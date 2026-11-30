use eframe::egui;

pub enum TitleBarIcon {
    Close,
    Minimize,
    Maximize,
    Restore,
    /// S2 (auto-actualización): flecha hacia arriba en un círculo abierto,
    /// el botón que solo aparece cuando hay un release más nuevo.
    Update,
    /// S2: el mismo botón mientras descarga e instala, como spinner.
    UpdateSpinner,
}

/// Dibuja un botón de la barra de título con un ícono hecho a mano
/// (líneas/rectángulos), en vez de un emoji — los emojis dependen de
/// qué fuente tenga el sistema, y bajo WSLg a veces se ven mal o
/// distinto a como se ven en Windows de verdad.
pub fn title_bar_icon_button(
    ui: &mut egui::Ui,
    icon: TitleBarIcon,
    theme: &crate::theme::Theme,
) -> egui::Response {
    let size = egui::vec2(32.0, 32.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());

    if response.hovered() {
        let bg = if matches!(icon, TitleBarIcon::Close) {
            theme.danger
        } else {
            theme.badge_bg
        };
        let ppp = ui.ctx().pixels_per_point();
        ui.painter()
            .rect_filled(crate::theme::snap_rect_to_pixels(rect, ppp), 0.0, bg);
    }

    // Íconos nítidos: el centro cae en el medio de un píxel y las líneas
    // rectas miden 1 px, así cada trazo horizontal o vertical ocupa un
    // solo píxel en vez de repartirse entre dos. Las diagonales y el
    // círculo usan un trazo algo más grueso para igualar el peso visual.
    let stroke_color = theme.text;
    let ppp = ui.ctx().pixels_per_point();
    let stroke = egui::Stroke::new(1.0_f32, stroke_color);
    let diag = egui::Stroke::new(1.2_f32, stroke_color);
    let center = crate::theme::crisp_point(rect.center(), 1.0, ppp);
    let painter = ui.painter();

    match icon {
        TitleBarIcon::Close => {
            let h = 4.5;
            painter.line_segment([center + egui::vec2(-h, -h), center + egui::vec2(h, h)], diag);
            painter.line_segment([center + egui::vec2(-h, h), center + egui::vec2(h, -h)], diag);
        }
        TitleBarIcon::Minimize => {
            painter.line_segment(
                [center + egui::vec2(-5.0, 5.0), center + egui::vec2(5.0, 5.0)],
                stroke,
            );
        }
        TitleBarIcon::Maximize => {
            // Lado par: con el centro en medio píxel, los bordes también.
            let square = egui::Rect::from_center_size(center, egui::vec2(10.0, 10.0));
            painter.rect_stroke(square, 0.0, stroke);
        }
        TitleBarIcon::Restore => {
            // El ícono clásico de "restaurar": dos ventanas superpuestas.
            let back = egui::Rect::from_center_size(center + egui::vec2(2.0, -2.0), egui::vec2(8.0, 8.0));
            let front = egui::Rect::from_center_size(center + egui::vec2(-2.0, 2.0), egui::vec2(8.0, 8.0));
            painter.rect_stroke(back, 0.0, stroke);
            // Tapamos la parte de atrás que "taparía" la ventana de
            // adelante, para que se vea como dos ventanas de verdad
            // superpuestas y no como dos cuadrados cruzados.
            painter.rect_filled(front, 0.0, theme.title_bar_bg);
            painter.rect_stroke(front, 0.0, stroke);
        }
        TitleBarIcon::Update => {
            // Círculo abierto arriba + flecha hacia arriba: el glifo de
            // "actualizar", en trazos vectoriales como el resto.
            painter.circle_stroke(center + egui::vec2(0.0, 1.0), 6.5, diag);
            painter.line_segment(
                [
                    center + egui::vec2(0.0, 3.5),
                    center + egui::vec2(0.0, -6.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + egui::vec2(0.0, -6.5),
                    center + egui::vec2(-3.0, -3.5),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    center + egui::vec2(0.0, -6.5),
                    center + egui::vec2(3.0, -3.5),
                ],
                stroke,
            );
        }
        TitleBarIcon::UpdateSpinner => {
            // Spinner de la descarga (S2): puntos alrededor del centro con
            // brillo en fase, así el conjunto parece girar sin mover la
            // geometría. El reloj viene de egui, así que el llamador pide
            // repintados mientras este ícono esté en pantalla.
            let time = ui.input(|i| i.time);
            const DOTS: usize = 8;
            let phase = (time * 1.6).rem_euclid(1.0) as f32;
            for dot in 0..DOTS {
                let offset = dot as f32 / DOTS as f32;
                let gap = (phase - offset).abs();
                let distance = gap.min(1.0 - gap);
                let alpha = (1.0 - distance * 2.0).clamp(0.0, 1.0);
                let angle = std::f32::consts::TAU * offset;
                let pos = center + egui::vec2(angle.cos(), angle.sin()) * 6.0;
                ui.painter().circle_filled(
                    pos,
                    1.2,
                    egui::Color32::from_white_alpha((40.0 + 215.0 * alpha) as u8),
                );
            }
        }
    }

    response
}

/// Dibuja un botón de cierre compacto con trazo vectorial en forma de X (independiente de fuentes).
pub fn icon_close_button(
    ui: &mut egui::Ui,
    hover_text: &str,
    theme: &crate::theme::Theme,
) -> egui::Response {
    let size = egui::vec2(18.0, 18.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hover_t = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12);
    if hover_t > 0.001 {
        ui.painter().rect_filled(rect, egui::Rounding::same(3.0), theme.badge_bg.gamma_multiply(hover_t));
    }
    let color = crate::theme::lerp_color(
        theme.text_muted,
        theme.danger,
        hover_t,
    );
    let center = rect.center();
    let h = 4.0;
    let stroke = egui::Stroke::new(1.2_f32, color);
    ui.painter().line_segment([center + egui::vec2(-h, -h), center + egui::vec2(h, h)], stroke);
    ui.painter().line_segment([center + egui::vec2(-h, h), center + egui::vec2(h, -h)], stroke);
    response.on_hover_text(hover_text)
}

/// Dibuja un botón compacto de colapso con trazo vectorial: triángulo con una raya horizontal (estilo VS Code collapse-all).
pub fn icon_collapse_button(
    ui: &mut egui::Ui,
    hover_text: &str,
    theme: &crate::theme::Theme,
) -> egui::Response {
    let size = egui::vec2(18.0, 18.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hover_t = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12);
    if hover_t > 0.001 {
        ui.painter().rect_filled(rect, egui::Rounding::same(3.0), theme.badge_bg.gamma_multiply(hover_t));
    }
    let color = crate::theme::lerp_color(theme.text_muted, theme.text, hover_t);
    let center = rect.center();
    let stroke = egui::Stroke::new(1.4_f32, color);

    // Raya horizontal superior
    ui.painter().line_segment(
        [center + egui::vec2(-5.0, -3.5), center + egui::vec2(5.0, -3.5)],
        stroke,
    );

    // Triángulo que apunta hacia abajo
    let tri_top_y = center.y - 0.5;
    let tri_bottom_y = center.y + 4.5;
    let tri_half_w = 4.0;
    let points = vec![
        egui::pos2(center.x - tri_half_w, tri_top_y),
        egui::pos2(center.x + tri_half_w, tri_top_y),
        egui::pos2(center.x, tri_bottom_y),
    ];
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));

    response.on_hover_text(hover_text)
}

/// T1 (v0.2.78): botón compacto de colapso del dock inferior. Dibuja sólo
/// un triángulo relleno apuntando hacia abajo (sin texto ni glifo de fuente),
/// con el mismo hover animado que `icon_close_button`.
pub fn icon_triangle_down_button(
    ui: &mut egui::Ui,
    hover_text: &str,
    theme: &crate::theme::Theme,
) -> egui::Response {
    let size = egui::vec2(18.0, 18.0);
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let hover_t = ui.ctx().animate_bool_with_time(response.id, response.hovered(), 0.12);
    if hover_t > 0.001 {
        ui.painter().rect_filled(rect, egui::Rounding::same(3.0), theme.badge_bg.gamma_multiply(hover_t));
    }
    let color = crate::theme::lerp_color(theme.text_muted, theme.text, hover_t);
    let center = rect.center();
    let tri_top_y = center.y - 4.5;
    let tri_bottom_y = center.y + 4.5;
    let tri_half_w = 4.5;
    let points = vec![
        egui::pos2(center.x - tri_half_w, tri_top_y),
        egui::pos2(center.x + tri_half_w, tri_top_y),
        egui::pos2(center.x, tri_bottom_y),
    ];
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::NONE,
    ));
    response.on_hover_text(hover_text)
}

/// Bordes invisibles en los 4 lados + 4 esquinas de la ventana, para
/// poder seguir redimensionando arrastrando el borde con el mouse
/// ahora que le sacamos la decoración nativa (que era la que hacía
/// esto automáticamente antes).
pub fn draw_resize_handles(ctx: &egui::Context) {
    const BORDER: f32 = 6.0;
    const CORNER: f32 = 12.0;

    let rect = ctx.input(|i| i.screen_rect());

    let handles: [(&str, egui::Rect, egui::CursorIcon, egui::ResizeDirection); 8] = [
        (
            "resize_n",
            egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), BORDER)),
            egui::CursorIcon::ResizeNorth,
            egui::ResizeDirection::North,
        ),
        (
            "resize_s",
            egui::Rect::from_min_size(
                egui::pos2(rect.min.x, rect.max.y - BORDER),
                egui::vec2(rect.width(), BORDER),
            ),
            egui::CursorIcon::ResizeSouth,
            egui::ResizeDirection::South,
        ),
        (
            "resize_w",
            egui::Rect::from_min_size(rect.min, egui::vec2(BORDER, rect.height())),
            egui::CursorIcon::ResizeWest,
            egui::ResizeDirection::West,
        ),
        (
            "resize_e",
            egui::Rect::from_min_size(
                egui::pos2(rect.max.x - BORDER, rect.min.y),
                egui::vec2(BORDER, rect.height()),
            ),
            egui::CursorIcon::ResizeEast,
            egui::ResizeDirection::East,
        ),
        (
            "resize_nw",
            egui::Rect::from_min_size(rect.min, egui::vec2(CORNER, CORNER)),
            egui::CursorIcon::ResizeNorthWest,
            egui::ResizeDirection::NorthWest,
        ),
        (
            "resize_ne",
            egui::Rect::from_min_size(
                egui::pos2(rect.max.x - CORNER, rect.min.y),
                egui::vec2(CORNER, CORNER),
            ),
            egui::CursorIcon::ResizeNorthEast,
            egui::ResizeDirection::NorthEast,
        ),
        (
            "resize_sw",
            egui::Rect::from_min_size(
                egui::pos2(rect.min.x, rect.max.y - CORNER),
                egui::vec2(CORNER, CORNER),
            ),
            egui::CursorIcon::ResizeSouthWest,
            egui::ResizeDirection::SouthWest,
        ),
        (
            "resize_se",
            egui::Rect::from_min_size(
                egui::pos2(rect.max.x - CORNER, rect.max.y - CORNER),
                egui::vec2(CORNER, CORNER),
            ),
            egui::CursorIcon::ResizeSouthEast,
            egui::ResizeDirection::SouthEast,
        ),
    ];

    for (id, handle_rect, cursor, direction) in handles {
        egui::Area::new(egui::Id::new(id))
            .fixed_pos(handle_rect.min)
            .order(egui::Order::Foreground)
            .interactable(true)
            .show(ctx, |ui| {
                let response = ui.allocate_rect(handle_rect, egui::Sense::drag());
                if response.hovered() {
                    ctx.set_cursor_icon(cursor);
                }
                if response.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
                }
            });
    }
}

/// UI-2 (v0.2.20): alto de la barra de título unificada (Tier 1).
pub const TITLE_BAR_HEIGHT: f32 = 36.0;

/// UI-2 (v0.2.20): alto de la franja de pestañas y breadcrumb (Tier 2).
pub const TAB_STRIP_HEIGHT: f32 = 30.0;

/// UI-2 (v0.2.20): segmentos del breadcrumb del archivo activo. Si el
/// archivo cuelga de la raíz de trabajo, muestra la ruta relativa; si no,
/// las últimas 3 partes para no desbordar la barra con rutas absolutas.
pub fn breadcrumb_segments(file: &std::path::Path, root: &std::path::Path) -> Vec<String> {
    use std::path::Component;
    let normal_parts = |path: &std::path::Path| -> Vec<String> {
        path.components()
            .filter_map(|c| match c {
                Component::Normal(s) => s.to_str().map(str::to_string),
                _ => None,
            })
            .collect()
    };
    match file.strip_prefix(root) {
        Ok(relative) => normal_parts(relative),
        Err(_) => {
            let all = normal_parts(file);
            let start = all.len().saturating_sub(3);
            all[start..].to_vec()
        }
    }
}

/// UI-4 (v0.2.22): alto estándar de la barra de estado inferior con micro-píldoras.
pub const STATUS_BAR_HEIGHT: f32 = 22.0;

/// UI-4 (v0.2.22): micro-contenedor en forma de píldora para la barra de estado.
pub fn status_pill(
    ui: &mut egui::Ui,
    text: impl Into<egui::WidgetText>,
    theme: &crate::theme::Theme,
) -> egui::Response {
    egui::Frame::none()
        .fill(theme.badge_bg)
        .rounding(egui::Rounding::same(4.0))
        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| {
            ui.add(egui::Label::new(text).wrap(false));
        })
        .response
}

/// Carapace S3.2: etiqueta en Geist SemiBold (peso real, sin el negrita
/// simulado de dos pasadas que usaba la UI-2).
pub fn bold_label(
    ui: &mut egui::Ui,
    text: &str,
    color: egui::Color32,
    size: f32,
    sense: egui::Sense,
) -> egui::Response {
    let font = crate::fonts::ui_semibold(ui, size);
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_owned(), font, color));
    let (rect, response) = ui.allocate_exact_size(galley.size(), sense);
    ui.painter().galley(rect.min, galley, color);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// UI-2: barra de título (36 px) + franja de pestañas (30 px) = 66 px,
    /// frente a los 94 px que sumaban los tres paneles superiores.
    #[test]
    fn header_tiers_add_up_to_66px() {
        assert_eq!(TITLE_BAR_HEIGHT + TAB_STRIP_HEIGHT, 66.0);
    }

    /// UI-2: el breadcrumb muestra la ruta relativa a la raíz de trabajo.
    #[test]
    fn breadcrumb_uses_path_relative_to_root() {
        let segments = breadcrumb_segments(
            Path::new("/proj/karkinos/src/main.rs"),
            Path::new("/proj"),
        );
        assert_eq!(segments, vec!["karkinos", "src", "main.rs"]);
    }

    /// UI-2: fuera de la raíz, solo las últimas 3 partes para no desbordar la barra.
    #[test]
    fn breadcrumb_outside_root_keeps_last_three_parts() {
        let segments = breadcrumb_segments(Path::new("/a/b/c/d/file.rs"), Path::new("/otro"));
        assert_eq!(segments, vec!["c", "d", "file.rs"]);
    }

    /// UI-4 (v0.2.22): altura estándar de la barra de estado es de 22 px.
    #[test]
    fn status_bar_height_is_22px() {
        assert_eq!(STATUS_BAR_HEIGHT, 22.0);
    }
}