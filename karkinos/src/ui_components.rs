//! Componentes visuales reutilizables del panel de extensiones (T5, S4).
//!
//! Todos los colores salen de los tokens de `Theme` (el rojo "Danger" es
//! `theme.danger` desde Carapace).

use eframe::egui;

use crate::theme::{lerp_color, Theme};

// Tarjetas rectas y sobrias: sin esquinas redondeadas y apiladas sin
// separación (una línea de 1 px las divide).
const CARD_RADIUS: f32 = 0.0;
const BUTTON_RADIUS: f32 = 6.0;
const CARD_PAD: f32 = 10.0;
/// Cuánto se oscurece la superficie del panel para el fondo de la tarjeta.
const CARD_DARKEN: f32 = 0.18;
/// Cuánto se acerca la tarjeta a `elevated_bg` con el hover completo.
const CARD_HOVER_LIFT: f32 = 0.5;

/// Fondo opaco de las tarjetas de extensión: la superficie del panel apenas
/// más oscura, que se aclara un poco hacia `elevated_bg` con el hover.
pub fn card_fill(theme: &Theme, hover_t: f32) -> egui::Color32 {
    let base = lerp_color(theme.surface_bg, egui::Color32::BLACK, CARD_DARKEN);
    lerp_color(base, theme.elevated_bg, CARD_HOVER_LIFT * hover_t)
}

/// Línea divisoria de 1 px en el borde inferior de una tarjeta.
fn card_divider(ui: &egui::Ui, theme: &Theme, rect: egui::Rect) {
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        egui::Stroke::new(1.0_f32, theme.border_subtle),
    );
}

/// Tipo de botón tipo píldora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillKind {
    Primary,
    Secondary,
    Danger,
}

/// Estado de una tarjeta de extensión.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardState {
    Available,
    Downloading,
    Downloaded,
    Active,
    /// Entrada de Showcase: sin acción disponible todavía.
    ComingSoon,
    /// Paquete descargado que Karkinos no puede usar: se puede borrar.
    Unsupported,
}

/// Contenido de una tarjeta de extensión.
#[derive(Debug, Clone)]
pub struct ExtensionCard {
    pub title: String,
    pub publisher: String,
    pub version: String,
    pub description: String,
    pub downloads: Option<u64>,
    pub state: CardState,
}

/// Acción que pidió el usuario desde una tarjeta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAction {
    None,
    Download,
    Delete,
}

/// Formatea una cantidad de descargas de forma compacta (`812`, `34.5K`, `1.2M`).
pub fn format_count(n: u64) -> String {
    if n < 1_000 {
        n.to_string()
    } else if n < 1_000_000 {
        scale_tenths(n as f64 / 1_000.0, "K")
    } else {
        scale_tenths(n as f64 / 1_000_000.0, "M")
    }
}

/// Redondea a un decimal con `round()` (medio hacia arriba, no al par) para
/// que `1_250` se muestre como `1.3K` y no como `1.2K`.
fn scale_tenths(value: f64, suffix: &str) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    format!("{rounded:.1}{suffix}")
}

fn text_size(ui: &egui::Ui, text: &str, font: egui::FontId) -> egui::Vec2 {
    ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE).size())
}

fn with_alpha(color: egui::Color32, alpha: f32) -> egui::Color32 {
    let a = (color.a() as f32 * alpha.clamp(0.0, 1.0)).round() as u8;
    egui::Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

/// Texto legible sobre `bg` usando solo tokens del tema.
fn readable_text(theme: &Theme, bg: egui::Color32) -> egui::Color32 {
    let lum = 0.2126 * bg.r() as f32 + 0.7152 * bg.g() as f32 + 0.0722 * bg.b() as f32;
    if lum > 140.0 {
        theme.bg
    } else {
        theme.text
    }
}

/// Control segmentado tipo pastilla. Devuelve `true` si cambió la selección.
pub fn segmented_control(
    ui: &mut egui::Ui,
    theme: &Theme,
    selected: &mut usize,
    labels: &[&str],
) -> bool {
    let mut changed = false;
    // Sin contorno fino: el pozo se distingue del panel por el relleno.
    egui::Frame::none()
        .fill(theme.well())
        .rounding(egui::Rounding::same(BUTTON_RADIUS))
        .inner_margin(egui::Margin::symmetric(3.0, 3.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (i, label) in labels.iter().enumerate() {
                    let font = egui::FontId::proportional(11.0);
                    let size = text_size(ui, label, font.clone()) + egui::vec2(18.0, 8.0);
                    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
                    let hover_t =
                        ui.ctx()
                            .animate_bool_with_time(response.id, response.hovered(), 0.12);
                    let active = *selected == i;
                    let bg = if active {
                        theme.selection
                    } else {
                        with_alpha(theme.badge_bg, hover_t)
                    };
                    if bg.a() > 0 {
                        let ppp = ui.ctx().pixels_per_point();
                        ui.painter().rect_filled(
                            crate::theme::snap_rect_to_pixels(rect, ppp),
                            egui::Rounding::same(4.0),
                            bg,
                        );
                    }
                    let color = if active {
                        theme.text
                    } else {
                        lerp_color(theme.text_muted, theme.text, hover_t)
                    };
                    ui.painter()
                        .text(rect.center(), egui::Align2::CENTER_CENTER, label, font, color);
                    if response.clicked() && !active {
                        *selected = i;
                        changed = true;
                    }
                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
            });
        });
    changed
}

/// Buscador con ícono y botón de limpiar. Devuelve la respuesta del `TextEdit`
/// para que el llamador detecte Enter (`lost_focus` + `Key::Enter`).
pub fn search_field(
    ui: &mut egui::Ui,
    theme: &Theme,
    text: &mut String,
    hint: &str,
) -> egui::Response {
    let id = ui.make_persistent_id("ui_components_search_field");
    let focused = ui.memory(|m| m.has_focus(id));
    let mut cleared = false;

    let framed = egui::Frame::none()
        .fill(theme.well())
        .rounding(egui::Rounding::same(BUTTON_RADIUS))
        .inner_margin(egui::Margin::symmetric(8.0, 5.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(
                    egui::RichText::new("🔍")
                        .size(crate::theme::type_scale::SECONDARY)
                        .color(theme.text_muted),
                );
                let available = (ui.available_width() - 18.0).max(24.0);
                let edit = ui.add(
                    egui::TextEdit::singleline(text)
                        .id(id)
                        .frame(false)
                        .text_color(theme.text)
                        .hint_text(
                            egui::RichText::new(hint)
                                .size(crate::theme::type_scale::SECONDARY)
                                .color(theme.text_muted),
                        )
                        .desired_width(available),
                );
                if !text.is_empty() && ui.small_button("✕").on_hover_text("Clear").clicked() {
                    cleared = true;
                }
                edit
            })
            .inner
        });
    // En reposo el pozo no lleva contorno; con foco, 1 px de acento
    // alineado a píxeles.
    if focused {
        crisp_rect_stroke(
            ui,
            framed.response.rect,
            egui::Rounding::same(BUTTON_RADIUS),
            egui::Stroke::new(1.0_f32, theme.border_focus),
        );
    }
    let response = framed.inner;

    if cleared {
        text.clear();
    }
    response
}

/// Ícono neutro de extensión: caja `badge_bg` con el glifo en `accent`.
/// Reemplaza a los antiguos avatares de color para que las tarjetas usen el
/// mismo lenguaje visual que el resto de la app.
pub fn extension_icon(ui: &mut egui::Ui, theme: &Theme, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    ui.painter()
        .rect_filled(rect, egui::Rounding::same(CARD_RADIUS), theme.badge_bg);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "🧩",
        egui::FontId::proportional(size * 0.5),
        theme.accent,
    );
}

/// Botón tipo píldora con hover animado.
pub fn pill_button(
    ui: &mut egui::Ui,
    theme: &Theme,
    label: &str,
    kind: PillKind,
) -> egui::Response {
    let font = egui::FontId::proportional(11.0);
    let size = text_size(ui, label, font) + egui::vec2(20.0, 9.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(response.id, response.hovered(), 0.12);
    paint_pill(ui, theme, rect, label, kind, hover_t, 1.0);
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn paint_pill(
    ui: &egui::Ui,
    theme: &Theme,
    rect: egui::Rect,
    label: &str,
    kind: PillKind,
    hover_t: f32,
    opacity: f32,
) {
    let font = egui::FontId::proportional(11.0);
    let (fill, stroke, text_color) = match kind {
        PillKind::Primary => {
            let base = lerp_color(theme.accent, theme.text, 0.12 * hover_t);
            (
                with_alpha(base, opacity),
                egui::Stroke::NONE,
                with_alpha(readable_text(theme, base), opacity),
            )
        }
        PillKind::Secondary => (
            with_alpha(theme.badge_bg, opacity * hover_t),
            egui::Stroke::new(
                1.0_f32,
                with_alpha(lerp_color(theme.border_subtle, theme.border_focus, hover_t), opacity),
            ),
            with_alpha(lerp_color(theme.text_muted, theme.text, hover_t), opacity),
        ),
        PillKind::Danger => (
            with_alpha(theme.danger, opacity * 0.12 * hover_t),
            egui::Stroke::new(1.0_f32, with_alpha(theme.danger, opacity * (0.35 + 0.4 * hover_t))),
            with_alpha(theme.danger, opacity),
        ),
    };
    let ppp = ui.ctx().pixels_per_point();
    if fill.a() > 0 {
        ui.painter().rect_filled(
            crate::theme::snap_rect_to_pixels(rect, ppp),
            egui::Rounding::same(BUTTON_RADIUS),
            fill,
        );
    }
    if stroke != egui::Stroke::NONE {
        crisp_rect_stroke(ui, rect, egui::Rounding::same(BUTTON_RADIUS), stroke);
    }
    ui.painter()
        .text(rect.center(), egui::Align2::CENTER_CENTER, label, font, text_color);
}

/// Contorno sin borde doble: el rectángulo se ajusta a píxeles y se achica
/// medio trazo para que la línea caiga entera dentro de píxeles.
fn crisp_rect_stroke(ui: &egui::Ui, rect: egui::Rect, rounding: egui::Rounding, stroke: egui::Stroke) {
    let ppp = ui.ctx().pixels_per_point();
    let r = crate::theme::crisp_stroke_rect(rect, stroke.width, ppp);
    let inset = stroke.width * 0.5;
    let rounding = egui::Rounding {
        nw: (rounding.nw - inset).max(0.0),
        ne: (rounding.ne - inset).max(0.0),
        sw: (rounding.sw - inset).max(0.0),
        se: (rounding.se - inset).max(0.0),
    };
    ui.painter().rect_stroke(r, rounding, stroke);
}

/// Botón principal (Run): relleno de acento y texto `on_accent`, con el
/// mismo alto y tipografía que los botones de egui para alinear con ellos.
/// El hover aclara el relleno; el foco de teclado muestra el anillo de 2 px.
pub fn primary_button(ui: &mut egui::Ui, theme: &Theme, label: &str) -> egui::Response {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let padding = ui.spacing().button_padding;
    let text = text_size(ui, label, font.clone());
    let height = ui.spacing().interact_size.y.max(text.y + 2.0 * padding.y);
    let size = egui::vec2(text.x + 2.0 * padding.x + 4.0, height);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    if ui.is_rect_visible(rect) {
        let hover_t = ui
            .ctx()
            .animate_bool_with_time(response.id, response.hovered(), 0.12);
        let pressed = response.is_pointer_button_down_on();
        let fill = lerp_color(
            theme.accent,
            theme.text,
            if pressed { 0.28 } else { 0.18 * hover_t },
        );
        let rounding = egui::Rounding::same(crate::theme::radius::CONTROL);
        let ppp = ui.ctx().pixels_per_point();
        ui.painter()
            .rect_filled(crate::theme::snap_rect_to_pixels(rect, ppp), rounding, fill);
        if response.has_focus() {
            crisp_rect_stroke(
                ui,
                rect.expand(3.0),
                egui::Rounding::same(crate::theme::radius::CONTROL + 3.0),
                egui::Stroke::new(2.0_f32, theme.accent),
            );
        }
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            label,
            font,
            theme.on_accent,
        );
    }
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn chip(ui: &mut egui::Ui, label: &str, color: egui::Color32) {
    let font = egui::FontId::proportional(10.0);
    let size = text_size(ui, label, font.clone()) + egui::vec2(10.0, 4.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let ppp = ui.ctx().pixels_per_point();
    ui.painter().rect_filled(
        crate::theme::snap_rect_to_pixels(rect, ppp),
        egui::Rounding::same(4.0),
        with_alpha(color, 0.16),
    );
    ui.painter()
        .text(rect.center(), egui::Align2::CENTER_CENTER, label, font, color);
}

/// Subtítulo en versalitas pequeñas para separar secciones dentro de una pestaña.
pub fn section_label(ui: &mut egui::Ui, theme: &Theme, label: &str) {
    ui.label(
        egui::RichText::new(label)
            .size(crate::theme::type_scale::STATUS)
            .strong()
            .color(theme.text_muted),
    );
    ui.add_space(2.0);
}

/// Marco común de las tarjetas: su alto se ajusta al contenido.
///
/// Primero se dibuja el contenido y recién después se reserva el rectángulo,
/// con el alto medido. Con un alto fijo el texto que no entraba (descripción
/// partida en más líneas, fuentes del sistema más altas) se salía por abajo y
/// la tarjeta siguiente, apilada sin separación, se pintaba encima.
///
/// El fondo se reserva como un shape vacío antes del contenido para que quede
/// debajo, y el hover se calcula con el rectángulo del frame anterior porque
/// el actual todavía no se conoce cuando se dibujan los controles.
fn card_frame<R>(
    ui: &mut egui::Ui,
    theme: &Theme,
    add_contents: impl FnOnce(&mut egui::Ui, f32, egui::Id) -> R,
) -> R {
    let id = ui.next_auto_id();
    let hovered = ui
        .data(|d| d.get_temp::<egui::Rect>(id))
        .is_some_and(|prev| ui.rect_contains_pointer(prev));
    let hover_t = ui.ctx().animate_bool_with_time(id, hovered, 0.12);

    let background = ui.painter().add(egui::Shape::Noop);
    let outer = ui.available_rect_before_wrap();
    let inner = egui::Rect::from_min_size(
        outer.min + egui::vec2(CARD_PAD, CARD_PAD),
        egui::vec2((outer.width() - 2.0 * CARD_PAD).max(0.0), f32::INFINITY),
    );
    let mut content = ui.child_ui(inner, egui::Layout::top_down(egui::Align::Min));
    let inner_result = add_contents(&mut content, hover_t, id);

    let rect = egui::Rect::from_min_max(
        outer.min,
        egui::pos2(outer.right(), content.min_rect().bottom() + CARD_PAD),
    );
    ui.allocate_rect(rect, egui::Sense::hover());
    ui.painter().set(
        background,
        egui::Shape::rect_filled(rect, egui::Rounding::same(CARD_RADIUS), card_fill(theme, hover_t)),
    );
    card_divider(ui, theme, rect);
    ui.data_mut(|d| d.insert_temp(id, rect));
    inner_result
}

/// Tarjeta de extensión con avatar, estado, descripción de 2 líneas y descargas.
pub fn extension_card(ui: &mut egui::Ui, theme: &Theme, card: &ExtensionCard) -> CardAction {
    card_frame(ui, theme, |content, hover_t, card_id| {
        extension_card_contents(content, theme, card, hover_t, card_id)
    })
}

fn extension_card_contents(
    content: &mut egui::Ui,
    theme: &Theme,
    card: &ExtensionCard,
    hover_t: f32,
    card_id: egui::Id,
) -> CardAction {
    let mut action = CardAction::None;
    content.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);

    let controls_w = match card.state {
        CardState::Available => 80.0,
        CardState::Downloading => 100.0,
        CardState::Downloaded | CardState::Active => 118.0,
        CardState::Unsupported => 138.0,
        CardState::ComingSoon => 82.0,
    };
    let title_w = (content.available_width() - 36.0 - 12.0 - controls_w).max(40.0);

    content.horizontal(|ui| {
        extension_icon(ui, theme, 36.0);
        ui.add_space(2.0);
        ui.allocate_ui_with_layout(
            egui::vec2(title_w, 36.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.add_space(1.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(&card.title)
                            .size(crate::theme::type_scale::BODY)
                            .strong()
                            .color(theme.text),
                    )
                    .truncate(true),
                );
                ui.add_space(1.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(format!("{} · v{}", card.publisher, card.version))
                            .size(crate::theme::type_scale::STATUS)
                            .color(theme.text_muted),
                    )
                    .truncate(true),
                );
            },
        );
        ui.with_layout(
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| match card.state {
                CardState::Available => {
                    if pill_button(ui, theme, "Download", PillKind::Primary).clicked() {
                        action = CardAction::Download;
                    }
                }
                CardState::Downloading => {
                    ui.add(egui::Spinner::new().size(crate::theme::type_scale::BODY));
                    ui.label(
                        egui::RichText::new("Downloading…")
                            .size(crate::theme::type_scale::STATUS)
                            .color(theme.text_muted),
                    );
                }
                CardState::Downloaded | CardState::Active | CardState::Unsupported => {
                    match card.state {
                        CardState::Active => chip(ui, "Active", theme.accent),
                        CardState::Unsupported => chip(ui, "Not supported", theme.text_muted),
                        _ => chip(ui, "Downloaded", theme.accent),
                    }

                    // Reservamos el lugar del botón para que la fila no salte
                    // cuando aparece en hover; se pinta e interactúa solo cuando
                    // la tarjeta está iluminada.
                    let font = egui::FontId::proportional(11.0);
                    let slot_size = text_size(ui, "Delete", font) + egui::vec2(20.0, 9.0);
                    let (slot, _) = ui.allocate_exact_size(slot_size, egui::Sense::hover());
                    if hover_t > 0.02 {
                        let delete = ui.interact(
                            slot,
                            card_id.with("delete"),
                            egui::Sense::click(),
                        );
                        let delete_t = ui.ctx().animate_bool_with_time(
                            delete.id,
                            delete.hovered(),
                            0.12,
                        );
                        paint_pill(
                            ui,
                            theme,
                            slot,
                            "Delete",
                            PillKind::Danger,
                            delete_t,
                            hover_t,
                        );
                        if delete.clicked() {
                            action = CardAction::Delete;
                        }
                    }
                }
                CardState::ComingSoon => {
                    chip(ui, "Coming soon", theme.text_muted);
                }
            },
        );
    });

    if !card.description.is_empty() {
        let mut job = egui::text::LayoutJob::default();
        job.append(
            &card.description,
            0.0,
            egui::text::TextFormat {
                font_id: egui::FontId::proportional(11.0),
                color: theme.text_muted,
                ..Default::default()
            },
        );
        job.wrap.max_width = content.available_width();
        job.wrap.max_rows = 2;
        job.wrap.break_anywhere = true;
        content.add(egui::Label::new(job));
    }

    if let Some(downloads) = card.downloads {
        content.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.label(
                egui::RichText::new("⬇")
                    .size(crate::theme::type_scale::STATUS)
                    .color(theme.text_muted),
            );
            ui.label(
                egui::RichText::new(format_count(downloads))
                    .size(crate::theme::type_scale::STATUS)
                    .color(theme.text_muted),
            );
        });
    }

    action
}

/// Estado vacío centrado con ícono, título y subtítulo.
pub fn empty_state(ui: &mut egui::Ui, theme: &Theme, icon: &str, title: &str, subtitle: &str) {
    ui.vertical_centered(|ui| {
        ui.add_space(24.0);
        ui.label(egui::RichText::new(icon).size(30.0));
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(title)
                .size(crate::theme::type_scale::BODY)
                .strong()
                .color(theme.text),
        );
        ui.add_space(2.0);
        ui.add(
            egui::Label::new(
                egui::RichText::new(subtitle)
                    .size(crate::theme::type_scale::STATUS)
                    .color(theme.text_muted),
            )
            .wrap(true),
        );
        ui.add_space(8.0);
    });
}

/// Filas de esqueleto con un brillo que pulsa mientras se espera contenido.
pub fn loading_skeleton(ui: &mut egui::Ui, theme: &Theme, rows: usize) {
    let t = ui.input(|i| i.time) as f32;
    let pulse = 0.5 + 0.5 * (t * 2.5).sin();
    let fill = lerp_color(theme.surface_bg, theme.elevated_bg, 0.35 + 0.5 * pulse);
    for _ in 0..rows {
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), 68.0),
            egui::Sense::hover(),
        );
        ui.painter()
            .rect_filled(rect, egui::Rounding::same(CARD_RADIUS), fill);
        ui.add_space(8.0);
    }
    // Solo repintamos mientras el esqueleto está visible.
    ui.ctx().request_repaint();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_count_formatea_descargas() {
        assert_eq!(format_count(0), "0");
        assert_eq!(format_count(812), "812");
        assert_eq!(format_count(1_250), "1.3K");
        assert_eq!(format_count(34_500), "34.5K");
        assert_eq!(format_count(1_200_000), "1.2M");
    }

    /// Dibuja una tarjeta en un panel de `width` px y devuelve el rectángulo
    /// que reservó y los rectángulos de todos los textos que pintó.
    fn render_card(
        width: f32,
        draw: impl Fn(&mut egui::Ui, &Theme),
    ) -> (egui::Rect, Vec<egui::Rect>) {
        let ctx = egui::Context::default();
        let theme = crate::theme::ThemeMode::ALL[0].theme();
        let mut card_rect = egui::Rect::NOTHING;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(width, 600.0),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let top = ui.cursor().top();
                draw(ui, &theme);
                card_rect = egui::Rect::from_x_y_ranges(
                    ui.max_rect().x_range(),
                    top..=ui.cursor().top(),
                );
            });
        });
        let texts = output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                egui::Shape::Text(text) => Some(
                    egui::Rect::from_min_size(text.pos, text.galley.size())
                        .intersect(clipped.clip_rect),
                ),
                _ => None,
            })
            .filter(|r| r.is_positive())
            .collect();
        (card_rect, texts)
    }

    fn assert_texts_inside(card: egui::Rect, texts: &[egui::Rect]) {
        assert!(!texts.is_empty(), "la tarjeta no pintó texto");
        for text in texts {
            assert!(
                text.bottom() <= card.bottom() + 0.5,
                "un texto termina en y={:.1} y la tarjeta en y={:.1}: se solapa con la siguiente",
                text.bottom(),
                card.bottom()
            );
        }
    }

    #[test]
    fn extension_card_contiene_todo_su_texto() {
        let card = ExtensionCard {
            title: "rust-analyzer".into(),
            publisher: "rust-lang".into(),
            version: "0.3.2000".into(),
            description: "Rust language support for Visual Studio Code with inlay hints, \
                          completion, diagnostics, refactorings and much more besides."
                .repeat(3),
            downloads: Some(1_234_567),
            state: CardState::Available,
        };
        for width in [180.0, 260.0, 420.0] {
            let (rect, texts) = render_card(width, |ui, theme| {
                ui.spacing_mut().item_spacing.y = 0.0;
                extension_card(ui, theme, &card);
            });
            assert_texts_inside(rect, &texts);
        }
    }

    #[test]
    fn card_fill_es_opaco_y_apenas_mas_oscuro_que_el_panel() {
        for mode in crate::theme::ThemeMode::ALL {
            let theme = mode.theme();
            let fill = card_fill(&theme, 0.0);
            assert_eq!(fill.a(), 255, "{}: el fondo de la tarjeta debe ser opaco", mode.name());
            let (sum_fill, sum_panel) = (
                fill.r() as u32 + fill.g() as u32 + fill.b() as u32,
                theme.surface_bg.r() as u32 + theme.surface_bg.g() as u32 + theme.surface_bg.b() as u32,
            );
            assert!(sum_fill < sum_panel, "{}: la tarjeta debe ser más oscura que el panel", mode.name());
            let ratio = crate::theme::contrast_ratio(fill, theme.surface_bg);
            assert!(ratio < 1.3, "{}: solo un poco más oscura, mide {ratio:.2}", mode.name());
        }
    }

    #[test]
    fn texto_de_tarjeta_legible_en_reposo_y_hover() {
        for mode in crate::theme::ThemeMode::ALL {
            let theme = mode.theme();
            for hover_t in [0.0, 1.0] {
                let fill = card_fill(&theme, hover_t);
                for (name, color) in [("text", theme.text), ("text_muted", theme.text_muted)] {
                    let ratio = crate::theme::contrast_ratio(color, fill);
                    assert!(
                        ratio >= 4.5,
                        "{}: {name} sobre la tarjeta (hover {hover_t}) mide {ratio:.2}",
                        mode.name()
                    );
                }
            }
        }
    }
}
