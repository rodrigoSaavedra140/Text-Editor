//! S9 (Roadmap v0.2.72): servicio de extensiones (Open VSX y `.vsix`).
//!
//! `ExtensionsService` posee el estado de la pestaña Open VSX (búsqueda,
//! resultados, errores y canales de fondo) y las operaciones sobre los
//! paquetes `.vsix` descargados. `app.rs` conserva solo la orquestación
//! que toca pestañas y presentación, igual que `lsp_service.rs` y
//! `terminal_service.rs`.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};

use karkinos_core::extension_manifest::{Compatibility, ExtensionManifest};
use karkinos_core::open_vsx::{OpenVsxClient, OpenVsxExtension, OpenVsxSearchResult};

use crate::document_service::DocumentService;

/// S2: cuántos `package.json` se bajan a la vez después de una búsqueda.
const MAX_MANIFEST_FETCHES: usize = 6;

/// S2: compatibilidad de un resultado del Marketplace, antes de descargarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompatState {
    /// Su `package.json` todavía se está bajando.
    Pending,
    Ready(Compatibility),
    /// Sin URL de manifiesto, o no se pudo bajar o leer.
    Failed,
}

/// Baja el `package.json` de una URL. En la app es
/// `OpenVsxClient::fetch_manifest`; los tests ponen uno sin red.
pub type ManifestFetcher = Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

/// Resultado de un chequeo: `(generación de la búsqueda, clave, estado)`.
type CompatMessage = (u64, String, CompatState);

/// S2: clave de compatibilidad de un resultado: `namespace.name@version`.
pub fn compat_key(ext: &OpenVsxExtension) -> String {
    format!("{}@{}", ext.id(), ext.version)
}

/// S3 (Rust IDE): estado y operaciones del catálogo Open VSX.
pub struct ExtensionsService {
    pub open_vsx_query_input: String,
    pub open_vsx_results: Vec<OpenVsxExtension>,
    pub open_vsx_total: usize,
    pub open_vsx_searching: bool,
    pub open_vsx_error: Option<String>,
    pub open_vsx_status: Option<String>,
    /// Identificador (`namespace.name`) de la extensión que se está descargando.
    /// La UI lo usa para mostrar el estado "Downloading" en su tarjeta.
    pub downloading: Option<String>,
    /// Filtro "Themes only" del Marketplace: busca con `category=Themes`.
    pub themes_only: bool,
    /// Carpeta de los `.vsix` (por defecto `~/.karkinos/extensions`; los
    /// tests usan una temporal con `with_dir`).
    dir: PathBuf,
    open_vsx_rx: Option<Receiver<Result<OpenVsxSearchResult, String>>>,
    /// Resultado de la descarga: `(archivo .vsix, mensaje)` o el error.
    open_vsx_download_rx: Option<Receiver<Result<(String, String), String>>>,
    /// S2: número de la búsqueda actual. Los chequeos de una búsqueda
    /// anterior llegan con otro número y se descartan.
    search_generation: u64,
    /// Copia de `search_generation` que leen los hilos de chequeo para dejar
    /// de bajar manifiestos de una búsqueda vieja.
    shared_generation: Arc<AtomicU64>,
    /// S2: compatibilidad por `namespace.name@version`.
    compat: HashMap<String, CompatState>,
    compat_tx: Sender<CompatMessage>,
    compat_rx: Receiver<CompatMessage>,
    manifest_fetcher: ManifestFetcher,
}

impl Default for ExtensionsService {
    fn default() -> Self {
        let (compat_tx, compat_rx) = std::sync::mpsc::channel();
        Self {
            open_vsx_query_input: "rust".to_string(),
            open_vsx_results: Vec::new(),
            open_vsx_total: 0,
            open_vsx_searching: false,
            open_vsx_error: None,
            open_vsx_status: None,
            downloading: None,
            themes_only: false,
            dir: Self::extensions_dir(),
            open_vsx_rx: None,
            open_vsx_download_rx: None,
            search_generation: 0,
            shared_generation: Arc::new(AtomicU64::new(0)),
            compat: HashMap::new(),
            compat_tx,
            compat_rx,
            manifest_fetcher: Arc::new(OpenVsxClient::fetch_manifest),
        }
    }
}

/// Lista los `.vsix` de `dir` como `(nombre de archivo, tamaño en bytes)`,
/// ordenados por nombre. Es la única lectura de la carpeta: la usan el
/// servicio y el catálogo de temas (`extension_themes`).
pub fn list_vsix_files(dir: &Path) -> Vec<(String, u64)> {
    let mut list = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) == Some("vsix") {
                let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                list.push((name, size));
            }
        }
    }
    list.sort_by(|a, b| a.0.cmp(&b.0));
    list
}

impl ExtensionsService {
    /// Servicio que guarda y lee los `.vsix` en `dir` (los tests usan una
    /// carpeta temporal).
    #[cfg(test)]
    pub fn with_dir(dir: PathBuf) -> Self {
        Self {
            dir,
            ..Self::default()
        }
    }

    /// Carpeta de los `.vsix` de este servicio.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// S3 (Rust IDE): dispara una búsqueda asincrónica en Open VSX. Con
    /// "Themes only" busca solo temas y admite la búsqueda vacía.
    pub fn search_open_vsx(&mut self, query: &str) {
        let q = query.trim().to_string();
        self.open_vsx_query_input = q.clone();
        self.open_vsx_searching = true;
        self.open_vsx_error = None;
        self.open_vsx_status = Some("Searching Open VSX...".to_string());
        let category = self.themes_only.then_some("Themes");
        self.search_generation += 1;
        self.shared_generation.store(self.search_generation, Ordering::SeqCst);

        let (tx, rx) = std::sync::mpsc::channel();
        self.open_vsx_rx = Some(rx);

        std::thread::spawn(move || {
            let res = karkinos_core::open_vsx::OpenVsxClient::search_in_category(&q, category, 25);
            let _ = tx.send(res);
        });
    }

    /// Returns the directory where extensions and downloaded .vsix files are stored.
    pub fn extensions_dir() -> PathBuf {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(".karkinos")
            .join("extensions")
    }

    /// Resuelve la ruta de un `.vsix` dentro de la carpeta del servicio,
    /// rechazando nombres con separadores, `..`, vacíos o sin extensión `.vsix`.
    fn vsix_path(&self, file_name: &str) -> Option<PathBuf> {
        if file_name.is_empty()
            || file_name == "."
            || file_name == ".."
            || file_name.contains('/')
            || file_name.contains('\\')
            || file_name.contains("..")
            || std::path::Path::new(file_name)
                .extension()
                .and_then(|ext| ext.to_str())
                != Some("vsix")
        {
            return None;
        }
        Some(self.dir.join(file_name))
    }

    /// Lists downloaded .vsix packages on disk. Returns list of (filename, file_size_bytes).
    #[cfg(test)]
    pub fn list_installed_vsix(&self) -> Vec<(String, u64)> {
        list_vsix_files(&self.dir)
    }

    /// Deletes a downloaded .vsix package by filename.
    pub fn uninstall_vsix(&mut self, doc: &mut DocumentService, filename: &str) -> bool {
        let Some(path) = self.vsix_path(filename) else {
            doc.status = "Invalid package name".to_string();
            return false;
        };
        if path.exists() {
            if std::fs::remove_file(&path).is_ok() {
                doc.status = format!("Deleted .vsix package: {}", filename);
                true
            } else {
                doc.status = format!("Failed to delete: {}", filename);
                false
            }
        } else {
            false
        }
    }

    /// S3 (Rust IDE): descarga un paquete `.vsix` de forma asincrónica.
    pub fn download_open_vsx_extension(&mut self, ext: &OpenVsxExtension) {
        let url = ext.download_url.clone();
        let (file_name, dest) = match ext
            .vsix_file_name()
            .and_then(|name| self.vsix_path(&name).map(|path| (name, path)))
        {
            Some(target) => target,
            None => {
                self.open_vsx_status = Some("Invalid extension name".to_string());
                return;
            }
        };
        let id_name = ext.id();

        self.downloading = Some(id_name.clone());
        self.open_vsx_status = Some(format!("Downloading {}...", file_name));

        let (tx, rx) = std::sync::mpsc::channel();
        self.open_vsx_download_rx = Some(rx);

        std::thread::spawn(move || {
            let res = karkinos_core::open_vsx::OpenVsxClient::download_vsix(&url, &dest);
            let msg = match res {
                Ok(_) => Ok((
                    file_name,
                    format!("Successfully downloaded {} to {}", id_name, dest.display()),
                )),
                Err(e) => Err(format!("Download failed: {}", e)),
            };
            let _ = tx.send(msg);
        });
    }

    /// S3 (Rust IDE): consume las tareas de fondo de Open VSX pendientes.
    /// Devuelve el nombre del `.vsix` cuando una descarga terminó bien, para
    /// que la app relea el catálogo de extensiones.
    pub fn poll_open_vsx(&mut self, doc: &mut DocumentService) -> Option<String> {
        let mut downloaded = None;
        if let Some(ref rx) = self.open_vsx_rx {
            if let Ok(result) = rx.try_recv() {
                self.open_vsx_searching = false;
                match result {
                    Ok(data) => {
                        self.open_vsx_total = data.total;
                        self.open_vsx_results = data.extensions;
                        self.open_vsx_status = Some(format!("Found {} extensions", self.open_vsx_total));
                        self.start_compat_checks();
                    }
                    Err(err) => {
                        self.open_vsx_error = Some(err);
                        self.open_vsx_status = None;
                    }
                }
                self.open_vsx_rx = None;
            }
        }

        while let Ok((generation, key, state)) = self.compat_rx.try_recv() {
            if generation == self.search_generation {
                self.compat.insert(key, state);
            }
        }

        if let Some(ref rx) = self.open_vsx_download_rx {
            if let Ok(result) = rx.try_recv() {
                // La descarga terminó (con éxito o error): la tarjeta deja de
                // mostrar "Downloading" y vuelve a su estado normal.
                self.downloading = None;
                match result {
                    Ok((file_name, msg)) => {
                        self.open_vsx_status = Some(msg.clone());
                        doc.status = msg;
                        downloaded = Some(file_name);
                    }
                    Err(err) => {
                        self.open_vsx_error = Some(err.clone());
                        doc.status = err;
                    }
                }
                self.open_vsx_download_rx = None;
            }
        }
        downloaded
    }

    /// S2: compatibilidad de un resultado del Marketplace. Sin URL de
    /// manifiesto es `Failed`; mientras no hay respuesta es `Pending`.
    ///
    /// S4 (R3-001): mientras corre una búsqueda nueva, todo lo que no está
    /// clasificado se lee como `Pending`: los chequeos de la búsqueda vieja
    /// se descartan y los fallidos se vuelven a pedir cuando lleguen los
    /// resultados, así que todavía no se sabe que fallen.
    pub fn compatibility(&self, ext: &OpenVsxExtension) -> CompatState {
        let stored = self.compat.get(&compat_key(ext));
        if let Some(state @ CompatState::Ready(_)) = stored {
            return state.clone();
        }
        if self.open_vsx_searching {
            return CompatState::Pending;
        }
        if let Some(state) = stored {
            return state.clone();
        }
        if ext.manifest_url.is_empty() {
            CompatState::Failed
        } else {
            CompatState::Pending
        }
    }

    /// Fija la compatibilidad de un resultado (para los tests de la UI).
    #[cfg(test)]
    pub fn set_compatibility(&mut self, ext: &OpenVsxExtension, state: CompatState) {
        self.compat.insert(compat_key(ext), state);
    }

    /// S2: baja en segundo plano los manifiestos de los resultados actuales
    /// que aún no tienen respuesta, con a lo sumo `MAX_MANIFEST_FETCHES`
    /// hilos. Se llama una vez por búsqueda, nunca por cuadro.
    fn start_compat_checks(&mut self) {
        // Lo pendiente de una búsqueda anterior nunca llegará (se descarta
        // por generación) y lo fallido puede haber sido un corte de red: se
        // vuelve a pedir si sigue en los resultados. Lo ya clasificado queda.
        self.compat.retain(|_, state| matches!(state, CompatState::Ready(_)));

        let mut queue = VecDeque::new();
        for ext in &self.open_vsx_results {
            let key = compat_key(ext);
            if ext.manifest_url.is_empty() || self.compat.contains_key(&key) {
                continue;
            }
            self.compat.insert(key.clone(), CompatState::Pending);
            queue.push_back((key, ext.manifest_url.clone()));
        }
        if queue.is_empty() {
            return;
        }

        let workers = queue.len().min(MAX_MANIFEST_FETCHES);
        let queue = Arc::new(Mutex::new(queue));
        let generation = self.search_generation;
        for _ in 0..workers {
            let queue = Arc::clone(&queue);
            let current = Arc::clone(&self.shared_generation);
            let fetch = Arc::clone(&self.manifest_fetcher);
            let tx = self.compat_tx.clone();
            std::thread::spawn(move || loop {
                if current.load(Ordering::SeqCst) != generation {
                    return;
                }
                let Some((key, url)) = queue.lock().ok().and_then(|mut q| q.pop_front()) else {
                    return;
                };
                let state = fetch(&url)
                    .and_then(|json| ExtensionManifest::parse(&json, None))
                    .map(|manifest| CompatState::Ready(manifest.compatibility()))
                    .unwrap_or(CompatState::Failed);
                if tx.send((generation, key, state)).is_err() {
                    return;
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::EditorApp;
    use crate::extension_themes::tests::TempDir;
    use karkinos_core::extension_manifest::Compatibility;
    #[test]
    fn test_editor_app_open_vsx_polling() {
        use karkinos_core::open_vsx::{OpenVsxExtension, OpenVsxSearchResult};

        let mut app = EditorApp::default();
        let (tx, rx) = std::sync::mpsc::channel();
        app.extensions.open_vsx_rx = Some(rx);
        app.extensions.open_vsx_searching = true;

        tx.send(Ok(OpenVsxSearchResult {
            total: 1,
            extensions: vec![OpenVsxExtension {
                namespace: "rust-lang".to_string(),
                name: "rust-analyzer".to_string(),
                version: "0.4.3101".to_string(),
                display_name: "rust-analyzer".to_string(),
                description: "Rust language support".to_string(),
                download_url: "https://example.com/rust-analyzer.vsix".to_string(),
                download_count: 5000,
                manifest_url: String::new(),
            }],
        })).unwrap();

        app.extensions.poll_open_vsx(&mut app.doc);
        assert!(!app.extensions.open_vsx_searching);
        assert_eq!(app.extensions.open_vsx_total, 1);
        assert_eq!(app.extensions.open_vsx_results.len(), 1);
        assert_eq!(app.extensions.open_vsx_results[0].id(), "rust-lang.rust-analyzer");
        assert!(app.extensions.open_vsx_status.as_ref().unwrap().contains("Found 1 extensions"));
    }

    #[test]
    fn test_editor_app_uninstall_extensions_and_vsix() {
        let mut app = EditorApp::default();
        assert_eq!(app.plugin_manager.len(), 3);

        // Test uninstall plugin
        let ok = app.uninstall_plugin("Case Transformer");
        assert!(ok);
        assert_eq!(app.plugin_manager.len(), 2);
        assert!(app.doc.status.contains("Uninstalled plugin: Case Transformer"));

        // Test uninstall vsix file (en una carpeta temporal, nunca en el HOME real)
        let tmp = TempDir::new("ext-uninstall");
        app.extensions = ExtensionsService::with_dir(tmp.0.clone());
        let test_vsix = tmp.0.join("test-ext-1.0.0.vsix");
        std::fs::write(&test_vsix, "fake vsix content").unwrap();

        let list = app.extensions.list_installed_vsix();
        assert!(list.iter().any(|(name, _)| name == "test-ext-1.0.0.vsix"));

        let uninstalled = app.extensions.uninstall_vsix(&mut app.doc, "test-ext-1.0.0.vsix");
        assert!(uninstalled);
        assert!(!test_vsix.exists());
        assert!(app.doc.status.contains("Deleted .vsix package: test-ext-1.0.0.vsix"));
    }

    #[test]
    fn downloading_se_limpia_al_terminar() {
        let mut app = EditorApp::default();
        let (tx, rx) = std::sync::mpsc::channel();
        app.extensions.open_vsx_download_rx = Some(rx);
        app.extensions.downloading = Some("rust-lang.rust-analyzer".to_string());

        tx.send(Ok((
            "rust-analyzer-0.4.3101.vsix".to_string(),
            "Successfully downloaded rust-lang.rust-analyzer".to_string(),
        )))
        .unwrap();
        let downloaded = app.extensions.poll_open_vsx(&mut app.doc);

        assert_eq!(app.extensions.downloading, None);
        assert_eq!(downloaded.as_deref(), Some("rust-analyzer-0.4.3101.vsix"));
        assert_eq!(app.doc.status, "Successfully downloaded rust-lang.rust-analyzer");
    }

    fn ext_with_manifest(name: &str, manifest_url: &str) -> OpenVsxExtension {
        OpenVsxExtension {
            namespace: "acme".to_string(),
            name: name.to_string(),
            version: "1.0.0".to_string(),
            display_name: name.to_string(),
            description: String::new(),
            download_url: format!("https://example.com/{name}.vsix"),
            download_count: 0,
            manifest_url: manifest_url.to_string(),
        }
    }

    /// S2: la clave de compatibilidad es `namespace.name@version`.
    #[test]
    fn compat_key_es_id_arroba_version() {
        assert_eq!(compat_key(&ext_with_manifest("tides", "https://m")), "acme.tides@1.0.0");
    }

    /// S2: los resultados de una búsqueda vieja se ignoran; los de la actual
    /// se guardan. Sin manifiesto, la compatibilidad no se puede saber.
    #[test]
    fn compat_ignora_resultados_de_una_busqueda_vieja() {
        let mut app = EditorApp::default();
        let old = ext_with_manifest("old", "https://m/old.json");
        let current = ext_with_manifest("current", "https://m/current.json");
        let no_manifest = ext_with_manifest("bare", "");
        app.extensions.search_generation = 2;

        let tx = app.extensions.compat_tx.clone();
        tx.send((1, compat_key(&old), CompatState::Ready(Compatibility::Empty))).unwrap();
        tx.send((
            2,
            compat_key(&current),
            CompatState::Ready(Compatibility::Themes { count: 1, partial: false }),
        ))
        .unwrap();
        app.extensions.poll_open_vsx(&mut app.doc);

        assert_eq!(app.extensions.compatibility(&old), CompatState::Pending);
        assert_eq!(
            app.extensions.compatibility(&current),
            CompatState::Ready(Compatibility::Themes { count: 1, partial: false })
        );
        assert_eq!(app.extensions.compatibility(&no_manifest), CompatState::Failed);
    }

    /// S4 (R3-001): mientras corre una búsqueda nueva, lo que no está
    /// clasificado se lee como `Pending`, nunca `Failed`; al llegar los
    /// resultados nuevos vuelve a decir lo que corresponde.
    #[test]
    fn compat_lee_pending_mientras_corre_una_busqueda_nueva() {
        use std::time::{Duration, Instant};

        let mut app = EditorApp::default();
        app.extensions.manifest_fetcher = Arc::new(|_: &str| Err("offline".to_string()));
        let failed = ext_with_manifest("failed", "https://m/failed.json");
        let pending = ext_with_manifest("pending", "https://m/pending.json");
        let bare = ext_with_manifest("bare", "");
        let ready = ext_with_manifest("ready", "https://m/ready.json");
        let themes = CompatState::Ready(Compatibility::Themes { count: 1, partial: false });
        app.extensions.set_compatibility(&failed, CompatState::Failed);
        app.extensions.set_compatibility(&pending, CompatState::Pending);
        app.extensions.set_compatibility(&ready, themes.clone());

        // Una búsqueda nueva en curso (sin red): la generación avanza y un
        // chequeo de la búsqueda vieja que llega tarde se descarta.
        let (tx, rx) = std::sync::mpsc::channel();
        app.extensions.open_vsx_rx = Some(rx);
        app.extensions.open_vsx_searching = true;
        app.extensions.search_generation += 1;
        let current = app.extensions.search_generation;
        app.extensions.shared_generation.store(current, Ordering::SeqCst);
        let old = current - 1;
        app.extensions.compat_tx.send((old, compat_key(&pending), CompatState::Failed)).unwrap();
        app.extensions.poll_open_vsx(&mut app.doc);

        for ext in [&failed, &pending, &bare] {
            assert_eq!(app.extensions.compatibility(ext), CompatState::Pending, "{}", ext.name);
        }
        assert_eq!(app.extensions.compatibility(&ready), themes);

        // Llegan los resultados nuevos: sin manifiesto vuelve a ser `Failed`
        // y lo que falla al bajarse también.
        tx.send(Ok(OpenVsxSearchResult {
            total: 3,
            extensions: vec![failed.clone(), bare.clone(), ready.clone()],
        }))
        .unwrap();
        app.extensions.poll_open_vsx(&mut app.doc);
        assert!(!app.extensions.open_vsx_searching);
        assert_eq!(app.extensions.compatibility(&bare), CompatState::Failed);
        assert_eq!(app.extensions.compatibility(&ready), themes);
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.extensions.compatibility(&failed) == CompatState::Pending {
            assert!(Instant::now() < deadline, "el chequeo no terminó");
            std::thread::sleep(Duration::from_millis(5));
            app.extensions.poll_open_vsx(&mut app.doc);
        }
        assert_eq!(app.extensions.compatibility(&failed), CompatState::Failed);
    }

    /// S2: tras una búsqueda se bajan los manifiestos en segundo plano, con a
    /// lo sumo 6 a la vez, una sola vez cada uno (nada por cuadro).
    #[test]
    fn busqueda_baja_manifiestos_con_a_lo_sumo_6_a_la_vez() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::Arc;
        use std::time::{Duration, Instant};

        let calls = Arc::new(AtomicUsize::new(0));
        let running = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let fetcher: ManifestFetcher = {
            let (calls, running, peak) = (calls.clone(), running.clone(), peak.clone());
            Arc::new(move |url: &str| {
                calls.fetch_add(1, Ordering::SeqCst);
                let now = running.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(15));
                running.fetch_sub(1, Ordering::SeqCst);
                if url.ends_with("broken.json") {
                    Err("boom".to_string())
                } else if url.ends_with("code.json") {
                    Ok(r#"{ "name": "c", "main": "./x.js" }"#.to_string())
                } else {
                    Ok(r#"{ "name": "t", "contributes": { "themes": [
                        { "label": "A", "path": "./a.json" } ] } }"#
                        .to_string())
                }
            })
        };

        let mut app = EditorApp::default();
        app.extensions.manifest_fetcher = fetcher;
        let mut results: Vec<_> = (0..18)
            .map(|i| ext_with_manifest(&format!("theme{i}"), &format!("https://m/{i}.json")))
            .collect();
        results.push(ext_with_manifest("code", "https://m/code.json"));
        results.push(ext_with_manifest("broken", "https://m/broken.json"));
        results.push(ext_with_manifest("bare", ""));

        let (tx, rx) = std::sync::mpsc::channel();
        app.extensions.open_vsx_rx = Some(rx);
        app.extensions.open_vsx_searching = true;
        tx.send(Ok(OpenVsxSearchResult { total: results.len(), extensions: results.clone() }))
            .unwrap();
        app.extensions.poll_open_vsx(&mut app.doc);
        assert_eq!(app.extensions.compatibility(&results[0]), CompatState::Pending);

        let deadline = Instant::now() + Duration::from_secs(10);
        while results
            .iter()
            .any(|ext| app.extensions.compatibility(ext) == CompatState::Pending)
        {
            assert!(Instant::now() < deadline, "los manifiestos no terminaron");
            std::thread::sleep(Duration::from_millis(5));
            app.extensions.poll_open_vsx(&mut app.doc);
        }
        for _ in 0..10 {
            app.extensions.poll_open_vsx(&mut app.doc);
        }

        assert_eq!(calls.load(Ordering::SeqCst), 20, "uno por manifiesto, sin repetir");
        let peak = peak.load(Ordering::SeqCst);
        assert!((1..=6).contains(&peak), "a lo sumo 6 a la vez; hubo {peak}");
        assert_eq!(
            app.extensions.compatibility(&results[0]),
            CompatState::Ready(Compatibility::Themes { count: 1, partial: false })
        );
        assert_eq!(
            app.extensions.compatibility(&results[18]),
            CompatState::Ready(Compatibility::NeedsExtensionHost)
        );
        assert_eq!(app.extensions.compatibility(&results[19]), CompatState::Failed);
        assert_eq!(app.extensions.compatibility(&results[20]), CompatState::Failed);
    }

    #[test]
    fn uninstall_vsix_rejects_path_traversal() {
        let mut app = EditorApp::default();
        // Carpeta temporal `<tmp>/a/b`: `../../algo` resolvería a `<tmp>/algo`
        // sin validar. Antes este test escribía el testigo en el HOME real.
        let tmp = TempDir::new("ext-traversal");
        let ext_dir = tmp.0.join("a").join("b");
        std::fs::create_dir_all(&ext_dir).unwrap();
        app.extensions = ExtensionsService::with_dir(ext_dir);
        let outside = tmp.0.join("algo");
        std::fs::write(&outside, b"testigo").unwrap();

        let uninstalled = app.extensions.uninstall_vsix(&mut app.doc, "../../algo");

        assert!(!uninstalled);
        assert_eq!(app.doc.status, "Invalid package name");
        assert!(outside.exists(), "el archivo testigo no debe borrarse");
    }


}
