use eframe::egui;

/// S5 (Etapa 2): Modos de tema visual soportados.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ThemeMode {
    /// Carapace (v0.3): tinta azul verdosa con acento ámbar. Es el tema de
    /// las instalaciones nuevas; un tema ya guardado se respeta.
    #[default]
    Tidepool,
    Dark,
    Monokai,
    Dracula,
    OneDark,
    /// Tema de color de una extensión instalada. El valor es el hash FNV-1a
    /// de su clave (`"<publisher>.<name>/<label>"`, ver
    /// `extension_themes::key_hash`): estable entre arranques y distinto
    /// por tema, así la caché de líneas no reusa colores de otro tema. La
    /// paleta real la resuelve la app (`EditorApp::base_theme`).
    Extension(u64),
}

impl ThemeMode {
    pub const ALL: [ThemeMode; 5] = [
        ThemeMode::Tidepool,
        ThemeMode::Dark,
        ThemeMode::Monokai,
        ThemeMode::Dracula,
        ThemeMode::OneDark,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            ThemeMode::Tidepool => "Tidepool",
            ThemeMode::Dark => "Dark",
            ThemeMode::Monokai => "Monokai",
            ThemeMode::Dracula => "Dracula",
            ThemeMode::OneDark => "One Dark",
            ThemeMode::Extension(_) => "Extension theme",
        }
    }

    pub fn to_storage_str(self) -> &'static str {
        match self {
            ThemeMode::Tidepool => "tidepool",
            ThemeMode::Dark => "dark",
            ThemeMode::Monokai => "monokai",
            ThemeMode::Dracula => "dracula",
            ThemeMode::OneDark => "onedark",
            // `editor_theme` siempre guarda un tema propio; el de la
            // extensión va en su propia clave (`editor_extension_theme`).
            ThemeMode::Extension(_) => ThemeMode::default().to_storage_str(),
        }
    }

    pub fn from_storage_str(s: &str) -> Self {
        match s.to_lowercase().as_str() {
            "tidepool" => ThemeMode::Tidepool,
            "monokai" => ThemeMode::Monokai,
            "dracula" => ThemeMode::Dracula,
            "onedark" | "one_dark" | "one-dark" => ThemeMode::OneDark,
            _ => ThemeMode::Dark,
        }
    }

    pub fn theme(&self) -> Theme {
        match self {
            // Carapace (v0.3): placas sobre un sustrato de tinta azul
            // verdosa, acento ámbar de caparazón. Paleta profunda y
            // saturada: cada capa se separa de la siguiente por su tono,
            // sin depender de bordes finos. Contrastes medidos en el
            // Log de odd/tasks/gui-redesign-carapace.md y fijados en tests.
            ThemeMode::Tidepool => Theme {
                mode: ThemeMode::Tidepool,
                substrate: egui::Color32::from_rgb(0x04, 0x13, 0x1A),
                bg: egui::Color32::from_rgb(0x09, 0x21, 0x2B),
                surface_bg: egui::Color32::from_rgb(0x0D, 0x2B, 0x37),
                elevated_bg: egui::Color32::from_rgb(0x15, 0x3C, 0x4C),
                border_subtle: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 16),
                border_focus: egui::Color32::from_rgb(0xFF, 0xB5, 0x3D),
                badge_bg: egui::Color32::from_rgba_unmultiplied(0x9C, 0xC2, 0xC3, 30),
                text: egui::Color32::from_rgb(0xEE, 0xF8, 0xF6),
                text_muted: egui::Color32::from_rgb(0x9C, 0xC2, 0xC3),
                seam_text: egui::Color32::from_rgb(0x88, 0xB0, 0xB5),
                accent: egui::Color32::from_rgb(0xFF, 0xB5, 0x3D),
                on_accent: egui::Color32::from_rgb(0x04, 0x13, 0x1A),
                gutter_bg: egui::Color32::from_rgb(0x09, 0x21, 0x2B),
                gutter_text: egui::Color32::from_rgb(0x7A, 0xA2, 0xA6),
                selection: egui::Color32::from_rgb(0x1F, 0x5A, 0x70),
                active_line: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 9),
                caret: egui::Color32::from_rgb(0xFF, 0xB5, 0x3D),
                title_bar_bg: egui::Color32::from_rgb(0x0D, 0x2B, 0x37),
                syntax_keyword: egui::Color32::from_rgb(0xFF, 0xB5, 0x3D),
                syntax_type: egui::Color32::from_rgb(0x55, 0xDD, 0xF2),
                syntax_string: egui::Color32::from_rgb(0xB6, 0xEE, 0x70),
                syntax_comment: egui::Color32::from_rgb(0x6E, 0x97, 0x9C),
                syntax_number: egui::Color32::from_rgb(0xFF, 0x8C, 0x68),
                danger: egui::Color32::from_rgb(0xFF, 0x61, 0x61),
                warning: egui::Color32::from_rgb(0xFF, 0xB5, 0x3D),
                info: egui::Color32::from_rgb(0x4F, 0xC3, 0xFF),
                success: egui::Color32::from_rgb(0x4A, 0xDB, 0x8E),
                ..SEMANTIC_BASE
            },
            // UI-1 (v0.2.19): "Graphite Modern" — jerarquía de
            // elevación en 3 niveles (canvas → superficie → elevado),
            // bordes sutiles de separación y acento cangrejo.
            ThemeMode::Dark => Theme {
                mode: ThemeMode::Dark,
                bg: egui::Color32::from_rgb(14, 17, 23),
                surface_bg: egui::Color32::from_rgb(22, 27, 34),
                elevated_bg: egui::Color32::from_rgb(31, 36, 44),
                border_subtle: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                border_focus: egui::Color32::from_rgb(222, 100, 50),
                badge_bg: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                text: egui::Color32::from_rgb(230, 237, 243),
                text_muted: egui::Color32::from_rgb(139, 148, 158),
                accent: egui::Color32::from_rgb(222, 100, 50),
                gutter_bg: egui::Color32::from_rgb(22, 27, 34),
                gutter_text: egui::Color32::from_rgb(139, 148, 158),
                selection: egui::Color32::from_rgb(60, 90, 150),
                active_line: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 6),
                caret: egui::Color32::WHITE,
                title_bar_bg: egui::Color32::from_rgb(22, 27, 34),
                syntax_keyword: egui::Color32::from_rgb(197, 134, 192),
                syntax_type: egui::Color32::from_rgb(78, 201, 176),
                syntax_string: egui::Color32::from_rgb(206, 145, 120),
                syntax_comment: egui::Color32::from_rgb(106, 153, 85),
                syntax_number: egui::Color32::from_rgb(181, 206, 168),
                substrate: egui::Color32::from_rgb(16, 20, 25),
                seam_text: egui::Color32::from_rgb(139, 148, 158),
                danger: egui::Color32::from_rgb(248, 81, 73),
                warning: egui::Color32::from_rgb(210, 153, 34),
                info: egui::Color32::from_rgb(88, 166, 255),
                success: egui::Color32::from_rgb(63, 185, 80),
                ..SEMANTIC_BASE
            },
            ThemeMode::Monokai => Theme {
                mode: ThemeMode::Monokai,
                bg: egui::Color32::from_rgb(39, 40, 34),
                surface_bg: egui::Color32::from_rgb(33, 34, 28),
                elevated_bg: egui::Color32::from_rgb(44, 45, 38),
                border_subtle: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                border_focus: egui::Color32::from_rgb(249, 38, 114),
                badge_bg: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                text: egui::Color32::from_rgb(248, 248, 242),
                // S2 (v0.2.81): 4.57:1 sobre elevated_bg (antes 2.83).
                text_muted: egui::Color32::from_rgb(154, 148, 124),
                accent: egui::Color32::from_rgb(249, 38, 114),
                gutter_bg: egui::Color32::from_rgb(28, 29, 23),
                gutter_text: egui::Color32::from_rgb(154, 148, 124),
                selection: egui::Color32::from_rgb(73, 72, 62),
                active_line: egui::Color32::from_rgb(62, 61, 50),
                caret: egui::Color32::from_rgb(248, 248, 240),
                title_bar_bg: egui::Color32::from_rgb(33, 34, 28),
                syntax_keyword: egui::Color32::from_rgb(249, 38, 114),
                syntax_type: egui::Color32::from_rgb(102, 217, 239),
                syntax_string: egui::Color32::from_rgb(230, 219, 116),
                syntax_comment: egui::Color32::from_rgb(154, 148, 124),
                syntax_number: egui::Color32::from_rgb(174, 129, 255),
                substrate: egui::Color32::from_rgb(25, 25, 21),
                seam_text: egui::Color32::from_rgb(154, 148, 124),
                danger: egui::Color32::from_rgb(249, 38, 114),
                warning: egui::Color32::from_rgb(253, 151, 31),
                info: egui::Color32::from_rgb(102, 217, 239),
                success: egui::Color32::from_rgb(166, 226, 46),
                ..SEMANTIC_BASE
            },
            ThemeMode::Dracula => Theme {
                mode: ThemeMode::Dracula,
                bg: egui::Color32::from_rgb(40, 42, 54),
                surface_bg: egui::Color32::from_rgb(33, 34, 44),
                elevated_bg: egui::Color32::from_rgb(50, 52, 66),
                border_subtle: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                border_focus: egui::Color32::from_rgb(255, 121, 198),
                badge_bg: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                text: egui::Color32::from_rgb(248, 248, 242),
                // S2 (v0.2.81): 4.60:1 sobre elevated_bg (antes 2.62).
                text_muted: egui::Color32::from_rgb(134, 156, 224),
                accent: egui::Color32::from_rgb(255, 121, 198),
                gutter_bg: egui::Color32::from_rgb(29, 30, 39),
                gutter_text: egui::Color32::from_rgb(134, 156, 224),
                selection: egui::Color32::from_rgb(68, 71, 90),
                active_line: egui::Color32::from_rgb(52, 55, 70),
                caret: egui::Color32::from_rgb(255, 121, 198),
                title_bar_bg: egui::Color32::from_rgb(33, 34, 44),
                syntax_keyword: egui::Color32::from_rgb(255, 121, 198),
                syntax_type: egui::Color32::from_rgb(139, 233, 253),
                syntax_string: egui::Color32::from_rgb(241, 250, 140),
                syntax_comment: egui::Color32::from_rgb(134, 156, 224),
                syntax_number: egui::Color32::from_rgb(189, 147, 249),
                substrate: egui::Color32::from_rgb(25, 25, 33),
                seam_text: egui::Color32::from_rgb(134, 156, 224),
                danger: egui::Color32::from_rgb(255, 85, 85),
                warning: egui::Color32::from_rgb(255, 184, 108),
                info: egui::Color32::from_rgb(139, 233, 253),
                success: egui::Color32::from_rgb(80, 250, 123),
                ..SEMANTIC_BASE
            },
            // Paleta auténtica de Atom One Dark (#282c34, #abb2bf).
            ThemeMode::OneDark => Theme {
                mode: ThemeMode::OneDark,
                bg: egui::Color32::from_rgb(40, 44, 52),                    // #282c34
                surface_bg: egui::Color32::from_rgb(33, 37, 43),           // #21252b
                elevated_bg: egui::Color32::from_rgb(47, 52, 64),          // #2f3440
                border_subtle: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18),
                border_focus: egui::Color32::from_rgb(97, 175, 239),       // #61afef
                badge_bg: egui::Color32::from_rgba_unmultiplied(255, 255, 255, 14),
                text: egui::Color32::from_rgb(171, 178, 191),              // #abb2bf
                // S2 (v0.2.81): 4.62:1 sobre elevated_bg (antes 2.06).
                text_muted: egui::Color32::from_rgb(147, 158, 179),        // #939eb3
                accent: egui::Color32::from_rgb(97, 175, 239),             // #61afef
                gutter_bg: egui::Color32::from_rgb(33, 37, 43),            // #21252b
                gutter_text: egui::Color32::from_rgb(147, 158, 179),       // #939eb3
                selection: egui::Color32::from_rgb(62, 68, 81),            // #3e4451
                active_line: egui::Color32::from_rgb(44, 49, 58),          // #2c313a
                caret: egui::Color32::from_rgb(82, 139, 255),              // #528bff
                title_bar_bg: egui::Color32::from_rgb(33, 37, 43),         // #21252b
                syntax_keyword: egui::Color32::from_rgb(198, 120, 221),    // #c678dd
                syntax_type: egui::Color32::from_rgb(229, 192, 123),       // #e5c07b
                syntax_string: egui::Color32::from_rgb(152, 195, 121),     // #98c379
                syntax_comment: egui::Color32::from_rgb(147, 158, 179),    // #939eb3
                syntax_number: egui::Color32::from_rgb(209, 154, 102),     // #d19a66
                substrate: egui::Color32::from_rgb(25, 28, 32),
                seam_text: egui::Color32::from_rgb(147, 158, 179),
                danger: egui::Color32::from_rgb(224, 108, 117),
                warning: egui::Color32::from_rgb(229, 192, 123),
                info: egui::Color32::from_rgb(97, 175, 239),
                success: egui::Color32::from_rgb(152, 195, 121),
                ..SEMANTIC_BASE
            },
            // Sin el catálogo de la app no hay paleta de extensión que
            // resolver: se usa el tema por defecto.
            ThemeMode::Extension(_) => ThemeMode::default().theme(),
        }
    }
}

/// S5 (Etapa 2) / UI-1 (v0.2.19): Paleta de colores concreta
/// para un tema, con jerarquía de elevación:
/// - `bg`: canvas (fondo del editor),
/// - `surface_bg`: paneles, barras y tabs (nivel 2),
/// - `elevated_bg`: modales flotantes, menús y dropdowns (nivel 3),
/// - `border_subtle`: separación de 1px entre superficies,
/// - `border_focus`: borde de inputs con foco y pestaña activa,
/// - `badge_bg`: chips de estado y hints de teclado.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    #[allow(dead_code)]
    pub mode: ThemeMode,
    /// Carapace: fondo de la ventana sobre el que flotan las placas; se ve
    /// en las costuras de 6 px y en las zonas de título, pestañas y estado.
    pub substrate: egui::Color32,
    /// Luz de borde (1 px arriba/izquierda) que da profundidad a las placas.
    pub edge_light: egui::Color32,
    /// Sombra de borde (1 px abajo/derecha) de las placas.
    pub edge_dark: egui::Color32,
    /// Texto e íconos sobre un relleno de acento.
    pub on_accent: egui::Color32,
    /// Texto de la barra de estado, dibujado sobre el sustrato.
    pub seam_text: egui::Color32,
    pub danger: egui::Color32,
    pub warning: egui::Color32,
    pub info: egui::Color32,
    pub success: egui::Color32,
    /// Opacidad de ventana aplicada (1.0 = opaca). Ver `with_opacity`.
    pub opacity: f32,
    /// Canvas del editor: la "placa" principal.
    pub bg: egui::Color32,
    // UI-1: tokens nuevos; cada `allow` que queda se retira al cablear su
    // token en la unidad consumidora (border_focus: foco de inputs, T-UI5).
    pub surface_bg: egui::Color32,
    pub elevated_bg: egui::Color32,
    pub border_subtle: egui::Color32,
    pub border_focus: egui::Color32,
    pub badge_bg: egui::Color32,
    pub text: egui::Color32,
    pub text_muted: egui::Color32,
    pub accent: egui::Color32,
    pub gutter_bg: egui::Color32,
    pub gutter_text: egui::Color32,
    pub selection: egui::Color32,
    pub active_line: egui::Color32,
    pub caret: egui::Color32,
    pub title_bar_bg: egui::Color32,
    pub syntax_keyword: egui::Color32,
    pub syntax_type: egui::Color32,
    pub syntax_string: egui::Color32,
    pub syntax_comment: egui::Color32,
    pub syntax_number: egui::Color32,
}

/// Carapace: valores compartidos que cada paleta puede sobreescribir. Solo
/// se usa como base del `..SEMANTIC_BASE` de las paletas concretas.
const SEMANTIC_BASE: Theme = Theme {
    mode: ThemeMode::Tidepool,
    substrate: egui::Color32::from_rgb(0, 0, 0),
    edge_light: egui::Color32::from_rgba_premultiplied(16, 16, 16, 16),
    edge_dark: egui::Color32::from_rgba_premultiplied(0, 0, 0, 60),
    on_accent: egui::Color32::from_rgb(12, 14, 18),
    seam_text: egui::Color32::from_rgb(139, 148, 158),
    danger: egui::Color32::from_rgb(248, 81, 73),
    warning: egui::Color32::from_rgb(210, 153, 34),
    info: egui::Color32::from_rgb(88, 166, 255),
    success: egui::Color32::from_rgb(63, 185, 80),
    opacity: 1.0,
    bg: egui::Color32::from_rgb(0, 0, 0),
    surface_bg: egui::Color32::from_rgb(0, 0, 0),
    elevated_bg: egui::Color32::from_rgb(0, 0, 0),
    border_subtle: egui::Color32::from_rgba_premultiplied(18, 18, 18, 18),
    border_focus: egui::Color32::from_rgb(0, 0, 0),
    badge_bg: egui::Color32::from_rgba_premultiplied(14, 14, 14, 14),
    text: egui::Color32::from_rgb(0, 0, 0),
    text_muted: egui::Color32::from_rgb(0, 0, 0),
    accent: egui::Color32::from_rgb(0, 0, 0),
    gutter_bg: egui::Color32::from_rgb(0, 0, 0),
    gutter_text: egui::Color32::from_rgb(0, 0, 0),
    selection: egui::Color32::from_rgb(0, 0, 0),
    active_line: egui::Color32::from_rgb(0, 0, 0),
    caret: egui::Color32::from_rgb(0, 0, 0),
    title_bar_bg: egui::Color32::from_rgb(0, 0, 0),
    syntax_keyword: egui::Color32::from_rgb(0, 0, 0),
    syntax_type: egui::Color32::from_rgb(0, 0, 0),
    syntax_string: egui::Color32::from_rgb(0, 0, 0),
    syntax_comment: egui::Color32::from_rgb(0, 0, 0),
    syntax_number: egui::Color32::from_rgb(0, 0, 0),
};

/// Carapace S4: rango y paso de la opacidad de ventana configurable.
pub const OPACITY_MIN: f32 = 0.55;
pub const OPACITY_MAX: f32 = 1.0;
pub const OPACITY_STEP: f32 = 0.05;
/// Piso de opacidad de la placa del editor: el código siempre se lee sobre
/// una placa casi sólida, haya lo que haya detrás de la ventana.
pub const PLATE_OPACITY_FLOOR: f32 = 0.88;
/// Piso de menús, popups y modales: su texto se lee sobre el editor.
pub const RAISED_OPACITY_FLOOR: f32 = 0.92;

/// Normaliza una opacidad al rango y paso de S4 (0.55–1.00, de 0.05 en 0.05).
/// Un valor no finito vuelve a 1.0.
pub fn clamp_opacity(value: f32) -> f32 {
    if !value.is_finite() {
        return OPACITY_MAX;
    }
    let stepped = (value / OPACITY_STEP).round() * OPACITY_STEP;
    stepped.clamp(OPACITY_MIN, OPACITY_MAX)
}

/// Carapace S3.3: escala de radios por jerarquía.
pub mod radius {
    pub const WINDOW: f32 = 12.0;
    pub const PLATE: f32 = 10.0;
    pub const MODAL: f32 = 12.0;
    pub const CONTROL: f32 = 6.0;
    pub const SELECTION: f32 = 3.0;
}

/// Carapace S3.3: costura entre placas y entre placas y el borde de ventana.
pub const SEAM: f32 = 6.0;

/// Ajusta un rectángulo (en puntos) a la grilla de píxeles físicos.
/// egui 0.27 no lo hace al teselar, así que un rectángulo que sale del
/// ancho de un texto queda en coordenadas fraccionarias y sus bordes se
/// ven difusos.
pub fn snap_rect_to_pixels(rect: egui::Rect, pixels_per_point: f32) -> egui::Rect {
    let snap = |v: f32| (v * pixels_per_point).round() / pixels_per_point;
    egui::Rect::from_min_max(
        egui::pos2(snap(rect.min.x), snap(rect.min.y)),
        egui::pos2(snap(rect.max.x), snap(rect.max.y)),
    )
}

/// Rectángulo para `rect_stroke`: ajustado a píxeles y achicado medio
/// trazo, para que el contorno (que egui centra en el borde) caiga entero
/// dentro de píxeles en vez de repartirse a medias entre dos.
pub fn crisp_stroke_rect(rect: egui::Rect, stroke_width: f32, pixels_per_point: f32) -> egui::Rect {
    snap_rect_to_pixels(rect, pixels_per_point).shrink(stroke_width * 0.5)
}

/// Punto para trazos finos (íconos vectoriales): si el trazo mide un
/// número impar de píxeles se centra en un píxel; si es par, cae sobre el
/// borde entre dos. Así las líneas rectas salen con un solo tono.
pub fn crisp_point(p: egui::Pos2, stroke_width: f32, pixels_per_point: f32) -> egui::Pos2 {
    let odd = (stroke_width * pixels_per_point).round() as i32 % 2 == 1;
    let snap = |v: f32| {
        let px = v * pixels_per_point;
        let px = if odd { px.floor() + 0.5 } else { px.round() };
        px / pixels_per_point
    };
    egui::pos2(snap(p.x), snap(p.y))
}

/// Carapace S3.2: escala tipográfica en px.
pub mod type_scale {
    pub const STATUS: f32 = 11.0;
    pub const SECONDARY: f32 = 12.5;
    pub const BODY: f32 = 13.5;
    pub const WORDMARK: f32 = 44.0;
}

impl Theme {
    /// Carapace S4: aplica la opacidad de ventana a los rellenos. El
    /// sustrato toma la opacidad tal cual; el cromo (paneles) la suaviza;
    /// la placa del editor nunca baja de `PLATE_OPACITY_FLOOR` y lo
    /// elevado de `RAISED_OPACITY_FLOOR`. Texto, íconos, caret y selección
    /// quedan opacos.
    pub fn with_opacity(mut self, opacity: f32) -> Theme {
        let opacity = clamp_opacity(opacity);
        if opacity >= OPACITY_MAX {
            return self;
        }
        let chrome = opacity + (1.0 - opacity) * 0.35;
        let plate = opacity.max(PLATE_OPACITY_FLOOR);
        let raised = chrome.max(RAISED_OPACITY_FLOOR);
        self.opacity = opacity;
        self.substrate = self.substrate.gamma_multiply(opacity);
        self.surface_bg = self.surface_bg.gamma_multiply(chrome);
        self.title_bar_bg = self.title_bar_bg.gamma_multiply(chrome);
        self.elevated_bg = self.elevated_bg.gamma_multiply(raised);
        self.bg = self.bg.gamma_multiply(plate);
        self.gutter_bg = self.gutter_bg.gamma_multiply(plate);
        self
    }

    /// Relleno de los campos de texto: el panel a mitad de luz, un pozo
    /// que se distingue sin contorno. Respeta la opacidad del cromo.
    pub fn well(&self) -> egui::Color32 {
        lerp_color(self.surface_bg, egui::Color32::from_black_alpha(self.surface_bg.a()), 0.5)
    }

    /// Fondo claro (luminancia relativa ≥ 0.4): los temas claros de
    /// extensiones se pintan con los visuals claros de egui.
    pub fn is_light(&self) -> bool {
        relative_luminance(self.bg) >= 0.4
    }

    /// Carapace S5.9: velo de los modales, el sustrato al 59 % (alfa 150).
    pub fn backdrop(&self) -> egui::Color32 {
        let [r, g, b, _] = self.substrate.to_srgba_unmultiplied();
        egui::Color32::from_rgba_unmultiplied(r, g, b, 150)
    }

    /// Marco de una placa (sidebar, dock, rail): relleno, radio de placa,
    /// luz de borde y la costura como margen exterior en los lados pedidos.
    pub fn plate_frame(&self, fill: egui::Color32, outer: egui::Margin) -> egui::Frame {
        egui::Frame::none()
            .fill(fill)
            .rounding(egui::Rounding::same(radius::PLATE))
            .stroke(egui::Stroke::new(1.0_f32, self.edge_light))
            .outer_margin(outer)
    }
}

/// UI-3 (v0.2.21): marco de las tarjetas flotantes (Quick Open, Code Actions
/// y Rename). Sin barra de título: fondo de elevación, borde sutil, esquinas
/// de 10 px y sombra de elevación con el desfase de la UI-1.
pub fn modal_card_frame(theme: &Theme) -> egui::Frame {
    egui::Frame::none()
        .fill(theme.elevated_bg)
        .rounding(egui::Rounding::same(radius::MODAL))
        .stroke(egui::Stroke::new(1.0_f32, theme.edge_light))
        .inner_margin(egui::Margin::same(12.0))
        .shadow(modal_shadow())
}

/// Carapace S3.3: la única sombra del sistema, para modales y popovers.
pub fn modal_shadow() -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: egui::vec2(0.0, 12.0),
        blur: 32.0,
        spread: 0.0,
        color: egui::Color32::from_black_alpha(110),
    }
}

/// Interpola linealmente entre dos colores en el espacio sRGB/RGBA con alfa pre-multiplicado.
pub fn lerp_color(a: egui::Color32, b: egui::Color32, t: f32) -> egui::Color32 {
    let t = t.clamp(0.0, 1.0);
    egui::Color32::from_rgba_premultiplied(
        (a.r() as f32 + (b.r() as f32 - a.r() as f32) * t).round() as u8,
        (a.g() as f32 + (b.g() as f32 - a.g() as f32) * t).round() as u8,
        (a.b() as f32 + (b.b() as f32 - a.b() as f32) * t).round() as u8,
        (a.a() as f32 + (b.a() as f32 - a.a() as f32) * t).round() as u8,
    )
}

/// S2 (v0.2.81): luminancia relativa WCAG 2.x de un color, con la
/// linealización sRGB que pide la norma. Ignora el alfa.
/// Hoy solo la usan los tests de contraste (y las mediciones del Log).
#[allow(dead_code)]
fn relative_luminance(color: egui::Color32) -> f32 {
    fn channel(value: u8) -> f32 {
        let v = value as f32 / 255.0;
        if v <= 0.03928 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * channel(color.r()) + 0.7152 * channel(color.g()) + 0.0722 * channel(color.b())
}

/// S2 (v0.2.81): relación de contraste WCAG 2.x entre dos colores
/// (de 1.0 a 21.0). Es simétrica e ignora el alfa. La usan los tests
/// de legibilidad, las mediciones de estilo y el mapeo de temas de
/// extensiones (`extension_themes`).
pub fn contrast_ratio(a: egui::Color32, b: egui::Color32) -> f32 {
    let la = relative_luminance(a);
    let lb = relative_luminance(b);
    let (claro, oscuro) = if la > lb { (la, lb) } else { (lb, la) };
    (claro + 0.05) / (oscuro + 0.05)
}

/// S2 (v0.2.81): copia la paleta del tema a los `egui::Visuals` para que
/// menús, popups, ventanas, tooltips, botones y labels que no fijan su
/// color usen los mismos colores que el resto de la app. Antes egui
/// seguía su propia paleta (clara si el sistema estaba en modo claro) y
/// el texto quedaba ilegible sobre los fondos oscuros de Karkinos.
pub fn apply_visuals(ctx: &egui::Context, theme: &Theme) {
    let mut visuals = if theme.is_light() {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };

    // Superficies base: paneles y ventanas.
    visuals.panel_fill = theme.surface_bg;
    visuals.window_fill = theme.elevated_bg;
    visuals.window_stroke = egui::Stroke::new(1.0_f32, theme.border_subtle);
    // Fondo de los `TextEdit` y de otros widgets que necesitan
    // distinguirse del panel.
    // Los campos de texto son un "pozo" más oscuro que el panel: se
    // distinguen por el relleno, sin contorno fino (ver `well`).
    visuals.extreme_bg_color = theme.well();
    visuals.faint_bg_color = theme.badge_bg;
    visuals.code_bg_color = theme.badge_bg;
    // El color de texto se resuelve por widget; nunca se fuerza uno global.
    visuals.override_text_color = None;
    visuals.selection.bg_fill = theme.selection;
    visuals.selection.stroke = egui::Stroke::new(1.0_f32, theme.text);
    visuals.hyperlink_color = theme.accent;

    // Botones nítidos: egui 0.27 no alinea los rectángulos a píxeles, así
    // que un contorno de 1 px cae entre dos píxeles y se ve doble. Los
    // controles se separan del fondo por su relleno (un escalón sobre la
    // elevación), y el hover y la pulsación lo aclaran hacia el texto.
    // Solo el foco de teclado lleva trazo: el anillo de 2 px en acento.
    let rest_bg = lerp_color(theme.elevated_bg, theme.text, 0.06);
    let hovered_bg = lerp_color(theme.elevated_bg, theme.text, 0.16);
    let active_bg = lerp_color(theme.elevated_bg, theme.text, 0.22);
    let borde = egui::Stroke::new(1.0_f32, theme.border_subtle);
    let sin_borde = egui::Stroke::NONE;
    // Carapace S3.3: egui pinta el foco de teclado con el estilo `active`;
    // el anillo de 2 px en acento lo hace visible siempre.
    let anillo_foco = egui::Stroke::new(2.0_f32, theme.accent);
    let texto = egui::Stroke::new(1.0_f32, theme.text);

    let widgets = &mut visuals.widgets;
    // `noninteractive` conserva el borde: lo usan separadores y marcos.
    widgets.noninteractive.bg_fill = theme.surface_bg;
    widgets.noninteractive.weak_bg_fill = theme.surface_bg;
    widgets.noninteractive.bg_stroke = borde;
    widgets.noninteractive.fg_stroke = texto;
    widgets.noninteractive.rounding = egui::Rounding::same(radius::CONTROL);

    widgets.inactive.bg_fill = rest_bg;
    widgets.inactive.weak_bg_fill = rest_bg;
    widgets.inactive.bg_stroke = sin_borde;
    widgets.inactive.fg_stroke = texto;
    widgets.inactive.rounding = egui::Rounding::same(radius::CONTROL);

    widgets.hovered.bg_fill = hovered_bg;
    widgets.hovered.weak_bg_fill = hovered_bg;
    widgets.hovered.bg_stroke = sin_borde;
    widgets.hovered.fg_stroke = texto;
    widgets.hovered.expansion = 0.0;
    widgets.hovered.rounding = egui::Rounding::same(radius::CONTROL);

    widgets.active.bg_fill = active_bg;
    widgets.active.weak_bg_fill = active_bg;
    widgets.active.bg_stroke = anillo_foco;
    widgets.active.expansion = 1.0;
    widgets.active.fg_stroke = texto;
    widgets.active.rounding = egui::Rounding::same(radius::CONTROL);

    widgets.open.bg_fill = hovered_bg;
    widgets.open.weak_bg_fill = hovered_bg;
    widgets.open.bg_stroke = sin_borde;
    widgets.open.fg_stroke = texto;
    widgets.open.rounding = egui::Rounding::same(radius::CONTROL);

    // Carapace S3.3: radios por jerarquía y una sola sombra (la de modal).
    visuals.window_rounding = egui::Rounding::same(radius::MODAL);
    visuals.window_stroke = egui::Stroke::new(1.0_f32, theme.edge_light);
    visuals.window_shadow = modal_shadow();
    visuals.popup_shadow = modal_shadow();
    visuals.menu_rounding = egui::Rounding::same(radius::PLATE);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    // Carapace S3.3: escala de espaciado (antes quedaban los defaults de egui).
    style.spacing.item_spacing = egui::vec2(6.0, 4.0);
    style.spacing.button_padding = egui::vec2(8.0, 4.0);
    style.spacing.menu_margin = egui::Margin::same(6.0);
    style.spacing.window_margin = egui::Margin::same(12.0);
    ctx.set_style(style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_color_interpolates_properly() {
        let c1 = egui::Color32::from_rgba_premultiplied(100, 50, 200, 100);
        let c2 = egui::Color32::from_rgba_premultiplied(200, 150, 100, 200);
        assert_eq!(lerp_color(c1, c2, 0.0), c1);
        assert_eq!(lerp_color(c1, c2, 1.0), c2);
        assert_eq!(
            lerp_color(c1, c2, 0.5),
            egui::Color32::from_rgba_premultiplied(150, 100, 150, 150)
        );
        assert_eq!(lerp_color(c1, c2, -1.0), c1);
        assert_eq!(lerp_color(c1, c2, 2.0), c2);
    }

    #[test]
    fn theme_mode_roundtrip_storage() {
        for mode in ThemeMode::ALL {
            let s = mode.to_storage_str();
            assert_eq!(ThemeMode::from_storage_str(s), mode);
        }
        // Fallback defensivo ante basura en storage
        assert_eq!(ThemeMode::from_storage_str("desconocido"), ThemeMode::Dark);
    }

    /// S2 (v0.2.81): la fórmula de contraste WCAG 2.x debe dar 21:1
    /// entre negro y blanco, 1:1 con el mismo color y ser simétrica.
    #[test]
    fn contrast_ratio_coincide_con_wcag() {
        let white = egui::Color32::WHITE;
        let black = egui::Color32::BLACK;
        assert!((contrast_ratio(black, white) - 21.0).abs() < 0.05);
        assert!(
            (contrast_ratio(white, black) - 21.0).abs() < 0.05,
            "la relación es simétrica"
        );

        let mismo = egui::Color32::from_rgb(120, 80, 200);
        assert!((contrast_ratio(mismo, mismo) - 1.0).abs() < f32::EPSILON);

        let a = egui::Color32::from_rgb(30, 40, 50);
        let b = egui::Color32::from_rgb(200, 210, 220);
        assert!(
            (contrast_ratio(a, b) - contrast_ratio(b, a)).abs() < f32::EPSILON,
            "invertir los colores no cambia la relación"
        );
    }

    /// S2 (v0.2.81): en los cuatro temas el texto principal y el
    /// secundario se leen sobre las tres superficies de la paleta.
    #[test]
    fn texto_legible_en_todos_los_temas() {
        for mode in ThemeMode::ALL {
            let theme = mode.theme();
            for (nombre, color) in [("text", theme.text), ("text_muted", theme.text_muted)] {
                for (fondo, bg) in [
                    ("bg", theme.bg),
                    ("surface_bg", theme.surface_bg),
                    ("elevated_bg", theme.elevated_bg),
                ] {
                    let ratio = contrast_ratio(color, bg);
                    assert!(
                        ratio >= 4.5,
                        "{:?}: {nombre} sobre {fondo} mide {ratio:.2}, mínimo 4.5",
                        mode
                    );
                }
            }
        }
    }

    /// S2 (v0.2.81): `apply_visuals` copia los tokens del tema a los
    /// `Visuals` que usan menús, popups, ventanas y widgets de egui.
    #[test]
    fn apply_visuals_usa_los_tokens_del_tema() {
        let ctx = egui::Context::default();
        for mode in ThemeMode::ALL {
            let theme = mode.theme();
            apply_visuals(&ctx, &theme);

            let style = ctx.style();
            let visuals = &style.visuals;
            assert_eq!(visuals.window_fill, theme.elevated_bg, "{:?}: window_fill", mode);
            assert_eq!(visuals.panel_fill, theme.surface_bg, "{:?}: panel_fill", mode);
            assert_eq!(
                visuals.widgets.noninteractive.fg_stroke.color, theme.text,
                "{:?}: el texto no interactivo usa el texto del tema",
                mode
            );
            assert!(visuals.dark_mode, "{:?}: los temas son oscuros", mode);
            let ratio = contrast_ratio(
                visuals.widgets.inactive.fg_stroke.color,
                visuals.widgets.inactive.bg_fill,
            );
            assert!(
                ratio >= 4.5,
                "{:?}: el texto de widgets inactivos mide {ratio:.2}, mínimo 4.5",
                mode
            );
        }
    }

    /// UI-1: los 3 temas exponen la jerarquía de elevación completa
    /// (canvas / superficie / elevado + bordes y badges).
    #[test]
    fn theme_exposes_elevation_tokens_para_los_3_modos() {
        for mode in ThemeMode::ALL {
            let t = mode.theme();
            assert_ne!(t.bg, t.surface_bg, "{:?}: superficie != canvas", mode);
            assert_ne!(t.surface_bg, t.elevated_bg, "{:?}: elevado != superficie", mode);
            assert_ne!(t.text, t.text_muted, "{:?}: texto != texto secundario", mode);
            assert_ne!(t.accent, t.bg, "{:?}: el acento debe ser visible sobre el canvas", mode);
            assert_eq!(
                t.border_focus, t.accent,
                "{:?}: el focus usa el acento del tema",
                mode
            );
            assert!(t.border_subtle.a() > 0, "{:?}: borde sutil visible", mode);
            assert!(t.badge_bg.a() > 0, "{:?}: badge visible", mode);
        }
    }

    /// UI-1: la paleta Dark ("Graphite Modern") usa los valores exactos
    /// del diseño (#0e1117 canvas, #161b22 superficie, #1f242c elevado,
    /// acento cangrejo #de6432).
    #[test]
    fn dark_usa_la_paleta_graphite_del_diseno() {
        let t = ThemeMode::Dark.theme();
        assert_eq!(t.bg, egui::Color32::from_rgb(14, 17, 23));
        assert_eq!(t.surface_bg, egui::Color32::from_rgb(22, 27, 34));
        assert_eq!(t.elevated_bg, egui::Color32::from_rgb(31, 36, 44));
        assert_eq!(t.accent, egui::Color32::from_rgb(222, 100, 50));
        assert_eq!(t.border_focus, egui::Color32::from_rgb(222, 100, 50));
        assert_eq!(t.text, egui::Color32::from_rgb(230, 237, 243));
        assert_eq!(t.text_muted, egui::Color32::from_rgb(139, 148, 158));
        assert_eq!(t.active_line, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 6));
        assert_eq!(
            t.border_subtle,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18)
        );
    }

    /// One Dark: la paleta usa los valores auténticos de Atom One Dark.
    #[test]
    fn one_dark_usa_la_paleta_de_atom() {
        let t = ThemeMode::OneDark.theme();
        assert_eq!(t.mode, ThemeMode::OneDark);
        assert_eq!(t.bg, egui::Color32::from_rgb(40, 44, 52));
        assert_eq!(t.surface_bg, egui::Color32::from_rgb(33, 37, 43));
        assert_eq!(t.elevated_bg, egui::Color32::from_rgb(47, 52, 64));
        assert_eq!(
            t.border_subtle,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 18)
        );
        assert_eq!(t.border_focus, egui::Color32::from_rgb(97, 175, 239));
        assert_eq!(
            t.badge_bg,
            egui::Color32::from_rgba_unmultiplied(255, 255, 255, 14)
        );
        assert_eq!(t.text, egui::Color32::from_rgb(171, 178, 191));
        assert_eq!(t.text_muted, egui::Color32::from_rgb(147, 158, 179));
        assert_eq!(t.accent, egui::Color32::from_rgb(97, 175, 239));
        assert_eq!(t.gutter_bg, egui::Color32::from_rgb(33, 37, 43));
        assert_eq!(t.gutter_text, egui::Color32::from_rgb(147, 158, 179));
        assert_eq!(t.selection, egui::Color32::from_rgb(62, 68, 81));
        assert_eq!(t.active_line, egui::Color32::from_rgb(44, 49, 58));
        assert_eq!(t.caret, egui::Color32::from_rgb(82, 139, 255));
        assert_eq!(t.title_bar_bg, egui::Color32::from_rgb(33, 37, 43));
        assert_eq!(t.syntax_keyword, egui::Color32::from_rgb(198, 120, 221));
        assert_eq!(t.syntax_type, egui::Color32::from_rgb(229, 192, 123));
        assert_eq!(t.syntax_string, egui::Color32::from_rgb(152, 195, 121));
        assert_eq!(t.syntax_comment, egui::Color32::from_rgb(147, 158, 179));
        assert_eq!(t.syntax_number, egui::Color32::from_rgb(209, 154, 102));
    }

    #[test]
    fn one_dark_from_storage_acepta_alias() {
        for alias in ["onedark", "one_dark", "one-dark", "OneDark"] {
            assert_eq!(
                ThemeMode::from_storage_str(alias),
                ThemeMode::OneDark,
                "alias {alias}"
            );
        }
        assert_eq!(ThemeMode::OneDark.to_storage_str(), "onedark");
        assert_eq!(ThemeMode::OneDark.name(), "One Dark");
    }

    /// Carapace S3.3: las tarjetas flotantes salen de los tokens de
    /// elevación, con esquinas de 12 px, margen de 12 px y la sombra de modal.
    #[test]
    fn modal_card_frame_usa_tokens_y_elevacion() {
        let theme = ThemeMode::Dark.theme();
        let frame = modal_card_frame(&theme);
        assert_eq!(frame.fill, theme.elevated_bg);
        assert_eq!(frame.rounding, egui::Rounding::same(12.0));
        assert_eq!(frame.stroke.color, theme.edge_light);
        assert_eq!(frame.inner_margin, egui::Margin::same(12.0));
        assert_eq!(frame.shadow.offset, egui::vec2(0.0, 12.0));
        assert_eq!(frame.shadow.blur, 32.0);
        assert_eq!(frame.shadow.color, egui::Color32::from_black_alpha(110));
    }

    /// Carapace S3.1: Tidepool usa los valores exactos del diseño y es el
    /// tema de las instalaciones nuevas.
    #[test]
    fn tidepool_usa_la_paleta_del_diseno_y_es_el_default() {
        assert_eq!(ThemeMode::default(), ThemeMode::Tidepool);
        assert_eq!(ThemeMode::from_storage_str("tidepool"), ThemeMode::Tidepool);
        let t = ThemeMode::Tidepool.theme();
        assert_eq!(t.substrate, egui::Color32::from_rgb(0x04, 0x13, 0x1A));
        assert_eq!(t.bg, egui::Color32::from_rgb(0x09, 0x21, 0x2B));
        assert_eq!(t.surface_bg, egui::Color32::from_rgb(0x0D, 0x2B, 0x37));
        assert_eq!(t.elevated_bg, egui::Color32::from_rgb(0x15, 0x3C, 0x4C));
        assert_eq!(t.accent, egui::Color32::from_rgb(0xFF, 0xB5, 0x3D));
        assert_eq!(t.text, egui::Color32::from_rgb(0xEE, 0xF8, 0xF6));
        assert_eq!(t.text_muted, egui::Color32::from_rgb(0x9C, 0xC2, 0xC3));
        assert_eq!(t.selection, egui::Color32::from_rgb(0x1F, 0x5A, 0x70));
        assert_eq!(t.opacity, 1.0);
    }

    /// Carapace S8: el texto de la costura se lee sobre el sustrato, los
    /// comentarios llegan a 3:1 sobre la placa y el acento (anillo de foco,
    /// línea de pestaña) llega a 3:1 sobre placas y sustrato en todos los temas.
    #[test]
    fn contrastes_carapace_en_todos_los_temas() {
        for mode in ThemeMode::ALL {
            let t = mode.theme();
            let seam = contrast_ratio(t.seam_text, t.substrate);
            assert!(seam >= 4.5, "{:?}: seam_text sobre substrate mide {seam:.2}", mode);
            let comment = contrast_ratio(t.syntax_comment, t.bg);
            assert!(comment >= 3.0, "{:?}: comentarios sobre bg miden {comment:.2}", mode);
            for (fondo, bg) in [("substrate", t.substrate), ("bg", t.bg), ("surface_bg", t.surface_bg)] {
                let ratio = contrast_ratio(t.accent, bg);
                assert!(ratio >= 3.0, "{:?}: acento sobre {fondo} mide {ratio:.2}", mode);
            }
            assert_ne!(t.substrate, t.surface_bg, "{:?}: el sustrato se distingue del cromo", mode);
        }
        let tide = ThemeMode::Tidepool.theme();
        assert!(contrast_ratio(tide.on_accent, tide.accent) >= 4.5);
    }

    /// Carapace S4: la opacidad se normaliza al rango 0.55–1.00 en pasos de 0.05.
    #[test]
    fn clamp_opacity_respeta_rango_y_paso() {
        assert_eq!(clamp_opacity(1.0), 1.0);
        assert_eq!(clamp_opacity(2.0), 1.0);
        assert_eq!(clamp_opacity(0.1), OPACITY_MIN);
        assert_eq!(clamp_opacity(f32::NAN), 1.0);
        assert!((clamp_opacity(0.73) - 0.75).abs() < 1e-6);
        assert!((clamp_opacity(0.85) - 0.85).abs() < 1e-6);
    }

    /// Carapace S4: con opacidad baja el sustrato se vuelve translúcido, el
    /// editor no baja del piso de 0.88, lo elevado no baja de 0.92 y el
    /// texto, el caret y la selección quedan opacos. Con 1.0 nada cambia.
    #[test]
    fn with_opacity_respeta_pisos_y_deja_el_texto_opaco() {
        let base = ThemeMode::Tidepool.theme();
        let same = base.with_opacity(1.0);
        assert_eq!(same.bg, base.bg);
        assert_eq!(same.substrate, base.substrate);

        let t = base.with_opacity(0.55);
        assert_eq!(t.opacity, 0.55);
        assert_eq!(t.substrate.a(), (255.0_f32 * 0.55).round() as u8);
        assert_eq!(t.bg.a(), (255.0_f32 * PLATE_OPACITY_FLOOR).round() as u8);
        assert_eq!(t.gutter_bg.a(), t.bg.a());
        assert_eq!(t.elevated_bg.a(), (255.0_f32 * RAISED_OPACITY_FLOOR).round() as u8);
        assert!(t.surface_bg.a() > t.substrate.a(), "el cromo es más opaco que el sustrato");
        assert!(t.surface_bg.a() < 255);
        for (nombre, c) in [("text", t.text), ("caret", t.caret), ("selection", t.selection), ("accent", t.accent)] {
            assert_eq!(c.a(), 255, "{nombre} queda opaco");
        }
    }

    /// Carapace S3.3: el anillo de foco (estilo `active`) mide 2 px en acento
    /// y egui usa la escala de espaciado del sistema.
    #[test]
    fn apply_visuals_pinta_anillo_de_foco_y_espaciado() {
        let ctx = egui::Context::default();
        let theme = ThemeMode::Tidepool.theme();
        apply_visuals(&ctx, &theme);
        let style = ctx.style();
        assert_eq!(style.visuals.widgets.active.bg_stroke, egui::Stroke::new(2.0_f32, theme.accent));
        assert_eq!(style.spacing.item_spacing, egui::vec2(6.0, 4.0));
        assert_eq!(style.spacing.button_padding, egui::vec2(8.0, 4.0));
        assert_eq!(style.visuals.window_rounding, egui::Rounding::same(radius::MODAL));
    }

    /// Botones nítidos: egui 0.27 no alinea los rectángulos a la grilla de
    /// píxeles, así que un contorno de 1 px cae entre dos píxeles y se ve
    /// doble y desparejo. Los controles en reposo, en hover y abiertos no
    /// llevan contorno fino: el relleno es lo que los separa del fondo, y
    /// los campos de texto son un "pozo" más oscuro que el panel.
    #[test]
    fn botones_sin_contorno_fino_y_con_relleno_visible() {
        let ctx = egui::Context::default();
        for mode in ThemeMode::ALL {
            let t = mode.theme();
            apply_visuals(&ctx, &t);
            let style = ctx.style();
            let w = &style.visuals.widgets;
            for (estado, v) in [("inactive", &w.inactive), ("hovered", &w.hovered), ("open", &w.open)] {
                assert_eq!(v.bg_stroke, egui::Stroke::NONE, "{:?}: {estado} sin contorno", mode);
            }
            for (fondo, bg) in [("substrate", t.substrate), ("surface_bg", t.surface_bg)] {
                let r = contrast_ratio(w.inactive.weak_bg_fill, bg);
                assert!(r >= 1.2, "{:?}: botón sobre {fondo} mide {r:.2}, mínimo 1.2", mode);
            }
            let hover = contrast_ratio(w.hovered.weak_bg_fill, w.inactive.weak_bg_fill);
            assert!(hover >= 1.2, "{:?}: el hover mide {hover:.2} contra reposo", mode);
            let pozo = contrast_ratio(style.visuals.extreme_bg_color, t.surface_bg);
            // 1.1: en Dark y Monokai el panel ya es casi negro y ningún
            // tono más oscuro llega a 1.2.
            assert!(pozo >= 1.1, "{:?}: el campo de texto mide {pozo:.2} contra el panel", mode);
            let texto = contrast_ratio(t.text, style.visuals.extreme_bg_color);
            assert!(texto >= 7.0, "{:?}: texto en campos mide {texto:.2}", mode);
        }
    }

    /// Un rectángulo ajustado a píxeles físicos y achicado medio trazo
    /// deja el contorno entero dentro de píxeles, sin borde difuso.
    #[test]
    fn crisp_stroke_rect_cae_en_pixeles_enteros() {
        let r = egui::Rect::from_min_max(egui::pos2(10.3, 4.6), egui::pos2(57.8, 30.2));
        assert_eq!(
            snap_rect_to_pixels(r, 1.0),
            egui::Rect::from_min_max(egui::pos2(10.0, 5.0), egui::pos2(58.0, 30.0))
        );
        assert_eq!(
            crisp_stroke_rect(r, 1.0, 1.0),
            egui::Rect::from_min_max(egui::pos2(10.5, 5.5), egui::pos2(57.5, 29.5))
        );
        assert_eq!(
            crisp_stroke_rect(r, 1.0, 2.0),
            egui::Rect::from_min_max(egui::pos2(11.0, 5.0), egui::pos2(57.5, 29.5))
        );
    }

    /// Un trazo de ancho impar (en píxeles) se centra en el píxel; uno par
    /// cae sobre el borde entre píxeles.
    #[test]
    fn crisp_point_centra_trazos_impares_en_el_pixel() {
        let p = egui::pos2(20.2, 7.9);
        assert_eq!(crisp_point(p, 1.0, 1.0), egui::pos2(20.5, 7.5));
        assert_eq!(crisp_point(p, 2.0, 1.0), egui::pos2(20.0, 8.0));
        assert_eq!(crisp_point(p, 1.0, 2.0), egui::pos2(20.0, 8.0));
    }

    /// Temas de extensiones: cada tema instalado tiene su propio
    /// `ThemeMode` (la caché de líneas lo usa como clave), no entra en
    /// `ALL` y, sin el catálogo de la app, cae al tema por defecto.
    #[test]
    fn extension_mode_tiene_identidad_propia_y_cae_al_default() {
        assert!(!ThemeMode::ALL.iter().any(|m| matches!(m, ThemeMode::Extension(_))));
        assert_ne!(ThemeMode::Extension(1), ThemeMode::Extension(2));
        let fallback = ThemeMode::Extension(7).theme();
        assert_eq!(fallback.bg, ThemeMode::default().theme().bg);
        assert_eq!(ThemeMode::Extension(7).to_storage_str(), ThemeMode::default().to_storage_str());
        assert_eq!(ThemeMode::Extension(7).name(), "Extension theme");
    }

    /// Un tema de fondo claro (de una extensión) usa los visuals claros de
    /// egui; los temas propios siguen siendo oscuros.
    #[test]
    fn apply_visuals_usa_visuals_claros_con_fondo_claro() {
        let mut claro = ThemeMode::Dark.theme();
        claro.bg = egui::Color32::from_rgb(0xFF, 0xFF, 0xFF);
        claro.text = egui::Color32::from_rgb(0x1F, 0x1F, 0x1F);
        assert!(claro.is_light());
        assert!(!ThemeMode::Tidepool.theme().is_light());

        let ctx = egui::Context::default();
        apply_visuals(&ctx, &claro);
        assert!(!ctx.style().visuals.dark_mode, "fondo claro: visuals claros");
        apply_visuals(&ctx, &ThemeMode::Tidepool.theme());
        assert!(ctx.style().visuals.dark_mode, "Tidepool: visuals oscuros");
    }
}
