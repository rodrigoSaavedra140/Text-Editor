//! Temas de color de VS Code (`*-color-theme.json`) leídos como datos.
//!
//! Un tema es un JSON con comentarios (JSONC) que trae `colors` (colores de
//! la interfaz por clave), `tokenColors` (reglas TextMate por scope), `name`,
//! `type` y, a veces, `include` (otro tema del que hereda). Este módulo solo
//! lee esos datos: no ejecuta nada del paquete.
//!
//! El texto viene de paquetes descargados de internet. Una entrada
//! malformada devuelve `Err` o se ignora el valor inválido; nunca provoca un
//! pánico. No se leen los `tokenColors` que apuntan a un `.tmTheme`, el
//! formato antiguo `settings` ni `semanticTokenColors`.

use std::collections::HashMap;

use serde_json::{Map, Value};

use crate::extension_manifest::resolve_package_path;

/// Color RGBA, un byte por canal.
pub type Rgba = [u8; 4];

/// Cantidad máxima de `include` anidados. El archivo de entrada tiene
/// profundidad 0 y cada `include` suma uno.
const MAX_INCLUDE_DEPTH: usize = 5;

/// Tipo de tema: decide si la interfaz se pinta clara u oscura.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKind {
    Dark,
    Light,
    HighContrastDark,
    HighContrastLight,
}

impl ThemeKind {
    /// `true` para los tipos claros: `Light` y `HighContrastLight`.
    pub fn is_light(self) -> bool {
        matches!(self, ThemeKind::Light | ThemeKind::HighContrastLight)
    }
}

/// Regla de `tokenColors` con al menos un selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TokenColorRule {
    /// Selectores de la regla, sin espacios en los extremos y sin vacíos.
    pub scopes: Vec<String>,
    /// `settings.foreground`, o `None` si falta o no es un color válido.
    pub foreground: Option<Rgba>,
}

/// Tema de color de VS Code con sus `include` ya aplicados.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VsCodeTheme {
    /// `name` del tema, si lo declara.
    pub name: Option<String>,
    /// Tipo declarado en `type`; `None` si falta o no se reconoce.
    pub kind: Option<ThemeKind>,
    /// Colores de la interfaz por clave (`editor.background`, ...).
    pub colors: HashMap<String, Rgba>,
    /// Reglas con selector, en orden: primero las heredadas por `include`.
    pub token_colors: Vec<TokenColorRule>,
    /// Color de la última regla sin selector (sin `scope`) que trae uno.
    pub default_foreground: Option<Rgba>,
}

impl VsCodeTheme {
    /// Lee el tema `entry_path` pidiendo a `load` el texto de cada archivo:
    /// el de entrada y los de sus `include`.
    ///
    /// `include` se resuelve contra la carpeta del archivo que lo declara con
    /// [`resolve_package_path`]. El tema incluido se lee primero; después el
    /// archivo actual pisa sus claves de `colors`, agrega sus `tokenColors`
    /// detrás de las heredadas y gana en `name` y `type`.
    ///
    /// Errores: el que devuelva `load`, un archivo que no es un objeto JSONC,
    /// un `include` absoluto o que sale del paquete, más de cinco `include`
    /// anidados (`"theme include depth exceeded"`) y un ciclo de `include`
    /// (`"theme include cycle"`).
    pub fn parse(
        entry_path: &str,
        load: &mut dyn FnMut(&str) -> Result<String, String>,
    ) -> Result<Self, String> {
        let mut theme = VsCodeTheme::default();
        let mut chain = vec![entry_path.to_string()];
        theme.merge_file(entry_path, load, &mut chain)?;
        Ok(theme)
    }

    /// Color de la interfaz para `key`, si el tema lo define.
    pub fn color(&self, key: &str) -> Option<Rgba> {
        self.colors.get(key).copied()
    }

    /// Color de la primera clave de `keys` que el tema define.
    pub fn first_color(&self, keys: &[&str]) -> Option<Rgba> {
        keys.iter().find_map(|key| self.color(key))
    }

    /// Color de texto para el scope TextMate `scope` (p. ej. `keyword.control`).
    ///
    /// De cada selector cuenta solo su último segmento separado por espacios,
    /// y se ignoran los que tienen exclusiones (`-`), `|` o `(`. Un selector
    /// cubre `scope` si es igual o si `scope` empieza por el selector y un
    /// punto. Gana el selector con más segmentos separados por puntos y, a
    /// igualdad, la regla posterior. Solo cuentan las reglas con color.
    pub fn token_foreground(&self, scope: &str) -> Option<Rgba> {
        let mut best: Option<(usize, Rgba)> = None;
        for rule in &self.token_colors {
            let Some(foreground) = rule.foreground else {
                continue;
            };
            for selector in &rule.scopes {
                if let Some(score) = selector_score(selector, scope) {
                    if best.is_none_or(|(best_score, _)| score >= best_score) {
                        best = Some((score, foreground));
                    }
                }
            }
        }
        best.map(|(_, foreground)| foreground)
    }

    /// Lee `path`, aplica primero su `include` (si lo tiene) y después el
    /// propio archivo. `chain` lleva las rutas que se están leyendo, de la de
    /// entrada a `path`, para detectar ciclos y medir la profundidad.
    fn merge_file(
        &mut self,
        path: &str,
        load: &mut dyn FnMut(&str) -> Result<String, String>,
        chain: &mut Vec<String>,
    ) -> Result<(), String> {
        let text = load(path)?;
        let root = match parse_jsonc(&text) {
            Ok(Value::Object(root)) => root,
            Ok(_) => return Err(format!("invalid theme file {path}: expected a JSON object")),
            Err(e) => return Err(format!("invalid theme file {path}: {e}")),
        };

        // Un `include` vacío o que no es texto se ignora.
        let include = root
            .get("include")
            .and_then(Value::as_str)
            .filter(|include| !include.is_empty());
        if let Some(include) = include {
            let target = resolve_package_path(parent_dir(path), include)
                .ok_or_else(|| format!("invalid theme include path: {include}"))?;
            if chain.contains(&target) {
                return Err("theme include cycle".to_string());
            }
            // El archivo incluido quedaría a profundidad `chain.len()`.
            if chain.len() > MAX_INCLUDE_DEPTH {
                return Err("theme include depth exceeded".to_string());
            }
            chain.push(target.clone());
            self.merge_file(&target, load, chain)?;
            chain.pop();
        }

        self.apply(&root);
        Ok(())
    }

    /// Aplica los datos de un archivo sobre lo ya leído (lo heredado).
    fn apply(&mut self, root: &Map<String, Value>) {
        let name = root.get("name").and_then(Value::as_str).filter(|name| !name.is_empty());
        if let Some(name) = name {
            self.name = Some(name.to_string());
        }
        if let Some(kind) = root.get("type").and_then(Value::as_str).and_then(kind_from_type) {
            self.kind = Some(kind);
        }
        if let Some(colors) = root.get("colors").and_then(Value::as_object) {
            for (key, value) in colors {
                if let Some(color) = value.as_str().and_then(parse_hex_color) {
                    self.colors.insert(key.clone(), color);
                }
            }
        }
        // Un `tokenColors` de texto apunta a un `.tmTheme`, que no se lee.
        if let Some(rules) = root.get("tokenColors").and_then(Value::as_array) {
            for rule in rules.iter().filter_map(Value::as_object) {
                let foreground = rule
                    .get("settings")
                    .and_then(|settings| settings.get("foreground"))
                    .and_then(Value::as_str)
                    .and_then(parse_hex_color);
                let scopes = selectors(rule.get("scope"));
                if !scopes.is_empty() {
                    self.token_colors.push(TokenColorRule { scopes, foreground });
                } else if foreground.is_some() {
                    self.default_foreground = foreground;
                }
            }
        }
    }
}

/// Lee un color `#rgb`, `#rgba`, `#rrggbb` o `#rrggbbaa`, en mayúsculas o
/// minúsculas. Cualquier otra cosa devuelve `None`.
pub fn parse_hex_color(s: &str) -> Option<Rgba> {
    let hex = s.strip_prefix('#')?;
    if !matches!(hex.len(), 3 | 4 | 6 | 8) {
        return None;
    }
    let digits = hex.bytes().map(hex_digit).collect::<Option<Vec<u8>>>()?;
    let byte = |high: u8, low: u8| (high << 4) | low;
    match digits[..] {
        [r, g, b] => Some([byte(r, r), byte(g, g), byte(b, b), 0xff]),
        [r, g, b, a] => Some([byte(r, r), byte(g, g), byte(b, b), byte(a, a)]),
        [r1, r2, g1, g2, b1, b2] => Some([byte(r1, r2), byte(g1, g2), byte(b1, b2), 0xff]),
        [r1, r2, g1, g2, b1, b2, a1, a2] => {
            Some([byte(r1, r2), byte(g1, g2), byte(b1, b2), byte(a1, a2)])
        }
        _ => None,
    }
}

/// Quita de un texto JSONC los comentarios `//` y `/* */` que están fuera
/// de las cadenas y las comas finales antes de `}` o `]`. Las cadenas quedan
/// idénticas, escapes incluidos.
///
/// Un comentario de línea se quita hasta el salto de línea, que se conserva.
/// Uno de bloque se cambia por un espacio para no unir los tokens que separa.
pub fn strip_jsonc(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push(c);
                while let Some(in_string) = chars.next() {
                    out.push(in_string);
                    if in_string == '\\' {
                        // El carácter escapado se copia sin interpretarlo.
                        if let Some(escaped) = chars.next() {
                            out.push(escaped);
                        }
                    } else if in_string == '"' {
                        break;
                    }
                }
            }
            '/' if chars.peek() == Some(&'/') => {
                while chars.next_if(|&next| next != '\n' && next != '\r').is_some() {}
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut previous = '\0';
                for next in chars.by_ref() {
                    if previous == '*' && next == '/' {
                        break;
                    }
                    previous = next;
                }
                out.push(' ');
            }
            '}' | ']' => {
                remove_trailing_comma(&mut out);
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Tipo de tema según el `uiTheme` de la contribución: `vs` es claro,
/// `hc-black` y `hc-light` son de alto contraste, y el resto (`vs-dark`
/// incluido) es oscuro.
pub fn kind_from_ui_theme(ui_theme: &str) -> ThemeKind {
    match ui_theme {
        "vs" => ThemeKind::Light,
        "hc-black" => ThemeKind::HighContrastDark,
        "hc-light" => ThemeKind::HighContrastLight,
        _ => ThemeKind::Dark,
    }
}

/// Lee un texto JSONC: quita una marca BOM inicial, los comentarios y las
/// comas finales con [`strip_jsonc`] y lo pasa a `serde_json`. Es la única
/// lectura de JSONC del núcleo: el manifiesto del paquete también la usa.
pub(crate) fn parse_jsonc(text: &str) -> Result<Value, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    serde_json::from_str(&strip_jsonc(text)).map_err(|e| e.to_string())
}

/// Quita la coma de `out` si es lo último antes del espacio en blanco final.
fn remove_trailing_comma(out: &mut String) {
    let content_len = out.trim_end_matches([' ', '\t', '\n', '\r']).len();
    if out[..content_len].ends_with(',') {
        out.remove(content_len - 1);
    }
}

/// Valor de un dígito hexadecimal ASCII, o `None`.
fn hex_digit(byte: u8) -> Option<u8> {
    char::from(byte).to_digit(16).map(|digit| digit as u8)
}

/// Tipo de tema del campo `type`: `dark`, `light`, `hc`/`hcDark` o `hcLight`.
fn kind_from_type(value: &str) -> Option<ThemeKind> {
    match value {
        "dark" => Some(ThemeKind::Dark),
        "light" => Some(ThemeKind::Light),
        "hc" | "hcDark" => Some(ThemeKind::HighContrastDark),
        "hcLight" => Some(ThemeKind::HighContrastLight),
        _ => None,
    }
}

/// Selectores de un `scope`: un texto separado por comas o una lista de
/// textos. Se quitan los espacios de los extremos y los selectores vacíos.
fn selectors(scope: Option<&Value>) -> Vec<String> {
    let raw: Vec<&str> = match scope {
        Some(Value::String(list)) => list.split(',').collect(),
        Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).collect(),
        _ => Vec::new(),
    };
    raw.into_iter()
        .map(str::trim)
        .filter(|selector| !selector.is_empty())
        .map(str::to_string)
        .collect()
}

/// Puntaje de `selector` para `scope`: los segmentos separados por puntos de
/// su último segmento separado por espacios, o `None` si no cubre `scope` o
/// si usa exclusiones, `|` o `(`, que no se interpretan.
fn selector_score(selector: &str, scope: &str) -> Option<usize> {
    if selector.contains(['|', '('])
        || selector.split_whitespace().any(|part| part.starts_with('-'))
    {
        return None;
    }
    let last = selector.split_whitespace().next_back()?;
    let covers = scope == last || scope.strip_prefix(last).is_some_and(|rest| rest.starts_with('.'));
    covers.then(|| last.split('.').count())
}

/// Carpeta de `path` (lo que está antes de la última `/` o `\`), o `""`.
fn parent_dir(path: &str) -> &str {
    path.rfind(['/', '\\']).map_or("", |end| &path[..end])
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// Cargador en memoria: devuelve el texto de cada ruta o un error si no
    /// existe, como haría el lector del paquete.
    fn loader(files: &[(&str, &str)]) -> impl FnMut(&str) -> Result<String, String> {
        let files: HashMap<String, String> = files
            .iter()
            .map(|(path, text)| (path.to_string(), text.to_string()))
            .collect();
        move |path: &str| {
            files
                .get(path)
                .cloned()
                .ok_or_else(|| format!("missing entry: {path}"))
        }
    }

    fn parse_theme(entry: &str, files: &[(&str, &str)]) -> Result<VsCodeTheme, String> {
        VsCodeTheme::parse(entry, &mut loader(files))
    }

    fn theme_from(text: &str) -> VsCodeTheme {
        parse_theme("t.json", &[("t.json", text)]).expect("theme should parse")
    }

    fn theme_with_rules(rules: &str) -> VsCodeTheme {
        theme_from(&format!(r#"{{"tokenColors": {rules}}}"#))
    }

    /// Cadena de `include`: `x/t0.json` incluye `x/t1.json`, que incluye
    /// `x/t2.json`... hasta `x/t{n}.json`, que no incluye nada.
    fn include_chain(n: usize) -> Vec<(String, String)> {
        (0..=n)
            .map(|i| {
                let text = if i < n {
                    format!(r#"{{"include": "./t{}.json"}}"#, i + 1)
                } else {
                    r#"{"name": "last"}"#.to_string()
                };
                (format!("x/t{i}.json"), text)
            })
            .collect()
    }

    fn as_refs(files: &[(String, String)]) -> Vec<(&str, &str)> {
        files
            .iter()
            .map(|(path, text)| (path.as_str(), text.as_str()))
            .collect()
    }

    // --- strip_jsonc ---

    #[test]
    fn strip_jsonc_removes_comments_and_trailing_commas() {
        let input = "{\n  // line comment\n  \"a\": 1, /* block\n comment */ \"b\": [1, 2,],\n  \"c\": {\"d\": true, /* x */},\n}";
        let out = strip_jsonc(input);
        assert!(!out.contains("comment"), "comments must be removed: {out}");
        let value: Value = serde_json::from_str(&out).expect("stripped text should be JSON");
        assert_eq!(value, json!({"a": 1, "b": [1, 2], "c": {"d": true}}));
        // Un comentario de línea se quita hasta el salto de línea, que queda.
        assert_eq!(strip_jsonc("[1, // c\n2,]"), "[1, \n2]");
        // Un comentario de bloque se cambia por un espacio: no une tokens.
        assert_eq!(strip_jsonc("[1,/* c */2]"), "[1, 2]");
    }

    #[test]
    fn strip_jsonc_keeps_strings_byte_for_byte() {
        let literals = [
            r#""http://example.com//a""#,
            r#""/* not a comment */""#,
            r#""say \"// hi\" /* x */""#,
            r#""ends with a backslash \\""#,
            r#""comma before bracket ,]""#,
            r#""é é \n""#,
        ];
        let input = format!("[{}] // trailing comment", literals.join(", "));
        let out = strip_jsonc(&input);
        assert_eq!(out, format!("[{}] ", literals.join(", ")));
        assert!(serde_json::from_str::<Value>(&out).is_ok(), "{out}");
    }

    // --- parse_hex_color ---

    #[test]
    fn parse_hex_color_accepts_the_four_lengths() {
        assert_eq!(parse_hex_color("#abc"), Some([0xaa, 0xbb, 0xcc, 0xff]));
        assert_eq!(parse_hex_color("#abcd"), Some([0xaa, 0xbb, 0xcc, 0xdd]));
        assert_eq!(parse_hex_color("#102030"), Some([0x10, 0x20, 0x30, 0xff]));
        assert_eq!(parse_hex_color("#10203040"), Some([0x10, 0x20, 0x30, 0x40]));
    }

    #[test]
    fn parse_hex_color_ignores_case() {
        assert_eq!(parse_hex_color("#ABCDEF"), Some([0xab, 0xcd, 0xef, 0xff]));
        assert_eq!(parse_hex_color("#aBcDeF80"), Some([0xab, 0xcd, 0xef, 0x80]));
        assert_eq!(parse_hex_color("#FfF"), Some([0xff, 0xff, 0xff, 0xff]));
    }

    #[test]
    fn parse_hex_color_rejects_anything_else() {
        for input in [
            "", "#", "abc", "#ab", "#abcde", "#abcdefa", "#abcdef012", "#ggg", "#12345g",
            " #abc", "#abc ", "red", "rgb(1, 2, 3)", "#ééé", "##abc",
        ] {
            assert_eq!(parse_hex_color(input), None, "{input:?}");
        }
    }

    // --- kind_from_ui_theme / ThemeKind ---

    #[test]
    fn kind_from_ui_theme_maps_every_value() {
        assert_eq!(kind_from_ui_theme("vs"), ThemeKind::Light);
        assert_eq!(kind_from_ui_theme("vs-dark"), ThemeKind::Dark);
        assert_eq!(kind_from_ui_theme("hc-black"), ThemeKind::HighContrastDark);
        assert_eq!(kind_from_ui_theme("hc-light"), ThemeKind::HighContrastLight);
        assert_eq!(kind_from_ui_theme("solarized"), ThemeKind::Dark);
        assert_eq!(kind_from_ui_theme(""), ThemeKind::Dark);
    }

    #[test]
    fn theme_kind_is_light_only_for_light_kinds() {
        assert!(ThemeKind::Light.is_light());
        assert!(ThemeKind::HighContrastLight.is_light());
        assert!(!ThemeKind::Dark.is_light());
        assert!(!ThemeKind::HighContrastDark.is_light());
    }

    // --- parse: type y colors ---

    #[test]
    fn parse_maps_every_type_value() {
        let cases = [
            (r#""dark""#, Some(ThemeKind::Dark)),
            (r#""light""#, Some(ThemeKind::Light)),
            (r#""hc""#, Some(ThemeKind::HighContrastDark)),
            (r#""hcDark""#, Some(ThemeKind::HighContrastDark)),
            (r#""hcLight""#, Some(ThemeKind::HighContrastLight)),
            (r#""sepia""#, None),
            ("3", None),
            ("null", None),
        ];
        for (value, expected) in cases {
            let theme = theme_from(&format!(r#"{{"type": {value}}}"#));
            assert_eq!(theme.kind, expected, "type {value}");
        }
        assert_eq!(theme_from("{}").kind, None);
    }

    #[test]
    fn parse_colors_skips_invalid_and_null_values() {
        let theme = theme_from(
            r##"{
                "colors": {
                    "editor.background": "#1e1e1e",
                    "editor.foreground": "#D4D4D480",
                    "bad.hex": "#12",
                    "bad.word": "red",
                    "null.value": null,
                    "number.value": 42,
                }
            }"##,
        );
        assert_eq!(theme.colors.len(), 2);
        assert_eq!(theme.color("editor.background"), Some([0x1e, 0x1e, 0x1e, 0xff]));
        assert_eq!(theme.color("editor.foreground"), Some([0xd4, 0xd4, 0xd4, 0x80]));
        assert_eq!(theme.color("bad.hex"), None);
        assert_eq!(theme.color("null.value"), None);
    }

    #[test]
    fn first_color_returns_the_first_key_present() {
        let theme = theme_from(r##"{"colors": {"b": "#000002", "c": "#000003"}}"##);
        assert_eq!(theme.first_color(&["a", "b", "c"]), Some([0, 0, 2, 255]));
        assert_eq!(theme.first_color(&["c", "b"]), Some([0, 0, 3, 255]));
        assert_eq!(theme.first_color(&["a", "z"]), None);
        assert_eq!(theme.first_color(&[]), None);
    }

    // --- parse: tokenColors ---

    #[test]
    fn token_colors_scope_string_is_split_on_commas() {
        let theme = theme_with_rules(
            r##"[{"scope": "comment, string.quoted , source.rust keyword,", "settings": {"foreground": "#010203"}}]"##,
        );
        assert_eq!(
            theme.token_colors,
            vec![TokenColorRule {
                scopes: vec![
                    "comment".to_string(),
                    "string.quoted".to_string(),
                    "source.rust keyword".to_string(),
                ],
                foreground: Some([1, 2, 3, 255]),
            }]
        );
    }

    #[test]
    fn token_colors_scope_array_keeps_each_string() {
        let theme = theme_with_rules(
            r##"[{"scope": ["keyword", " storage.type ", 7, ""], "settings": {"fontStyle": "bold"}}]"##,
        );
        assert_eq!(
            theme.token_colors,
            vec![TokenColorRule {
                scopes: vec!["keyword".to_string(), "storage.type".to_string()],
                foreground: None,
            }]
        );
    }

    #[test]
    fn rule_without_scope_sets_default_foreground() {
        let theme = theme_with_rules(
            r##"[
                {"settings": {"foreground": "#111111"}},
                {"scope": "comment", "settings": {"foreground": "#222222"}},
                {"settings": {"foreground": "#333333"}},
                {"settings": {"fontStyle": "italic"}},
                "not a rule"
            ]"##,
        );
        // La última regla sin `scope` que trae color gana.
        assert_eq!(theme.default_foreground, Some([0x33, 0x33, 0x33, 0xff]));
        assert_eq!(theme.token_colors.len(), 1);
        assert_eq!(theme.token_colors[0].scopes, ["comment"]);
        // Un `scope` vacío no nombra ningún selector: cuenta como sin `scope`.
        let empty = theme_with_rules(r##"[{"scope": "", "settings": {"foreground": "#444444"}}]"##);
        assert_eq!(empty.default_foreground, Some([0x44, 0x44, 0x44, 0xff]));
        assert!(empty.token_colors.is_empty());
    }

    #[test]
    fn token_colors_as_a_string_gives_no_rules() {
        // El cargador no tiene `syntax.tmTheme`: si se intentara leer, fallaría.
        let theme = parse_theme(
            "extension/themes/t.json",
            &[("extension/themes/t.json", r#"{"tokenColors": "./syntax.tmTheme"}"#)],
        )
        .expect("theme should parse");
        assert!(theme.token_colors.is_empty());
        assert_eq!(theme.default_foreground, None);
    }

    // --- parse: include ---

    #[test]
    fn include_is_merged_under_the_current_file() {
        let base = r##"{
            // tema base
            "name": "Base",
            "type": "light",
            "colors": {"editor.background": "#111111", "editor.foreground": "#222222", "kept": "#555555"},
            "tokenColors": [
                {"settings": {"foreground": "#0000aa"}},
                {"scope": "comment", "settings": {"foreground": "#0000bb"}},
            ],
        }"##;
        let child = r##"{
            "include": "./base.json",
            "name": "Child",
            "type": "dark",
            "colors": {"editor.foreground": "#333333", "editor.lineHighlightBackground": "#444444", "kept": null},
            "tokenColors": [{"scope": "string", "settings": {"foreground": "#0000cc"}}],
        }"##;
        let theme = parse_theme(
            "extension/themes/child.json",
            &[
                ("extension/themes/child.json", child),
                ("extension/themes/base.json", base),
            ],
        )
        .expect("theme should parse");
        assert_eq!(theme.name.as_deref(), Some("Child"));
        assert_eq!(theme.kind, Some(ThemeKind::Dark));
        assert_eq!(theme.color("editor.background"), Some([0x11, 0x11, 0x11, 0xff]));
        assert_eq!(theme.color("editor.foreground"), Some([0x33, 0x33, 0x33, 0xff]));
        assert_eq!(theme.color("editor.lineHighlightBackground"), Some([0x44, 0x44, 0x44, 0xff]));
        // Un valor nulo del archivo actual no borra el color heredado.
        assert_eq!(theme.color("kept"), Some([0x55, 0x55, 0x55, 0xff]));
        let scopes: Vec<&str> = theme.token_colors.iter().map(|r| r.scopes[0].as_str()).collect();
        assert_eq!(scopes, ["comment", "string"]);
        assert_eq!(theme.default_foreground, Some([0, 0, 0xaa, 0xff]));
    }

    #[test]
    fn include_keeps_name_and_type_when_the_current_file_has_none() {
        let theme = parse_theme(
            "extension/themes/child.json",
            &[
                ("extension/themes/child.json", r#"{"include": "base.json", "type": "sepia"}"#),
                ("extension/themes/base.json", r#"{"name": "Base", "type": "hcLight"}"#),
            ],
        )
        .expect("theme should parse");
        assert_eq!(theme.name.as_deref(), Some("Base"));
        assert_eq!(theme.kind, Some(ThemeKind::HighContrastLight));
    }

    #[test]
    fn include_is_resolved_from_the_directory_of_its_file() {
        // `main.json` incluye `../shared/mid.json`, y ese incluye `./base.json`,
        // que se busca junto a `mid.json`, no junto a `main.json`.
        let theme = parse_theme(
            "extension/themes/dark/main.json",
            &[
                ("extension/themes/dark/main.json", r#"{"include": "..\\shared//mid.json"}"#),
                ("extension/themes/shared/mid.json", r#"{"include": "./base.json"}"#),
                ("extension/themes/shared/base.json", r#"{"name": "Shared"}"#),
            ],
        )
        .expect("theme should parse");
        assert_eq!(theme.name.as_deref(), Some("Shared"));

        let escaping = parse_theme(
            "extension/themes/t.json",
            &[
                ("extension/themes/t.json", r#"{"include": "../../outside.json"}"#),
                ("outside.json", "{}"),
            ],
        );
        assert!(escaping.is_err(), "{escaping:?}");
    }

    #[test]
    fn include_depth_above_five_is_an_error() {
        let five = include_chain(5);
        let theme = parse_theme("x/t0.json", &as_refs(&five)).expect("five includes are allowed");
        assert_eq!(theme.name.as_deref(), Some("last"));

        let six = include_chain(6);
        assert_eq!(
            parse_theme("x/t0.json", &as_refs(&six)),
            Err("theme include depth exceeded".to_string())
        );
    }

    #[test]
    fn include_cycle_is_an_error() {
        let files = [
            ("extension/themes/a.json", r#"{"include": "./b.json"}"#),
            ("extension/themes/b.json", r#"{"include": "./a.json"}"#),
        ];
        assert_eq!(
            parse_theme("extension/themes/a.json", &files),
            Err("theme include cycle".to_string())
        );
        let self_include = [("a.json", r#"{"include": "a.json"}"#)];
        assert_eq!(
            parse_theme("a.json", &self_include),
            Err("theme include cycle".to_string())
        );
    }

    #[test]
    fn parse_rejects_unreadable_or_malformed_files() {
        // El error del cargador llega tal cual.
        assert_eq!(
            parse_theme("missing.json", &[]),
            Err("missing entry: missing.json".to_string())
        );
        assert!(parse_theme("t.json", &[("t.json", "{ not json")]).is_err());
        assert!(parse_theme("t.json", &[("t.json", "[1, 2]")]).is_err());
        assert!(parse_theme("t.json", &[("t.json", r#"{"include": "./gone.json"}"#)]).is_err());
    }

    #[test]
    fn parse_never_panics_on_truncated_input() {
        let text = r##"{"name": "T", "type": "dark", /* c */ "colors": {"a": "#fff", "b": "\"x\\"},
            "tokenColors": [{"scope": ["a", "b c"], "settings": {"foreground": "#010203"}}], // x
        }"##;
        for end in (0..=text.len()).filter(|&i| text.is_char_boundary(i)) {
            let _ = parse_theme("t.json", &[("t.json", &text[..end])]);
            let _ = strip_jsonc(&text[..end]);
        }
    }

    // --- token_foreground ---

    #[test]
    fn token_foreground_most_specific_selector_wins() {
        let theme = theme_with_rules(
            r##"[
                {"scope": "keyword.control.flow", "settings": {"foreground": "#000003"}},
                {"scope": "keyword.control", "settings": {"foreground": "#000002"}},
                {"scope": "keyword", "settings": {"foreground": "#000001"}}
            ]"##,
        );
        assert_eq!(theme.token_foreground("keyword.control.flow.rust"), Some([0, 0, 3, 255]));
        assert_eq!(theme.token_foreground("keyword.control.rust"), Some([0, 0, 2, 255]));
        assert_eq!(theme.token_foreground("keyword.control"), Some([0, 0, 2, 255]));
        assert_eq!(theme.token_foreground("keyword.operator"), Some([0, 0, 1, 255]));
        // El prefijo debe terminar en un punto: `keyword` no cubre `keywords`.
        assert_eq!(theme.token_foreground("keywords"), None);
        assert_eq!(theme.token_foreground("comment"), None);
    }

    #[test]
    fn token_foreground_tie_is_won_by_the_later_rule() {
        let theme = theme_with_rules(
            r##"[
                {"scope": "string", "settings": {"foreground": "#000001"}},
                {"scope": ["comment", "string"], "settings": {"foreground": "#000002"}},
                {"scope": "string.quoted", "settings": {"foreground": "#000003"}},
                {"scope": "string", "settings": {"fontStyle": "italic"}}
            ]"##,
        );
        // La última regla no trae color: no cuenta.
        assert_eq!(theme.token_foreground("string"), Some([0, 0, 2, 255]));
        assert_eq!(theme.token_foreground("string.quoted.double"), Some([0, 0, 3, 255]));
    }

    #[test]
    fn token_foreground_descendant_selector_uses_its_last_segment() {
        let theme = theme_with_rules(
            r##"[
                {"scope": "source.rust keyword.control", "settings": {"foreground": "#000001"}},
                {"scope": "keyword", "settings": {"foreground": "#000002"}}
            ]"##,
        );
        // `keyword.control` (dos segmentos) gana a `keyword` aunque venga antes.
        assert_eq!(theme.token_foreground("keyword.control"), Some([0, 0, 1, 255]));
        assert_eq!(theme.token_foreground("source.rust"), None);
    }

    #[test]
    fn token_foreground_skips_exclusion_selectors() {
        let theme = theme_with_rules(
            r##"[
                {"scope": "string", "settings": {"foreground": "#000001"}},
                {"scope": ["string -string.regexp", "string - comment", "string | comment", "string (comment)", "(string)"], "settings": {"foreground": "#000002"}},
                {"scope": "markup.inserted.git-diff", "settings": {"foreground": "#000003"}}
            ]"##,
        );
        assert_eq!(theme.token_foreground("string"), Some([0, 0, 1, 255]));
        assert_eq!(theme.token_foreground("string.regexp"), Some([0, 0, 1, 255]));
        assert_eq!(theme.token_foreground("comment"), None);
        // Un `-` dentro de un nombre no es una exclusión.
        assert_eq!(theme.token_foreground("markup.inserted.git-diff"), Some([0, 0, 3, 255]));
    }
}
