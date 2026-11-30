//! Temas de color de las extensiones descargadas (`.vsix` de Open VSX).
//!
//! `ExtensionCatalog` lee el manifiesto de cada paquete de la carpeta de
//! extensiones (sin extraer nada a disco) y arma la lista de paquetes con
//! lo que aporta cada uno. El archivo de cada tema se interpreta recién la
//! primera vez que se usa (`ExtensionTheme::palette`) y se convierte a la
//! paleta de Karkinos con `map_vscode_theme`: interpretar todos al arrancar
//! costaba ~1–1,5 ms por tema (20 ms con 5 paquetes reales).
//! Spec: `odd/tasks/vsix-extension-themes.md`, S6 y S7.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use eframe::egui::Color32;
use karkinos_core::extension_manifest::{resolve_package_path, ExtensionManifest};
use karkinos_core::vscode_theme::{kind_from_ui_theme, Rgba, VsCodeTheme};
use karkinos_core::vsix::VsixArchive;

use crate::app::PaletteCommand;
use crate::theme::{contrast_ratio, lerp_color, Theme, ThemeMode};

/// Un tema de color que trae una extensión instalada.
#[derive(Debug, Clone)]
pub struct ExtensionTheme {
    /// Clave estable: `"<publisher>.<name>/<label>"`.
    pub key: String,
    pub label: String,
    /// Nombre visible del paquete que lo trae.
    pub package: String,
    /// Archivo `.vsix` de origen.
    pub file_name: String,
    /// `ThemeMode::Extension(key_hash(key))`: su identidad en la app.
    pub mode: ThemeMode,
    /// Id y título de su comando en la paleta (internados, ver `intern`).
    pub palette_id: &'static str,
    pub palette_title: &'static str,
    vsix_path: PathBuf,
    /// Entrada del archivo de tema dentro del paquete.
    entry: String,
    ui_theme: String,
    /// Paleta convertida, o el error al leerla; se calcula una sola vez.
    palette: OnceLock<Result<Theme, String>>,
}

impl ExtensionTheme {
    /// Paleta de Karkinos del tema. La primera llamada lee y convierte el
    /// archivo de tema del paquete; las siguientes usan el resultado guardado.
    pub fn palette(&self) -> Result<Theme, String> {
        self.palette
            .get_or_init(|| load_palette(&self.vsix_path, &self.entry, &self.ui_theme, self.mode))
            .clone()
    }
}

/// Tope de un archivo de tema (los temas reales pesan menos de 200 KB).
/// Interpretar JSON multiplica su tamaño en memoria, así que un archivo
/// hostil enorme se rechaza antes de interpretarlo.
pub const THEME_FILE_LIMIT: usize = 2 * 1024 * 1024;
/// Tope de la suma de un tema y todos sus `include`.
pub const THEME_TOTAL_LIMIT: usize = 4 * 1024 * 1024;

/// Lee el archivo de tema `entry` del paquete y lo convierte.
fn load_palette(path: &Path, entry: &str, ui_theme: &str, mode: ThemeMode) -> Result<Theme, String> {
    let mut archive = VsixArchive::open(path).map_err(|e| e.to_string())?;
    let mut total = 0usize;
    let mut load = |name: &str| {
        let text = archive.read_to_string(name).map_err(|e| e.to_string())?;
        if text.len() > THEME_FILE_LIMIT {
            return Err(format!(
                "theme file too large ({} bytes, limit {THEME_FILE_LIMIT})",
                text.len()
            ));
        }
        total += text.len();
        if total > THEME_TOTAL_LIMIT {
            return Err(format!(
                "theme files too large ({total} bytes with includes, limit {THEME_TOTAL_LIMIT})"
            ));
        }
        Ok(text)
    };
    let vscode = VsCodeTheme::parse(entry, &mut load)?;
    Ok(map_vscode_theme(&vscode, ui_theme, mode))
}

/// Un `.vsix` descargado y lo que se pudo leer de él.
#[derive(Debug, Clone)]
pub struct InstalledPackage {
    pub file_name: String,
    pub manifest: Result<ExtensionManifest, String>,
    /// Temas que el manifiesto declara pero cuyo archivo no está en el
    /// paquete (o cuya ruta no es válida).
    pub theme_errors: Vec<String>,
    /// Versión más nueva del mismo paquete cuyos temas se usan en lugar de
    /// los de este (`None` si este es el que se usa).
    pub superseded_by: Option<String>,
}

/// Paquetes instalados y los temas que aportan, leídos al arrancar,
/// después de una descarga o de un borrado y al abrir Installed, nunca por
/// frame. Solo se leen los manifiestos; cada tema se interpreta al usarlo.
#[derive(Debug, Clone, Default)]
pub struct ExtensionCatalog {
    pub packages: Vec<InstalledPackage>,
    pub themes: Vec<ExtensionTheme>,
}

impl ExtensionCatalog {
    /// Lee todos los `.vsix` de `dir`, en orden de nombre de archivo. Si dos
    /// paquetes traen el mismo tema (dos versiones de la misma extensión),
    /// queda el de la versión más nueva.
    pub fn load(dir: &Path) -> Self {
        let mut catalog = ExtensionCatalog::default();
        let mut versions: HashMap<String, String> = HashMap::new();
        for (file_name, _size) in crate::extensions_service::list_vsix_files(dir) {
            let path = dir.join(&file_name);
            let (package, themes) = load_package(&path, file_name);
            let version = package
                .manifest
                .as_ref()
                .map(|m| m.version.clone())
                .unwrap_or_default();
            for theme in themes {
                match catalog.themes.iter().position(|t| t.key == theme.key) {
                    Some(index) => {
                        let current = versions.get(&theme.key).cloned().unwrap_or_default();
                        if version_is_newer(&version, &current) {
                            versions.insert(theme.key.clone(), version.clone());
                            catalog.themes[index] = theme;
                        }
                    }
                    None => {
                        versions.insert(theme.key.clone(), version.clone());
                        catalog.themes.push(theme);
                    }
                }
            }
            catalog.packages.push(package);
        }
        catalog.mark_superseded_packages();
        catalog
    }

    /// Un paquete de temas cuyos temas vienen de otra versión instalada del
    /// mismo paquete guarda esa versión, para decirlo en vez de aparecer
    /// como no compatible.
    fn mark_superseded_packages(&mut self) {
        let has_themes = |catalog: &ExtensionCatalog, file: &str| catalog.themes_in(file).next().is_some();
        let mut marks = Vec::new();
        for (index, package) in self.packages.iter().enumerate() {
            let Ok(manifest) = &package.manifest else { continue };
            if manifest.themes.is_empty() || has_themes(self, &package.file_name) {
                continue;
            }
            let id = manifest.id();
            let newer = self.packages.iter().find_map(|other| {
                let other_manifest = other.manifest.as_ref().ok()?;
                (other.file_name != package.file_name
                    && other_manifest.id() == id
                    && has_themes(self, &other.file_name))
                .then(|| other_manifest.version.clone())
            });
            if let Some(version) = newer {
                marks.push((index, version));
            }
        }
        for (index, version) in marks {
            self.packages[index].superseded_by = Some(version);
        }
    }

    /// Tema instalado que corresponde a `mode` (`ThemeMode::Extension`).
    pub fn theme_by_mode(&self, mode: ThemeMode) -> Option<&ExtensionTheme> {
        match mode {
            ThemeMode::Extension(_) => self.themes.iter().find(|t| t.mode == mode),
            _ => None,
        }
    }

    pub fn theme_by_key(&self, key: &str) -> Option<&ExtensionTheme> {
        self.themes.iter().find(|t| t.key == key)
    }

    /// Temas que aporta el paquete `file_name`.
    pub fn themes_in<'a>(&'a self, file_name: &'a str) -> impl Iterator<Item = &'a ExtensionTheme> {
        self.themes.iter().filter(move |t| t.file_name == file_name)
    }

    pub fn contains_file(&self, file_name: &str) -> bool {
        self.packages.iter().any(|p| p.file_name == file_name)
    }

    pub fn package(&self, file_name: &str) -> Option<&InstalledPackage> {
        self.packages.iter().find(|p| p.file_name == file_name)
    }

    /// Un comando de la paleta por tema instalado: `Preferences: Theme: <label>`.
    pub fn palette_commands(&self) -> Vec<PaletteCommand> {
        self.themes
            .iter()
            .map(|t| PaletteCommand {
                id: t.palette_id,
                title: t.palette_title,
                category: "Theme",
                shortcut: None,
            })
            .collect()
    }
}

/// "1 color theme" / "N color themes".
pub fn color_theme_count(count: usize) -> String {
    if count == 1 {
        "1 color theme".to_string()
    } else {
        format!("{count} color themes")
    }
}

/// Línea de la tarjeta de Installed que dice qué aporta un paquete y si
/// Karkinos lo puede usar (spec S8). `usable_themes` son los temas cuyo
/// archivo está en el paquete (pueden ser menos que los declarados).
pub fn package_summary(package: &InstalledPackage, usable_themes: usize) -> String {
    use karkinos_core::extension_manifest::Compatibility;
    let manifest = match &package.manifest {
        Ok(manifest) => manifest,
        Err(err) => return format!("Couldn't read this package: {err}"),
    };
    let mut summary = match manifest.compatibility() {
        Compatibility::Themes { partial, count } => {
            if let Some(newer) = &package.superseded_by {
                return format!(
                    "{}. Version {newer} is installed and used instead.",
                    color_theme_count(count)
                );
            }
            let mut line = color_theme_count(usable_themes);
            if partial {
                line.push_str(". Its other features need VS Code.");
            }
            line
        }
        Compatibility::NeedsExtensionHost => {
            "Not supported: needs the VS Code extension host (JavaScript).".to_string()
        }
        Compatibility::UnsupportedContributions(kinds) => {
            format!("Not supported yet: contributes {}.", join_with_and(&kinds))
        }
        Compatibility::Empty => "Nothing Karkinos can use.".to_string(),
    };
    for error in &package.theme_errors {
        if !summary.ends_with('.') {
            summary.push('.');
        }
        summary.push_str(&format!(" Couldn't read {error}."));
    }
    summary
}

/// S2: línea de una tarjeta del Marketplace mientras se baja su `package.json`.
pub const COMPATIBILITY_CHECKING: &str = "Checking compatibility…";
/// S2: línea de una tarjeta del Marketplace sin manifiesto o cuyo
/// manifiesto no se pudo bajar o leer.
pub const COMPATIBILITY_UNKNOWN: &str = "Couldn't check compatibility";

/// S2: línea de una tarjeta del Marketplace que dice, antes de descargar,
/// qué puede usar Karkinos de la extensión.
pub fn compatibility_label(
    compatibility: &karkinos_core::extension_manifest::Compatibility,
) -> String {
    use karkinos_core::extension_manifest::Compatibility;
    match compatibility {
        Compatibility::Themes { count, partial: false } => {
            format!("Works in Karkinos: {}", color_theme_count(*count))
        }
        Compatibility::Themes { count, partial: true } => format!(
            "Partly works: {}; other features need VS Code",
            color_theme_count(*count)
        ),
        Compatibility::NeedsExtensionHost => {
            "Not supported yet: needs the VS Code extension host (JavaScript)".to_string()
        }
        Compatibility::UnsupportedContributions(kinds) => {
            format!("Not supported yet: contributes {}", join_with_and(kinds))
        }
        Compatibility::Empty => "Nothing Karkinos can use".to_string(),
    }
}

/// `["a"]` → `a`; `["a", "b"]` → `a and b`; `["a", "b", "c"]` → `a, b and c`.
fn join_with_and(items: &[&str]) -> String {
    match items {
        [] => String::new(),
        [only] => only.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Prefijo de los ids de la paleta para temas de extensiones.
pub const PALETTE_PREFIX: &str = "theme:ext:";

/// Clave estable de un tema: `"<publisher>.<name>/<label>"`.
pub fn theme_key(manifest: &ExtensionManifest, label: &str) -> String {
    format!("{}/{}", manifest.id(), label)
}

/// Hash FNV-1a de 64 bits de la clave: estable entre arranques y
/// plataformas (no depende del hasher aleatorio de `std`).
pub fn key_hash(key: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in key.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Lee un paquete: su manifiesto y sus temas. Un error del paquete queda
/// en `manifest`; uno de un tema, en `theme_errors`, sin perder los demás.
fn load_package(path: &Path, file_name: String) -> (InstalledPackage, Vec<ExtensionTheme>) {
    let mut themes = Vec::new();
    let mut theme_errors = Vec::new();
    let manifest = read_package(path, &file_name, &mut themes, &mut theme_errors);
    (
        InstalledPackage {
            file_name,
            manifest,
            theme_errors,
            superseded_by: None,
        },
        themes,
    )
}

fn read_package(
    path: &Path,
    file_name: &str,
    themes: &mut Vec<ExtensionTheme>,
    errors: &mut Vec<String>,
) -> Result<ExtensionManifest, String> {
    let mut archive = VsixArchive::open(path).map_err(|e| e.to_string())?;
    let package_json = archive
        .read_to_string("extension/package.json")
        .map_err(|e| e.to_string())?;
    let nls = archive.read_to_string("extension/package.nls.json").ok();
    let manifest = ExtensionManifest::parse(&package_json, nls.as_deref())?;

    let mut labels = HashSet::new();
    for contribution in &manifest.themes {
        // La etiqueta forma la clave del tema: una repetida pisaría a la otra.
        if !labels.insert(contribution.label.as_str()) {
            errors.push(format!("{}: duplicate label in this package", contribution.label));
            continue;
        }
        let Some(entry) = resolve_package_path("extension", &contribution.path) else {
            errors.push(format!("{}: invalid theme path {}", contribution.label, contribution.path));
            continue;
        };
        if !archive.contains(&entry) {
            errors.push(format!("{}: missing {}", contribution.label, entry));
            continue;
        }
        let key = theme_key(&manifest, &contribution.label);
        themes.push(ExtensionTheme {
            mode: ThemeMode::Extension(key_hash(&key)),
            palette_id: intern(format!("{PALETTE_PREFIX}{key}")),
            palette_title: intern(format!("Preferences: Theme: {}", contribution.label)),
            key,
            label: contribution.label.clone(),
            package: manifest.display_name.clone(),
            file_name: file_name.to_string(),
            vsix_path: path.to_path_buf(),
            entry,
            ui_theme: contribution.ui_theme.clone(),
            palette: OnceLock::new(),
        });
    }
    Ok(manifest)
}

/// `true` si la versión `a` es más nueva que `b`. Compara por segmentos
/// numéricos (`2.10.0` > `2.9.1`); un segmento no numérico se compara
/// como texto.
fn version_is_newer(a: &str, b: &str) -> bool {
    let parts = |v: &str| -> Vec<String> {
        v.split(['.', '-', '+']).map(str::to_string).collect()
    };
    let (pa, pb) = (parts(a), parts(b));
    for i in 0..pa.len().max(pb.len()) {
        let (x, y) = (pa.get(i).map(String::as_str).unwrap_or("0"), pb.get(i).map(String::as_str).unwrap_or("0"));
        let ordering = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(nx), Ok(ny)) => nx.cmp(&ny),
            _ => x.cmp(y),
        };
        if ordering != std::cmp::Ordering::Equal {
            return ordering == std::cmp::Ordering::Greater;
        }
    }
    false
}

/// Devuelve un `&'static str` con el mismo texto y guarda cada texto
/// distinto una sola vez. La paleta de comandos trabaja con
/// `&'static str`; internar los títulos de los temas de extensiones los
/// suma a ella sin cambiar ese tipo. La memoria queda acotada por la
/// cantidad de temas distintos instalados durante la sesión.
fn intern(text: String) -> &'static str {
    static POOL: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut pool = POOL
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = pool.get(text.as_str()) {
        return existing;
    }
    let leaked: &'static str = Box::leak(text.into_boxed_str());
    pool.insert(leaked);
    leaked
}

/// Convierte un tema de VS Code a la paleta de Karkinos (spec S6). Las
/// claves que el tema no define se derivan de las que sí, y los textos
/// secundarios se aclaran u oscurecen hasta ser legibles.
pub fn map_vscode_theme(vscode: &VsCodeTheme, ui_theme: &str, mode: ThemeMode) -> Theme {
    let light = vscode
        .kind
        .as_ref()
        .map(|kind| kind.is_light())
        .unwrap_or_else(|| kind_from_ui_theme(ui_theme).is_light());
    let hex = |value: u32| Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8);
    let black = Color32::BLACK;

    // Fondos y texto principal.
    let bg = vscode
        .color("editor.background")
        .map(|c| over(c, if light { hex(0xFFFFFF) } else { hex(0x1E1E1E) }))
        .unwrap_or_else(|| if light { hex(0xFFFFFF) } else { hex(0x1E1E1E) });
    let opaque = |keys: &[&str], base: Color32| vscode.first_color(keys).map(|c| over(c, base));
    let text = opaque(&["editor.foreground", "foreground"], bg)
        .or_else(|| vscode.default_foreground.map(|c| over(c, bg)))
        .unwrap_or_else(|| if light { hex(0x1F1F1F) } else { hex(0xD4D4D4) });
    let gutter_bg = opaque(&["editorGutter.background"], bg).unwrap_or(bg);
    let surface_bg = opaque(&["sideBar.background", "activityBar.background", "panel.background"], bg)
        .unwrap_or_else(|| lerp_color(bg, black, if light { 0.04 } else { 0.15 }));
    let substrate = opaque(&["editorGroupHeader.tabsBackground", "titleBar.activeBackground"], bg)
        .unwrap_or_else(|| lerp_color(surface_bg, black, if light { 0.06 } else { 0.25 }));
    let title_bar_bg = opaque(&["titleBar.activeBackground"], bg).unwrap_or(surface_bg);
    let elevated_bg = opaque(
        &["editorWidget.background", "menu.background", "quickInput.background", "dropdown.background"],
        bg,
    )
    .unwrap_or_else(|| lerp_color(surface_bg, text, 0.08));

    // Textos secundarios: se acercan al texto principal hasta ser legibles.
    let text_muted = raise_until(
        opaque(&["descriptionForeground"], bg).unwrap_or_else(|| lerp_color(text, bg, 0.4)),
        text,
        &[bg, surface_bg, elevated_bg],
        4.5,
    );
    let gutter_text = raise_until(
        opaque(&["editorLineNumber.foreground"], gutter_bg).unwrap_or(text_muted),
        text,
        &[gutter_bg],
        3.0,
    );
    let seam_text = raise_until(text_muted, text, &[substrate], 4.5);

    // Colores de sintaxis por scope de TextMate.
    let token = |scopes: &[&str]| scopes.iter().find_map(|scope| vscode.token_foreground(scope)).map(|c| over(c, bg));
    let keyword = token(&["keyword.control", "keyword", "storage.modifier", "storage"]);

    // Acento: el primer color de acento visible (alfa ≥ 128 y ≥ 2:1 sobre bg).
    let accent = [
        "focusBorder",
        "button.background",
        "activityBarBadge.background",
        "textLink.foreground",
        "editorCursor.foreground",
    ]
    .iter()
    .filter_map(|key| vscode.color(key))
    .filter(|c| c[3] >= 128)
    .map(|c| over(c, bg))
    .find(|c| contrast_ratio(*c, bg) >= 2.0)
    .or(keyword)
    .unwrap_or_else(|| hex(0x3794FF));
    let on_accent = opaque(&["button.foreground"], accent)
        .filter(|c| contrast_ratio(*c, accent) >= 4.5)
        .unwrap_or_else(|| {
            if contrast_ratio(Color32::BLACK, accent) >= contrast_ratio(Color32::WHITE, accent) {
                Color32::BLACK
            } else {
                Color32::WHITE
            }
        });
    let caret = opaque(&["editorCursor.foreground"], bg).unwrap_or(accent);
    let selection = vscode
        .color("editor.selectionBackground")
        .map(with_alpha)
        .unwrap_or_else(|| lerp_color(bg, accent, 0.35));
    let active_line = vscode
        .color("editor.lineHighlightBackground")
        .map(with_alpha)
        .unwrap_or_else(|| Color32::from_rgba_unmultiplied(text.r(), text.g(), text.b(), 10));

    let danger = opaque(&["editorError.foreground", "errorForeground"], bg).unwrap_or_else(|| hex(0xF14C4C));
    let warning = opaque(&["editorWarning.foreground"], bg).unwrap_or_else(|| hex(0xCCA700));
    let info = opaque(&["editorInfo.foreground"], bg).unwrap_or_else(|| hex(0x3794FF));
    let success = opaque(&["gitDecoration.addedResourceForeground", "terminal.ansiGreen"], bg)
        .unwrap_or_else(|| hex(0x73C991));

    let base = ThemeMode::Dark.theme();
    Theme {
        mode,
        substrate,
        // En un tema claro la luz de borde blanca no se ve y la sombra
        // negra marca de más: se ajustan a fondos claros.
        edge_light: if light { Color32::from_rgba_unmultiplied(255, 255, 255, 160) } else { base.edge_light },
        edge_dark: if light { Color32::from_rgba_unmultiplied(0, 0, 0, 28) } else { base.edge_dark },
        on_accent,
        seam_text,
        danger,
        warning,
        info,
        success,
        opacity: 1.0,
        bg,
        surface_bg,
        elevated_bg,
        border_subtle: Color32::from_rgba_unmultiplied(text.r(), text.g(), text.b(), 22),
        border_focus: accent,
        badge_bg: Color32::from_rgba_unmultiplied(text.r(), text.g(), text.b(), 26),
        text,
        text_muted,
        accent,
        gutter_bg,
        gutter_text,
        selection,
        active_line,
        caret,
        title_bar_bg,
        syntax_keyword: keyword.unwrap_or(accent),
        syntax_type: token(&[
            "entity.name.type",
            "support.type",
            "entity.name.class",
            "storage.type",
            "support.class",
        ])
        .unwrap_or(info),
        syntax_string: token(&["string"]).unwrap_or(success),
        syntax_comment: raise_until(token(&["comment"]).unwrap_or(text_muted), text, &[bg], 3.0),
        syntax_number: token(&["constant.numeric", "constant.language", "constant"]).unwrap_or(warning),
    }
}

/// Color de VS Code tal cual (con su alfa).
fn with_alpha(c: Rgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
}

/// Color de VS Code compuesto sobre `bg`: el resultado es opaco.
fn over(c: Rgba, bg: Color32) -> Color32 {
    let a = f32::from(c[3]) / 255.0;
    let mix = |fg: u8, back: u8| (f32::from(fg) * a + f32::from(back) * (1.0 - a)).round() as u8;
    Color32::from_rgb(mix(c[0], bg.r()), mix(c[1], bg.g()), mix(c[2], bg.b()))
}

/// Acerca `color` a `toward` (el texto principal) en pasos de 10 % hasta
/// que contraste al menos `min` con todos los fondos. Si ni el texto
/// principal llega (por ejemplo, un tema claro con barras oscuras), prueba
/// hacia negro y hacia blanco, y si nada alcanza devuelve el candidato con
/// el mejor contraste mínimo.
fn raise_until(color: Color32, toward: Color32, backgrounds: &[Color32], min: f32) -> Color32 {
    let worst = |c: Color32| {
        backgrounds
            .iter()
            .map(|bg| contrast_ratio(c, *bg))
            .fold(f32::INFINITY, f32::min)
    };
    if worst(color) >= min {
        return color;
    }
    let mut best = color;
    for target in [toward, Color32::BLACK, Color32::WHITE] {
        for step in 1..=10 {
            let candidate = lerp_color(color, target, step as f32 / 10.0);
            if worst(candidate) >= min {
                return candidate;
            }
            if worst(candidate) > worst(best) {
                best = candidate;
            }
        }
    }
    best
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use eframe::egui;
    use std::collections::HashMap;

    /// Lector en memoria para `VsCodeTheme::parse`.
    fn parse_theme(files: &[(&str, &str)], entry: &str) -> VsCodeTheme {
        let map: HashMap<String, String> = files
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        let mut load = |name: &str| map.get(name).cloned().ok_or_else(|| format!("missing {name}"));
        VsCodeTheme::parse(entry, &mut load).expect("tema válido")
    }

    fn rgb(hex: u32) -> Color32 {
        Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
    }

    const DRACULA_LIKE: &str = r##"{
        // comentario JSONC
        "name": "Dracula",
        "type": "dark",
        "colors": {
            "editor.background": "#282A36",
            "editor.foreground": "#F8F8F2",
            "sideBar.background": "#21222C",
            "editorGroupHeader.tabsBackground": "#191A21",
            "titleBar.activeBackground": "#21222C",
            "editorWidget.background": "#343746",
            "descriptionForeground": "#B6B9C8",
            "editorLineNumber.foreground": "#9EA3C0",
            "focusBorder": "#BD93F9",
            "button.foreground": "#101010",
            "editorCursor.foreground": "#F8F8F0",
            "editor.selectionBackground": "#44475A80",
            "editor.lineHighlightBackground": "#44475A75",
            "editorError.foreground": "#FF5555",
            "editorWarning.foreground": "#FFB86C",
            "editorInfo.foreground": "#8BE9FD",
            "gitDecoration.addedResourceForeground": "#50FA7B",
        },
        "tokenColors": [
            { "scope": "comment", "settings": { "foreground": "#6272A4" } },
            { "scope": "string", "settings": { "foreground": "#F1FA8C" } },
            { "scope": ["keyword", "storage.type"], "settings": { "foreground": "#FF79C6" } },
            { "scope": "entity.name.type", "settings": { "foreground": "#8BE9FD" } },
            { "scope": "constant.numeric", "settings": { "foreground": "#BD93F9" } },
        ],
    }"##;

    #[test]
    fn mapea_las_claves_de_vscode_a_los_tokens() {
        let vs = parse_theme(&[("extension/themes/d.json", DRACULA_LIKE)], "extension/themes/d.json");
        let mode = ThemeMode::Extension(42);
        let t = map_vscode_theme(&vs, "vs-dark", mode);

        assert_eq!(t.mode, mode);
        assert_eq!(t.bg, rgb(0x282A36));
        assert_eq!(t.gutter_bg, rgb(0x282A36));
        assert_eq!(t.text, rgb(0xF8F8F2));
        assert_eq!(t.surface_bg, rgb(0x21222C));
        assert_eq!(t.substrate, rgb(0x191A21));
        assert_eq!(t.title_bar_bg, rgb(0x21222C));
        assert_eq!(t.elevated_bg, rgb(0x343746));
        assert_eq!(t.text_muted, rgb(0xB6B9C8));
        assert_eq!(t.gutter_text, rgb(0x9EA3C0));
        assert_eq!(t.accent, rgb(0xBD93F9));
        assert_eq!(t.border_focus, t.accent);
        assert_eq!(t.on_accent, rgb(0x101010));
        assert_eq!(t.caret, rgb(0xF8F8F0));
        assert_eq!(t.selection, Color32::from_rgba_unmultiplied(0x44, 0x47, 0x5A, 0x80));
        assert_eq!(t.active_line, Color32::from_rgba_unmultiplied(0x44, 0x47, 0x5A, 0x75));
        assert_eq!(t.danger, rgb(0xFF5555));
        assert_eq!(t.warning, rgb(0xFFB86C));
        assert_eq!(t.info, rgb(0x8BE9FD));
        assert_eq!(t.success, rgb(0x50FA7B));
        assert_eq!(t.syntax_keyword, rgb(0xFF79C6), "keyword.control cae en la regla `keyword`");
        assert_eq!(t.syntax_type, rgb(0x8BE9FD));
        assert_eq!(t.syntax_string, rgb(0xF1FA8C));
        assert_eq!(t.syntax_comment, rgb(0x6272A4));
        assert_eq!(t.syntax_number, rgb(0xBD93F9));
        assert_eq!(t.opacity, 1.0);
        assert!(!t.is_light());
    }

    /// Un tema que solo define fondo y texto: el resto se deriva y los
    /// textos secundarios quedan legibles.
    #[test]
    fn claves_faltantes_se_derivan_legibles() {
        let minimal = r##"{ "type": "dark", "colors": { "editor.background": "#1B1B1B", "editor.foreground": "#E0E0E0" } }"##;
        let vs = parse_theme(&[("extension/m.json", minimal)], "extension/m.json");
        let t = map_vscode_theme(&vs, "vs-dark", ThemeMode::Extension(1));

        assert_eq!(t.bg, rgb(0x1B1B1B));
        assert_eq!(t.text, rgb(0xE0E0E0));
        assert_ne!(t.surface_bg, t.bg, "la superficie se deriva distinta del fondo");
        assert_ne!(t.substrate, t.surface_bg, "el sustrato se deriva distinto de la superficie");
        for (nombre, fondo) in [("bg", t.bg), ("surface_bg", t.surface_bg), ("elevated_bg", t.elevated_bg)] {
            let r = contrast_ratio(t.text_muted, fondo);
            assert!(r >= 4.5, "text_muted sobre {nombre} mide {r:.2}");
        }
        assert!(contrast_ratio(t.seam_text, t.substrate) >= 4.5);
        assert!(contrast_ratio(t.gutter_text, t.gutter_bg) >= 3.0);
        assert!(contrast_ratio(t.syntax_comment, t.bg) >= 3.0);
        assert_eq!(t.accent, rgb(0x3794FF), "sin claves de acento ni keyword: azul por defecto");
        assert_eq!(t.syntax_keyword, t.accent);
        assert_eq!(t.syntax_string, t.success);
        assert_eq!(t.syntax_type, t.info);
        assert_eq!(t.syntax_number, t.warning);
        assert!(contrast_ratio(t.on_accent, t.accent) >= 4.5);
    }

    /// Un tema claro sin colores usa los valores por defecto claros y se
    /// pinta con visuals claros.
    #[test]
    fn tema_claro_usa_fallbacks_claros() {
        let vs = parse_theme(&[("extension/l.json", r#"{ "colors": {} }"#)], "extension/l.json");
        let t = map_vscode_theme(&vs, "vs", ThemeMode::Extension(3));
        assert_eq!(t.bg, rgb(0xFFFFFF));
        assert_eq!(t.text, rgb(0x1F1F1F));
        assert!(t.is_light());
        assert!(contrast_ratio(t.text_muted, t.bg) >= 4.5);
    }

    /// Los colores con alfa se componen sobre el fondo, salvo la
    /// selección y la línea activa, que conservan su transparencia.
    #[test]
    fn colores_con_alfa_se_componen_sobre_el_fondo() {
        let json = r##"{ "colors": {
            "editor.background": "#000000",
            "editor.foreground": "#FFFFFF80",
            "focusBorder": "#FF000010",
            "button.background": "#00AAFF"
        } }"##;
        let vs = parse_theme(&[("extension/a.json", json)], "extension/a.json");
        let t = map_vscode_theme(&vs, "vs-dark", ThemeMode::Extension(4));
        assert_eq!(t.text, rgb(0x808080), "texto con alfa 0x80 sobre negro");
        assert_eq!(t.accent, rgb(0x00AAFF), "un focusBorder casi transparente no sirve de acento");
    }

    fn manifest(json: &str) -> Result<ExtensionManifest, String> {
        ExtensionManifest::parse(json, None)
    }

    fn package_with(json: &str, theme_errors: Vec<String>) -> InstalledPackage {
        InstalledPackage {
            file_name: "x-1.0.0.vsix".to_string(),
            manifest: manifest(json),
            theme_errors,
            superseded_by: None,
        }
    }

    /// S2: la línea de compatibilidad de cada tarjeta del Marketplace.
    #[test]
    fn compatibility_label_dice_si_funciona_antes_de_descargar() {
        use karkinos_core::extension_manifest::Compatibility;
        assert_eq!(
            compatibility_label(&Compatibility::Themes { count: 1, partial: false }),
            "Works in Karkinos: 1 color theme"
        );
        assert_eq!(
            compatibility_label(&Compatibility::Themes { count: 3, partial: false }),
            "Works in Karkinos: 3 color themes"
        );
        assert_eq!(
            compatibility_label(&Compatibility::Themes { count: 2, partial: true }),
            "Partly works: 2 color themes; other features need VS Code"
        );
        assert_eq!(
            compatibility_label(&Compatibility::NeedsExtensionHost),
            "Not supported yet: needs the VS Code extension host (JavaScript)"
        );
        assert_eq!(
            compatibility_label(&Compatibility::UnsupportedContributions(vec![
                "grammars", "snippets"
            ])),
            "Not supported yet: contributes grammars and snippets"
        );
        assert_eq!(compatibility_label(&Compatibility::Empty), "Nothing Karkinos can use");
        assert_eq!(COMPATIBILITY_CHECKING, "Checking compatibility…");
        assert_eq!(COMPATIBILITY_UNKNOWN, "Couldn't check compatibility");
    }

    /// S8: la línea de cada paquete en Installed.
    #[test]
    fn package_summary_dice_que_aporta_cada_paquete() {
        let themes = r#"{ "name": "t", "publisher": "p", "contributes": { "themes": [
            { "label": "A", "path": "./a.json" }, { "label": "B", "path": "./b.json" } ] } }"#;
        assert_eq!(package_summary(&package_with(themes, vec![]), 2), "2 color themes");
        assert_eq!(package_summary(&package_with(themes, vec![]), 1), "1 color theme");

        let partial = r#"{ "name": "t", "publisher": "p", "main": "./x.js", "contributes": { "themes": [
            { "label": "A", "path": "./a.json" } ] } }"#;
        assert_eq!(
            package_summary(&package_with(partial, vec![]), 1),
            "1 color theme. Its other features need VS Code."
        );

        let code = r#"{ "name": "t", "publisher": "p", "main": "./x.js" }"#;
        assert_eq!(
            package_summary(&package_with(code, vec![]), 0),
            "Not supported: needs the VS Code extension host (JavaScript)."
        );

        let grammars = r#"{ "name": "t", "publisher": "p", "contributes": {
            "grammars": [{}], "snippets": [{}], "languages": [{}] } }"#;
        assert_eq!(
            package_summary(&package_with(grammars, vec![]), 0),
            "Not supported yet: contributes grammars, snippets and language settings."
        );

        let empty = r#"{ "name": "t", "publisher": "p" }"#;
        assert_eq!(package_summary(&package_with(empty, vec![]), 0), "Nothing Karkinos can use.");

        let broken = InstalledPackage {
            file_name: "b-1.vsix".to_string(),
            manifest: Err("not a ZIP archive".to_string()),
            theme_errors: vec![],
            superseded_by: None,
        };
        assert_eq!(package_summary(&broken, 0), "Couldn't read this package: not a ZIP archive");

        assert_eq!(
            package_summary(&package_with(themes, vec!["B: missing extension/b.json".to_string()]), 1),
            "1 color theme. Couldn't read B: missing extension/b.json."
        );
    }

    #[test]
    fn key_hash_es_fnv1a_estable() {
        assert_eq!(key_hash("dracula-theme.theme-dracula/Dracula"), 0xb7ef_0e73_46a6_88c8);
        assert_ne!(key_hash("a.b/Dark"), key_hash("a.b/Light"));
    }

    #[test]
    fn version_is_newer_compara_por_segmentos() {
        assert!(version_is_newer("2.10.0", "2.9.1"));
        assert!(!version_is_newer("2.9.1", "2.10.0"));
        assert!(!version_is_newer("1.0.0", "1.0.0"));
        assert!(version_is_newer("1.0.1", ""));
    }

    // -------------------------------------------------------------------
    // Catálogo sobre paquetes reales en una carpeta temporal
    // -------------------------------------------------------------------

    /// CRC-32 (IEEE) para armar ZIP de prueba.
    fn crc32(data: &[u8]) -> u32 {
        let mut crc = 0xFFFF_FFFFu32;
        for &byte in data {
            crc ^= u32::from(byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
            }
        }
        !crc
    }

    /// ZIP sin compresión con las entradas dadas.
    pub(crate) fn stored_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut central = Vec::new();
        for (name, data) in entries {
            let offset = out.len() as u32;
            let crc = crc32(data);
            let size = data.len() as u32;
            out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
            out.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            out.extend_from_slice(&(name.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name.as_bytes());
            out.extend_from_slice(data);

            central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
            central.extend_from_slice(&[20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
            central.extend_from_slice(&crc.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&size.to_le_bytes());
            central.extend_from_slice(&(name.len() as u16).to_le_bytes());
            central.extend_from_slice(&[0; 12]);
            central.extend_from_slice(&offset.to_le_bytes());
            central.extend_from_slice(name.as_bytes());
        }
        let cd_offset = out.len() as u32;
        out.extend_from_slice(&central);
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(central.len() as u32).to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    /// Carpeta temporal única fuera del repositorio; se borra al final.
    pub(crate) struct TempDir(pub std::path::PathBuf);

    impl TempDir {
        pub(crate) fn new(tag: &str) -> Self {
            use std::sync::atomic::{AtomicUsize, Ordering};
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "karkinos-{tag}-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Paquete de temas con dos temas (uno con `include`).
    pub(crate) fn theme_package(version: &str, bg: &str) -> Vec<u8> {
        let package = format!(
            r#"{{ "publisher": "acme", "name": "tides", "displayName": "Tides", "version": "{version}",
                 "contributes": {{ "themes": [
                    {{ "label": "Tides Night", "uiTheme": "vs-dark", "path": "./themes/night.json" }},
                    {{ "label": "Tides Day", "uiTheme": "vs", "path": "./themes/day.json" }}
                 ] }} }}"#
        );
        let night = format!(r#"{{ "include": "./base.json", "colors": {{ "editor.background": "{bg}" }} }}"#);
        let base = r##"{ "colors": { "editor.foreground": "#EEEEEE" } }"##;
        let day = r##"{ "type": "light", "colors": { "editor.background": "#FAFAFA", "editor.foreground": "#222222" } }"##;
        stored_zip(&[
            ("extension/package.json", package.as_bytes()),
            ("extension/themes/night.json", night.as_bytes()),
            ("extension/themes/base.json", base.as_bytes()),
            ("extension/themes/day.json", day.as_bytes()),
        ])
    }

    #[test]
    fn catalogo_lee_temas_y_lo_que_aporta_cada_paquete() {
        let dir = TempDir::new("ext-catalog");
        std::fs::write(dir.0.join("tides-1.0.0.vsix"), theme_package("1.0.0", "#101820")).unwrap();
        let code = stored_zip(&[(
            "extension/package.json",
            br#"{ "publisher": "acme", "name": "linter", "version": "2.0.0", "main": "./out/extension.js" }"#,
        )]);
        std::fs::write(dir.0.join("linter-2.0.0.vsix"), code).unwrap();
        std::fs::write(dir.0.join("broken-0.1.0.vsix"), b"not a zip").unwrap();
        std::fs::write(dir.0.join("notes.txt"), b"ignored").unwrap();

        let catalog = ExtensionCatalog::load(&dir.0);

        let files: Vec<&str> = catalog.packages.iter().map(|p| p.file_name.as_str()).collect();
        assert_eq!(files, ["broken-0.1.0.vsix", "linter-2.0.0.vsix", "tides-1.0.0.vsix"]);
        assert!(catalog.package("broken-0.1.0.vsix").unwrap().manifest.is_err());
        assert!(catalog.package("linter-2.0.0.vsix").unwrap().manifest.as_ref().unwrap().has_code);

        let labels: Vec<&str> = catalog.themes.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(labels, ["Tides Night", "Tides Day"]);
        let night = catalog.theme_by_key("acme.tides/Tides Night").expect("tema nocturno");
        let palette = night.palette().expect("paleta nocturna");
        assert_eq!(palette.bg, rgb(0x101820));
        assert_eq!(palette.text, rgb(0xEEEEEE), "el color del include llega");
        assert_eq!(night.mode, ThemeMode::Extension(key_hash("acme.tides/Tides Night")));
        assert_eq!(palette.mode, night.mode);
        assert!(catalog.theme_by_key("acme.tides/Tides Day").unwrap().palette().unwrap().is_light());
        assert_eq!(catalog.themes_in("tides-1.0.0.vsix").count(), 2);
        assert!(catalog.contains_file("linter-2.0.0.vsix"));
        assert!(!catalog.contains_file("notes.txt"));

        let commands = catalog.palette_commands();
        assert_eq!(commands[0].id, "theme:ext:acme.tides/Tides Night");
        assert_eq!(commands[0].title, "Preferences: Theme: Tides Night");
        assert_eq!(commands[0].category, "Theme");
    }

    #[test]
    fn con_dos_versiones_gana_el_tema_de_la_mas_nueva() {
        let dir = TempDir::new("ext-versions");
        std::fs::write(dir.0.join("tides-1.10.0.vsix"), theme_package("1.10.0", "#0A0A0A")).unwrap();
        std::fs::write(dir.0.join("tides-1.9.0.vsix"), theme_package("1.9.0", "#090909")).unwrap();

        let catalog = ExtensionCatalog::load(&dir.0);

        assert_eq!(catalog.packages.len(), 2);
        assert_eq!(catalog.themes.len(), 2, "los temas no se duplican");
        let night = catalog.theme_by_key("acme.tides/Tides Night").unwrap();
        assert_eq!(night.file_name, "tides-1.10.0.vsix");
        assert_eq!(night.palette().unwrap().bg, rgb(0x0A0A0A));

        // R3-001: la versión vieja no queda como "no compatible": dice qué
        // versión se usa en su lugar.
        let old = catalog.package("tides-1.9.0.vsix").unwrap();
        assert_eq!(old.superseded_by.as_deref(), Some("1.10.0"));
        assert_eq!(catalog.package("tides-1.10.0.vsix").unwrap().superseded_by, None);
        assert_eq!(
            package_summary(old, 0),
            "2 color themes. Version 1.10.0 is installed and used instead."
        );
    }

    /// Los archivos de tema se leen al usarlos: uno roto no impide listar el
    /// paquete, y uno que falta en el paquete queda como error de carga.
    #[test]
    fn un_tema_roto_se_lista_pero_avisa_al_aplicarlo() {
        let dir = TempDir::new("ext-broken-theme");
        let package = br#"{ "publisher": "acme", "name": "rough", "version": "1.0.0",
            "contributes": { "themes": [
                { "label": "Broken", "path": "./themes/broken.json" },
                { "label": "Missing", "path": "./themes/missing.json" } ] } }"#;
        let zip = stored_zip(&[
            ("extension/package.json", package),
            ("extension/themes/broken.json", b"{ not json"),
        ]);
        std::fs::write(dir.0.join("rough-1.0.0.vsix"), zip).unwrap();

        let catalog = ExtensionCatalog::load(&dir.0);
        let labels: Vec<&str> = catalog.themes.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(labels, ["Broken"]);
        let package = catalog.package("rough-1.0.0.vsix").unwrap();
        assert_eq!(package.theme_errors, ["Missing: missing extension/themes/missing.json"]);
        assert!(catalog.themes[0].palette().is_err());

        let mut app = crate::app::EditorApp::default();
        app.extensions = crate::extensions_service::ExtensionsService::with_dir(dir.0.clone());
        app.reload_extension_catalog();
        app.theme_mode = ThemeMode::Monokai;
        assert!(!app.apply_extension_theme("acme.rough/Broken"));
        assert_eq!(app.theme_mode, ThemeMode::Monokai, "queda el tema que estaba");
        assert!(
            app.doc.status.starts_with("Couldn't read theme Broken: "),
            "estado: {}",
            app.doc.status
        );
    }

    /// A4: aunque el texto principal no se lea sobre una superficie (tema
    /// claro con barras oscuras), los textos secundarios buscan el contraste
    /// en negro o blanco.
    #[test]
    fn textos_secundarios_legibles_aunque_el_texto_no_alcance() {
        let json = r##"{ "type": "light", "colors": {
            "activityBar.background": "#2C2C2C",
            "titleBar.activeBackground": "#3C3C3C"
        } }"##;
        let vs = parse_theme(&[("extension/l.json", json)], "extension/l.json");
        let t = map_vscode_theme(&vs, "vs", ThemeMode::Extension(9));
        assert!(contrast_ratio(t.seam_text, t.substrate) >= 4.5, "seam_text sobre el sustrato oscuro");
        let worst = [t.bg, t.surface_bg, t.elevated_bg]
            .iter()
            .map(|bg| contrast_ratio(t.text_muted, *bg))
            .fold(f32::INFINITY, f32::min);
        assert!(worst >= 3.0, "text_muted queda en el mejor contraste posible: {worst:.2}");
    }

    /// A5: dos temas con la misma etiqueta en un paquete no se pisan en
    /// silencio: el segundo queda como error del paquete.
    #[test]
    fn etiqueta_repetida_en_un_paquete_queda_como_error() {
        let dir = TempDir::new("ext-dup-label");
        let package = br#"{ "publisher": "acme", "name": "twins", "version": "1.0.0",
            "contributes": { "themes": [
                { "label": "Same", "path": "./a.json" },
                { "label": "Same", "path": "./b.json" } ] } }"#;
        let theme = br#"{ "colors": {} }"#;
        let zip = stored_zip(&[
            ("extension/package.json", package),
            ("extension/a.json", theme),
            ("extension/b.json", theme),
        ]);
        std::fs::write(dir.0.join("twins-1.0.0.vsix"), zip).unwrap();

        let catalog = ExtensionCatalog::load(&dir.0);

        assert_eq!(catalog.themes.len(), 1);
        let package = catalog.package("twins-1.0.0.vsix").unwrap();
        assert_eq!(package.theme_errors, ["Same: duplicate label in this package"]);
        assert_eq!(
            package_summary(package, 1),
            "1 color theme. Couldn't read Same: duplicate label in this package."
        );
    }

    /// A1: un archivo de tema enorme (o una cadena de `include` que suma
    /// demasiado) no se interpreta: se informa al aplicarlo.
    #[test]
    fn archivos_de_tema_demasiado_grandes_no_se_interpretan() {
        let dir = TempDir::new("ext-big-theme");
        let big = format!(r#"{{ "colors": {{}}, "padding": "{}" }}"#, "a".repeat(THEME_FILE_LIMIT));
        // Cada archivo de la cadena entra en el tope por archivo, pero los
        // tres juntos pasan el tope total.
        let part = format!(r#"{{ "include": "./next.json", "padding": "{}" }}"#, "b".repeat(THEME_FILE_LIMIT - 1024));
        let last = format!(r#"{{ "colors": {{}}, "padding": "{}" }}"#, "c".repeat(THEME_FILE_LIMIT - 1024));
        let package = br#"{ "publisher": "acme", "name": "heavy", "version": "1.0.0",
            "contributes": { "themes": [
                { "label": "Big", "path": "./big.json" },
                { "label": "Chain", "path": "./chain.json" } ] } }"#;
        let zip = stored_zip(&[
            ("extension/package.json", package),
            ("extension/big.json", big.as_bytes()),
            ("extension/chain.json", part.as_bytes()),
            ("extension/next.json", part.replace("./next.json", "./last.json").as_bytes()),
            ("extension/last.json", last.as_bytes()),
        ]);
        std::fs::write(dir.0.join("heavy-1.0.0.vsix"), zip).unwrap();

        let catalog = ExtensionCatalog::load(&dir.0);
        let big = catalog.theme_by_key("acme.heavy/Big").unwrap().palette().unwrap_err();
        assert!(big.contains("theme file too large"), "{big}");
        let chain = catalog.theme_by_key("acme.heavy/Chain").unwrap().palette().unwrap_err();
        assert!(chain.contains("theme files too large"), "{chain}");
    }

    /// A6: al releer el catálogo con un tema de extensión activo se vacía la
    /// caché de líneas, porque una versión nueva del tema puede traer otros
    /// colores con la misma identidad.
    #[test]
    fn releer_el_catalogo_vacia_la_cache_de_lineas() {
        let dir = TempDir::new("ext-cache");
        let mut app = app_with_packages(&dir);
        app.apply_extension_theme("acme.tides/Tides Night");
        let ctx = egui::Context::default();
        let mode = app.theme_mode;
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            let galley = ctx.fonts(|f| {
                f.layout_no_wrap("x".to_string(), egui::FontId::default(), Color32::WHITE)
            });
            app.editor_state.layout_cache.get_or_insert(1, mode, || galley);
        });
        assert_eq!(app.editor_state.layout_cache.len(), 1);

        app.reload_extension_catalog();

        assert!(app.editor_state.layout_cache.is_empty());
    }

    // -------------------------------------------------------------------
    // La app: elegir, persistir, restaurar y borrar temas de extensiones
    // -------------------------------------------------------------------

    fn app_with_packages(dir: &TempDir) -> crate::app::EditorApp {
        std::fs::write(dir.0.join("tides-1.0.0.vsix"), theme_package("1.0.0", "#101820")).unwrap();
        let mut app = crate::app::EditorApp::default();
        app.extensions = crate::extensions_service::ExtensionsService::with_dir(dir.0.clone());
        app.reload_extension_catalog();
        app
    }

    #[test]
    fn elegir_un_tema_de_extension_lo_aplica_al_instante() {
        let dir = TempDir::new("ext-apply");
        let mut app = app_with_packages(&dir);

        assert!(app.apply_extension_theme("acme.tides/Tides Night"));

        assert_eq!(app.theme_mode, ThemeMode::Extension(key_hash("acme.tides/Tides Night")));
        assert_eq!(app.base_theme().bg, rgb(0x101820));
        assert_eq!(app.theme().bg, rgb(0x101820));
        assert_eq!(app.doc.status, "Theme: Tides Night");
        assert_eq!(app.extension_theme_storage_key(), "acme.tides/Tides Night");

        app.theme_mode = ThemeMode::Dark;
        assert_eq!(app.extension_theme_storage_key(), "");
        assert_eq!(app.base_theme().bg, ThemeMode::Dark.theme().bg);
    }

    #[test]
    fn la_paleta_lista_y_aplica_los_temas_de_extensiones() {
        let dir = TempDir::new("ext-palette");
        let mut app = app_with_packages(&dir);

        app.command_palette.query = "tides".to_string();
        let titles: Vec<&str> = app.filtered_palette_commands().iter().map(|c| c.title).collect();
        assert_eq!(titles, ["Preferences: Theme: Tides Night", "Preferences: Theme: Tides Day"]);

        app.execute_palette_command("theme:ext:acme.tides/Tides Day");
        assert!(app.base_theme().is_light());
        assert_eq!(app.doc.status, "Theme: Tides Day");
    }

    #[test]
    fn borrar_el_paquete_del_tema_activo_vuelve_al_tema_por_defecto() {
        let dir = TempDir::new("ext-delete");
        let mut app = app_with_packages(&dir);
        app.apply_extension_theme("acme.tides/Tides Night");

        assert!(app.delete_vsix_package("tides-1.0.0.vsix"));

        assert!(!dir.0.join("tides-1.0.0.vsix").exists());
        assert!(app.extension_catalog.themes.is_empty());
        assert_eq!(app.theme_mode, ThemeMode::default());
        assert_eq!(app.doc.status, "Theme Tides Night was removed with its package");
    }

    /// R3-002: si al releer el catálogo el tema activo ya no se puede leer
    /// (una versión nueva lo trae roto), se vuelve al tema por defecto y se
    /// avisa, en vez de mostrar otro tema con la selección intacta.
    #[test]
    fn releer_con_el_tema_activo_roto_vuelve_al_default_y_avisa() {
        let dir = TempDir::new("ext-broken-update");
        let mut app = app_with_packages(&dir);
        assert!(app.apply_extension_theme("acme.tides/Tides Night"));

        let broken = stored_zip(&[
            (
                "extension/package.json",
                br#"{ "publisher": "acme", "name": "tides", "displayName": "Tides", "version": "2.0.0",
                     "contributes": { "themes": [
                        { "label": "Tides Night", "path": "./themes/night.json" } ] } }"#,
            ),
            ("extension/themes/night.json", b"{ broken"),
        ]);
        std::fs::write(dir.0.join("tides-2.0.0.vsix"), broken).unwrap();

        app.reload_extension_catalog();

        assert_eq!(app.theme_mode, ThemeMode::default());
        assert!(
            app.doc.status.starts_with("Couldn't read theme Tides Night: "),
            "estado: {}",
            app.doc.status
        );
    }

    #[test]
    fn el_tema_guardado_se_restaura_al_arrancar() {
        let dir = TempDir::new("ext-restore");
        let mut app = app_with_packages(&dir);
        app.theme_mode = ThemeMode::Monokai;

        app.restore_extension_theme("");
        assert_eq!(app.theme_mode, ThemeMode::Monokai, "sin clave no cambia nada");

        app.restore_extension_theme("acme.gone/Old Theme");
        assert_eq!(app.theme_mode, ThemeMode::Monokai, "sin el paquete queda el tema propio");
        assert_eq!(app.doc.status, "Extension theme not found: acme.gone/Old Theme");

        app.restore_extension_theme("acme.tides/Tides Night");
        assert_eq!(app.theme_mode, ThemeMode::Extension(key_hash("acme.tides/Tides Night")));
    }

    #[test]
    fn al_terminar_la_descarga_de_un_paquete_de_temas_lo_avisa() {
        let dir = TempDir::new("ext-downloaded");
        let mut app = crate::app::EditorApp::default();
        app.extensions = crate::extensions_service::ExtensionsService::with_dir(dir.0.clone());
        app.doc.status = "Successfully downloaded acme.tides".to_string();
        std::fs::write(dir.0.join("tides-1.0.0.vsix"), theme_package("1.0.0", "#101820")).unwrap();

        app.on_vsix_downloaded("tides-1.0.0.vsix");

        assert_eq!(app.extension_catalog.themes.len(), 2, "el catálogo se releyó");
        assert_eq!(
            app.doc.status,
            "Downloaded Tides: 2 color themes. Apply from Installed or File → Appearance → Theme."
        );

        // Un paquete sin temas deja el mensaje de la descarga como estaba.
        let code = stored_zip(&[(
            "extension/package.json",
            br#"{ "publisher": "acme", "name": "linter", "version": "2.0.0", "main": "./x.js" }"#,
        )]);
        std::fs::write(dir.0.join("linter-2.0.0.vsix"), code).unwrap();
        app.doc.status = "Successfully downloaded acme.linter".to_string();
        app.on_vsix_downloaded("linter-2.0.0.vsix");
        assert_eq!(app.doc.status, "Successfully downloaded acme.linter");
    }

    /// `save` guarda la clave del tema de extensión y deja en
    /// `editor_theme` un tema propio (el que se usa si falta el paquete).
    #[test]
    fn save_guarda_la_clave_del_tema_de_extension() {
        struct MemStorage(HashMap<String, String>);
        impl eframe::Storage for MemStorage {
            fn get_string(&self, key: &str) -> Option<String> {
                self.0.get(key).cloned()
            }
            fn set_string(&mut self, key: &str, value: String) {
                self.0.insert(key.to_string(), value);
            }
            fn flush(&mut self) {}
        }

        let dir = TempDir::new("ext-save");
        let mut app = app_with_packages(&dir);
        app.apply_extension_theme("acme.tides/Tides Night");
        let mut storage = MemStorage(HashMap::new());
        eframe::App::save(&mut app, &mut storage);
        assert_eq!(storage.0["editor_extension_theme"], "acme.tides/Tides Night");
        assert_eq!(storage.0["editor_theme"], ThemeMode::default().to_storage_str());

        app.theme_mode = ThemeMode::Dracula;
        eframe::App::save(&mut app, &mut storage);
        assert_eq!(storage.0["editor_extension_theme"], "");
        assert_eq!(storage.0["editor_theme"], "dracula");
    }
}
