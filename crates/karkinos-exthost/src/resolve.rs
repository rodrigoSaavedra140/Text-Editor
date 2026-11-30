//! Resolución de `require` CommonJS confinada al directorio de la extensión
//! (ADR-001, decisión 5).
//!
//! Sigue el algoritmo de Node para lo que necesitan las extensiones:
//! rutas relativas y absolutas, `X`, `X.js`, `X.json`, `X/package.json`
//! (`main`), `X/index.js`, `X/index.json`, y la búsqueda de `node_modules`
//! subiendo directorios. Nunca sube por encima de la raíz de la extensión.
//!
//! Seguridad: la ruta se normaliza léxicamente y se comprueba antes de tocar
//! el disco, y el archivo encontrado se canoniza (resolviendo enlaces
//! simbólicos) y se vuelve a comprobar. Las comparaciones son por componentes
//! (`Path::starts_with`), así que `/ext-evil` no está dentro de `/ext`.

use std::path::{Component, Path, PathBuf};

/// Tipo de módulo según la extensión del archivo resuelto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModuleKind {
    Js,
    Json,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Resolved {
    /// Ruta canónica, dentro de la raíz.
    pub path: PathBuf,
    pub kind: ModuleKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolveError {
    NotFound,
    /// La petición o el archivo encontrado quedan fuera de la raíz.
    Outside,
    /// Complementos nativos (`.node`): QuickJS no puede cargarlos.
    NativeAddon,
}

impl ResolveError {
    /// Mensaje para el `Error` de JavaScript.
    pub fn message(&self, request: &str) -> String {
        match self {
            ResolveError::NotFound => format!("Cannot find module '{request}'"),
            ResolveError::Outside => {
                format!("Cannot require '{request}': it resolves outside the extension directory")
            }
            ResolveError::NativeAddon => {
                format!("Cannot require '{request}': native addons (.node) are not supported")
            }
        }
    }
}

/// `true` si `path` está dentro de `root` (o es `root`), comparando
/// componentes. Ambas rutas deben estar normalizadas.
pub fn is_inside(root: &Path, path: &Path) -> bool {
    path.starts_with(root)
}

/// Canoniza `path` y comprueba que siga dentro de `root` (canónica).
pub fn canonical_inside(root: &Path, path: &Path) -> Result<PathBuf, ResolveError> {
    let canonical = path.canonicalize().map_err(|_| ResolveError::NotFound)?;
    if is_inside(root, &canonical) {
        Ok(canonical)
    } else {
        Err(ResolveError::Outside)
    }
}

/// Resuelve `request` desde `from_dir`.
///
/// - `root`: directorio canónico de la extensión.
/// - `from_dir`: directorio canónico del módulo que llama, dentro de `root`.
/// - `read_main`: lee el campo `main` de un `package.json` (inyectado para no
///   depender de un parser JSON en Rust).
pub fn resolve(
    root: &Path,
    from_dir: &Path,
    request: &str,
    read_main: &dyn Fn(&Path) -> Option<String>,
) -> Result<Resolved, ResolveError> {
    if request.is_empty() || request.contains('\0') {
        return Err(ResolveError::NotFound);
    }
    if is_path_request(request) {
        let base = lexical_join(from_dir, request);
        if !is_inside(root, &base) {
            return Err(ResolveError::Outside);
        }
        return load(root, &base, read_main)?.ok_or(ResolveError::NotFound);
    }
    // Paquete: `<dir>/node_modules/<request>` desde `from_dir` hacia arriba,
    // sin pasar de la raíz.
    let mut dir = Some(from_dir);
    while let Some(current) = dir.filter(|d| is_inside(root, d)) {
        if current.file_name().is_some_and(|n| n != "node_modules") || current == root {
            let base = lexical_join(&current.join("node_modules"), request);
            if !is_inside(root, &base) {
                return Err(ResolveError::Outside);
            }
            if let Some(found) = load(root, &base, read_main)? {
                return Ok(found);
            }
        }
        dir = current.parent();
    }
    Err(ResolveError::NotFound)
}

fn is_path_request(request: &str) -> bool {
    request == "."
        || request == ".."
        || request.starts_with("./")
        || request.starts_with("../")
        || Path::new(request).is_absolute()
        || (cfg!(windows) && (request.starts_with(".\\") || request.starts_with("..\\")))
}

/// `base.join(rel)` normalizando `.` y `..` sin tocar el disco.
fn lexical_join(base: &Path, rel: &str) -> PathBuf {
    let mut out = base.to_path_buf();
    for component in Path::new(rel).components() {
        match component {
            Component::Prefix(_) | Component::RootDir => {
                out = PathBuf::from(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

/// LOAD_AS_FILE y luego LOAD_AS_DIRECTORY.
fn load(
    root: &Path,
    base: &Path,
    read_main: &dyn Fn(&Path) -> Option<String>,
) -> Result<Option<Resolved>, ResolveError> {
    if let Some(found) = load_as_file(root, base)? {
        return Ok(Some(found));
    }
    if base.is_dir() {
        let package = base.join("package.json");
        if package.is_file() {
            canonical_inside(root, &package)?;
            if let Some(main) = read_main(&package).filter(|m| !m.is_empty()) {
                let target = lexical_join(base, &main);
                if !is_inside(root, &target) {
                    return Err(ResolveError::Outside);
                }
                if let Some(found) = load_as_file(root, &target)? {
                    return Ok(Some(found));
                }
                if let Some(found) = load_index(root, &target)? {
                    return Ok(Some(found));
                }
            }
        }
        return load_index(root, base);
    }
    Ok(None)
}

fn load_as_file(root: &Path, base: &Path) -> Result<Option<Resolved>, ResolveError> {
    if base.is_file() {
        return accept(root, base).map(Some);
    }
    for ext in ["js", "json"] {
        let candidate = with_extra_extension(base, ext);
        if candidate.is_file() {
            return accept(root, &candidate).map(Some);
        }
    }
    Ok(None)
}

fn load_index(root: &Path, dir: &Path) -> Result<Option<Resolved>, ResolveError> {
    for name in ["index.js", "index.json"] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return accept(root, &candidate).map(Some);
        }
    }
    Ok(None)
}

/// `foo.min` + `js` → `foo.min.js` (no sustituye la extensión existente).
fn with_extra_extension(base: &Path, ext: &str) -> PathBuf {
    let mut name = base.as_os_str().to_owned();
    name.push(".");
    name.push(ext);
    PathBuf::from(name)
}

fn accept(root: &Path, file: &Path) -> Result<Resolved, ResolveError> {
    let path = canonical_inside(root, file)?;
    let kind = match path.extension().and_then(|e| e.to_str()) {
        Some("json") => ModuleKind::Json,
        Some("node") => return Err(ResolveError::NativeAddon),
        _ => ModuleKind::Js,
    };
    Ok(Resolved { path, kind })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_main(_: &Path) -> Option<String> {
        None
    }

    #[test]
    fn lexical_join_normalizes_dots() {
        assert_eq!(
            lexical_join(Path::new("/ext/lib"), "../a/./b"),
            PathBuf::from("/ext/a/b")
        );
        assert_eq!(
            lexical_join(Path::new("/ext"), "/etc/x"),
            PathBuf::from("/etc/x")
        );
        assert_eq!(lexical_join(Path::new("/"), "../.."), PathBuf::from("/"));
    }

    #[test]
    fn component_wise_prefix() {
        assert!(is_inside(Path::new("/ext"), Path::new("/ext/a.js")));
        assert!(is_inside(Path::new("/ext"), Path::new("/ext")));
        assert!(!is_inside(Path::new("/ext"), Path::new("/ext-evil/a.js")));
        assert!(!is_inside(Path::new("/ext"), Path::new("/")));
    }

    #[test]
    fn escaping_requests_are_rejected_before_touching_disk() {
        let root = Path::new("/definitely/not/here/ext");
        for request in ["../x", "./a/../../x", "/etc/passwd", "pkg/../../../x", ".."] {
            assert_eq!(
                resolve(root, root, request, &no_main),
                Err(ResolveError::Outside),
                "{request}"
            );
        }
        assert_eq!(
            resolve(root, root, "", &no_main),
            Err(ResolveError::NotFound)
        );
    }
}
