//! Lectura segura de paquetes `.vsix` (archivos ZIP) en memoria.
//!
//! Un `.vsix` descargado de Open VSX es un ZIP no confiable. Este módulo
//! nunca lo extrae a disco ni lo carga entero: lee la cola del archivo para
//! hallar el registro de fin del directorio central, después el directorio
//! central y, bajo demanda, solo las entradas pedidas.
//!
//! Cada desplazamiento, longitud y tamaño sale de datos no confiables, así que
//! se verifica con aritmética comprobada contra la longitud del archivo, y
//! toda reserva de memoria queda acotada por [`MAX_ARCHIVE_BYTES`],
//! [`MAX_ENTRY_BYTES`] y el límite del directorio central. Ninguna entrada
//! provoca un pánico.
//!
//! Se leen los métodos 0 (guardado) y 8 (deflate crudo). ZIP64, archivos
//! multidisco, entradas cifradas y otros métodos son
//! [`VsixError::Unsupported`].

use std::collections::btree_map::{BTreeMap, Entry};
use std::fmt;
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

use miniz_oxide::inflate::{decompress_to_vec_with_limit, TINFLStatus};

/// Tamaño máximo aceptado para un `.vsix` (el mismo límite que la descarga).
pub const MAX_ARCHIVE_BYTES: u64 = 100 * 1024 * 1024;
/// Tamaño máximo de una entrada, una vez descomprimida.
pub const MAX_ENTRY_BYTES: u64 = 16 * 1024 * 1024;
/// Tamaño máximo del directorio central.
const MAX_CENTRAL_DIRECTORY_BYTES: u64 = 16 * 1024 * 1024;
/// `MAX_ENTRY_BYTES` como límite de salida del descompresor.
const MAX_ENTRY_LEN: usize = MAX_ENTRY_BYTES as usize;

/// Firma del registro de fin del directorio central ("EOCD").
const EOCD_SIGNATURE: u32 = 0x0605_4b50;
/// Longitud del registro de fin sin su comentario.
const EOCD_LEN: usize = 22;
/// El registro de fin mide 22 bytes más un comentario de hasta 65535: basta
/// con buscarlo en esa cola del archivo.
const EOCD_SEARCH_LEN: u64 = 22 + 0xFFFF;
const CENTRAL_HEADER_SIGNATURE: u32 = 0x0201_4b50;
const LOCAL_HEADER_SIGNATURE: u32 = 0x0403_4b50;
/// Longitud fija de una cabecera local, antes del nombre y el campo extra.
const LOCAL_HEADER_LEN: u64 = 30;

/// Bit 0 de los flags de una entrada: datos cifrados.
const FLAG_ENCRYPTED: u16 = 0x0001;
const METHOD_STORED: u16 = 0;
const METHOD_DEFLATED: u16 = 8;
/// Valores con los que ZIP64 indica que el dato real está en un registro
/// ZIP64.
const ZIP64_MARKER_U16: u16 = 0xFFFF;
const ZIP64_MARKER_U32: u32 = 0xFFFF_FFFF;

const UTF8_BOM: &[u8] = b"\xEF\xBB\xBF";

/// Error al leer un `.vsix`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VsixError {
    /// Fallo de entrada/salida al abrir o leer el archivo.
    Io(String),
    /// No hay registro de fin del directorio central: no es un ZIP.
    NotZip,
    /// ZIP que este lector no soporta: ZIP64, multidisco, entradas cifradas
    /// o métodos de compresión distintos de 0 y 8.
    Unsupported(String),
    /// Estructura inconsistente: rangos fuera del archivo, nombres inválidos
    /// o repetidos, deflate inválido, tamaños o CRC-32 que no cuadran.
    Corrupt(String),
    /// Supera un límite de tamaño: el archivo, el directorio central o una
    /// entrada.
    TooLarge(String),
    /// El archivo no tiene la entrada pedida.
    MissingEntry(String),
}

impl fmt::Display for VsixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(message) => write!(f, "I/O error: {message}"),
            Self::NotZip => f.write_str("not a ZIP archive"),
            Self::Unsupported(message) => write!(f, "unsupported archive: {message}"),
            Self::Corrupt(message) => write!(f, "corrupt archive: {message}"),
            Self::TooLarge(message) => write!(f, "too large: {message}"),
            Self::MissingEntry(name) => write!(f, "missing entry: {name}"),
        }
    }
}

impl std::error::Error for VsixError {}

/// Paquete `.vsix` abierto: el índice del directorio central y el lector del
/// que se sacan las entradas bajo demanda.
pub struct VsixArchive<R: Read + Seek> {
    reader: R,
    /// Longitud del archivo; todo rango leído se verifica contra ella.
    len: u64,
    /// Entradas por nombre; el `BTreeMap` las mantiene ordenadas.
    entries: BTreeMap<String, EntryInfo>,
}

impl VsixArchive<File> {
    /// Abre un `.vsix` del disco. Solo lee la cola del archivo y el
    /// directorio central; las entradas se leen después con [`Self::read`].
    pub fn open(path: &Path) -> Result<Self, VsixError> {
        let file = File::open(path)
            .map_err(|error| VsixError::Io(format!("{}: {error}", path.display())))?;
        Self::from_reader(file)
    }
}

impl VsixArchive<Cursor<Vec<u8>>> {
    /// Abre un `.vsix` que ya está en memoria.
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Self, VsixError> {
        Self::from_reader(Cursor::new(bytes))
    }
}

impl<R: Read + Seek> VsixArchive<R> {
    /// Indexa el directorio central de `reader` sin leer los datos de las
    /// entradas.
    fn from_reader(mut reader: R) -> Result<Self, VsixError> {
        let len = reader.seek(SeekFrom::End(0)).map_err(io_error)?;
        if len > MAX_ARCHIVE_BYTES {
            return Err(VsixError::TooLarge(format!(
                "the archive has {len} bytes; the limit is {MAX_ARCHIVE_BYTES}"
            )));
        }
        let directory = locate_central_directory(&mut reader, len)?;
        let bytes = read_range(
            &mut reader,
            len,
            directory.offset,
            directory.size,
            "the central directory",
        )?;
        let entries = parse_central_directory(&bytes, directory.entry_count)?;
        Ok(Self {
            reader,
            len,
            entries,
        })
    }

    /// Nombres de todas las entradas, ordenados.
    pub fn entry_names(&self) -> Vec<String> {
        self.entries.keys().cloned().collect()
    }

    /// Indica si el archivo tiene una entrada con ese nombre exacto.
    pub fn contains(&self, name: &str) -> bool {
        self.entries.contains_key(name)
    }

    /// Lee y descomprime una entrada; verifica su tamaño y su CRC-32.
    pub fn read(&mut self, name: &str) -> Result<Vec<u8>, VsixError> {
        let entry = *self
            .entries
            .get(name)
            .ok_or_else(|| VsixError::MissingEntry(name.to_string()))?;
        entry.check_readable(name)?;
        let data_offset = self.data_offset(name, entry.local_header_offset)?;
        let raw = read_range(
            &mut self.reader,
            self.len,
            data_offset,
            entry.compressed_size,
            &format!("the data of {name}"),
        )?;
        let data = if entry.method == METHOD_DEFLATED {
            inflate(name, &raw)?
        } else {
            raw
        };
        if data.len() as u64 != entry.uncompressed_size {
            return Err(VsixError::Corrupt(format!(
                "{name} has {} bytes but declares {}",
                data.len(),
                entry.uncompressed_size
            )));
        }
        if crc32(&data) != entry.crc32 {
            return Err(VsixError::Corrupt(format!("CRC-32 mismatch in {name}")));
        }
        Ok(data)
    }

    /// Lee una entrada como texto UTF-8, sin el BOM inicial si lo tiene.
    pub fn read_to_string(&mut self, name: &str) -> Result<String, VsixError> {
        let mut bytes = self.read(name)?;
        if bytes.starts_with(UTF8_BOM) {
            bytes.drain(..UTF8_BOM.len());
        }
        String::from_utf8(bytes)
            .map_err(|_| VsixError::Corrupt(format!("{name} is not valid UTF-8")))
    }

    /// Posición de los datos de una entrada según su cabecera local: el
    /// nombre y el campo extra locales pueden medir distinto que en el
    /// directorio central.
    fn data_offset(&mut self, name: &str, header_offset: u64) -> Result<u64, VsixError> {
        let header = read_range(
            &mut self.reader,
            self.len,
            header_offset,
            LOCAL_HEADER_LEN,
            &format!("the local header of {name}"),
        )?;
        let (name_len, extra_len) = local_header_lengths(&header)
            .ok_or_else(|| VsixError::Corrupt(format!("bad local header for {name}")))?;
        header_offset
            .checked_add(LOCAL_HEADER_LEN + u64::from(name_len) + u64::from(extra_len))
            .ok_or_else(|| VsixError::Corrupt(format!("the data of {name} is out of bounds")))
    }
}

/// Lo que el directorio central dice de una entrada.
#[derive(Debug, Clone, Copy)]
struct EntryInfo {
    flags: u16,
    method: u16,
    crc32: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_header_offset: u64,
}

impl EntryInfo {
    /// Rechaza, antes de leer nada del archivo, lo que no se puede o no se
    /// debe leer.
    fn check_readable(&self, name: &str) -> Result<(), VsixError> {
        if self.flags & FLAG_ENCRYPTED != 0 {
            return Err(VsixError::Unsupported(format!("{name} is encrypted")));
        }
        if self.method != METHOD_STORED && self.method != METHOD_DEFLATED {
            return Err(VsixError::Unsupported(format!(
                "{name} uses compression method {}",
                self.method
            )));
        }
        if self.uncompressed_size > MAX_ENTRY_BYTES {
            return Err(VsixError::TooLarge(format!(
                "{name} declares {} bytes; the limit is {MAX_ENTRY_BYTES}",
                self.uncompressed_size
            )));
        }
        if self.method == METHOD_STORED && self.compressed_size != self.uncompressed_size {
            return Err(VsixError::Corrupt(format!(
                "{name} is stored, but its compressed and uncompressed sizes differ"
            )));
        }
        // Los datos comprimidos también se cargan enteros en memoria.
        if self.compressed_size > MAX_ENTRY_BYTES {
            return Err(VsixError::TooLarge(format!(
                "{name} has {} compressed bytes; the limit is {MAX_ENTRY_BYTES}",
                self.compressed_size
            )));
        }
        Ok(())
    }
}

/// Dónde está el directorio central y cuántas entradas tiene.
struct CentralDirectory {
    offset: u64,
    size: u64,
    entry_count: u16,
}

/// Campos del registro de fin del directorio central.
struct EndOfCentralDirectory {
    disk: u16,
    directory_disk: u16,
    disk_entry_count: u16,
    entry_count: u16,
    directory_size: u32,
    directory_offset: u32,
}

/// Busca el registro de fin en la cola del archivo y valida lo que dice del
/// directorio central.
fn locate_central_directory<R: Read + Seek>(
    reader: &mut R,
    len: u64,
) -> Result<CentralDirectory, VsixError> {
    let tail_len = len.min(EOCD_SEARCH_LEN);
    let tail_start = len - tail_len;
    let tail = read_range(reader, len, tail_start, tail_len, "the end of the archive")?;
    let (record_pos, record) = find_end_of_central_directory(&tail).ok_or(VsixError::NotZip)?;

    if record.disk_entry_count == ZIP64_MARKER_U16
        || record.entry_count == ZIP64_MARKER_U16
        || record.directory_size == ZIP64_MARKER_U32
        || record.directory_offset == ZIP64_MARKER_U32
    {
        return Err(VsixError::Unsupported(
            "ZIP64 archives are not supported".to_string(),
        ));
    }
    if record.disk != 0
        || record.directory_disk != 0
        || record.disk_entry_count != record.entry_count
    {
        return Err(VsixError::Unsupported(
            "multi-disk archives are not supported".to_string(),
        ));
    }
    let size = u64::from(record.directory_size);
    if size > MAX_CENTRAL_DIRECTORY_BYTES {
        return Err(VsixError::TooLarge(format!(
            "the central directory has {size} bytes; the limit is {MAX_CENTRAL_DIRECTORY_BYTES}"
        )));
    }
    // El directorio central tiene que terminar antes del registro de fin.
    let offset = u64::from(record.directory_offset);
    let record_offset = tail_start.checked_add(record_pos as u64);
    match (offset.checked_add(size), record_offset) {
        (Some(end), Some(limit)) if end <= limit => Ok(CentralDirectory {
            offset,
            size,
            entry_count: record.entry_count,
        }),
        _ => Err(VsixError::Corrupt(
            "the central directory is out of bounds".to_string(),
        )),
    }
}

/// Busca hacia atrás en `tail` (la cola del archivo) un registro de fin cuyo
/// comentario termine justo donde termina el archivo. Así se descarta una
/// firma suelta dentro del comentario, y un archivo cortado no tiene registro
/// válido.
fn find_end_of_central_directory(tail: &[u8]) -> Option<(usize, EndOfCentralDirectory)> {
    let last_start = tail.len().checked_sub(EOCD_LEN)?;
    (0..=last_start).rev().find_map(|pos| {
        let mut fields = Fields::at(tail, pos);
        if fields.u32()? != EOCD_SIGNATURE {
            return None;
        }
        let record = EndOfCentralDirectory {
            disk: fields.u16()?,
            directory_disk: fields.u16()?,
            disk_entry_count: fields.u16()?,
            entry_count: fields.u16()?,
            directory_size: fields.u32()?,
            directory_offset: fields.u32()?,
        };
        let comment_len = usize::from(fields.u16()?);
        let record_end = pos.checked_add(EOCD_LEN)?.checked_add(comment_len)?;
        (record_end == tail.len()).then_some((pos, record))
    })
}

/// Cabecera de una entrada en el directorio central, sin su firma.
struct CentralHeader<'a> {
    flags: u16,
    method: u16,
    crc32: u32,
    compressed_size: u32,
    uncompressed_size: u32,
    disk_start: u16,
    local_header_offset: u32,
    name: &'a [u8],
}

impl<'a> CentralHeader<'a> {
    /// Lee una cabecera a continuación de su firma y salta su campo extra y
    /// su comentario. `None` si el directorio termina antes.
    fn parse(fields: &mut Fields<'a>) -> Option<Self> {
        fields.skip(4)?; // versión creadora y versión necesaria
        let flags = fields.u16()?;
        let method = fields.u16()?;
        fields.skip(4)?; // hora y fecha
        let crc32 = fields.u32()?;
        let compressed_size = fields.u32()?;
        let uncompressed_size = fields.u32()?;
        let name_len = fields.u16()?;
        let extra_len = fields.u16()?;
        let comment_len = fields.u16()?;
        let disk_start = fields.u16()?;
        fields.skip(6)?; // atributos interno y externo
        let local_header_offset = fields.u32()?;
        let name = fields.take(usize::from(name_len))?;
        fields.skip(usize::from(extra_len))?;
        fields.skip(usize::from(comment_len))?;
        Some(Self {
            flags,
            method,
            crc32,
            compressed_size,
            uncompressed_size,
            disk_start,
            local_header_offset,
            name,
        })
    }
}

/// Indexa por nombre las `entry_count` entradas del directorio central.
fn parse_central_directory(
    bytes: &[u8],
    entry_count: u16,
) -> Result<BTreeMap<String, EntryInfo>, VsixError> {
    let mut fields = Fields::at(bytes, 0);
    let mut entries = BTreeMap::new();
    for index in 0..entry_count {
        if fields.u32() != Some(CENTRAL_HEADER_SIGNATURE) {
            return Err(VsixError::Corrupt(format!(
                "central directory entry {index} has no valid header"
            )));
        }
        let header = CentralHeader::parse(&mut fields).ok_or_else(|| {
            VsixError::Corrupt(format!("central directory entry {index} is truncated"))
        })?;
        if [
            header.compressed_size,
            header.uncompressed_size,
            header.local_header_offset,
        ]
        .contains(&ZIP64_MARKER_U32)
        {
            return Err(VsixError::Unsupported(
                "ZIP64 archives are not supported".to_string(),
            ));
        }
        if header.disk_start != 0 {
            return Err(VsixError::Unsupported(
                "multi-disk archives are not supported".to_string(),
            ));
        }
        let name = std::str::from_utf8(header.name).map_err(|_| {
            VsixError::Corrupt(format!(
                "entry name is not valid UTF-8: {}",
                String::from_utf8_lossy(header.name)
            ))
        })?;
        let info = EntryInfo {
            flags: header.flags,
            method: header.method,
            crc32: header.crc32,
            compressed_size: u64::from(header.compressed_size),
            uncompressed_size: u64::from(header.uncompressed_size),
            local_header_offset: u64::from(header.local_header_offset),
        };
        match entries.entry(name.to_string()) {
            Entry::Occupied(_) => {
                return Err(VsixError::Corrupt(format!("duplicate entry name: {name}")));
            }
            Entry::Vacant(slot) => {
                slot.insert(info);
            }
        }
    }
    Ok(entries)
}

/// Longitudes del nombre y del campo extra de una cabecera local. `None` si
/// la firma no es la de una cabecera local.
fn local_header_lengths(header: &[u8]) -> Option<(u16, u16)> {
    let mut fields = Fields::at(header, 0);
    if fields.u32()? != LOCAL_HEADER_SIGNATURE {
        return None;
    }
    // Versión, flags, método, hora, fecha, CRC-32 y los dos tamaños.
    fields.skip(22)?;
    Some((fields.u16()?, fields.u16()?))
}

/// Lee `size` bytes desde `offset` después de comprobar que el rango cabe en
/// el archivo de `len` bytes. Quien llama acota `size` antes.
fn read_range<R: Read + Seek>(
    reader: &mut R,
    len: u64,
    offset: u64,
    size: u64,
    what: &str,
) -> Result<Vec<u8>, VsixError> {
    if !offset.checked_add(size).is_some_and(|end| end <= len) {
        return Err(VsixError::Corrupt(format!("{what} is out of bounds")));
    }
    let size = usize::try_from(size)
        .map_err(|_| VsixError::TooLarge(format!("{what} does not fit in memory")))?;
    let mut buffer = vec![0; size];
    reader.seek(SeekFrom::Start(offset)).map_err(io_error)?;
    reader.read_exact(&mut buffer).map_err(io_error)?;
    Ok(buffer)
}

/// Descomprime deflate crudo sin producir más de `MAX_ENTRY_BYTES`: un flujo
/// que se expande más allá es `TooLarge` sin llegar a reservar ese tamaño.
fn inflate(name: &str, compressed: &[u8]) -> Result<Vec<u8>, VsixError> {
    decompress_to_vec_with_limit(compressed, MAX_ENTRY_LEN).map_err(|error| {
        if error.status == TINFLStatus::HasMoreOutput {
            VsixError::TooLarge(format!(
                "{name} inflates to more than {MAX_ENTRY_BYTES} bytes"
            ))
        } else {
            VsixError::Corrupt(format!("invalid deflate data in {name}: {error}"))
        }
    })
}

/// Tabla de CRC-32/IEEE (polinomio reflejado `0xEDB88320`), calculada al
/// compilar.
const CRC32_TABLE: [u32; 256] = crc32_table();

const fn crc32_table() -> [u32; 256] {
    let mut table = [0; 256];
    let mut index = 0;
    while index < 256 {
        let mut value = index as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ 0xEDB8_8320
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[index] = value;
        index += 1;
    }
    table
}

/// CRC-32/IEEE de `data`, el que el ZIP guarda para cada entrada.
fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, &byte| {
        CRC32_TABLE[usize::from(crc as u8 ^ byte)] ^ (crc >> 8)
    })
}

/// Cursor de campos little-endian sobre un bloque ya leído. Una lectura que
/// se saldría del bloque devuelve `None` en vez de entrar en pánico.
struct Fields<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Fields<'a> {
    fn at(bytes: &'a [u8], pos: usize) -> Self {
        Self { bytes, pos }
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(count)?;
        let slice = self.bytes.get(self.pos..end)?;
        self.pos = end;
        Some(slice)
    }

    fn skip(&mut self, count: usize) -> Option<()> {
        self.take(count).map(|_| ())
    }

    fn u16(&mut self) -> Option<u16> {
        self.take(2)?.try_into().ok().map(u16::from_le_bytes)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take(4)?.try_into().ok().map(u32::from_le_bytes)
    }
}

fn io_error(error: std::io::Error) -> VsixError {
    VsixError::Io(error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    // --- Constructor de ZIP para las pruebas ---

    const FLAG_ENCRYPTED: u16 = 0x0001;
    const FLAG_DATA_DESCRIPTOR: u16 = 0x0008;
    /// Longitud del registro de fin sin comentario.
    const EOCD_LEN: usize = 22;

    /// Entrada de un ZIP de prueba. Cada campo se escribe tal cual, así una
    /// prueba puede falsificar uno solo.
    #[derive(Clone)]
    struct TestEntry {
        name: Vec<u8>,
        flags: u16,
        method: u16,
        crc32: u32,
        compressed_size: u32,
        uncompressed_size: u32,
        disk_start: u16,
        /// Desplazamiento de la cabecera local escrito en el directorio
        /// central; `None` escribe el real.
        local_header_offset: Option<u32>,
        local_extra: Vec<u8>,
        central_extra: Vec<u8>,
        /// Bytes escritos tras la cabecera local.
        data: Vec<u8>,
    }

    fn stored(name: &str, content: &[u8]) -> TestEntry {
        TestEntry {
            name: name.as_bytes().to_vec(),
            flags: 0,
            method: 0,
            crc32: reference_crc32(content),
            compressed_size: len_u32(content),
            uncompressed_size: len_u32(content),
            disk_start: 0,
            local_header_offset: None,
            local_extra: Vec::new(),
            central_extra: Vec::new(),
            data: content.to_vec(),
        }
    }

    fn deflated(name: &str, content: &[u8]) -> TestEntry {
        let data = miniz_oxide::deflate::compress_to_vec(content, 6);
        TestEntry {
            method: 8,
            compressed_size: len_u32(&data),
            data,
            ..stored(name, content)
        }
    }

    fn len_u16(bytes: &[u8]) -> u16 {
        u16::try_from(bytes.len()).unwrap()
    }

    fn len_u32(bytes: &[u8]) -> u32 {
        u32::try_from(bytes.len()).unwrap()
    }

    fn put_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    fn put_u32(out: &mut Vec<u8>, value: u32) {
        out.extend_from_slice(&value.to_le_bytes());
    }

    /// Sobrescribe bytes de `bytes` a partir de `at`.
    fn patch(bytes: &mut [u8], at: usize, value: &[u8]) {
        bytes[at..at + value.len()].copy_from_slice(value);
    }

    /// Arma un ZIP en memoria: cabeceras locales con sus datos (y descriptor
    /// de datos si la entrada lleva el bit 3), directorio central y registro
    /// de fin con `comment`.
    fn build_zip(entries: &[TestEntry], comment: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for entry in entries {
            let offset = entry.local_header_offset.unwrap_or(len_u32(&out));
            let descriptor = entry.flags & FLAG_DATA_DESCRIPTOR != 0;
            let (crc32, compressed_size, uncompressed_size) = if descriptor {
                (0, 0, 0)
            } else {
                (entry.crc32, entry.compressed_size, entry.uncompressed_size)
            };
            put_u32(&mut out, 0x0403_4b50);
            put_u16(&mut out, 20);
            put_u16(&mut out, entry.flags);
            put_u16(&mut out, entry.method);
            put_u32(&mut out, 0);
            put_u32(&mut out, crc32);
            put_u32(&mut out, compressed_size);
            put_u32(&mut out, uncompressed_size);
            put_u16(&mut out, len_u16(&entry.name));
            put_u16(&mut out, len_u16(&entry.local_extra));
            out.extend_from_slice(&entry.name);
            out.extend_from_slice(&entry.local_extra);
            out.extend_from_slice(&entry.data);
            if descriptor {
                put_u32(&mut out, 0x0807_4b50);
                put_u32(&mut out, entry.crc32);
                put_u32(&mut out, entry.compressed_size);
                put_u32(&mut out, entry.uncompressed_size);
            }

            put_u32(&mut central, 0x0201_4b50);
            put_u16(&mut central, 20);
            put_u16(&mut central, 20);
            put_u16(&mut central, entry.flags);
            put_u16(&mut central, entry.method);
            put_u32(&mut central, 0);
            put_u32(&mut central, entry.crc32);
            put_u32(&mut central, entry.compressed_size);
            put_u32(&mut central, entry.uncompressed_size);
            put_u16(&mut central, len_u16(&entry.name));
            put_u16(&mut central, len_u16(&entry.central_extra));
            put_u16(&mut central, 0);
            put_u16(&mut central, entry.disk_start);
            put_u16(&mut central, 0);
            put_u32(&mut central, 0);
            put_u32(&mut central, offset);
            central.extend_from_slice(&entry.name);
            central.extend_from_slice(&entry.central_extra);
        }
        let directory_offset = len_u32(&out);
        let count = u16::try_from(entries.len()).unwrap();
        out.extend_from_slice(&central);
        put_u32(&mut out, 0x0605_4b50);
        put_u16(&mut out, 0);
        put_u16(&mut out, 0);
        put_u16(&mut out, count);
        put_u16(&mut out, count);
        put_u32(&mut out, len_u32(&central));
        put_u32(&mut out, directory_offset);
        put_u16(&mut out, len_u16(comment));
        out.extend_from_slice(comment);
        out
    }

    /// CRC-32/IEEE bit a bit, independiente de la tabla del módulo.
    fn reference_crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFF_u32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
            }
        }
        !crc
    }

    /// Escritor de bits de deflate: los valores van con el bit menos
    /// significativo primero y los códigos Huffman con el más significativo
    /// primero.
    #[derive(Default)]
    struct BitWriter {
        bytes: Vec<u8>,
        current: u8,
        filled: u32,
    }

    impl BitWriter {
        fn put_bits(&mut self, value: u32, count: u32) {
            for index in 0..count {
                if (value >> index) & 1 == 1 {
                    self.current |= 1 << self.filled;
                }
                self.filled += 1;
                if self.filled == 8 {
                    self.bytes.push(self.current);
                    self.current = 0;
                    self.filled = 0;
                }
            }
        }

        fn put_code(&mut self, code: u32, len: u32) {
            for index in (0..len).rev() {
                self.put_bits((code >> index) & 1, 1);
            }
        }

        fn finish(mut self) -> Vec<u8> {
            if self.filled > 0 {
                self.bytes.push(self.current);
            }
            self.bytes
        }
    }

    /// Flujo deflate crudo de un solo bloque con Huffman fijo que se expande
    /// a `1 + 258 * copies` bytes `a`: un literal y luego copias de 258 bytes
    /// a distancia 1. Ocupa unos 13 bits por copia.
    fn deflate_bomb(copies: usize) -> Vec<u8> {
        let mut bits = BitWriter::default();
        bits.put_bits(1, 1); // BFINAL
        bits.put_bits(1, 2); // BTYPE = 01: Huffman fijo
        bits.put_code(0x30 + u32::from(b'a'), 8); // literal 'a'
        for _ in 0..copies {
            bits.put_code(0xC0 + (285 - 280), 8); // longitud 258 (símbolo 285)
            bits.put_code(0, 5); // distancia 1 (código 0)
        }
        bits.put_code(0, 7); // fin de bloque (símbolo 256)
        bits.finish()
    }

    /// Generador xorshift64 determinista para las pruebas de robustez.
    struct XorShift(u64);

    impl XorShift {
        fn next_u64(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }

        fn byte(&mut self) -> u8 {
            self.next_u64().to_le_bytes()[3]
        }

        fn below(&mut self, bound: usize) -> usize {
            usize::try_from(self.next_u64() % u64::try_from(bound).unwrap()).unwrap()
        }
    }

    /// Archivo temporal fuera del repositorio; se borra al terminar la
    /// prueba, también si falla.
    struct TempFile(PathBuf);

    impl TempFile {
        fn new(tag: &str) -> Self {
            let nanos = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|elapsed| elapsed.as_nanos())
                .unwrap_or_default();
            let name = format!("karkinos-vsix-{tag}-{}-{nanos}.vsix", std::process::id());
            Self(std::env::temp_dir().join(name))
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    const PACKAGE_JSON: &str = r#"{"name":"sample-theme","publisher":"karkinos","contributes":{"themes":[{"label":"Sample","uiTheme":"vs-dark","path":"./themes/sample.json"}]}}"#;
    const THEME_JSON: &str = r##"{"name":"Sample","type":"dark","colors":{"editor.background":"#1e1e1e","editor.foreground":"#d4d4d4"},"tokenColors":[]}"##;

    /// Paquete pequeño con entradas guardadas, comprimidas y un comentario.
    fn sample_archive() -> Vec<u8> {
        build_zip(
            &[
                stored("extension.vsixmanifest", b"<PackageManifest/>"),
                deflated("extension/package.json", PACKAGE_JSON.as_bytes()),
                deflated("extension/themes/sample.json", THEME_JSON.as_bytes()),
            ],
            b"sample package",
        )
    }

    fn open_bytes(bytes: Vec<u8>) -> VsixArchive<Cursor<Vec<u8>>> {
        VsixArchive::from_bytes(bytes).expect("the archive should open")
    }

    fn open_error(bytes: Vec<u8>) -> VsixError {
        match VsixArchive::from_bytes(bytes) {
            Ok(_) => panic!("the archive should not open"),
            Err(error) => error,
        }
    }

    /// Error de `read(name)` sobre un ZIP con `entries`.
    fn read_error(entries: &[TestEntry], name: &str) -> VsixError {
        open_bytes(build_zip(entries, b"")).read(name).unwrap_err()
    }

    /// ZIP escrito por `zipfile` de Python sobre un flujo sin `seek`: las dos
    /// entradas (una comprimida y una guardada) llevan el bit 3, sus cabeceras
    /// locales tienen CRC y tamaños en cero y los datos van seguidos de un
    /// descriptor. `unzip -t` lo valida.
    const PYTHON_ZIPFILE_ARCHIVE: [u8; 369] = [
        0x50, 0x4b, 0x03, 0x04, 0x14, 0x00, 0x08, 0x00, 0x08, 0x00, 0x00, 0x00, 0x21, 0x58, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x16, 0x00, 0x00, 0x00,
        0x65, 0x78, 0x74, 0x65, 0x6e, 0x73, 0x69, 0x6f, 0x6e, 0x2f, 0x70, 0x61, 0x63, 0x6b, 0x61,
        0x67, 0x65, 0x2e, 0x6a, 0x73, 0x6f, 0x6e, 0xab, 0x56, 0xca, 0x4b, 0xcc, 0x4d, 0x55, 0xb2,
        0x52, 0x4a, 0xcb, 0xac, 0x28, 0x29, 0x2d, 0x4a, 0x55, 0xd2, 0x51, 0x2a, 0x4b, 0x2d, 0x2a,
        0xce, 0xcc, 0xcf, 0x03, 0x8a, 0x19, 0xea, 0x19, 0xe8, 0x19, 0x00, 0x45, 0x92, 0xf3, 0xf3,
        0x4a, 0x8a, 0x32, 0x93, 0x4a, 0x4b, 0x52, 0x8b, 0x95, 0xac, 0xaa, 0x95, 0x4a, 0x32, 0x52,
        0x73, 0x41, 0xac, 0xe8, 0xd8, 0xda, 0x5a, 0x00, 0x50, 0x4b, 0x07, 0x08, 0x6b, 0xc7, 0x7f,
        0xfa, 0x3d, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x50, 0x4b, 0x03, 0x04, 0x14, 0x00,
        0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x21, 0x58, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x14, 0x00, 0x00, 0x00, 0x65, 0x78, 0x74, 0x65, 0x6e, 0x73,
        0x69, 0x6f, 0x6e, 0x2f, 0x72, 0x65, 0x61, 0x64, 0x6d, 0x65, 0x2e, 0x74, 0x78, 0x74, 0x73,
        0x74, 0x6f, 0x72, 0x65, 0x64, 0x20, 0x62, 0x79, 0x20, 0x7a, 0x69, 0x70, 0x66, 0x69, 0x6c,
        0x65, 0x0a, 0x50, 0x4b, 0x07, 0x08, 0x54, 0x90, 0x7a, 0xd5, 0x12, 0x00, 0x00, 0x00, 0x12,
        0x00, 0x00, 0x00, 0x50, 0x4b, 0x01, 0x02, 0x14, 0x03, 0x14, 0x00, 0x08, 0x00, 0x08, 0x00,
        0x00, 0x00, 0x21, 0x58, 0x6b, 0xc7, 0x7f, 0xfa, 0x3d, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00,
        0x00, 0x16, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xa4, 0x01,
        0x00, 0x00, 0x00, 0x00, 0x65, 0x78, 0x74, 0x65, 0x6e, 0x73, 0x69, 0x6f, 0x6e, 0x2f, 0x70,
        0x61, 0x63, 0x6b, 0x61, 0x67, 0x65, 0x2e, 0x6a, 0x73, 0x6f, 0x6e, 0x50, 0x4b, 0x01, 0x02,
        0x14, 0x03, 0x14, 0x00, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x21, 0x58, 0x54, 0x90, 0x7a,
        0xd5, 0x12, 0x00, 0x00, 0x00, 0x12, 0x00, 0x00, 0x00, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xa4, 0x01, 0x81, 0x00, 0x00, 0x00, 0x65, 0x78, 0x74,
        0x65, 0x6e, 0x73, 0x69, 0x6f, 0x6e, 0x2f, 0x72, 0x65, 0x61, 0x64, 0x6d, 0x65, 0x2e, 0x74,
        0x78, 0x74, 0x50, 0x4b, 0x05, 0x06, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x02, 0x00, 0x86,
        0x00, 0x00, 0x00, 0xd5, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    // --- Fin del directorio central ---

    #[test]
    fn end_of_central_directory_is_found_behind_the_longest_comment() {
        let longest = vec![b'x'; 0xFFFF];
        // Una firma de fin falsa dentro del comentario no confunde la
        // búsqueda: su longitud de comentario no llega al final del archivo.
        let mut fake_signature = b"PK\x05\x06".to_vec();
        fake_signature.resize(40, 0);
        for comment in [longest, fake_signature] {
            let mut archive = open_bytes(build_zip(&[stored("a.txt", b"found")], &comment));
            assert_eq!(archive.read("a.txt").unwrap(), b"found");
        }
    }

    #[test]
    fn bytes_without_end_of_central_directory_are_not_zip() {
        let mut headers_only = build_zip(&[stored("a.txt", b"data")], b"");
        headers_only.truncate(headers_only.len() - EOCD_LEN);
        for bytes in [
            Vec::new(),
            b"plain text, not a package".to_vec(),
            headers_only,
        ] {
            assert_eq!(open_error(bytes), VsixError::NotZip);
        }
    }

    // --- ZIP64 y multidisco ---

    #[test]
    fn zip64_markers_are_unsupported() {
        let base = build_zip(&[stored("a.txt", b"data")], b"");
        let eocd = base.len() - EOCD_LEN;
        // Registro de fin: los dos contadores de entradas (8..12), el tamaño
        // (12) y el desplazamiento (16) del directorio central.
        for field in [8, 12, 16] {
            let mut bytes = base.clone();
            patch(&mut bytes, eocd + field, &u32::MAX.to_le_bytes());
            let error = open_error(bytes);
            assert!(
                matches!(error, VsixError::Unsupported(_)),
                "EOCD field {field}: {error:?}"
            );
        }
        // Directorio central: tamaños y desplazamiento de la cabecera local.
        let entry_markers: [fn(&mut TestEntry); 3] = [
            |entry| entry.compressed_size = u32::MAX,
            |entry| entry.uncompressed_size = u32::MAX,
            |entry| entry.local_header_offset = Some(u32::MAX),
        ];
        for mark in entry_markers {
            let mut entry = stored("a.txt", b"data");
            mark(&mut entry);
            let error = open_error(build_zip(&[entry], b""));
            assert!(matches!(error, VsixError::Unsupported(_)), "{error:?}");
        }
    }

    #[test]
    fn multi_disk_archives_are_unsupported() {
        let base = build_zip(&[stored("a.txt", b"data")], b"");
        let eocd = base.len() - EOCD_LEN;
        // Número de disco, disco del directorio y entradas en este disco.
        for (field, value) in [(4, 1_u16), (6, 1), (8, 0)] {
            let mut bytes = base.clone();
            patch(&mut bytes, eocd + field, &value.to_le_bytes());
            let error = open_error(bytes);
            assert!(
                matches!(error, VsixError::Unsupported(_)),
                "EOCD field {field}: {error:?}"
            );
        }
        let mut entry = stored("a.txt", b"data");
        entry.disk_start = 1;
        let error = open_error(build_zip(&[entry], b""));
        assert!(matches!(error, VsixError::Unsupported(_)), "{error:?}");
    }

    // --- Límites del archivo ---

    #[test]
    fn archive_above_size_limit_is_too_large() {
        // Archivo disperso: ocupa el tamaño sin escribir datos.
        let file = TempFile::new("too-large");
        File::create(file.path())
            .and_then(|handle| handle.set_len(MAX_ARCHIVE_BYTES + 1))
            .unwrap();
        let result = VsixArchive::open(file.path());
        assert!(matches!(result, Err(VsixError::TooLarge(_))));
    }

    #[test]
    fn central_directory_above_size_limit_is_too_large() {
        let mut bytes = build_zip(&[stored("a.txt", b"data")], b"");
        let eocd = bytes.len() - EOCD_LEN;
        patch(
            &mut bytes,
            eocd + 12,
            &(16 * 1024 * 1024 + 1_u32).to_le_bytes(),
        );
        let error = open_error(bytes);
        assert!(matches!(error, VsixError::TooLarge(_)), "{error:?}");
    }

    // --- Nombres de entrada ---

    #[test]
    fn invalid_utf8_entry_name_is_corrupt() {
        let mut entry = stored("a.txt", b"data");
        entry.name = vec![b'a', 0xFF, b'b'];
        let error = open_error(build_zip(&[entry], b""));
        assert!(matches!(error, VsixError::Corrupt(_)), "{error:?}");
    }

    #[test]
    fn duplicate_entry_name_is_corrupt() {
        let bytes = build_zip(
            &[
                stored("extension/package.json", b"{}"),
                stored("extension/package.json", b"[]"),
            ],
            b"",
        );
        let error = open_error(bytes);
        assert!(matches!(error, VsixError::Corrupt(_)), "{error:?}");
    }

    #[test]
    fn entry_names_are_sorted_and_contains_finds_them() {
        let archive = open_bytes(build_zip(
            &[
                stored("extension/package.json", b"{}"),
                stored("[Content_Types].xml", b"<Types/>"),
                stored("extension/", b""),
                stored("extension.vsixmanifest", b"<PackageManifest/>"),
            ],
            b"",
        ));
        assert_eq!(
            archive.entry_names(),
            [
                "[Content_Types].xml",
                "extension.vsixmanifest",
                "extension/",
                "extension/package.json",
            ]
        );
        assert!(archive.contains("extension/package.json"));
        assert!(!archive.contains("extension/package.nls.json"));
    }

    // --- Lectura de entradas ---

    #[test]
    fn reads_stored_entry() {
        // "123456789" es el valor de control de CRC-32/IEEE: 0xCBF43926.
        let mut entry = stored("check.txt", b"123456789");
        entry.crc32 = 0xCBF4_3926;
        let mut archive = open_bytes(build_zip(&[entry], b""));
        assert_eq!(archive.read("check.txt").unwrap(), b"123456789");
    }

    #[test]
    fn reads_deflated_entry() {
        let content = PACKAGE_JSON.repeat(20);
        let entry = deflated("extension/package.json", content.as_bytes());
        assert!(
            entry.data.len() < content.len(),
            "the entry must really be compressed"
        );
        let mut archive = open_bytes(build_zip(&[entry], b""));
        assert_eq!(
            archive.read("extension/package.json").unwrap(),
            content.as_bytes()
        );
    }

    #[test]
    fn data_offset_comes_from_the_local_header() {
        // Como en los ZIP de Info-ZIP, el campo extra local ("UT" con dos
        // fechas) mide distinto que el del directorio central (una fecha).
        let mut entry = stored("extension/package.json", PACKAGE_JSON.as_bytes());
        entry.local_extra = vec![0x55, 0x54, 0x09, 0x00, 0x03, 1, 2, 3, 4, 5, 6, 7, 8];
        entry.central_extra = vec![0x55, 0x54, 0x05, 0x00, 0x03, 1, 2, 3, 4];
        let mut archive = open_bytes(build_zip(&[entry], b""));
        assert_eq!(
            archive.read_to_string("extension/package.json").unwrap(),
            PACKAGE_JSON
        );
    }

    #[test]
    fn entry_ranges_outside_the_file_are_corrupt() {
        let content = b"some entry data";
        let file_len = build_zip(&[stored("a.txt", content)], b"").len();
        let mut past_end = stored("a.txt", content);
        past_end.local_header_offset = Some(1_000_000);
        let mut header_cut_by_end = stored("a.txt", content);
        header_cut_by_end.local_header_offset = Some(u32::try_from(file_len - 10).unwrap());
        let mut not_a_header = stored("a.txt", content);
        not_a_header.local_header_offset = Some(1);
        let mut data_past_end = deflated("a.txt", content);
        data_past_end.compressed_size = 1_000_000;
        for (label, entry) in [
            ("local header past the end", past_end),
            ("local header cut by the end", header_cut_by_end),
            ("bad local header signature", not_a_header),
            ("data past the end", data_past_end),
        ] {
            let error = read_error(&[entry], "a.txt");
            assert!(matches!(error, VsixError::Corrupt(_)), "{label}: {error:?}");
        }
        // Campo extra local que llevaría el inicio de los datos fuera del
        // archivo (la longitud del extra está en el byte 28 de la cabecera).
        let mut bytes = build_zip(&[stored("a.txt", content)], b"");
        patch(&mut bytes, 28, &u16::MAX.to_le_bytes());
        let error = open_bytes(bytes).read("a.txt").unwrap_err();
        assert!(
            matches!(error, VsixError::Corrupt(_)),
            "extra past the end: {error:?}"
        );
    }

    #[test]
    fn encrypted_entry_is_unsupported() {
        let mut secret = stored("secret.txt", b"data");
        secret.flags |= FLAG_ENCRYPTED;
        let mut archive = open_bytes(build_zip(&[secret, stored("plain.txt", b"ok")], b""));
        assert!(matches!(
            archive.read("secret.txt"),
            Err(VsixError::Unsupported(_))
        ));
        // El resto del paquete sigue legible.
        assert_eq!(archive.read("plain.txt").unwrap(), b"ok");
    }

    #[test]
    fn data_descriptor_entries_from_another_writer_are_read() {
        assert_ne!(
            PYTHON_ZIPFILE_ARCHIVE[6] & 0x08,
            0,
            "the fixture must set flag bit 3"
        );
        let mut archive = open_bytes(PYTHON_ZIPFILE_ARCHIVE.to_vec());
        assert_eq!(
            archive.read_to_string("extension/package.json").unwrap(),
            r#"{"name":"fixture","version":"1.0.0","contributes":{"themes":[]}}"#
        );
        assert_eq!(
            archive.read_to_string("extension/readme.txt").unwrap(),
            "stored by zipfile\n"
        );
    }

    #[test]
    fn unknown_compression_method_is_unsupported() {
        let mut bzip2 = stored("bzip2.bin", b"data");
        bzip2.method = 12;
        let error = read_error(&[bzip2], "bzip2.bin");
        assert!(matches!(error, VsixError::Unsupported(_)), "{error:?}");
    }

    #[test]
    fn stored_entry_with_different_sizes_is_corrupt() {
        let mut entry = stored("a.txt", b"data");
        entry.uncompressed_size += 1;
        let error = read_error(&[entry], "a.txt");
        assert!(matches!(error, VsixError::Corrupt(_)), "{error:?}");
    }

    #[test]
    fn invalid_deflate_data_is_corrupt() {
        // 0xFF abre un bloque final de tipo 11, que deflate reserva.
        let entry = TestEntry {
            method: 8,
            compressed_size: 8,
            data: vec![0xFF; 8],
            ..stored("a.txt", b"data")
        };
        let error = read_error(&[entry], "a.txt");
        assert!(matches!(error, VsixError::Corrupt(_)), "{error:?}");
    }

    #[test]
    fn declared_size_above_limit_is_too_large() {
        // Cabeceras falsificadas: los datos reales miden unos pocos bytes y
        // nada llega a reservarse.
        let over = u32::try_from(MAX_ENTRY_BYTES + 1).unwrap();
        let mut big_deflated = deflated("big.json", b"{}");
        big_deflated.uncompressed_size = over;
        let mut big_stored = stored("big.bin", b"tiny");
        big_stored.compressed_size = over;
        big_stored.uncompressed_size = over;
        let mut big_compressed = deflated("packed.json", b"{}");
        big_compressed.compressed_size = over;
        let mut archive = open_bytes(build_zip(&[big_deflated, big_stored, big_compressed], b""));
        for name in ["big.json", "big.bin", "packed.json"] {
            let error = archive.read(name).unwrap_err();
            assert!(matches!(error, VsixError::TooLarge(_)), "{name}: {error:?}");
        }
    }

    #[test]
    fn inflated_size_above_limit_is_too_large() {
        // El flujo de prueba es válido: con dos copias se lee entero.
        let expected = vec![b'a'; 1 + 258 * 2];
        let small = deflate_bomb(2);
        let entry = TestEntry {
            method: 8,
            compressed_size: len_u32(&small),
            data: small,
            ..stored("small.bin", &expected)
        };
        assert_eq!(
            open_bytes(build_zip(&[entry], b""))
                .read("small.bin")
                .unwrap(),
            expected
        );

        // La cabecera declara 1 KiB, pero el flujo (unos 100 KiB) se expande
        // a más de `MAX_ENTRY_BYTES`.
        let copies = usize::try_from(MAX_ENTRY_BYTES).unwrap() / 258 + 1;
        let bomb = deflate_bomb(copies);
        let entry = TestEntry {
            method: 8,
            compressed_size: len_u32(&bomb),
            uncompressed_size: 1024,
            data: bomb,
            ..stored("bomb.bin", b"")
        };
        let error = read_error(&[entry], "bomb.bin");
        assert!(matches!(error, VsixError::TooLarge(_)), "{error:?}");
    }

    #[test]
    fn inflated_length_different_from_declared_is_corrupt() {
        let content = br#"{"name":"short"}"#;
        let mut shorter = deflated("a.json", content);
        shorter.uncompressed_size -= 1;
        let mut longer = deflated("a.json", content);
        longer.uncompressed_size += 1;
        for entry in [shorter, longer] {
            let error = read_error(&[entry], "a.json");
            assert!(matches!(error, VsixError::Corrupt(_)), "{error:?}");
        }
    }

    #[test]
    fn crc_mismatch_is_corrupt() {
        for mut entry in [
            stored("a.txt", b"stored data"),
            deflated("a.txt", b"deflated data"),
        ] {
            entry.crc32 ^= 1;
            let error = read_error(&[entry], "a.txt");
            assert!(matches!(error, VsixError::Corrupt(_)), "{error:?}");
        }
    }

    #[test]
    fn unknown_entry_is_missing_entry() {
        let mut archive = open_bytes(sample_archive());
        let expected = VsixError::MissingEntry("extension/missing.json".to_string());
        assert_eq!(
            archive.read("extension/missing.json").unwrap_err(),
            expected
        );
        assert_eq!(
            archive
                .read_to_string("extension/missing.json")
                .unwrap_err(),
            expected
        );
    }

    #[test]
    fn read_to_string_strips_utf8_bom() {
        let content = "\u{FEFF}{\"displayName\":\"Sample\"}";
        let mut archive = open_bytes(build_zip(
            &[stored("extension/package.nls.json", content.as_bytes())],
            b"",
        ));
        assert_eq!(
            archive
                .read_to_string("extension/package.nls.json")
                .unwrap(),
            "{\"displayName\":\"Sample\"}"
        );
        // `read` devuelve los bytes tal cual, BOM incluido.
        assert_eq!(
            archive.read("extension/package.nls.json").unwrap(),
            content.as_bytes()
        );
    }

    #[test]
    fn read_to_string_rejects_invalid_utf8() {
        let mut archive = open_bytes(build_zip(&[stored("bad.txt", &[b'a', 0xFF, b'b'])], b""));
        let error = archive.read_to_string("bad.txt").unwrap_err();
        assert!(matches!(error, VsixError::Corrupt(_)), "{error:?}");
        assert_eq!(archive.read("bad.txt").unwrap(), [b'a', 0xFF, b'b']);
    }

    #[test]
    fn open_reads_an_archive_from_disk() {
        let file = TempFile::new("open");
        std::fs::write(file.path(), sample_archive()).unwrap();
        let mut archive = VsixArchive::open(file.path()).unwrap();
        assert_eq!(
            archive.read_to_string("extension/package.json").unwrap(),
            PACKAGE_JSON
        );
        assert_eq!(
            archive
                .read_to_string("extension/themes/sample.json")
                .unwrap(),
            THEME_JSON
        );
        // Una ruta que no existe es un error de E/S.
        let missing = TempFile::new("missing");
        assert!(matches!(
            VsixArchive::open(missing.path()),
            Err(VsixError::Io(_))
        ));
    }

    // --- Robustez: nunca entra en pánico ---

    #[test]
    fn every_truncated_prefix_is_an_error() {
        let bytes = sample_archive();
        for len in 0..bytes.len() {
            assert!(
                VsixArchive::from_bytes(bytes[..len].to_vec()).is_err(),
                "a prefix of {len} bytes opened"
            );
        }
    }

    #[test]
    fn random_bytes_are_an_error() {
        let mut rng = XorShift(0x0123_4567_89AB_CDEF);
        for len in [1, 21, 22, 23, 64, 1024, 70_000] {
            let bytes: Vec<u8> = (0..len).map(|_| rng.byte()).collect();
            assert!(
                VsixArchive::from_bytes(bytes).is_err(),
                "{len} random bytes opened"
            );
        }
        // Un registro de fin plausible tras bytes aleatorios apunta a basura:
        // también falla.
        for round in 0..200 {
            let mut bytes: Vec<u8> = (0..rng.below(4096)).map(|_| rng.byte()).collect();
            let count = u16::try_from(1 + rng.below(50)).unwrap();
            put_u32(&mut bytes, 0x0605_4b50);
            put_u16(&mut bytes, 0);
            put_u16(&mut bytes, 0);
            put_u16(&mut bytes, count);
            put_u16(&mut bytes, count);
            put_u32(&mut bytes, u32::try_from(rng.below(8192)).unwrap());
            put_u32(&mut bytes, u32::try_from(rng.below(8192)).unwrap());
            put_u16(&mut bytes, 0);
            assert!(
                VsixArchive::from_bytes(bytes).is_err(),
                "round {round} opened"
            );
        }
    }

    #[test]
    fn mutated_archives_never_panic() {
        let bases = [sample_archive(), PYTHON_ZIPFILE_ARCHIVE.to_vec()];
        let mut rng = XorShift(0x5EED_5EED_5EED_5EED);
        for iteration in 0..2000 {
            let mut bytes = bases[iteration % bases.len()].clone();
            for _ in 0..=rng.below(4) {
                let at = rng.below(bytes.len());
                bytes[at] = rng.byte();
            }
            if let Ok(mut archive) = VsixArchive::from_bytes(bytes) {
                for name in archive.entry_names() {
                    let _ = archive.read(&name);
                    let _ = archive.read_to_string(&name);
                }
            }
        }
    }
}
