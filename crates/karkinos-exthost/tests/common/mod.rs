//! Utilidades compartidas por las pruebas de integración del host.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

pub fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
        .to_string_lossy()
        .into_owned()
}

/// Directorio temporal fuera del worktree que se borra al soltarse.
pub struct TempDir(PathBuf);

impl TempDir {
    pub fn new(tag: &str) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "kk-exthost-{tag}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        TempDir(path)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    pub fn str(&self) -> String {
        self.0.to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Copia `fixtures/cache` a un directorio temporal y genera un módulo grande.
pub fn cache_extension(tmp: &TempDir) -> String {
    let ext = tmp.path().join("ext");
    std::fs::create_dir_all(&ext).unwrap();
    std::fs::copy(
        Path::new(&fixture("cache")).join("extension.js"),
        ext.join("extension.js"),
    )
    .unwrap();
    let mut src = String::from("const parts = [];\n");
    for i in 0..20_000 {
        src.push_str(&format!(
            "function f{i}(a, b) {{ const o = {{ k: a + {i}, s: 'v{i}' }}; return b ? o.k * 2 : o.s.length; }}\nparts.push(f{i});\n"
        ));
    }
    src.push_str("exports.sum = () => parts.reduce((acc, f) => acc + f(1, true), 0);\n");
    std::fs::write(ext.join("generated.js"), src).unwrap();
    ext.to_string_lossy().into_owned()
}
