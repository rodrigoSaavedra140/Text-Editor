//! Manifiesto (`package.json`) de un paquete de extensión de VS Code y lo
//! que Karkinos puede usar de él.
//!
//! Karkinos no ejecuta el JavaScript de las extensiones: de un paquete solo
//! aprovecha sus temas de color. El manifiesto dice qué aporta el paquete y
//! [`ExtensionManifest::compatibility`] lo resume para la interfaz.
//!
//! El texto viene de paquetes descargados de internet. Una entrada
//! malformada devuelve `Err` o se ignora el valor inválido; nunca provoca un
//! pánico.

use serde_json::{Map, Value};

use crate::vscode_theme::parse_jsonc;

/// `uiTheme` que se asume cuando una contribución de tema no lo declara.
const DEFAULT_UI_THEME: &str = "vs-dark";

/// Tema de color que aporta el paquete (`contributes.themes[]`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ThemeContribution {
    /// Nombre visible, con los marcadores `%clave%` ya resueltos.
    pub label: String,
    /// `uiTheme` (`vs`, `vs-dark`, `hc-black` o `hc-light`).
    pub ui_theme: String,
    /// Ruta del archivo del tema tal como viene en el manifiesto, relativa a
    /// la carpeta del paquete. Se resuelve con [`resolve_package_path`].
    pub path: String,
}

/// Lo que Karkinos usa del `package.json` de un paquete.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExtensionManifest {
    pub publisher: String,
    pub name: String,
    /// `displayName`, o `name` si falta.
    pub display_name: String,
    pub version: String,
    pub description: String,
    pub themes: Vec<ThemeContribution>,
    /// `true` si el paquete trae código (`main` o `browser`).
    pub has_code: bool,
    pub grammars: usize,
    pub snippets: usize,
    /// `iconThemes` más `productIconThemes`.
    pub icon_themes: usize,
    pub languages: usize,
}

/// Qué puede usar Karkinos de un paquete.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Compatibility {
    /// Trae temas de color. `partial` indica que además trae funciones que
    /// necesitan VS Code (código, gramáticas, snippets o temas de iconos).
    Themes { count: usize, partial: bool },
    /// Sin temas, y necesita el host de extensiones de VS Code (JavaScript).
    NeedsExtensionHost,
    /// Sin temas ni código; trae contribuciones que Karkinos aún no usa, en
    /// este orden: `"grammars"`, `"snippets"`, `"icon themes"`,
    /// `"language settings"`.
    UnsupportedContributions(Vec<&'static str>),
    /// No trae nada que Karkinos pueda usar.
    Empty,
}

impl ExtensionManifest {
    /// Lee un `package.json` (se aceptan comentarios y comas finales).
    ///
    /// `nls_json` es el `package.nls.json` del paquete, si lo tiene. Con él se
    /// resuelven los marcadores `%clave%` de `displayName`, `description` y
    /// los nombres de los temas; un `nls_json` ilegible se ignora. Un marcador
    /// sin traducción queda como su clave, sin los `%`.
    ///
    /// Sin `name` (o con un `name` vacío o que no es texto) devuelve `Err`.
    pub fn parse(package_json: &str, nls_json: Option<&str>) -> Result<Self, String> {
        let root = parse_jsonc(package_json).map_err(|e| format!("invalid package.json: {e}"))?;
        let name = non_empty_str(&root, "name")
            .ok_or_else(|| "package.json has no name".to_string())?;
        let nls_root = nls_json.and_then(|text| parse_jsonc(text).ok());
        let nls = nls_root.as_ref().and_then(Value::as_object);

        let display_name = non_empty_str(&root, "displayName")
            .map(|value| localize(value, nls))
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| name.to_string());
        let description = root
            .get("description")
            .and_then(Value::as_str)
            .map(|value| localize(value, nls))
            .unwrap_or_default();
        let contributes = root.get("contributes");
        let themes = contributes
            .and_then(|c| c.get("themes"))
            .and_then(Value::as_array)
            .map(|entries| entries.iter().filter_map(|e| theme_contribution(e, nls)).collect())
            .unwrap_or_default();

        Ok(Self {
            publisher: root.get("publisher").and_then(Value::as_str).unwrap_or_default().to_string(),
            name: name.to_string(),
            display_name,
            version: root.get("version").and_then(Value::as_str).unwrap_or_default().to_string(),
            description,
            themes,
            has_code: non_empty_str(&root, "main").is_some()
                || non_empty_str(&root, "browser").is_some(),
            grammars: array_len(contributes, "grammars"),
            snippets: array_len(contributes, "snippets"),
            icon_themes: array_len(contributes, "iconThemes")
                + array_len(contributes, "productIconThemes"),
            languages: array_len(contributes, "languages"),
        })
    }

    /// Identificador `publisher.name` (p. ej. `sdras.night-owl`).
    pub fn id(&self) -> String {
        format!("{}.{}", self.publisher, self.name)
    }

    /// Qué puede usar Karkinos del paquete. Los temas mandan: un paquete con
    /// temas es compatible aunque traiga otras cosas, y entonces es parcial.
    /// `languages` no lo vuelve parcial, porque no requiere código.
    pub fn compatibility(&self) -> Compatibility {
        if !self.themes.is_empty() {
            let partial =
                self.has_code || self.grammars > 0 || self.snippets > 0 || self.icon_themes > 0;
            return Compatibility::Themes { count: self.themes.len(), partial };
        }
        if self.has_code {
            return Compatibility::NeedsExtensionHost;
        }
        let unsupported: Vec<&'static str> = [
            (self.grammars, "grammars"),
            (self.snippets, "snippets"),
            (self.icon_themes, "icon themes"),
            (self.languages, "language settings"),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(_, label)| label)
        .collect();
        if unsupported.is_empty() {
            Compatibility::Empty
        } else {
            Compatibility::UnsupportedContributions(unsupported)
        }
    }
}

/// Une `relative` a la carpeta `from_dir` de un paquete y la normaliza:
/// `\` se lee como `/`, y se resuelven `.`, `..` y las `/` repetidas.
///
/// Es el único normalizador de rutas dentro de un paquete. Devuelve `None`
/// si alguna de las dos rutas es absoluta (`/x`, `\x`, `C:...`), si el
/// resultado sale del primer segmento de `from_dir` o si queda vacío.
///
/// `resolve_package_path("extension", "./themes/dark.json")` devuelve
/// `Some("extension/themes/dark.json")`, y
/// `resolve_package_path("extension/themes", "../../x")` devuelve `None`.
pub fn resolve_package_path(from_dir: &str, relative: &str) -> Option<String> {
    if is_absolute(from_dir) || is_absolute(relative) {
        return None;
    }
    let mut segments: Vec<&str> = Vec::new();
    for segment in from_dir.split(['/', '\\']) {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop()?;
            }
            _ => segments.push(segment),
        }
    }
    // El primer segmento de `from_dir` (la raíz del paquete) no se puede quitar.
    let floor = segments.len().min(1);
    for segment in relative.split(['/', '\\']) {
        match segment {
            "" | "." => {}
            ".." => {
                if segments.len() <= floor {
                    return None;
                }
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    if segments.is_empty() {
        None
    } else {
        Some(segments.join("/"))
    }
}

/// `true` para rutas absolutas: empiezan por `/` o `\`, o por una letra de
/// unidad de Windows (`C:`).
fn is_absolute(path: &str) -> bool {
    match path.as_bytes() {
        [b'/' | b'\\', ..] => true,
        [drive, b':', ..] => drive.is_ascii_alphabetic(),
        _ => false,
    }
}

/// Lee una entrada de `contributes.themes`. Sin `path` se descarta.
fn theme_contribution(entry: &Value, nls: Option<&Map<String, Value>>) -> Option<ThemeContribution> {
    let path = non_empty_str(entry, "path")?;
    let label = non_empty_str(entry, "label")
        .map(|label| localize(label, nls))
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| file_stem(path).to_string());
    let ui_theme = non_empty_str(entry, "uiTheme").unwrap_or(DEFAULT_UI_THEME);
    Some(ThemeContribution {
        label,
        ui_theme: ui_theme.to_string(),
        path: path.to_string(),
    })
}

/// Resuelve un marcador `%clave%` (el valor completo) con el
/// `package.nls.json`, cuyos valores son `"texto"` o `{"message": "texto"}`.
/// Un marcador sin traducción queda como la clave, sin los `%`; un texto que
/// no es un marcador queda igual.
fn localize(value: &str, nls: Option<&Map<String, Value>>) -> String {
    let Some(key) = value.strip_prefix('%').and_then(|rest| rest.strip_suffix('%')) else {
        return value.to_string();
    };
    nls.and_then(|messages| messages.get(key))
        .and_then(|message| {
            message
                .as_str()
                .or_else(|| message.get("message").and_then(Value::as_str))
        })
        .unwrap_or(key)
        .to_string()
}

/// Campo de texto no vacío de un objeto JSON.
fn non_empty_str<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str).filter(|text| !text.is_empty())
}

/// Largo de la lista `contributes.<key>`, o 0 si falta o no es una lista.
fn array_len(contributes: Option<&Value>, key: &str) -> usize {
    contributes
        .and_then(|c| c.get(key))
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

/// Nombre del archivo de `path` sin su última extensión (`/` y `\` cuentan
/// como separadores). Si queda vacío, devuelve `path` entero.
fn file_stem(path: &str) -> &str {
    let file_name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let stem = match file_name.rfind('.') {
        Some(dot) if dot > 0 => &file_name[..dot],
        _ => file_name,
    };
    if stem.is_empty() {
        path
    } else {
        stem
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(package_json: &str) -> ExtensionManifest {
        ExtensionManifest::parse(package_json, None).expect("manifest should parse")
    }

    fn theme(label: &str, ui_theme: &str, path: &str) -> ThemeContribution {
        ThemeContribution {
            label: label.to_string(),
            ui_theme: ui_theme.to_string(),
            path: path.to_string(),
        }
    }

    // --- parse: identidad ---

    #[test]
    fn parse_requires_a_name() {
        for package_json in [
            r#"{"publisher": "acme"}"#,
            r#"{"name": ""}"#,
            r#"{"name": 3}"#,
            "[]",
            "not json",
            "",
        ] {
            assert!(
                ExtensionManifest::parse(package_json, None).is_err(),
                "{package_json:?}"
            );
        }
        assert_eq!(manifest(r#"{"name": "x"}"#).name, "x");
    }

    #[test]
    fn parse_reads_the_identity_fields() {
        let m = manifest(
            r#"{"publisher": "acme", "name": "night", "displayName": "Night Owl",
                "version": "1.2.3", "description": "A dark theme"}"#,
        );
        assert_eq!(m.publisher, "acme");
        assert_eq!(m.name, "night");
        assert_eq!(m.display_name, "Night Owl");
        assert_eq!(m.version, "1.2.3");
        assert_eq!(m.description, "A dark theme");
        assert_eq!(m.id(), "acme.night");
    }

    #[test]
    fn display_name_falls_back_to_name() {
        assert_eq!(manifest(r#"{"name": "night"}"#).display_name, "night");
        assert_eq!(manifest(r#"{"name": "night", "displayName": ""}"#).display_name, "night");
        assert_eq!(manifest(r#"{"name": "night", "displayName": 5}"#).display_name, "night");
    }

    #[test]
    fn parse_accepts_comments_and_trailing_commas() {
        let m = manifest(
            r#"{
                // comentario de línea
                "name": "night", /* comentario de bloque */
                "contributes": {"themes": [{"path": "a.json",},],},
            }"#,
        );
        assert_eq!(m.name, "night");
        assert_eq!(m.themes, vec![theme("a", "vs-dark", "a.json")]);
    }

    // --- parse: marcadores de package.nls.json ---

    #[test]
    fn placeholders_are_resolved_from_nls_in_both_value_shapes() {
        let package_json = r#"{
            "name": "night",
            "displayName": "%displayName%",
            "description": "%description%",
            "contributes": {"themes": [{"label": "%theme.label%", "path": "./themes/night.json"}]}
        }"#;
        let nls_json = r#"{
            "displayName": "Night Owl",
            "description": {"message": "A dark theme", "comment": ["shown in the gallery"]},
            "theme.label": "Night Owl (No Italics)"
        }"#;
        let m = ExtensionManifest::parse(package_json, Some(nls_json)).expect("manifest should parse");
        assert_eq!(m.display_name, "Night Owl");
        assert_eq!(m.description, "A dark theme");
        assert_eq!(m.themes[0].label, "Night Owl (No Italics)");
    }

    #[test]
    fn unresolved_placeholder_keeps_its_text_without_percent_signs() {
        let package_json = r#"{
            "name": "night",
            "displayName": "%displayName%",
            "description": "%description%",
            "contributes": {"themes": [{"label": "%label%", "path": "t.json"}]}
        }"#;
        for nls_json in [
            None,
            Some(r#"{"other": "x"}"#),
            Some("not json"),
            Some(r#"{"displayName": 5, "description": {"text": "no message"}, "label": null}"#),
        ] {
            let m = ExtensionManifest::parse(package_json, nls_json).expect("manifest should parse");
            assert_eq!(m.display_name, "displayName", "{nls_json:?}");
            assert_eq!(m.description, "description", "{nls_json:?}");
            assert_eq!(m.themes[0].label, "label", "{nls_json:?}");
        }
        // Un texto que no es un marcador completo queda igual, aunque tenga `%`.
        let m = manifest(r#"{"name": "n", "displayName": "%", "description": "100% dark"}"#);
        assert_eq!(m.display_name, "%");
        assert_eq!(m.description, "100% dark");
    }

    // --- parse: contributes.themes ---

    #[test]
    fn theme_without_path_is_skipped() {
        let m = manifest(
            r#"{"name": "n", "contributes": {"themes": [
                {"label": "No path", "uiTheme": "vs"},
                {"label": "Empty path", "path": ""},
                {"label": "Number path", "path": 7},
                "not an object",
                {"label": "Kept", "uiTheme": "vs", "path": "./themes/kept.json"}
            ]}}"#,
        );
        assert_eq!(m.themes, vec![theme("Kept", "vs", "./themes/kept.json")]);
        assert!(manifest(r#"{"name": "n", "contributes": {"themes": {}}}"#).themes.is_empty());
    }

    #[test]
    fn theme_label_falls_back_to_the_file_stem() {
        let m = manifest(
            r#"{"name": "n", "contributes": {"themes": [
                {"path": "./themes/Night Owl-color-theme.json"},
                {"path": "themes\\light.theme.json", "label": ""},
                {"path": "noext", "label": 4}
            ]}}"#,
        );
        let labels: Vec<&str> = m.themes.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(labels, ["Night Owl-color-theme", "light.theme", "noext"]);
    }

    #[test]
    fn theme_ui_theme_defaults_to_vs_dark() {
        let m = manifest(
            r#"{"name": "n", "contributes": {"themes": [
                {"label": "A", "path": "a.json"},
                {"label": "B", "path": "b.json", "uiTheme": ""},
                {"label": "C", "path": "c.json", "uiTheme": "hc-light"}
            ]}}"#,
        );
        let ui_themes: Vec<&str> = m.themes.iter().map(|t| t.ui_theme.as_str()).collect();
        assert_eq!(ui_themes, ["vs-dark", "vs-dark", "hc-light"]);
    }

    // --- parse: código y conteos ---

    #[test]
    fn has_code_comes_from_main_or_browser() {
        assert!(manifest(r#"{"name": "n", "main": "./out/extension.js"}"#).has_code);
        assert!(manifest(r#"{"name": "n", "browser": "./dist/web.js"}"#).has_code);
        assert!(!manifest(r#"{"name": "n", "main": "", "browser": ""}"#).has_code);
        assert!(!manifest(r#"{"name": "n", "main": 1, "browser": null}"#).has_code);
        assert!(!manifest(r#"{"name": "n"}"#).has_code);
    }

    #[test]
    fn contribution_counts_are_array_lengths() {
        let m = manifest(
            r#"{"name": "n", "contributes": {
                "grammars": [{}, {}],
                "snippets": [{}],
                "languages": [{}, {}, {}],
                "iconThemes": [{}],
                "productIconThemes": [{}, {}]
            }}"#,
        );
        assert_eq!((m.grammars, m.snippets, m.languages, m.icon_themes), (2, 1, 3, 3));
        let m = manifest(
            r#"{"name": "n", "contributes": {"grammars": {}, "snippets": "x", "languages": null}}"#,
        );
        assert_eq!((m.grammars, m.snippets, m.languages, m.icon_themes), (0, 0, 0, 0));
    }

    #[test]
    fn parse_never_panics_on_truncated_input() {
        let package_json = r#"{"name": "n", "displayName": "%d%", "main": "x.js", /* c */
            "contributes": {"themes": [{"label": "%l%", "uiTheme": "vs", "path": ".\\t.json"}], "grammars": [{}]}, // x
        }"#;
        let nls_json = r#"{"d": "D", "l": {"message": "L"}}"#;
        for end in (0..=package_json.len()).filter(|&i| package_json.is_char_boundary(i)) {
            let nls_end = end.min(nls_json.len());
            let _ = ExtensionManifest::parse(&package_json[..end], Some(&nls_json[..nls_end]));
        }
    }

    // --- compatibility ---

    #[test]
    fn compatibility_with_only_themes_is_complete() {
        // `languages` no vuelve parcial a un paquete de temas.
        let m = manifest(
            r#"{"name": "n", "contributes": {"themes": [{"path": "a.json"}, {"path": "b.json"}], "languages": [{}]}}"#,
        );
        assert_eq!(m.compatibility(), Compatibility::Themes { count: 2, partial: false });
    }

    #[test]
    fn compatibility_with_themes_and_other_features_is_partial() {
        for package_json in [
            r#"{"name": "n", "main": "x.js", "contributes": {"themes": [{"path": "a.json"}]}}"#,
            r#"{"name": "n", "browser": "x.js", "contributes": {"themes": [{"path": "a.json"}]}}"#,
            r#"{"name": "n", "contributes": {"themes": [{"path": "a.json"}], "grammars": [{}]}}"#,
            r#"{"name": "n", "contributes": {"themes": [{"path": "a.json"}], "snippets": [{}]}}"#,
            r#"{"name": "n", "contributes": {"themes": [{"path": "a.json"}], "iconThemes": [{}]}}"#,
            r#"{"name": "n", "contributes": {"themes": [{"path": "a.json"}], "productIconThemes": [{}]}}"#,
        ] {
            assert_eq!(
                manifest(package_json).compatibility(),
                Compatibility::Themes { count: 1, partial: true },
                "{package_json}"
            );
        }
    }

    #[test]
    fn compatibility_with_code_and_no_themes_needs_the_extension_host() {
        let m = manifest(
            r#"{"name": "n", "main": "x.js", "contributes": {"grammars": [{}], "languages": [{}]}}"#,
        );
        assert_eq!(m.compatibility(), Compatibility::NeedsExtensionHost);
    }

    #[test]
    fn compatibility_lists_unsupported_contributions_in_fixed_order() {
        let all = manifest(
            r#"{"name": "n", "contributes": {"languages": [{}], "productIconThemes": [{}], "snippets": [{}], "grammars": [{}]}}"#,
        );
        assert_eq!(
            all.compatibility(),
            Compatibility::UnsupportedContributions(vec![
                "grammars",
                "snippets",
                "icon themes",
                "language settings",
            ])
        );
        let some = manifest(r#"{"name": "n", "contributes": {"languages": [{}], "snippets": [{}]}}"#);
        assert_eq!(
            some.compatibility(),
            Compatibility::UnsupportedContributions(vec!["snippets", "language settings"])
        );
    }

    #[test]
    fn compatibility_without_usable_contributions_is_empty() {
        assert_eq!(manifest(r#"{"name": "n"}"#).compatibility(), Compatibility::Empty);
        assert_eq!(
            manifest(r#"{"name": "n", "contributes": {"commands": [{}], "themes": []}}"#).compatibility(),
            Compatibility::Empty
        );
    }

    // --- resolve_package_path ---

    #[test]
    fn resolve_package_path_spec_examples() {
        assert_eq!(
            resolve_package_path("extension", "./themes/dark.json").as_deref(),
            Some("extension/themes/dark.json")
        );
        assert_eq!(resolve_package_path("extension/themes", "../../x"), None);
    }

    #[test]
    fn resolve_package_path_normalizes_dot_segments_and_repeated_slashes() {
        assert_eq!(
            resolve_package_path("extension/themes", "../other/./x.json").as_deref(),
            Some("extension/other/x.json")
        );
        assert_eq!(
            resolve_package_path("extension", "themes//dark.json").as_deref(),
            Some("extension/themes/dark.json")
        );
        assert_eq!(
            resolve_package_path("extension//themes/", "a/../b.json").as_deref(),
            Some("extension/themes/b.json")
        );
        assert_eq!(
            resolve_package_path("", "themes/dark.json").as_deref(),
            Some("themes/dark.json")
        );
    }

    #[test]
    fn resolve_package_path_reads_backslash_as_slash() {
        assert_eq!(
            resolve_package_path("extension", ".\\themes\\dark.json").as_deref(),
            Some("extension/themes/dark.json")
        );
        assert_eq!(
            resolve_package_path("extension\\themes", "..\\x.json").as_deref(),
            Some("extension/x.json")
        );
    }

    #[test]
    fn resolve_package_path_rejects_absolute_paths() {
        for relative in ["/x", "\\x", "//server/share/x", "C:\\x", "C:/x", "c:x"] {
            assert_eq!(resolve_package_path("extension", relative), None, "{relative:?}");
        }
        assert_eq!(resolve_package_path("/extension", "x.json"), None);
    }

    #[test]
    fn resolve_package_path_rejects_escaping_the_first_segment() {
        assert_eq!(resolve_package_path("extension", "../x"), None);
        assert_eq!(resolve_package_path("extension", "themes/../../x"), None);
        assert_eq!(resolve_package_path("extension/themes", "../../x"), None);
        assert_eq!(resolve_package_path("", "../x"), None);
        assert_eq!(
            resolve_package_path("extension/themes", "../x").as_deref(),
            Some("extension/x")
        );
    }
}
