use std::path::PathBuf;

use eframe::egui;

use crate::app::{picker_should_stay_open, EditorApp, FileMenuAction, PickerNewItemKind};
use crate::title_bar::{draw_resize_handles, icon_close_button, icon_triangle_down_button, title_bar_icon_button, TitleBarIcon};
use crate::util::{format_size, request_close};
use crate::LOGO_BYTES;

// Métodos de EditorApp que dibujan cosas con egui. La lógica de
// negocio (abrir/guardar/deshacer) vive en app.rs — Rust permite
// repartir los métodos de un mismo struct en varios `impl` de
// distintos archivos, así que acá van los que necesitan `egui`.
impl EditorApp {
    /// Popup del explorador de archivos (carpetas + archivos del
    /// browse_dir actual), posicionado debajo del botón "Abrir…".
    /// A diferencia de egui::ComboBox, se mantiene abierto mientras
    /// se navega de carpeta en carpeta: cada frame re-dibuja el
    /// listado de la carpeta actual (cached_list_dir refresca solo
    /// si cambió la carpeta o su mtime).
    fn show_picker_popup(&mut self, ctx: &egui::Context) {
        if !self.picker_open {
            return;
        }
        // Esc cancela la creación inline si hay una; si no, cierra el popup.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if self.picker_new_kind.is_some() {
                self.picker_new_kind = None;
                self.picker_new_name.clear();
            } else {
                self.picker_open = false;
            }
            return;
        }

        let button_rect = self.picker_button_rect;
        let pos = button_rect
            .map(|r| r.left_bottom())
            .unwrap_or_else(|| ctx.screen_rect().left_top() + egui::vec2(10.0, 34.0));
        let theme = self.base_theme();

        let dir_label = format!("📂 {}", self.doc.browse_dir.display());
        let mut navigate_to: Option<PathBuf> = None;
        let mut open_file: Option<PathBuf> = None;
        let mut new_kind_request: Option<PickerNewItemKind> = None;
        let mut submit_new_item = false;
        let mut cancel_new_item = false;

        let area_response = egui::Area::new(egui::Id::new("file_picker_popup"))
            .order(egui::Order::Foreground)
            .constrain(true)
            .fixed_pos(pos)
            .pivot(egui::Align2::LEFT_TOP)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_min_width(280.0);
                    egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                        ui.label(&dir_label);
                        ui.separator();

                        // v0.2.52: crear archivos/carpetas sin salir del popup.
                        ui.horizontal(|ui| {
                            if ui.button("📄+ New File").clicked() {
                                new_kind_request = Some(PickerNewItemKind::File);
                            }
                            if ui.button("📁+ New Folder").clicked() {
                                new_kind_request = Some(PickerNewItemKind::Folder);
                            }
                        });
                        if let Some(kind) = self.picker_new_kind {
                            let hint = match kind {
                                PickerNewItemKind::File => "New file name",
                                PickerNewItemKind::Folder => "New folder name",
                            };
                            ui.horizontal(|ui| {
                                let input = ui.add_sized(
                                    [(ui.available_width() - 28.0).max(80.0), 22.0],
                                    egui::TextEdit::singleline(&mut self.picker_new_name)
                                        .id_source("picker_new_item_input")
                                        .hint_text(hint),
                                );
                                if !input.has_focus() && self.picker_new_name.is_empty() {
                                    input.request_focus();
                                }
                                if input.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    submit_new_item = true;
                                }
                                if icon_close_button(ui, "Cancel", &theme).clicked() {
                                    cancel_new_item = true;
                                }
                            });
                        }
                        ui.separator();

                        // Subir a la carpeta padre (si existe).
                        if let Some(parent) = self.doc.browse_dir.parent() {
                            if ui.selectable_label(false, ".. (Parent directory)").clicked() {
                                navigate_to = Some(parent.to_path_buf());
                            }
                        }

                        // Caché del listado (ver cached_list_dir en
                        // app.rs): sin read_dir por frame.
                        let (dirs, files) = self.doc.cached_list_dir();

                        for name in &dirs {
                            if ui.selectable_label(false, format!("📁 {}", name)).clicked() {
                                navigate_to = Some(self.doc.browse_dir.join(name));
                            }
                        }
                        for name in &files {
                            if ui.selectable_label(false, name).clicked() {
                                open_file = Some(self.doc.browse_dir.join(name));
                            }
                        }
                        if dirs.is_empty() && files.is_empty() {
                            ui.label("(empty directory)");
                        }
                    });
                });
            });

        // v0.2.52: abrir el input inline o crear/cancelar el ítem pendiente.
        if let Some(kind) = new_kind_request {
            self.picker_new_kind = Some(kind);
            self.picker_new_name.clear();
        }
        if submit_new_item {
            let _ = self.picker_create_item();
        }
        if cancel_new_item {
            self.picker_new_kind = None;
            self.picker_new_name.clear();
        }

        // Elegir un ARCHIVO cierra el popup (ya se abrió en el
        // editor): es el objetivo final del selector.
        if let Some(dir) = navigate_to {
            self.doc.browse_dir = dir;
        }
        if let Some(path) = open_file {
            self.picker_open = false;
            self.open_path(path);
        }

        // Click COMPLETO afuera del popup (y que no sea el propio
        // toggle del botón): cerrar. La decisión va por el helper
        // puro picker_should_stay_open (testeable).
        let (any_click, click_pos) =
            ctx.input(|i| (i.pointer.any_click(), i.pointer.interact_pos()));
        if any_click {
            if let Some(click_pos) = click_pos {
                if !picker_should_stay_open(
                    click_pos,
                    Some(area_response.response.rect),
                    button_rect,
                ) {
                    self.picker_open = false;
                }
            }
        }
    }

    /// Dibuja la ventana emergente de progreso mientras haya un
    /// guardado en curso, y la cierra sola cuando termina.
    fn show_save_progress(&mut self, ctx: &egui::Context) {
        let Some(progress) = &self.doc.save_progress else {
            return;
        };
        let (written, total, done) = {
            // S5: si el hilo de guardado paniqueó con el lock tomado,
            // el mutex queda envenenado; recuperamos el estado interno
            // en vez de tumbar la UI.
            let p = progress.lock().unwrap_or_else(|e| e.into_inner());
            (p.written, p.total, p.done)
        };

        let fraction = if total == 0 { 1.0 } else { written as f32 / total as f32 };

        egui::Window::new("Saving…")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(280.0);
                ui.add(egui::ProgressBar::new(fraction.clamp(0.0, 1.0)).show_percentage());
                ui.label(format!("{} / {}", format_size(written), format_size(total)));
            });

        // Mientras esté guardando, seguimos pidiendo repintar cada
        // frame — si no, la barra de progreso quedaría congelada
        // hasta que el usuario mueva el mouse o toque algo.
        ctx.request_repaint();

        let mut save_ok = false;
        if done {
            // S1/S2/S3: cerrar el guardado — refresca el mtime
            // recordado (¡el disco acaba de cambiar!), recalcula
            // `dirty` comparando el buffer con lo que se escribió y,
            // si falló, restaura el `current_file` anterior. Un
            // guardado fallido cancela además el "cerrar tras
            // guardar" para no matar la ventana encima de un error.
            save_ok = self.doc.finish_save();
            // v0.2.51: al guardar, el journal de esa pestaña deja de
            // ser necesario. Se borra apenas termina la escritura.
            if save_ok {
                self.cleanup_recovery_for_active_tab();
            }
        } else {
            ctx.request_repaint();
        }

        // S1: si el usuario pidió guardar-Y-cerrar desde el diálogo y
        // el guardado terminó bien, se revisa si quedan pestañas sucias antes de cerrar.
        // S2: si el buffer cambió durante el guardado el documento
        // sigue sucio, así que tampoco se cierra (se perdería esa edición).
        if self.doc.close_after_save && self.doc.save_progress.is_none() {
            self.doc.close_after_save = false;
            if save_ok && !self.doc.dirty {
                if let Some(next_dirty) = self.doc.first_dirty_tab_index() {
                    self.switch_tab(next_dirty);
                    self.doc.close_pending = true;
                } else {
                    request_close(ctx, &mut self.doc.closing_since);
                }
            }
        }
        // S3: si se pidió guardar y cerrar una pestaña puntual
        if let Some(target_idx) = self.doc.tab_close_after_save {
            if self.doc.save_progress.is_none() {
                self.doc.tab_close_after_save = None;
                self.close_tab(target_idx);
            }
        }
        // S8: si el usuario pidió guardar-Y-nuevo desde el diálogo y
        // el guardado terminó bien, limpiamos el editor para el nuevo documento.
        if self.doc.new_after_save && self.doc.save_progress.is_none() {
            self.doc.new_after_save = false;
            self.new_document();
        }
    }

    /// S1 / S8: ventana de confirmación "¿cerrar con cambios sin
    /// guardar?" o "¿nuevo con cambios sin guardar?", visible mientras
    /// `close_pending` o `new_doc_pending`. Tres caminos:
    /// Guardar (guarda y procede al terminar), Descartar (procede sin
    /// guardar) y Cancelar (vuelve al editor sin tocar nada). NADA
    /// mata el proceso mientras el diálogo esté abierto.
    fn show_close_confirm(&mut self, ctx: &egui::Context) {
        if !self.doc.close_pending && !self.doc.new_doc_pending {
            return;
        }
        // Esc = Cancelar, convención universal de diálogos.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.doc.cancel_close();
            return;
        }
        let is_new = self.doc.new_doc_pending;
        let dirty_count = self.doc.dirty_tabs_count();
        let title = if is_new { "New Document" } else { "Unsaved Changes" };
        let doc_name = self
            .doc
            .tabs
            .get(self.doc.active_tab)
            .map(|t| t.display_title())
            .unwrap_or_else(|| "this document".to_string());

        let prompt = if is_new {
            "You have unsaved changes. Do you want to save before creating a new document?".to_string()
        } else if dirty_count > 1 {
            format!(
                "You have {} tabs with unsaved changes.\nDo you want to save \"{}\" before quitting?",
                dirty_count, doc_name
            )
        } else {
            format!(
                "You have unsaved changes in \"{}\".\nDo you want to save before quitting?",
                doc_name
            )
        };

        let mut open = true;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.set_min_width(320.0);
                ui.label(prompt);
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        if is_new {
                            self.doc.confirm_new_doc_save();
                        } else {
                            self.doc.confirm_close_save();
                        }
                    }
                    if ui.button("Discard").clicked() {
                        if is_new {
                            self.doc.new_doc_pending = false;
                            self.new_document();
                        } else {
                            self.doc.confirm_close_discard();
                            // v0.2.51: un descarte explícito invalida el
                            // journal; no debe reaparecer al reabrir.
                            self.cleanup_recovery_for_dirty_tabs();
                            self.doc.dirty = false;
                            if let Some(tab) = self.doc.tabs.get_mut(self.doc.active_tab) {
                                tab.dirty = false;
                            }
                            if let Some(next_dirty) = self.doc.first_dirty_tab_index() {
                                self.switch_tab(next_dirty);
                                self.doc.close_pending = true;
                            } else {
                                request_close(ctx, &mut self.doc.closing_since);
                            }
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        self.doc.cancel_close();
                    }
                });
            });
        if !open {
            // La X del propio diálogo cuenta como Cancelar.
            self.doc.cancel_close();
        }
    }

    /// T4 (S2/S5): diálogo con el resultado de la actualización. Éxito →
    /// "Karkinos vX.Y.Z is installed. Restart now?" con `Restart` / `Later`
    /// (y el aviso de pestañas sin guardar antes de reiniciar). Error → el
    /// mensaje tal cual, sin haber tocado el ejecutable.
    fn show_update_result(&mut self, ctx: &egui::Context) {
        let Some(outcome) = self.updates.result().cloned() else {
            return;
        };

        match outcome {
            crate::update_service::InstallOutcome::Failed { message } => {
                let mut close = false;
                egui::Window::new("Update Failed")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.set_min_width(340.0);
                        ui.label(message);
                        ui.add_space(6.0);
                        if ui.button("OK").clicked() {
                            close = true;
                        }
                    });
                if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    // Cerrar el diálogo NO descarta la actualización: el
                    // botón sigue ahí para reintentar.
                    self.updates.dismiss_result();
                }
            }
            crate::update_service::InstallOutcome::Installed { .. } => {
                let Some(prompt) = self.update_restart_prompt() else {
                    return;
                };
                let mut restart = false;
                let mut later = false;
                egui::Window::new("Update Installed")
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                    .show(ctx, |ui| {
                        ui.set_min_width(360.0);
                        ui.label(prompt);
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("Restart").clicked() {
                                restart = true;
                            }
                            if ui.button("Later").clicked() {
                                later = true;
                            }
                        });
                    });
                if restart {
                    self.restart_after_update(ctx);
                } else if later || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                    self.updates.dismiss_result();
                }
            }
        }
    }

    /// S8 (Etapa 2) / S3: Diálogo de confirmación para cerrar pestaña con cambios sin guardar.
    fn show_tab_close_confirm(&mut self, ctx: &egui::Context) {
        let Some(idx) = self.doc.tab_close_pending else {
            return;
        };
        let mut save_and_close = false;
        let mut discard = false;
        let mut cancel = false;

        let title = self
            .doc
            .tabs
            .get(idx)
            .map(|t| t.display_title())
            .unwrap_or_default();

        egui::Window::new("Close Tab")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(format!("Tab \"{}\" has unsaved changes.", title));
                ui.label("Do you want to save changes before closing it?");
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        save_and_close = true;
                    }
                    if ui.button("Discard").clicked() {
                        discard = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if save_and_close {
            self.doc.tab_close_pending = None;
            if idx != self.doc.active_tab {
                self.switch_tab(idx);
            }
            self.doc.tab_close_after_save = Some(idx);
            self.save_document();
        } else if discard {
            self.doc.tab_close_pending = None;
            if idx == self.doc.active_tab {
                self.doc.dirty = false;
            }
            if let Some(tab) = self.doc.tabs.get_mut(idx) {
                tab.dirty = false;
            }
            self.close_tab(idx);
        } else if cancel || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.doc.tab_close_pending = None;
        }
    }

    /// Diálogo modal para solicitar nombre al guardar un archivo sin nombre.
    fn show_save_name_dialog(&mut self, ctx: &egui::Context) {
        if !self.doc.save_name_pending {
            return;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.doc.cancel_save_name();
            return;
        }

        let theme = self.theme();
        let mut apply = false;
        let mut cancel = false;
        let mut is_open = true;

        egui::Window::new("Save File")
            .open(&mut is_open)
            .collapsible(false)
            .resizable(false)
            .default_width(380.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label("Enter a name for this file:");
                ui.label(
                    egui::RichText::new("(If left blank, it will be saved as untitled.txt)")
                        .color(theme.text_muted)
                        .small(),
                );
                ui.add_space(4.0);

                let field = ui.add_sized(
                    [ui.available_width(), 24.0],
                    egui::TextEdit::singleline(&mut self.doc.save_name_input)
                        .hint_text("untitled.txt"),
                );
                field.request_focus();

                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    apply = true;
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Save").clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if !is_open || cancel {
            self.doc.cancel_save_name();
        } else if apply {
            self.doc.confirm_save_name();
        }
    }

    /// S4 (Rust IDE): Modal popup for Quick Fixes & Code Actions (Ctrl+. / Alt+Enter)
    /// UI-3 (v0.2.21): velo a pantalla completa mientras hay un modal activo.
    /// Es un área de `Order::Middle` sin interacción, creada antes de la
    /// tarjeta: egui dibuja las áreas en su orden de memoria, así que la
    /// tarjeta queda encima. Una capa sin área caería en un orden no
    /// determinista junto a los paneles de fondo.
    fn paint_modal_backdrop(ctx: &egui::Context, theme: &crate::theme::Theme) {
        let id = egui::Id::new("modal_backdrop");
        let _ = egui::Area::new(id)
            .order(egui::Order::Middle)
            .interactable(false)
            .fixed_pos(egui::Pos2::ZERO)
            .show(ctx, |_ui| {});
        ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, id))
            .rect_filled(ctx.screen_rect(), 0.0, theme.backdrop());
    }

    /// Carapace S4/S7: controles de apariencia (tema, opacidad de ventana y
    /// reducir movimiento). Los usan el menú File → Appearance y el botón de
    /// ajustes del rail; los cambios se aplican en vivo.
    pub(crate) fn appearance_controls(&mut self, ui: &mut egui::Ui) {
        let theme = self.theme();
        ui.set_min_width(240.0);
        ui.label(
            egui::RichText::new("Theme")
                .color(theme.text_muted)
                .size(crate::theme::type_scale::SECONDARY),
        );
        for mode in crate::theme::ThemeMode::ALL {
            if ui.radio(self.theme_mode == mode, mode.name()).clicked() {
                self.theme_mode = mode;
            }
        }
        // Temas de las extensiones instaladas (spec S7).
        if !self.extension_catalog.themes.is_empty() {
            ui.label(
                egui::RichText::new("From extensions")
                    .color(theme.text_muted)
                    .size(crate::theme::type_scale::SECONDARY),
            );
            let mut chosen = None;
            for ext_theme in &self.extension_catalog.themes {
                if ui
                    .radio(self.theme_mode == ext_theme.mode, ext_theme.label.as_str())
                    .on_hover_text(ext_theme.package.as_str())
                    .clicked()
                {
                    chosen = Some(ext_theme.key.clone());
                }
            }
            if let Some(key) = chosen {
                self.apply_extension_theme(&key);
            }
        }
        ui.separator();
        ui.label(
            egui::RichText::new("Window opacity")
                .color(theme.text_muted)
                .size(crate::theme::type_scale::SECONDARY),
        );
        let mut opacity = self.window_opacity;
        let slider = egui::Slider::new(
            &mut opacity,
            crate::theme::OPACITY_MIN..=crate::theme::OPACITY_MAX,
        )
        .step_by(crate::theme::OPACITY_STEP as f64)
        .custom_formatter(|v, _| format!("{}%", (v * 100.0).round() as u32))
        .custom_parser(|s| {
            s.trim()
                .trim_end_matches('%')
                .trim()
                .parse::<f64>()
                .ok()
                .map(|v| if v > 1.0 { v / 100.0 } else { v })
        });
        if ui.add(slider).changed() {
            self.set_window_opacity(opacity);
        }
        ui.label(
            egui::RichText::new(appearance_opacity_hint(crate::util::is_wsl()))
                .color(theme.text_muted)
                .size(crate::theme::type_scale::STATUS),
        );
        ui.separator();
        if ui.checkbox(&mut self.reduce_motion, "Reduce motion").changed() {
            self.doc.status = if self.reduce_motion {
                "Reduce motion: on".to_string()
            } else {
                "Reduce motion: off".to_string()
            };
        }
    }

    /// UI-3 (v0.2.21): pastilla de atajo de teclado, p. ej. "ESC to close".
    fn kbd_hint(ui: &mut egui::Ui, text: &str, theme: &crate::theme::Theme) {
        egui::Frame::none()
            .fill(theme.badge_bg)
            .rounding(egui::Rounding::same(4.0))
            .inner_margin(egui::Margin::symmetric(6.0, 2.0))
            .show(ui, |ui| {
                ui.label(egui::RichText::new(text).color(theme.text_muted).size(crate::theme::type_scale::STATUS));
            });
    }

    fn show_code_actions_modal(&mut self, ctx: &egui::Context) {
        if !self.lsp.code_actions_menu_open {
            return;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.lsp.code_actions_menu_open = false;
            return;
        }

        let theme = self.base_theme();
        let mut applied_action = None;
        let mut close_modal = false;

        // UI-3 (v0.2.21): tarjeta flotante sin barra de título; el título
        // pasa a ser una línea muted dentro de la tarjeta.
        egui::Window::new("code_actions_modal")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
            .min_width(420.0)
            .max_width(420.0)
            .frame(crate::theme::modal_card_frame(&theme))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("💡 Quick Fix / Code Actions (Ctrl+.)")
                        .color(theme.text_muted)
                        .size(crate::theme::type_scale::SECONDARY),
                );
                ui.add_space(6.0);

                if self.lsp.code_actions.is_empty() {
                    ui.label("No quick fixes or assists available at cursor.");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("Close").clicked() {
                            close_modal = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            Self::kbd_hint(ui, "ESC to close", &theme);
                        });
                    });
                } else {
                    ui.label(egui::RichText::new("Select an assist to apply:").small());
                    ui.add_space(4.0);

                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for (idx, action) in self.lsp.code_actions.iter().enumerate() {
                            let is_pref = if action.is_preferred == Some(true) { "★ " } else { "" };
                            let kind_badge = action.kind.as_deref().unwrap_or("assist");
                            let text = format!("{}[{}] {}", is_pref, kind_badge, action.title);

                            if ui
                                .add_sized([ui.available_width(), 26.0], egui::Button::new(text))
                                .clicked()
                            {
                                applied_action = Some(idx);
                            }
                        }
                    });

                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button("Cancel").clicked() {
                            close_modal = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            Self::kbd_hint(ui, "ESC to close", &theme);
                        });
                    });
                }
            });

        if let Some(idx) = applied_action {
            self.apply_code_action(idx);
        } else if close_modal {
            self.lsp.code_actions_menu_open = false;
        }
    }

    /// S4 (Rust IDE): Modal dialog for symbol renaming (Shift+F6)
    fn show_rename_dialog(&mut self, ctx: &egui::Context) {
        if !self.lsp.rename_dialog_open {
            return;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.lsp.rename_dialog_open = false;
            return;
        }

        let theme = self.base_theme();
        let mut apply = false;
        let mut cancel = false;

        // UI-3 (v0.2.21): tarjeta flotante sin barra de título.
        egui::Window::new("rename_modal")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
            .min_width(380.0)
            .max_width(380.0)
            .frame(crate::theme::modal_card_frame(&theme))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("✏ Rename Symbol (Shift+F6)")
                        .color(theme.text_muted)
                        .size(crate::theme::type_scale::SECONDARY),
                );
                ui.add_space(4.0);
                ui.label("Enter new name for symbol:");
                ui.add_space(4.0);

                let field = ui.add_sized(
                    [ui.available_width(), 24.0],
                    egui::TextEdit::singleline(&mut self.lsp.rename_input).hint_text("New symbol name"),
                );
                field.request_focus();

                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    apply = true;
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button("Rename").clicked() {
                        apply = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                    // A la derecha; el primero agregado queda más a la derecha.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        Self::kbd_hint(ui, "↵ to rename", &theme);
                        Self::kbd_hint(ui, "ESC to cancel", &theme);
                    });
                });
            });

        if cancel {
            self.lsp.rename_dialog_open = false;
        } else if apply {
            let name = self.lsp.rename_input.clone();
            self.lsp.rename_dialog_open = false;
            self.request_rename(&name);
        }
    }

    /// Cierre de ventana con puertas de datos: si hay cambios sin
    /// guardar (en la pestaña activa o en cualquier otra) o un guardado
    /// en pleno vuelo, NO cierra nada — planta el diálogo S1 y, si el cierre
    /// vino del sistema (X/Alt+F4 del WM), lo cancela para que la ventana
    /// siga viva mientras el usuario decide. Sin cambios: cierre de toda la vida.
    /// T2 (S4): `pub(crate)` para que el menú File (app.rs) pueda cerrar
    /// la ventana con las mismas puertas de datos.
    pub(crate) fn try_close(&mut self, ctx: &egui::Context) {
        self.sync_active_to_tab();

        // T4b: un cierre forzado (reinicio tras actualizar, ya confirmado
        // por el usuario) se salta las puertas de datos: no vuelve a
        // preguntar por las pestañas sucias.
        let outcome = crate::util::close_outcome(
            self.force_close,
            self.doc.all_dirty_tabs_are_empty(),
            self.doc.save_progress.is_some(),
        );

        match outcome {
            // Sin nada que perder (o con el cierre ya confirmado): salimos
            // de inmediato sin diálogo.
            crate::util::CloseOutcome::Close | crate::util::CloseOutcome::ForceClose => {
                request_close(ctx, &mut self.doc.closing_since);
            }
            crate::util::CloseOutcome::Confirm => {
                if let Some(dirty_idx) = self.doc.first_dirty_tab_index() {
                    if dirty_idx != self.doc.active_tab {
                        self.switch_tab(dirty_idx);
                    }
                    self.doc.close_pending = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                } else if self.doc.save_progress.is_some() {
                    self.doc.close_pending = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                } else {
                    request_close(ctx, &mut self.doc.closing_since);
                }
            }
        }
    }

    /// Barra lateral de navegación (v0.2.33): explorador, búsqueda global,
    /// extensiones, consola Cargo y debugger. Reemplaza la ausencia de una
    /// barra izquierda que el blueprint de F6 daba por hecha.
    fn show_activity_bar(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        // UI-8 (v0.2.38 / v0.2.39): indicador de herramienta activa en la barra lateral unificada.
        let explorer_active = self.sidebar_tab == crate::app::SidebarTab::Explorer;
        let search_active = self.sidebar_tab == crate::app::SidebarTab::Search;
        let symbols_active = self.sidebar_tab == crate::app::SidebarTab::Symbols;
        let source_control_active =
            self.sidebar_tab == crate::app::SidebarTab::SourceControl;
        let extensions_active =
            self.sidebar_tab == crate::app::SidebarTab::Extensions;
        let cargo_active = self.cargo.panel_open && self.cargo.active_tab != 2;
        let debug_active = self.cargo.panel_open && self.cargo.active_tab == 2;

        // Carapace S5.3: el rail es una placa de 40 px con dos grupos: las
        // vistas del sidebar arriba y las utilidades (dock, depurador,
        // opacidad y apariencia) abajo, así no queda una columna vacía.
        let mut settings_rect: Option<egui::Rect> = None;
        egui::SidePanel::left("activity_bar")
            // Carapace: las costuras separan las placas; sin líneas de egui.
            .show_separator_line(false)
            .exact_width(RAIL_WIDTH + crate::theme::SEAM)
            .resizable(false)
            .frame(
                theme
                    .plate_frame(
                        theme.surface_bg,
                        egui::Margin {
                            left: crate::theme::SEAM,
                            right: 0.0,
                            top: 0.0,
                            bottom: 0.0,
                        },
                    )
                    .inner_margin(egui::Margin::symmetric(4.0, 6.0)),
            )
            .show(ctx, |ui| {
                let tool = |ui: &mut egui::Ui, icon: &str, active: bool| -> egui::Response {
                        let (rect, response) =
                            ui.allocate_exact_size(egui::vec2(RAIL_ITEM, RAIL_ITEM), egui::Sense::click());
                        let hover_t = ui
                            .ctx()
                            .animate_bool_with_time(response.id, response.hovered(), 0.15);
                        if active {
                            ui.painter().rect_filled(
                                rect,
                                egui::Rounding::same(crate::theme::radius::CONTROL),
                                theme.elevated_bg,
                            );
                        } else if hover_t > 0.001 {
                            ui.painter().rect_filled(
                                rect,
                                egui::Rounding::same(crate::theme::radius::CONTROL),
                                theme.badge_bg.gamma_multiply(hover_t),
                            );
                        }
                        if response.has_focus() {
                            // Anillo de 2 px alineado a píxeles (sin borde difuso).
                            let ppp = ui.ctx().pixels_per_point();
                            ui.painter().rect_stroke(
                                crate::theme::crisp_stroke_rect(rect.expand(2.0), 2.0, ppp),
                                egui::Rounding::same(crate::theme::radius::CONTROL + 1.0),
                                egui::Stroke::new(2.0_f32, theme.accent),
                            );
                        }
                        let text_color = if active {
                            theme.accent
                        } else {
                            crate::theme::lerp_color(theme.text_muted, theme.text, hover_t)
                        };
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            icon,
                            egui::FontId::proportional(16.0),
                            text_color,
                        );
                        response
                    };
                ui.vertical_centered(|ui| {

                    if tool(ui, "📁", explorer_active)
                        .on_hover_text("Explorer")
                        .clicked()
                    {
                        self.toggle_explorer();
                    }
                    if tool(ui, "🔎", search_active)
                        .on_hover_text("Search in Workspace (Ctrl+Shift+F)")
                        .clicked()
                    {
                        self.open_workspace_search();
                    }
                    if tool(ui, "ƒ", symbols_active)
                        .on_hover_text("Document Symbols (Ctrl+Shift+O)")
                        .clicked()
                    {
                        self.open_symbol_picker();
                    }
                    // v0.2.42: Source Control con badge de cambios pendientes.
                    let source_control = tool(ui, "🌿", source_control_active)
                        .on_hover_text("Source Control (Ctrl+Shift+G)");
                    if !self.git_ui.entries.is_empty() {
                        let count = self.git_ui.entries.len();
                        let badge = egui::Rect::from_center_size(
                            egui::pos2(
                                source_control.rect.right() - 6.0,
                                source_control.rect.top() + 7.0,
                            ),
                            egui::vec2(14.0, 14.0),
                        );
                        ui.painter().circle_filled(badge.center(), 7.0, theme.accent);
                        ui.painter().text(
                            badge.center(),
                            egui::Align2::CENTER_CENTER,
                            count.to_string(),
                            egui::FontId::proportional(9.0),
                            theme.on_accent,
                        );
                    }
                    if source_control.clicked() {
                        self.open_source_control();
                    }
                    if tool(ui, "📦", extensions_active)
                        .on_hover_text("Extensions (Ctrl+Shift+X)")
                        .clicked()
                    {
                        self.open_extensions();
                    }
                });

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    let settings = tool(ui, "⚙", self.appearance_popup_open)
                        .on_hover_text("Appearance");
                    if settings.clicked() {
                        self.appearance_popup_open = !self.appearance_popup_open;
                    }
                    settings_rect = Some(settings.rect);

                    let percent = (self.window_opacity * 100.0).round() as u32;
                    // "◐" no existe en Geist ni en las fuentes de egui: el
                    // ícono de opacidad se dibuja con trazos (medio disco).
                    let opacity = tool(ui, "", self.window_opacity < 1.0);
                    paint_half_disc_icon(
                        ui.painter(),
                        opacity.rect.center(),
                        6.0,
                        if self.window_opacity < 1.0 { theme.accent } else { theme.text_muted },
                    );
                    let opacity = opacity.on_hover_text(format!(
                        "Window opacity: {percent}% (click to cycle, right-click for the slider)"
                    ));
                    if opacity.clicked() {
                        self.set_window_opacity(next_opacity_preset(self.window_opacity));
                    }
                    if opacity.secondary_clicked() {
                        self.appearance_popup_open = true;
                    }

                    if tool(ui, "🐞", debug_active)
                        .on_hover_text("Debugger")
                        .clicked()
                    {
                        self.cargo.panel_open = true;
                        self.cargo.active_tab = 2;
                    }
                    if tool(ui, "⚡", cargo_active)
                        .on_hover_text("Toggle panel (Ctrl+`)")
                        .clicked()
                    {
                        self.cargo.panel_open = !self.cargo.panel_open;
                    }
                });
            });

        self.show_appearance_popup(ctx, theme, settings_rect);
    }

    /// Carapace S5.3: tarjeta de apariencia anclada al botón de ajustes del
    /// rail. Se cierra con Esc o con un clic fuera de la tarjeta y del botón.
    fn show_appearance_popup(
        &mut self,
        ctx: &egui::Context,
        theme: &crate::theme::Theme,
        anchor: Option<egui::Rect>,
    ) {
        if !self.appearance_popup_open {
            return;
        }
        let Some(anchor) = anchor else {
            return;
        };
        let area = egui::Area::new(egui::Id::new("appearance_popup"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::LEFT_BOTTOM)
            .fixed_pos(anchor.right_bottom() + egui::vec2(10.0, 0.0))
            .show(ctx, |ui| {
                crate::theme::modal_card_frame(theme).show(ui, |ui| {
                    self.appearance_controls(ui);
                });
            });
        let clicked_outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p) && !anchor.contains(p))
        });
        if clicked_outside || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.appearance_popup_open = false;
        }
    }

    /// Barra lateral unificada (v0.2.39): muestra el panel lateral izquierdo con
    /// la herramienta activa (Explorador, Búsqueda en Workspace o Símbolos del documento).
    fn show_sidebar_panel(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        if self.sidebar_tab == crate::app::SidebarTab::None {
            return;
        }

        let mut close_panel = false;

        egui::SidePanel::left("unified_sidebar_panel")
            // Carapace: las costuras separan las placas; sin líneas de egui.
            .show_separator_line(false)
            .resizable(true)
            .default_width(260.0)
            .min_width(200.0)
            .max_width(550.0)
            // Carapace S5.4: placa del sidebar; al cerrarse desaparece entera.
            .frame(
                theme
                    .plate_frame(
                        theme.surface_bg,
                        egui::Margin {
                            left: crate::theme::SEAM,
                            right: 0.0,
                            top: 0.0,
                            bottom: 0.0,
                        },
                    )
                    .inner_margin(egui::Margin::same(10.0)),
            )
            .show(ctx, |ui| match self.sidebar_tab {
                crate::app::SidebarTab::Explorer => {
                    self.render_explorer_tab(ui, theme, &mut close_panel);
                }
                crate::app::SidebarTab::Search => {
                    self.render_search_tab(ui, ctx, theme, &mut close_panel);
                }
                crate::app::SidebarTab::SourceControl => {
                    self.render_source_control_tab(ui, theme, &mut close_panel);
                }
                crate::app::SidebarTab::Symbols => {
                    self.render_symbols_tab(ui, theme, &mut close_panel);
                }
                crate::app::SidebarTab::Extensions => {
                    self.render_extensions_tab(ui, theme, &mut close_panel);
                }
                crate::app::SidebarTab::None => {}
            });

        if close_panel {
            self.sidebar_tab = crate::app::SidebarTab::None;
            self.explorer.open = false;
            self.workspace_search.open = false;
            self.symbol_picker.open = false;
        }
    }

    /// Pestaña del Explorador de archivos (UI-6 / v0.2.39).
    /// F7 (Roadmap v0.2.34): modal del selector de símbolos (Ctrl+Shift+O).
    /// Lista filtrable de lo que extrajo el AST, con insignia por tipo.
    fn show_symbol_picker(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        if !self.symbol_picker.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.symbol_picker.open = false;
            return;
        }

        let filtered: Vec<karkinos_core::syntax_ast::DocumentSymbol> =
            self.filtered_symbols().into_iter().cloned().collect();
        let count = filtered.len();
        if self.symbol_picker.selected >= count {
            self.symbol_picker.selected = count.saturating_sub(1);
        }

        let mut jump: Option<karkinos_core::syntax_ast::DocumentSymbol> = None;
        let mut close = false;

        egui::Window::new("symbol_picker_modal")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
            .min_width(520.0)
            .max_width(520.0)
            .frame(crate::theme::modal_card_frame(theme))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("ƒ Document Symbols (Ctrl+Shift+O)")
                        .color(theme.text_muted)
                        .size(crate::theme::type_scale::SECONDARY),
                );
                ui.add_space(4.0);

                let input = ui.add_sized(
                    [ui.available_width(), 30.0],
                    egui::TextEdit::singleline(&mut self.symbol_picker.query)
                        .id_source("symbol_picker_input")
                        .hint_text("Filter symbols..."),
                );
                input.request_focus();
                if input.changed() {
                    self.symbol_picker.selected = 0;
                }

                if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) && self.symbol_picker.selected > 0
                {
                    self.symbol_picker.selected -= 1;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown))
                    && self.symbol_picker.selected + 1 < count
                {
                    self.symbol_picker.selected += 1;
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Enter)) && count > 0 {
                    jump = Some(filtered[self.symbol_picker.selected].clone());
                }

                ui.separator();
                egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                    for (idx, symbol) in filtered.iter().enumerate() {
                        let selected = idx == self.symbol_picker.selected;
                        let text = format!(
                            "{} {}  ·  line {}",
                            symbol.kind.label(),
                            symbol.name,
                            symbol.line + 1
                        );
                        let row = ui.selectable_label(
                            selected,
                            egui::RichText::new(text).color(if selected {
                                theme.text
                            } else {
                                theme.text_muted
                            }),
                        );
                        if row.clicked() {
                            jump = Some(symbol.clone());
                        }
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        Self::kbd_hint(ui, "↵ to jump", theme);
                        Self::kbd_hint(ui, "ESC to close", theme);
                    });
                });
            });

        if close {
            self.symbol_picker.open = false;
        }
        if let Some(symbol) = jump {
            self.jump_to_symbol(&symbol);
        }
    }

    /// v0.2.44: ventana del visor de diff. Toma el estado con `take` para
    /// poder cerrarlo desde adentro sin pelear con el borrow del modal.
    fn show_git_diff_modal(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        let Some(diff_state) = self.git_diff_modal.take() else {
            return;
        };

        let mut close = false;
        egui::Window::new(format!("Git Diff — {}", diff_state.rel_name))
            .id(egui::Id::new("git_diff_modal"))
            .resizable(true)
            .default_width(650.0)
            .default_height(450.0)
            .frame(
                egui::Frame::none()
                    .fill(theme.elevated_bg)
                    .stroke(egui::Stroke::new(1.0_f32, theme.border_subtle))
                    .inner_margin(egui::Margin::symmetric(8.0, 6.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(&diff_state.rel_name)
                            .color(theme.text)
                            .size(crate::theme::type_scale::SECONDARY)
                            .strong(),
                    )
                    .on_hover_text(diff_state.file_path.display().to_string());
                    if diff_state.is_staged {
                        ui.label(
                            egui::RichText::new("staged")
                                .color(theme.accent)
                                .size(9.5)
                                .strong(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_close_button(ui, "Close diff", theme).clicked() {
                            close = true;
                        }
                    });
                });
                ui.separator();

                if diff_state.diff_text.trim().is_empty() || diff_state.parsed_lines.is_empty() {
                    ui.label(
                        egui::RichText::new("No changes detected in this file")
                            .color(theme.text_muted)
                            .size(crate::theme::type_scale::SECONDARY),
                    );
                    return;
                }

                egui::ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for line in &diff_state.parsed_lines {
                            let (color, background) = match line.kind {
                                karkinos_core::git_status::DiffLineKind::Added => (
                                    theme.success,
                                    theme.success.gamma_multiply(0.18),
                                ),
                                karkinos_core::git_status::DiffLineKind::Deleted => (
                                    theme.danger,
                                    theme.danger.gamma_multiply(0.18),
                                ),
                                karkinos_core::git_status::DiffLineKind::HunkHeader => (
                                    theme.info,
                                    egui::Color32::TRANSPARENT,
                                ),
                                karkinos_core::git_status::DiffLineKind::Header => {
                                    (theme.text_muted, egui::Color32::TRANSPARENT)
                                }
                                karkinos_core::git_status::DiffLineKind::Context => {
                                    (theme.text, egui::Color32::TRANSPARENT)
                                }
                            };

                            egui::Frame::none()
                                .fill(background)
                                .inner_margin(egui::Margin::symmetric(4.0, 1.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(&line.text)
                                            .monospace()
                                            .size(crate::theme::type_scale::SECONDARY)
                                            .color(color),
                                    );
                                });
                        }
                    });
            });

        if close {
            self.close_git_diff();
        } else {
            self.git_diff_modal = Some(diff_state);
        }
    }

    /// v0.2.40: modal del Command Palette (`Ctrl+Shift+P` / `F1`). Filtra el
    /// catálogo en vivo, navega con ↑/↓ y ejecuta con Enter o click.
    fn show_command_palette(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        if !self.command_palette.open {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.command_palette.open = false;
            return;
        }

        let commands = self.filtered_palette_commands();
        let count = commands.len();
        if self.command_palette.selected >= count {
            self.command_palette.selected = count.saturating_sub(1);
        }

        if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
            self.move_palette_selection(-1);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
            self.move_palette_selection(1);
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
            self.execute_selected_palette_command();
            return;
        }

        let mut execute: Option<&'static str> = None;
        let mut close = false;

        egui::Window::new("command_palette_modal")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 60.0))
            .min_width(560.0)
            .max_width(560.0)
            .frame(crate::theme::modal_card_frame(theme))
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new("Command Palette (Ctrl+Shift+P / F1)")
                        .color(theme.text_muted)
                        .size(crate::theme::type_scale::SECONDARY),
                );
                ui.add_space(4.0);

                let input = ui.add_sized(
                    [ui.available_width(), 30.0],
                    egui::TextEdit::singleline(&mut self.command_palette.query)
                        .id_source("command_palette_input")
                        .hint_text("> Type a command..."),
                );
                input.request_focus();
                if input.changed() {
                    self.command_palette.selected = 0;
                }

                ui.add_space(4.0);
                ui.separator();

                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                    for (idx, command) in commands.iter().enumerate() {
                        let selected = idx == self.command_palette.selected;
                        let (rect, response) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 26.0),
                            egui::Sense::click(),
                        );
                        let response =
                            response.on_hover_cursor(egui::CursorIcon::PointingHand);
                        let fill = if selected {
                            theme.active_line
                        } else if response.hovered() {
                            theme.badge_bg
                        } else {
                            egui::Color32::TRANSPARENT
                        };
                        if fill != egui::Color32::TRANSPARENT {
                            ui.painter().rect_filled(rect, egui::Rounding::same(4.0), fill);
                        }

                        let painter = ui.painter();
                        let category_galley = painter.layout_no_wrap(
                            command.category.to_uppercase(),
                            egui::FontId::proportional(10.0),
                            theme.text_muted,
                        );
                        let category_pos = egui::pos2(
                            rect.left() + 8.0,
                            rect.center().y - category_galley.size().y / 2.0,
                        );
                        painter.galley(category_pos, category_galley.clone(), theme.text_muted);

                        let title_galley = painter.layout_no_wrap(
                            command.title.to_string(),
                            egui::FontId::proportional(13.0),
                            theme.text,
                        );
                        let title_pos = egui::pos2(
                            category_pos.x + category_galley.size().x + 10.0,
                            rect.center().y - title_galley.size().y / 2.0,
                        );
                        painter.galley(title_pos, title_galley, theme.text);

                        if let Some(shortcut) = command.shortcut {
                            let chip_galley = painter.layout_no_wrap(
                                shortcut.to_string(),
                                egui::FontId::monospace(10.0),
                                theme.text_muted,
                            );
                            let chip_size = chip_galley.size() + egui::vec2(10.0, 4.0);
                            let chip_rect = egui::Rect::from_min_size(
                                egui::pos2(
                                    rect.right() - 8.0 - chip_size.x,
                                    rect.center().y - chip_size.y / 2.0,
                                ),
                                chip_size,
                            );
                            painter.rect_filled(chip_rect, egui::Rounding::same(4.0), theme.badge_bg);
                            painter.galley(
                                egui::pos2(chip_rect.left() + 5.0, chip_rect.top() + 2.0),
                                chip_galley,
                                theme.text_muted,
                            );
                        }

                        if response.clicked() {
                            execute = Some(command.id);
                        }
                    }
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        Self::kbd_hint(ui, "↵ run", theme);
                        Self::kbd_hint(ui, "↑↓ navigate", theme);
                        Self::kbd_hint(ui, "ESC to close", theme);
                    });
                });
            });

        if close {
            self.command_palette.open = false;
        }
        if let Some(id) = execute {
            self.execute_palette_command(id);
        }
    }

    /// v0.2.45 (Tarea C): modal "Open Folder / Change Workspace".
    /// `Enter` confirma, `Escape` o la X cancelan; "Open" valida la ruta
    /// con `confirm_open_folder` y "Cancel" cierra sin cambios.
    fn show_open_folder_modal(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        let Some(mut path) = self.open_folder_modal.clone() else {
            return;
        };

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open_folder_modal = None;
            return;
        }

        let mut open = true;
        let mut confirm = false;
        let mut cancel = false;

        egui::Window::new("📂 Open Folder / Change Workspace")
            .id(egui::Id::new("open_folder_modal"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .min_width(420.0)
            .frame(crate::theme::modal_card_frame(theme))
            .show(ctx, |ui| {
                let field = ui.add_sized(
                    [ui.available_width(), 26.0],
                    egui::TextEdit::singleline(&mut path)
                        .id_source("open_folder_input")
                        .hint_text("/path/to/folder"),
                );
                field.request_focus();

                // Enter con el campo enfocado confirma, como el botón "Open".
                let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Open").clicked() || enter {
                        confirm = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });

        if !open || cancel {
            self.open_folder_modal = None;
            return;
        }
        self.open_folder_modal = Some(path);
        if confirm {
            self.confirm_open_folder();
        }
    }

    /// v0.2.51: modal de Crash Recovery mostrado al abrir la app cuando
    /// `recovery_pending` tiene journals de una sesión anterior. No se
    /// puede cerrar con X ni Escape: hay que restaurar o descartar.
    fn show_recovery_modal(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        if !self.show_recovery_modal {
            return;
        }

        let mut restore = false;
        let mut discard = false;

        egui::Window::new("⚠ Sesión previa recuperada (Crash Recovery)")
            .id(egui::Id::new("recovery_modal"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .min_width(520.0)
            .frame(crate::theme::modal_card_frame(theme))
            .show(ctx, |ui| {
                ui.label("Se encontraron archivos modificados sin guardar de una sesión anterior:");
                ui.add_space(8.0);

                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (journal_path, entry) in &self.recovery_pending {
                            let name = entry
                                .original_path
                                .as_ref()
                                .and_then(|path| path.file_name())
                                .and_then(|name| name.to_str())
                                .map(|name| name.to_string())
                                .unwrap_or_else(|| entry.title.clone());
                            let lines = entry.content.lines().count().max(1);

                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(name).strong());
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{} · {} líneas",
                                        crate::app::format_recovery_age(entry.timestamp_secs),
                                        lines
                                    ))
                                    .color(theme.text_muted)
                                    .small(),
                                );
                            });
                            let detail = entry
                                .original_path
                                .as_ref()
                                .map(|path| path.display().to_string())
                                .unwrap_or_else(|| {
                                    format!("Sin archivo en disco ({})", journal_path.display())
                                });
                            ui.label(
                                egui::RichText::new(detail)
                                    .color(theme.text_muted)
                                    .small(),
                            );
                            ui.add_space(6.0);
                        }
                    });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button("Restaurar todo").clicked() {
                        restore = true;
                    }
                    if ui.button("Descartar").clicked() {
                        discard = true;
                    }
                });
            });

        if restore {
            self.restore_all_recovery();
        } else if discard {
            self.discard_all_recovery();
        }
    }

    /// Pestaña de búsqueda en workspace en la barra lateral unificada (F6 / v0.2.39).
    fn render_search_tab(
        &mut self,
        ui: &mut egui::Ui,
        _ctx: &egui::Context,
        theme: &crate::theme::Theme,
        close_panel: &mut bool,
    ) {
        let mut edited = false;
        let mut trigger = false;
        let mut replace = false;
        let mut jump: Option<(std::path::PathBuf, karkinos_core::SearchMatch)> = None;
        let mut toggle: Option<std::path::PathBuf> = None;

        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Search in workspace")
                    .color(theme.text)
                    .font(crate::fonts::ui_semibold(ui, crate::theme::type_scale::BODY)),
            );
            let arrow = if self.workspace_search.show_replace {
                "▼"
            } else {
                "▶"
            };
            if ui
                .button(arrow)
                .on_hover_text("Toggle replace field (Ctrl+Shift+H)")
                .clicked()
            {
                self.workspace_search.show_replace = !self.workspace_search.show_replace;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_close_button(ui, "Close (Ctrl+Shift+F)", theme).clicked() {
                    *close_panel = true;
                }
            });
        });
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            let input = ui.add_sized(
                [ui.available_width(), 24.0],
                egui::TextEdit::singleline(&mut self.workspace_search.input)
                    .id_source("workspace_search_input")
                    .hint_text("Search... (Enter)"),
            );
            if self.workspace_search.focus_requested {
                input.request_focus();
                self.workspace_search.focus_requested = false;
            }
            if input.changed() {
                edited = true;
            }
            if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                trigger = true;
            }
        });

        if self.workspace_search.show_replace {
            ui.horizontal(|ui| {
                let button_width = 92.0;
                let input_width = (ui.available_width() - button_width).max(60.0);
                let input = ui.add_sized(
                    [input_width, 24.0],
                    egui::TextEdit::singleline(&mut self.workspace_search.replace_input)
                        .id_source("workspace_replace_input")
                        .hint_text("Replace... (Enter / Replace All)"),
                );
                if self.workspace_search.replace_focus_requested {
                    input.request_focus();
                    self.workspace_search.replace_focus_requested = false;
                }
                if input.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    replace = true;
                }
                if ui
                    .button("🔄 Replace All")
                    .on_hover_text("Replace every match in the workspace")
                    .clicked()
                {
                    replace = true;
                }
            });

            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new("Files to include")
                        .color(theme.text_muted)
                        .size(crate::theme::type_scale::STATUS),
                );
                let filter = ui.add_sized(
                    [ui.available_width(), 20.0],
                    egui::TextEdit::singleline(&mut self.workspace_search.file_filter)
                        .id_source("workspace_file_filter")
                        .hint_text("files to include (e.g. *.rs, *.toml)"),
                );
                if filter.changed() {
                    edited = true;
                }
            });

            if let Some(summary) = &self.workspace_search.replace_summary {
                ui.label(
                    egui::RichText::new(summary)
                        .color(theme.success)
                        .size(crate::theme::type_scale::STATUS),
                );
            }
        }

        ui.horizontal(|ui| {
            if ui
                .toggle_value(&mut self.workspace_search.case_sensitive, "Aa")
                .on_hover_text("Case sensitive")
                .changed()
            {
                trigger = true;
            }
            if ui
                .toggle_value(&mut self.workspace_search.match_word, "\\b")
                .on_hover_text("Whole word")
                .changed()
            {
                trigger = true;
            }
            if ui
                .toggle_value(&mut self.workspace_search.use_regex, ".*")
                .on_hover_text("Use regex")
                .changed()
            {
                trigger = true;
            }
            if ui.button("Search").clicked() {
                trigger = true;
            }
        });
        ui.separator();

        let status = if let Some(err) = &self.workspace_search.error {
            format!("⚠ {err}")
        } else if self.workspace_search.searching {
            "Searching…".to_string()
        } else {
            format!(
                "{} matches in {} files ({} scanned)",
                self.workspace_search.total_matches,
                self.workspace_search.results.len(),
                self.workspace_search.files_scanned
            )
        };
        ui.label(egui::RichText::new(status).color(theme.text_muted).size(crate::theme::type_scale::STATUS));
        ui.add_space(2.0);

        // Carapace S6.2: estados vacíos de la búsqueda.
        if !self.workspace_search.searching
            && self.workspace_search.error.is_none()
            && self.workspace_search.results.is_empty()
        {
            let (title, subtitle) = search_empty_state(&self.workspace_search.input);
            crate::ui_components::empty_state(ui, theme, "🔎", &title, subtitle);
        }

        egui::ScrollArea::vertical().show(ui, |ui| {
            for file in &self.workspace_search.results {
                let expanded = !self.workspace_search.collapsed.contains(&file.path);
                let header = format!(
                    "{} {} ({})",
                    if expanded { "▾" } else { "▸" },
                    file.relative_display,
                    file.matches.len()
                );
                if ui
                    .add(
                        egui::Button::new(
                            egui::RichText::new(header).color(theme.text).size(crate::theme::type_scale::SECONDARY),
                        )
                        .frame(false),
                    )
                    .clicked()
                {
                    toggle = Some(file.path.clone());
                }
                if !expanded {
                    continue;
                }
                for m in &file.matches {
                    let text = format!("{:>4}: {}", m.line_number, m.line_content.trim());
                    let row = ui.add(
                        egui::Label::new(
                            egui::RichText::new(text)
                                .color(theme.text_muted)
                                .size(crate::theme::type_scale::STATUS)
                                .monospace(),
                        )
                        .sense(egui::Sense::click()),
                    );
                    if row.clicked() {
                        jump = Some((file.path.clone(), m.clone()));
                    }
                }
            }
        });

        if let Some(path) = toggle {
            if !self.workspace_search.collapsed.remove(&path) {
                self.workspace_search.collapsed.insert(path);
            }
        }
        if let Some((path, m)) = jump {
            self.jump_to_search_match(&path, &m);
        }
        if edited {
            self.workspace_search.last_edit_at = Some(std::time::Instant::now());
        }
        if trigger {
            self.trigger_workspace_search();
        }
        if replace {
            let _ = self.execute_workspace_replace();
        }
    }

    /// v0.2.42: pestaña Source Control en la barra lateral unificada.
    /// Pestaña de símbolos del documento en la barra lateral unificada (F7 / v0.2.39).
    fn render_symbols_tab(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::Theme,
        close_panel: &mut bool,
    ) {
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Document symbols")
                    .color(theme.text)
                    .font(crate::fonts::ui_semibold(ui, crate::theme::type_scale::BODY)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_close_button(ui, "Close", theme).clicked() {
                    *close_panel = true;
                }
            });
        });
        ui.add_space(4.0);

        ui.add_sized(
            [ui.available_width(), 24.0],
            egui::TextEdit::singleline(&mut self.symbol_picker.query)
                .hint_text("Filter symbols..."),
        );
        ui.separator();

        let filtered: Vec<karkinos_core::syntax_ast::DocumentSymbol> =
            self.filtered_symbols().into_iter().cloned().collect();

        if filtered.is_empty() {
            crate::ui_components::empty_state(
                ui,
                theme,
                "ƒ",
                "This file has no symbols",
                "Functions, types and constants appear here.",
            );
            return;
        }

        let mut jump: Option<karkinos_core::syntax_ast::DocumentSymbol> = None;

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for sym in filtered {
                    let (kind_str, kind_color) = match sym.kind {
                        karkinos_core::syntax_ast::SymbolKind::Function => {
                            ("ƒ", theme.warning)
                        }
                        karkinos_core::syntax_ast::SymbolKind::Method => {
                            ("m", theme.success)
                        }
                        karkinos_core::syntax_ast::SymbolKind::Struct => {
                            ("S", theme.info)
                        }
                        karkinos_core::syntax_ast::SymbolKind::Enum => {
                            ("E", theme.syntax_number)
                        }
                        karkinos_core::syntax_ast::SymbolKind::Trait => {
                            ("T", theme.syntax_type)
                        }
                        karkinos_core::syntax_ast::SymbolKind::Constant => {
                            ("c", theme.danger)
                        }
                    };

                    let row_height = 22.0;
                    let (rect, response) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), row_height),
                        egui::Sense::click(),
                    );
                    if response.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            egui::Rounding::same(4.0),
                            theme.active_line.gamma_multiply(2.0),
                        );
                    }
                    if response.clicked() {
                        jump = Some(sym.clone());
                    }

                    // Badge kind
                    ui.painter().text(
                        egui::pos2(rect.left() + 4.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        kind_str,
                        egui::FontId::monospace(11.0),
                        kind_color,
                    );
                    // Name
                    ui.painter().text(
                        egui::pos2(rect.left() + 24.0, rect.center().y),
                        egui::Align2::LEFT_CENTER,
                        &sym.name,
                        egui::FontId::proportional(11.5),
                        if response.hovered() {
                            theme.text
                        } else {
                            theme.text.gamma_multiply(0.9)
                        },
                    );
                    // Line number on right
                    ui.painter().text(
                        egui::pos2(rect.right() - 6.0, rect.center().y),
                        egui::Align2::RIGHT_CENTER,
                        format!(":{}", sym.line + 1),
                        egui::FontId::monospace(10.0),
                        theme.text_muted,
                    );
                    response.on_hover_cursor(egui::CursorIcon::PointingHand);
                }
            });

        if let Some(sym) = jump {
            self.jump_to_symbol(&sym);
        }
    }

    /// F5 (Roadmap v0.2.31): dibuja el editor en uno o dos paneles. Cada panel
    /// tiene su propio cursor y scroll; ambos editan el mismo buffer del tab
    /// activo. Comparar dos pestañas distintas queda fuera de alcance: el
    /// buffer y el undo siguen siendo uno solo.
    fn show_editor_panes(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::Theme,
    ) -> crate::editor_widget::EditorResponse {
        let language = self.current_language();
        let Some(layout) = self.split.clone() else {
            let search = if self.find_open && !self.find_query.is_empty() && !self.find_matches.is_empty() {
                Some(crate::editor_widget::SearchHighlight {
                    matches: &self.find_matches,
                    query_len: self.find_query.chars().count(),
                    current_idx: self.find_current,
                })
            } else {
                None
            };
            return crate::editor_widget::show(
                ui,
                self.doc.buffer_mut(),
                &mut self.editor_state,
                theme,
                language,
                search,
            );
        };

        const DIVIDER: f32 = 6.0;
        let full = ui.available_rect_before_wrap();
        let direction = layout.direction;
        let (first_rect, divider_rect, second_rect) = match direction {
            crate::app::SplitDirection::Vertical => {
                let usable = (full.width() - DIVIDER).max(0.0);
                let first_w = (usable * layout.ratio).clamp(80.0, (usable - 80.0).max(80.0));
                let x = full.left() + first_w;
                (
                    egui::Rect::from_min_max(full.min, egui::pos2(x, full.bottom())),
                    egui::Rect::from_min_max(
                        egui::pos2(x, full.top()),
                        egui::pos2(x + DIVIDER, full.bottom()),
                    ),
                    egui::Rect::from_min_max(egui::pos2(x + DIVIDER, full.top()), full.max),
                )
            }
            crate::app::SplitDirection::Horizontal => {
                let usable = (full.height() - DIVIDER).max(0.0);
                let first_h = (usable * layout.ratio).clamp(60.0, (usable - 60.0).max(60.0));
                let y = full.top() + first_h;
                (
                    egui::Rect::from_min_max(full.min, egui::pos2(full.right(), y)),
                    egui::Rect::from_min_max(
                        egui::pos2(full.left(), y),
                        egui::pos2(full.right(), y + DIVIDER),
                    ),
                    egui::Rect::from_min_max(egui::pos2(full.left(), y + DIVIDER), full.max),
                )
            }
        };

        let mut first_ui = ui.child_ui(first_rect, *ui.layout());
        let search_first = if self.find_open && !self.find_query.is_empty() && !self.find_matches.is_empty() {
            Some(crate::editor_widget::SearchHighlight {
                matches: &self.find_matches,
                query_len: self.find_query.chars().count(),
                current_idx: self.find_current,
            })
        } else {
            None
        };
        let first = crate::editor_widget::show(
            &mut first_ui,
            self.doc.buffer_mut(),
            &mut self.editor_state,
            theme,
            language,
            search_first,
        );

        let mut second_ui = ui.child_ui(second_rect, *ui.layout());
        let search_second = if self.find_open && !self.find_query.is_empty() && !self.find_matches.is_empty() {
            Some(crate::editor_widget::SearchHighlight {
                matches: &self.find_matches,
                query_len: self.find_query.chars().count(),
                current_idx: self.find_current,
            })
        } else {
            None
        };
        let second = {
            let split = self.split.as_mut().expect("split activo");
            crate::editor_widget::show(
                &mut second_ui,
                self.doc.buffer_mut(),
                &mut split.secondary,
                theme,
                language,
                search_second,
            )
        };

        // Divisor arrastrable entre los dos paneles.
        let divider =
            ui.interact(divider_rect, ui.id().with("split_divider"), egui::Sense::click_and_drag());
        if divider.hovered() || divider.dragged() {
            ui.ctx().set_cursor_icon(match direction {
                crate::app::SplitDirection::Vertical => egui::CursorIcon::ResizeHorizontal,
                crate::app::SplitDirection::Horizontal => egui::CursorIcon::ResizeVertical,
            });
        }
        if divider.dragged() {
            if let Some(pos) = divider.interact_pointer_pos() {
                let ratio = match direction {
                    crate::app::SplitDirection::Vertical => {
                        (pos.x - full.left()) / full.width().max(1.0)
                    }
                    crate::app::SplitDirection::Horizontal => {
                        (pos.y - full.top()) / full.height().max(1.0)
                    }
                };
                self.set_split_ratio(ratio);
            }
        }

        crate::editor_widget::EditorResponse {
            changed: first.changed || second.changed,
            lost_focus: first.lost_focus || second.lost_focus,
            pre_break_snapshot: first.pre_break_snapshot.or(second.pre_break_snapshot),
            force_snapshot: first.force_snapshot || second.force_snapshot,
        }
    }

    /// S2: barra de búsqueda y reemplazo debajo del editor (Ctrl+F).
    /// UI-5 (v0.2.23): tarjeta flotante en la esquina superior derecha con sombra y bordes redondeados.
    fn show_find_bar(&mut self, ctx: &egui::Context) {
        if !self.find_open {
            return;
        }
        let theme = self.base_theme();

        egui::Window::new("find_replace_floating")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-20.0, 72.0))
            .frame(
                egui::Frame::none()
                    .fill(theme.elevated_bg)
                    .rounding(egui::Rounding::same(8.0))
                    .stroke(egui::Stroke::new(1.0_f32, theme.border_subtle))
                    .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 6.0),
                        blur: 16.0,
                        spread: 0.0,
                        color: egui::Color32::from_black_alpha(140),
                    }),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("🔍").color(theme.text_muted));
                    let find_field = ui.add(
                        egui::TextEdit::singleline(&mut self.find_query)
                            .desired_width(160.0)
                            .hint_text("Find…"),
                    );
                    if find_field.changed() {
                        self.find_update_matches();
                        if !self.find_matches.is_empty() {
                            self.find_goto_current();
                        }
                    }
                    if find_field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        self.find_next();
                        find_field.request_focus();
                    }

                    let total = self.find_matches.len();
                    let match_str = if total > 0 {
                        format!("{}/{}", self.find_current + 1, total)
                    } else if !self.find_query.is_empty() {
                        "0/0".to_string()
                    } else {
                        "".to_string()
                    };
                    if !match_str.is_empty() {
                        crate::title_bar::status_pill(
                            ui,
                            egui::RichText::new(match_str).color(theme.text_muted).size(crate::theme::type_scale::STATUS),
                            &theme,
                        );
                    }

                    if ui.small_button("◀").on_hover_text("Previous match (Shift+Enter)").clicked() {
                        self.find_prev();
                    }
                    if ui.small_button("▶").on_hover_text("Next match (Enter)").clicked() {
                        self.find_next();
                    }

                    let mut case = self.find_case_sensitive;
                    if ui.checkbox(&mut case, "Aa").on_hover_text("Match case").changed() {
                        self.find_case_sensitive = case;
                        self.find_update_matches();
                        if !self.find_matches.is_empty() {
                            self.find_goto_current();
                        }
                    }

                    if icon_close_button(ui, "Close (Esc)", &theme).clicked() {
                        self.find_open = false;
                    }
                });

                ui.add_space(4.0);

                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("✏").color(theme.text_muted));
                    ui.add(
                        egui::TextEdit::singleline(&mut self.find_replace)
                            .desired_width(160.0)
                            .hint_text("Replace…"),
                    );
                    if ui.small_button("Replace").clicked() {
                        self.find_replace_current();
                    }
                    if ui.small_button("All").clicked() {
                        self.find_replace_all();
                    }
                });
            });
    }

    /// UI-4 (v0.2.22): botón de pestaña segmentada para el dock inferior.
    fn dock_segmented_tab(
        ui: &mut egui::Ui,
        is_active: bool,
        label: impl Into<egui::WidgetText>,
        theme: &crate::theme::Theme,
    ) -> egui::Response {
        let bg = if is_active { theme.elevated_bg } else { egui::Color32::TRANSPARENT };
        let frame = egui::Frame::none()
            .fill(bg)
            .rounding(egui::Rounding::same(4.0))
            .inner_margin(egui::Margin::symmetric(10.0, 4.0));
        let response = frame
            .show(ui, |ui| {
                ui.add(egui::Label::new(label).wrap(false).sense(egui::Sense::click()))
            })
            .inner;
        if is_active {
            let rect = response.rect;
            let accent_rect = egui::Rect::from_min_max(
                egui::pos2(rect.min.x, rect.max.y + 1.0),
                egui::pos2(rect.max.x, rect.max.y + 3.0),
            );
            ui.painter().rect_filled(accent_rect, 1.0, theme.accent);
        }
        response
    }

    /// S1 (Rust IDE): Panel inferior para ejecución y diagnósticos de Cargo (F7 / F5 / Ctrl+\).
    /// UI-4 (v0.2.22): dock inferior segmentado con diseño moderno, píldoras de estado y logs claros.
    fn show_cargo_panel(&mut self, ctx: &egui::Context, theme: &crate::theme::Theme) {
        // Carapace S7: el dock se abre y cierra con una animación de alto
        // (la duración sale de `animation_time`, que "reduce motion" anula).
        let open = self.cargo.panel_open;

        let mut close_panel = false;
        let mut jump_target: Option<karkinos_core::cargo::CargoDiagnostic> = None;

        let status = self.cargo.runner.status();
        let (errors_count, warnings_count) = self.cargo.runner.error_and_warning_counts();

        egui::TopBottomPanel::bottom("cargo_panel")
            // Carapace: las costuras separan las placas; sin líneas de egui.
            .show_separator_line(false)
            .resizable(true)
            .default_height(200.0)
            .min_height(100.0)
            .max_height(450.0)
            // Carapace S5.7: el dock es una placa propia, separada del editor
            // por una costura de 6 px.
            .frame(
                theme
                    .plate_frame(
                        theme.surface_bg,
                        egui::Margin {
                            left: crate::theme::SEAM,
                            right: crate::theme::SEAM,
                            top: crate::theme::SEAM,
                            bottom: 0.0,
                        },
                    )
                    .inner_margin(egui::Margin::same(8.0)),
            )
            .show_animated(ctx, open, |ui| {
                // T1 (v0.2.78): egui persiste el alto del panel a partir del
                // rect del *contenido* (PanelState en containers/panel.rs),
                // no del panel. Una pestaña con contenido más bajo (Diagnostics
                // vacío, Debugger sin frames) encogía el panel al frame
                // siguiente y parecía volver al tamaño default. Forzar que el
                // contenido ocupe todo el alto disponible mantiene la misma
                // altura persistida en terminal, Diagnostics y Debugger.
                ui.set_min_height(ui.available_height());

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    let (status_text, status_color) = if self.cargo.active_tab == 0 {
                        if self.terminal.is_alive() {
                            ("Running", theme.success)
                        } else {
                            ("Idle", theme.text_muted)
                        }
                    } else {
                        match status {
                            karkinos_core::cargo::CargoStatus::Idle => ("Idle", theme.text_muted),
                            karkinos_core::cargo::CargoStatus::Running => ("Running…", theme.warning),
                            karkinos_core::cargo::CargoStatus::Success => ("Success", theme.success),
                            karkinos_core::cargo::CargoStatus::Failed(_code) => {
                                ("Failed", theme.danger)
                            }
                            karkinos_core::cargo::CargoStatus::Killed => ("Terminated", theme.text_muted),
                        }
                    };

                    let pill_prefix = if self.cargo.active_tab == 0 { "💻" } else { "⚡" };
                    crate::title_bar::status_pill(
                        ui,
                        egui::RichText::new(format!("{} {}", pill_prefix, status_text))
                            .color(status_color)
                            .strong()
                            .size(crate::theme::type_scale::STATUS),
                        theme,
                    );

                    if let Some(action) = self.cargo.runner.current_action {
                        ui.label(
                            egui::RichText::new(action.display_name())
                                .italics()
                                .color(theme.text_muted)
                                .size(crate::theme::type_scale::STATUS),
                        );
                    } else if let Some(ref cmd) = self.cargo.runner.current_command_line {
                        ui.label(
                            egui::RichText::new(cmd)
                                .italics()
                                .color(theme.text_muted)
                                .size(crate::theme::type_scale::STATUS),
                        );
                    }

                    ui.separator();

                    let term_tab_label = format!("💻 {}", self.terminal.shell_name());
                    if Self::dock_segmented_tab(
                        ui,
                        self.cargo.active_tab == 0,
                        egui::RichText::new(term_tab_label)
                            .color(if self.cargo.active_tab == 0 { theme.text } else { theme.text_muted })
                            .size(crate::theme::type_scale::SECONDARY),
                        theme,
                    )
                    .clicked()
                    {
                        self.cargo.active_tab = 0;
                    }

                    let diag_tab_label = format!("🔍 Diagnostics ({} err, {} warn)", errors_count, warnings_count);
                    let diag_color = if errors_count > 0 {
                        theme.danger
                    } else if warnings_count > 0 {
                        theme.warning
                    } else if self.cargo.active_tab == 1 {
                        theme.text
                    } else {
                        theme.text_muted
                    };

                    if Self::dock_segmented_tab(
                        ui,
                        self.cargo.active_tab == 1,
                        egui::RichText::new(diag_tab_label).color(diag_color).size(crate::theme::type_scale::SECONDARY),
                        theme,
                    )
                    .clicked()
                    {
                        self.cargo.active_tab = 1;
                    }

                    let dap_label = if self.dap.client.as_ref().map(|c| c.state().is_stopped).unwrap_or(false) {
                        "🐞 Debugger (STOPPED)"
                    } else if self.dap.client.is_some() {
                        "🐞 Debugger (Running)"
                    } else {
                        "🐞 Debugger"
                    };
                    if Self::dock_segmented_tab(
                        ui,
                        self.cargo.active_tab == 2,
                        egui::RichText::new(dap_label)
                            .color(if self.cargo.active_tab == 2 { theme.text } else { theme.text_muted })
                            .size(crate::theme::type_scale::SECONDARY),
                        theme,
                    )
                    .clicked()
                    {
                        self.cargo.active_tab = 2;
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_triangle_down_button(ui, "Close Console (Ctrl+`)", theme).clicked() {
                            close_panel = true;
                        }
                        if ui.small_button("🗑 Clear").on_hover_text("Clear console (Ctrl+L)").clicked() {
                            if self.cargo.active_tab == 0 {
                                self.terminal.clear();
                            } else {
                                self.cargo.runner.clear();
                            }
                        }
                        if self.cargo.active_tab == 0 {
                            if ui.small_button("↻ Restart").on_hover_text("Restart interactive terminal session").clicked() {
                                let cwd = self.current_working_dir();
                                self.terminal.restart(&cwd);
                            }
                        } else if self.cargo.runner.is_running()
                            && ui.small_button("Stop").clicked()
                        {
                            self.cargo.runner.kill();
                        }
                    });
                });

                ui.separator();

                if self.cargo.active_tab == 0 {
                    self.show_interactive_terminal(ui, ctx, theme);
                } else if self.cargo.active_tab == 1 {
                    let diags = self.cargo.runner.diagnostics();
                    if diags.is_empty() {
                        crate::ui_components::empty_state(
                            ui,
                            theme,
                            "✔",
                            "No problems in open files",
                            "Run Check or Build to refresh diagnostics.",
                        );
                    } else {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                            for diag in &diags {
                                let (badge, color) = match diag.level.as_str() {
                                    "error" => ("● Error", theme.danger),
                                    "warning" => ("▲ Warning", theme.warning),
                                    _ => ("ℹ Note", theme.info),
                                };

                                ui.group(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(badge).strong().color(color));
                                        if let Some(ref file) = diag.file {
                                            let loc_str = format!("{}:{}:{}", file.display(), diag.line + 1, diag.col + 1);
                                            if ui.link(egui::RichText::new(loc_str).color(theme.info)).clicked() {
                                                jump_target = Some(diag.clone());
                                            }
                                        }
                                    });
                                    ui.label(egui::RichText::new(&diag.message).color(theme.text));
                                    if !diag.rendered.is_empty() {
                                        ui.collapsing("Compiler Details", |ui| {
                                            ui.label(egui::RichText::new(&diag.rendered).monospace().small());
                                        });
                                    }
                                });
                                ui.add_space(2.0);
                            }
                        });
                    }
                } else if self.cargo.active_tab == 2 {
                    // S4 (Rust IDE): DAP Native Debugger & Inspector
                    let dap_state = self.dap.client.as_ref().map(|c| c.state()).unwrap_or_default();

                    ui.horizontal(|ui| {
                        let is_active = dap_state.is_active;
                        let is_stopped = dap_state.is_stopped;

                        if !is_active {
                            if ui.button("▶ Start Debugging (F5)").clicked() {
                                self.start_debugging();
                            }
                        } else if is_stopped {
                            if ui.button("▶ Continue (F5)").clicked() {
                                self.start_debugging();
                            }
                        } else {
                            if ui.button("⏸ Pause").clicked() {
                                self.pause_debugger();
                            }
                        }

                        if ui.add_enabled(is_stopped, egui::Button::new("Step Over (F10)")).clicked() {
                            self.step_over();
                        }
                        if ui.add_enabled(is_stopped, egui::Button::new("Step In (F11)")).clicked() {
                            self.step_in();
                        }
                        if ui.add_enabled(is_stopped, egui::Button::new("Step Out (Shift+F11)")).clicked() {
                            self.step_out();
                        }
                        if ui.add_enabled(is_active, egui::Button::new("Stop (Shift+F5)")).clicked() {
                            self.stop_debugging();
                        }

                        if let Some(ref reason) = dap_state.stop_reason {
                            ui.label(egui::RichText::new(format!("Stopped: {:?}", reason)).strong().color(theme.warning));
                        }
                    });

                    ui.separator();

                    ui.columns(3, |cols| {
                        // Col 0: Call Stack
                        cols[0].label(egui::RichText::new("Call Stack:").strong());
                        if dap_state.stack_frames.is_empty() {
                            cols[0].label(egui::RichText::new("No active frames").italics().small());
                        } else {
                            let stack_height = cols[0].available_height();
                            egui::ScrollArea::vertical().id_source("dap_stack_scroll").max_height(stack_height).auto_shrink([false, false]).show(&mut cols[0], |ui| {
                                for frame in &dap_state.stack_frames {
                                    let label = format!("{}:{}", frame.name, frame.line + 1);
                                    if ui.selectable_label(false, label).clicked() {
                                        if let Some(ref path) = frame.source_path {
                                            if path.exists() {
                                                self.open_path(path.clone());
                                                self.editor_state.cursor_line = frame.line;
                                                self.editor_state.cursor_col = frame.column;
                                                self.editor_state.preferred_col = None;
                                                self.editor_state.needs_autoscroll = true;
                                            }
                                        }
                                    }
                                }
                            });
                        }

                        // Col 1: Variables
                        cols[1].label(egui::RichText::new("Variables:").strong());
                        if dap_state.variables.is_empty() {
                            cols[1].label(egui::RichText::new("No local variables").italics().small());
                        } else {
                            let vars_height = cols[1].available_height();
                            egui::ScrollArea::vertical().id_source("dap_vars_scroll").max_height(vars_height).auto_shrink([false, false]).show(&mut cols[1], |ui| {
                                for var in &dap_state.variables {
                                    let type_part = var.type_name.as_deref().map(|t| format!(": {}", t)).unwrap_or_default();
                                    ui.label(egui::RichText::new(format!("{}{}", var.name, type_part)).monospace().color(theme.syntax_keyword));
                                    ui.label(egui::RichText::new(format!(" = {}", var.value)).monospace().color(theme.text));
                                }
                            });
                        }

                        // Col 2: Breakpoints
                        cols[2].label(egui::RichText::new("Breakpoints:").strong());
                        if self.dap.breakpoints.is_empty() {
                            cols[2].label(egui::RichText::new("No breakpoints set (F9 to toggle)").italics().small());
                        } else {
                            let mut to_remove = None;
                            let bps_height = cols[2].available_height();
                            egui::ScrollArea::vertical().id_source("dap_bps_scroll").max_height(bps_height).auto_shrink([false, false]).show(&mut cols[2], |ui| {
                                for (path, line) in &self.dap.breakpoints {
                                    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(format!("● {}:{}", file_name, line + 1)).color(theme.danger));
                                        if icon_close_button(ui, "Remove breakpoint", theme).clicked() {
                                            to_remove = Some((path.clone(), *line));
                                        }
                                    });
                                }
                            });
                            if let Some(target) = to_remove {
                                self.dap.breakpoints.remove(&target);
                                self.sync_editor_breakpoints();
                            }
                        }
                    });
                }
            });

        if close_panel {
            self.cargo.panel_open = false;
        }

        if let Some(target) = jump_target {
            self.jump_to_cargo_diagnostic(&target);
        }
    }

    /// S5 (Roadmap v0.2.25): Renderiza el emulador de terminal interactiva PTY (vt100 + portable-pty).
    fn show_interactive_terminal(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, theme: &crate::theme::Theme) {
        // F10 (Roadmap v0.2.37): pestañas del dock de terminales. Las consolas
        // inactivas no generan snapshot: sólo se fotografía la activa.
        let mut switch_to = None;
        let mut close_tab = false;
        let mut new_tab = false;
        ui.horizontal(|ui| {
            let titles = self.terminal.titles();
            for (idx, title) in titles.iter().enumerate() {
                let selected = idx == self.terminal.active;
                if ui.selectable_label(selected, title).clicked() {
                    switch_to = Some(idx);
                }
            }
            if ui.button("+").on_hover_text("New Terminal").clicked() {
                new_tab = true;
            }
            if self.terminal.len() > 1
                && icon_close_button(ui, "Close Terminal (Ctrl+Shift+W)", theme).clicked()
            {
                close_tab = true;
            }
        });
        if let Some(idx) = switch_to {
            self.terminal.set_active(idx);
        }
        if close_tab {
            self.terminal.close_active();
        }
        if new_tab {
            let cwd = self.current_working_dir();
            let (cols, rows) = (self.terminal.cols, self.terminal.rows);
            self.terminal.new_tab(&cwd, cols, rows);
        }

        // OPT-1 (v0.2.26): nada de repintado a 30 ms por frame. La terminal
        // sólo se repinta rápido mientras llega salida del PTY (la revisión
        // avanza); en reposo baja a 150 ms para el cursor, y sin sesión viva
        // no se pide repintado periódico.

        let cwd = self.current_working_dir();
        let font_id = egui::FontId::monospace(12.0);
        let char_width = ui.fonts(|f| f.glyph_width(&font_id, 'M')).max(6.0);
        let line_height = ui.fonts(|f| f.row_height(&font_id)).max(14.0);

        let available_size = ui.available_size();
        let cols = ((available_size.x - 16.0) / char_width).floor().max(20.0) as u16;
        let rows = ((available_size.y - 12.0) / line_height).floor().max(5.0) as u16;

        self.terminal.ensure_running(&cwd, cols, rows);
        // S4 (T5): recién ahora hay una PTY viva a la que escribirle. El
        // comando pendiente del gestor de paquetes se manda una sola vez y
        // el `Enter` final lo ejecuta en la shell del dock. Si la escritura
        // falla (la shell murió justo ahora) queda pendiente para el frame
        // siguiente, que vuelve a levantar la sesión.
        if let Some(command) = self.terminal_pending_command.take() {
            if self
                .terminal
                .send_str(&format!("{}\n", command))
                .is_err()
            {
                self.terminal_pending_command = Some(command);
            }
            ctx.request_repaint();
        }
        let revision_before = self.terminal.revision();

        egui::Frame::none()
            .fill(theme.bg)
            .inner_margin(egui::Margin::same(4.0))
            .show(ui, |ui| {
                let (rect, resp) = ui.allocate_exact_size(ui.available_size(), egui::Sense::click_and_drag());
                let painter = ui.painter_at(rect);

                if resp.clicked() {
                    resp.request_focus();
                }

                // Si el área de la terminal tiene foco o está hovered, procesa eventos de teclado
                if resp.has_focus() || resp.hovered() {
                    let events = ui.input(|i| i.events.clone());
                    for event in events {
                        match event {
                            egui::Event::Key { key, pressed: true, modifiers, .. } => {
                                if self.terminal.handle_key_event(key, &modifiers) {
                                    ctx.request_repaint();
                                }
                            }
                            egui::Event::Text(ref text) => {
                                let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
                                if !ctrl && !text.is_empty() {
                                    let _ = self.terminal.send_str(text);
                                    ctx.request_repaint();
                                }
                            }
                            egui::Event::Paste(ref text) => {
                                let _ = self.terminal.send_str(text);
                                ctx.request_repaint();
                            }
                            _ => {}
                        }
                    }
                }

                // Renderiza la cuadrícula 2D del emulador VT100
                if let Some(snap) = self.terminal.snapshot() {
                    let origin_x = rect.min.x + 6.0;
                    let origin_y = rect.min.y + 4.0;

                    for (row_idx, row_cells) in snap.grid.iter().enumerate() {
                        if row_idx as f32 * line_height > rect.height() {
                            break;
                        }
                        let y = origin_y + row_idx as f32 * line_height;

                        // 1. Fondos de celda no predeterminados
                        for (col_idx, cell) in row_cells.iter().enumerate() {
                            if col_idx as f32 * char_width > rect.width() {
                                break;
                            }
                            if cell.bg != karkinos_core::terminal::TerminalColor::Default {
                                let cell_rect = egui::Rect::from_min_size(
                                    egui::pos2(origin_x + col_idx as f32 * char_width, y),
                                    egui::vec2(char_width, line_height),
                                );
                                painter.rect_filled(cell_rect, 0.0, Self::terminal_color_to_egui(cell.bg, false, theme));
                            }
                        }

                        // 2. Caracteres y estilos agrupados en corridas para máximo rendimiento
                        let mut run_text = String::new();
                        let mut run_start_col = 0;
                        let mut current_fg = karkinos_core::terminal::TerminalColor::Default;
                        let mut current_bold = false;

                        for (col_idx, cell) in row_cells.iter().enumerate() {
                            if col_idx as f32 * char_width > rect.width() {
                                break;
                            }
                            let fg = cell.fg;
                            let bold = cell.bold;
                            if fg != current_fg || bold != current_bold {
                                if !run_text.is_empty() {
                                    let x = origin_x + run_start_col as f32 * char_width;
                                    let color = Self::terminal_color_to_egui(current_fg, current_bold, theme);
                                    painter.text(egui::pos2(x, y), egui::Align2::LEFT_TOP, &run_text, font_id.clone(), color);
                                    run_text.clear();
                                }
                                current_fg = fg;
                                current_bold = bold;
                                run_start_col = col_idx;
                            }
                            run_text.push_str(if cell.contents.is_empty() { " " } else { &cell.contents });
                        }
                        if !run_text.is_empty() {
                            let x = origin_x + run_start_col as f32 * char_width;
                            let color = Self::terminal_color_to_egui(current_fg, current_bold, theme);
                            painter.text(egui::pos2(x, y), egui::Align2::LEFT_TOP, &run_text, font_id.clone(), color);
                        }

                        // 3. Cursor del emulador
                        if row_idx as u16 == snap.cursor_pos.0 && !snap.hide_cursor {
                            let cursor_col = snap.cursor_pos.1 as usize;
                            let cursor_rect = egui::Rect::from_min_size(
                                egui::pos2(origin_x + cursor_col as f32 * char_width, y),
                                egui::vec2(char_width, line_height),
                            );
                            painter.rect_filled(cursor_rect, 1.0, theme.accent.gamma_multiply(0.7));
                        }
                    }
                }
            });

        // OPT-1: repintado proporcional a la actividad real del PTY.
        if self.terminal.is_alive() {
            let delay_ms = if self.terminal.revision() != revision_before { 30 } else { 150 };
            ctx.request_repaint_after(std::time::Duration::from_millis(delay_ms));
        }
    }

    /// Convierte colores de celda de terminal a `egui::Color32`.
    fn terminal_color_to_egui(
        color: karkinos_core::terminal::TerminalColor,
        bold: bool,
        theme: &crate::theme::Theme,
    ) -> egui::Color32 {
        match color {
            karkinos_core::terminal::TerminalColor::Default => {
                if bold {
                    egui::Color32::WHITE
                } else {
                    theme.text
                }
            }
            karkinos_core::terminal::TerminalColor::Rgb(r, g, b) => egui::Color32::from_rgb(r, g, b),
            karkinos_core::terminal::TerminalColor::Idx(idx) => match idx {
                0 => egui::Color32::from_rgb(0, 0, 0),
                1 => egui::Color32::from_rgb(205, 49, 49),
                2 => egui::Color32::from_rgb(13, 188, 121),
                3 => egui::Color32::from_rgb(229, 229, 16),
                4 => egui::Color32::from_rgb(36, 114, 200),
                5 => egui::Color32::from_rgb(188, 63, 188),
                6 => egui::Color32::from_rgb(17, 168, 205),
                7 => egui::Color32::from_rgb(229, 229, 229),
                8 => egui::Color32::from_rgb(102, 102, 102),
                9 => egui::Color32::from_rgb(241, 76, 76),
                10 => egui::Color32::from_rgb(35, 209, 139),
                11 => egui::Color32::from_rgb(245, 245, 67),
                12 => egui::Color32::from_rgb(59, 142, 234),
                13 => egui::Color32::from_rgb(214, 112, 214),
                14 => egui::Color32::from_rgb(41, 184, 219),
                15 => egui::Color32::from_rgb(255, 255, 255),
                16..=231 => {
                    let i = idx - 16;
                    let r = (i / 36) * 51;
                    let g = ((i % 36) / 6) * 51;
                    let b = (i % 6) * 51;
                    egui::Color32::from_rgb(r, g, b)
                }
                232..=255 => {
                    let v = (idx - 232) * 10 + 8;
                    egui::Color32::from_rgb(v, v, v)
                }
            },
        }
    }

    /// S4: ventana pequeña "Ir a línea" de Ctrl+G. Enter aplica,
    /// Esc cierra; la X del propio diálogo cuenta como cerrar.
    /// Números inválidos no mueven el cursor: solo avisan.
    /// S4: diálogo "Ir a línea N" como ventana flotante (Ctrl+G).
    fn show_goto_line(&mut self, ctx: &egui::Context) {
        if !self.goto_pending {
            return;
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.goto_pending = false;
            return;
        }
        let mut apply = false;
        let mut enter_pressed = false;
        egui::Window::new("Go to Line")
            // La X del diálogo escribe false directamente en el flag.
            .open(&mut self.goto_pending)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 64.0))
            .show(ctx, |ui| {
                ui.set_min_width(240.0);
                ui.horizontal(|ui| {
                    ui.label("Line:");
                    let field =
                        ui.add(egui::TextEdit::singleline(&mut self.goto_input).char_limit(12));
                    // El campo pide el foco cada frame del diálogo:
                    // escribir y Enter salen solos.
                    field.request_focus();
                    if ui.button("Go").clicked() {
                        apply = true;
                    }
                    // Enter del campo (con foco) = Ir. Se lleva a una
                    // flag local: no hay valores que "escapen" del
                    // closure.
                    if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        enter_pressed = true;
                    }
                });
            });
        if enter_pressed {
            apply = true;
        }
        if apply {
            self.goto_pending = false;
            match crate::util::parse_goto_line(&self.goto_input, self.doc.line_count()) {
                Some(idx) => {
                    self.editor_state.cursor_line = idx;
                    self.editor_state.cursor_col = 0;
                    self.editor_state.preferred_col = None;
                    self.editor_state.sel_anchor = Some((idx, 0));
                    self.editor_state.request_autoscroll();
                    self.doc.status = format!("Line {}", idx + 1);
                }
                None => self.doc.status = "Please enter a valid line number".to_string(),
            }
        }
    }

    /// S7 (Etapa 2): Diálogo modal de búsqueda rápida de archivos (Ctrl+P / Quick Open).
    fn show_quick_open(&mut self, ctx: &egui::Context) {
        if !self.quick_open.open {
            return;
        }

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.quick_open.close();
            return;
        }

        let theme = self.base_theme();
        let mut is_open = true;
        let mut query_changed = false;
        let mut open_selected = false;

        // UI-3 (v0.2.21): paleta flotante sin barra de título, de 560 px y
        // anclada arriba al centro. Entrada de 36 px con 🔍 y pastillas de atajo.
        egui::Window::new("quick_open_modal")
            .open(&mut is_open)
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 70.0))
            .min_width(560.0)
            .max_width(560.0)
            .frame(crate::theme::modal_card_frame(&theme))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("🔍").color(theme.text_muted));
                    let input_resp = ui.add_sized(
                        [ui.available_width() - 190.0, 36.0],
                        egui::TextEdit::singleline(&mut self.quick_open.query)
                            .hint_text("Search files... (↑/↓ navigate)"),
                    );
                    if self.quick_open.request_focus {
                        input_resp.request_focus();
                        self.quick_open.request_focus = false;
                    }
                    if input_resp.changed() {
                        query_changed = true;
                    }
                    // A la derecha; el primero agregado queda más a la derecha.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        Self::kbd_hint(ui, "↵ to select", &theme);
                        Self::kbd_hint(ui, "ESC to close", &theme);
                    });
                });

                if ctx.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    self.quick_open.select_prev();
                }
                if ctx.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    self.quick_open.select_next();
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                    open_selected = true;
                }

                ui.separator();
                // S4 (Roadmap v0.2.9): estados de fondo — nunca un "0 files
                // found" que mienta mientras el worker escanea o puntúa.
                if self.quick_open.indexing {
                    ui.label("Scanning… (indexing in background)");
                } else if self.quick_open.scoring {
                    ui.label(format!(
                        "Scoring… ({} files indexed)",
                        self.quick_open.scanned_files.len()
                    ));
                } else {
                    let total = self.quick_open.filtered.len();
                    ui.label(format!("{} files found", total));
                }

                egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                    let mut clicked_idx = None;
                    for (idx, (path, _score)) in self.quick_open.filtered.iter().enumerate().take(50) {
                        let is_selected = idx == self.quick_open.selected_idx;
                        let path_str = path.display().to_string();
                        let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or(&path_str);
                        let parent = path.parent().and_then(|p| p.to_str()).unwrap_or("");

                        // Fila de 32 px: fondo redondeado al seleccionar o al pasar el mouse.
                        let (rect, row) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 32.0),
                            egui::Sense::click(),
                        );
                        if is_selected {
                            ui.painter().rect_filled(rect, egui::Rounding::same(6.0), theme.surface_bg);
                        } else if row.hovered() {
                            ui.painter().rect_filled(rect, egui::Rounding::same(6.0), theme.badge_bg);
                        }
                        let name_rect = ui.painter().text(
                            egui::pos2(rect.left() + 10.0, rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            file_name,
                            egui::FontId::proportional(14.0),
                            theme.text,
                        );
                        if !parent.is_empty() {
                            ui.painter().text(
                                egui::pos2(name_rect.right() + 10.0, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                parent,
                                egui::FontId::proportional(12.0),
                                theme.text_muted,
                            );
                        }
                        if row.clicked() {
                            clicked_idx = Some(idx);
                        }
                    }
                    if let Some(idx) = clicked_idx {
                        self.quick_open.selected_idx = idx;
                        open_selected = true;
                    }
                });
            });

        if !is_open {
            self.quick_open.close();
            return;
        }

        if query_changed {
            let q = self.quick_open.query.clone();
            self.quick_open.set_query(q, &mut self.quick_open_services);
        }

        if open_selected {
            if let Some(rel) = self.quick_open.selected_path() {
                let full = self.doc.browse_dir.join(rel);
                self.quick_open.close();
                self.open_path(full);
            }
        }
    }

    /// Carga el logo como textura de egui, una sola vez (la primera
    /// vez que hace falta dibujarlo), aplicando recorte alfa para
    /// que se fusione perfectamente con cualquier tema.
    fn ensure_logo_texture(&mut self, ctx: &egui::Context) {
        if self.logo_texture.is_some() {
            return;
        }
        if let Ok(img) = image::load_from_memory(LOGO_BYTES) {
            let img = img.to_rgba8();
            let color_image = cutout_dark_background(&img);
            self.logo_texture =
                Some(ctx.load_texture("karkinos_logo", color_image, egui::TextureOptions::default()));
        }
    }

    /// Fondo minimalista: SOLO el logo, bien tenue, centrado — se
    /// dibuja mientras el buffer está vacío, y queda "detrás" de
    /// donde vas a empezar a escribir. El nombre "Karkinos" ya se
    /// muestra en la barra de título propia, así que acá no hace
    /// falta repetirlo. El tinte se adapta según el tema visual.
    /// Carapace S6.1: el editor vacío (sin archivo, sin texto, sin
    /// cambios) muestra la marca "karkinos", tres acciones y el asterismo de
    /// Cáncer. Se dibuja DESPUÉS del editor para que las acciones reciban el
    /// clic; el caret sigue activo y la primera tecla la oculta.
    fn draw_empty_editor(&mut self, ui: &mut egui::Ui, rect: egui::Rect, theme: &crate::theme::Theme) {
        let layout = empty_editor_layout(rect);
        let mut action: Option<EmptyEditorAction> = None;

        ui.allocate_ui_at_rect(
            egui::Rect::from_min_size(layout.column_origin, egui::vec2(320.0, 260.0)),
            |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(
                        egui::RichText::new("karkinos")
                            .font(crate::fonts::mono_bold(ui, crate::theme::type_scale::WORDMARK))
                            .color(theme.text.gamma_multiply(0.85)),
                    );
                    ui.add_space(12.0);
                    egui::Grid::new("empty_editor_actions")
                        .num_columns(2)
                        .spacing(egui::vec2(16.0, 6.0))
                        .show(ui, |ui| {
                            for (kind, label, keys) in EMPTY_EDITOR_ACTIONS {
                                let button = egui::Button::new(
                                    egui::RichText::new(label)
                                        .color(theme.text)
                                        .size(crate::theme::type_scale::BODY),
                                )
                                .fill(egui::Color32::TRANSPARENT)
                                .stroke(egui::Stroke::NONE)
                                .min_size(egui::vec2(0.0, 28.0));
                                if ui.add(button).clicked() {
                                    action = Some(kind);
                                }
                                Self::kbd_hint(ui, keys, theme);
                                ui.end_row();
                            }
                        });
                });
            },
        );

        if let Some((stars, links)) = layout.asterism {
            let painter = ui.painter_at(rect);
            let line = egui::Stroke::new(1.0_f32, theme.accent.gamma_multiply(0.6));
            for (a, b) in links {
                painter.line_segment([stars[a].0, stars[b].0], line);
            }
            for (pos, radius) in stars {
                painter.circle_filled(pos, radius * 2.4, theme.accent.gamma_multiply(0.12));
                painter.circle_filled(pos, radius, theme.accent);
            }
        }

        match action {
            Some(EmptyEditorAction::OpenFolder) => self.prompt_open_folder(),
            Some(EmptyEditorAction::FindFile) => {
                self.apply_file_menu_action(crate::app::FileMenuAction::SearchFiles, None)
            }
            Some(EmptyEditorAction::RunCommand) => self.open_command_palette(),
            None => {}
        }
    }

}

/// Procesa una imagen RGBA eliminando el fondo oscuro opaco y suavizando
/// los bordes con transparencia alfa (feathering), para que el logo se
/// mezcle de forma limpia sin contornos ni bordes cuadrados sobre
/// cualquier tema visual o color de fondo.
/// Carapace S6.2: título y subtítulo del estado vacío de la búsqueda.
pub fn search_empty_state(query: &str) -> (String, &'static str) {
    if query.trim().is_empty() {
        ("Type to search across the workspace".to_string(), "Matches from every file show up here.")
    } else {
        (format!("No matches for \u{201c}{}\u{201d}", query.trim()), "Try another term or change the filters.")
    }
}

/// Carapace S6.1: acciones del editor vacío.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyEditorAction {
    OpenFolder,
    FindFile,
    RunCommand,
}

/// Carapace S6.1: texto y atajo de cada acción del editor vacío.
pub const EMPTY_EDITOR_ACTIONS: [(EmptyEditorAction, &str, &str); 3] = [
    (EmptyEditorAction::OpenFolder, "Open folder", "Ctrl+K Ctrl+O"),
    (EmptyEditorAction::FindFile, "Find a file", "Ctrl+P"),
    (EmptyEditorAction::RunCommand, "Run a command", "Ctrl+Shift+P"),
];

/// Carapace S6.1: el estado vacío aparece solo con un buffer sin archivo,
/// sin texto y sin cambios.
pub fn show_empty_editor(untitled: bool, empty: bool, dirty: bool) -> bool {
    untitled && empty && !dirty
}

/// Carapace S6.1: estrellas (posición, radio) y uniones (índices) del asterismo.
pub type Asterism = (Vec<(egui::Pos2, f32)>, Vec<(usize, usize)>);

/// Carapace S6.1: geometría del editor vacío dentro de la placa.
pub struct EmptyEditorLayout {
    /// Esquina superior izquierda de la columna (12 % / 22 % de la placa).
    pub column_origin: egui::Pos2,
    /// Estrellas (posición, radio) y uniones del asterismo de Cáncer; `None`
    /// cuando la placa mide menos de 520 px de ancho.
    pub asterism: Option<Asterism>,
}

/// Carapace S6.1: posiciones relativas reales de las cinco estrellas de
/// Cáncer (ascensión recta invertida × cos δ, declinación hacia arriba), en
/// grados respecto de RA 130°, Dec +18°, y su radio según la magnitud.
/// Orden: Acubens (α), Al Tarf (β), Asellus Australis (δ), Asellus Borealis (γ), Iota (ι).
const CANCER_STARS: [(f32, f32, f32); 5] = [
    (-4.40, 6.15, 3.0),
    (5.58, 8.82, 4.0),
    (-1.12, -0.15, 3.5),
    (-0.79, -3.47, 2.5),
    (-1.60, -10.77, 3.3),
];
/// Uniones del dibujo clásico: ι–γ–δ–β y δ–α.
const CANCER_LINKS: [(usize, usize); 4] = [(4, 3), (3, 2), (2, 1), (2, 0)];

/// Carapace S6.1: calcula la columna de acciones y el asterismo, anclado al
/// cuadrante inferior derecho y de alto ~45 % de la placa.
pub fn empty_editor_layout(rect: egui::Rect) -> EmptyEditorLayout {
    let column_origin = rect.min + egui::vec2(rect.width() * 0.12, rect.height() * 0.22);
    if rect.width() < 520.0 {
        return EmptyEditorLayout { column_origin, asterism: None };
    }
    let (min_x, max_x, min_y, max_y) = CANCER_STARS.iter().fold(
        (f32::MAX, f32::MIN, f32::MAX, f32::MIN),
        |(a, b, c, d), (x, y, _)| (a.min(*x), b.max(*x), c.min(*y), d.max(*y)),
    );
    let height = rect.height() * 0.45;
    let scale = height / (max_y - min_y);
    let width = (max_x - min_x) * scale;
    let origin = egui::pos2(
        rect.right() - rect.width() * 0.14 - width,
        rect.bottom() - rect.height() * 0.12 - height,
    );
    let stars = CANCER_STARS
        .iter()
        .map(|(x, y, r)| {
            (
                origin + egui::vec2((x - min_x) * scale, (y - min_y) * scale),
                *r,
            )
        })
        .collect();
    EmptyEditorLayout {
        column_origin,
        asterism: Some((stars, CANCER_LINKS.to_vec())),
    }
}

/// Carapace S5.3: ancho de la placa del rail y lado de sus botones.
const RAIL_WIDTH: f32 = 40.0;
const RAIL_ITEM: f32 = 32.0;

/// Carapace S5.3: el botón de opacidad del rail recorre 100 % → 85 % → 70 %.
/// Cualquier otro valor vuelve a 100 %.
pub fn next_opacity_preset(current: f32) -> f32 {
    if current > 0.9 {
        0.85
    } else if current > 0.75 {
        0.70
    } else {
        1.0
    }
}

/// Carapace S5.2: rectángulo del labio de la pestaña activa: el ancho de la
/// pestaña, desde su borde superior hasta el borde inferior de la franja,
/// para que se una a la placa del editor sin costura.
pub fn active_tab_lip_rect(tab: egui::Rect, strip: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(tab.left(), tab.top()), egui::pos2(tab.right(), strip.bottom()))
}

/// Carapace S5.3: ícono de opacidad: un círculo con la mitad izquierda llena.
fn paint_half_disc_icon(painter: &egui::Painter, center: egui::Pos2, r: f32, color: egui::Color32) {
    painter.circle_stroke(center, r, egui::Stroke::new(1.4_f32, color));
    let steps = 16;
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let angle = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / steps as f32;
        points.push(center + egui::vec2(angle.cos(), angle.sin()) * r);
    }
    painter.add(egui::Shape::convex_polygon(points, color, egui::Stroke::NONE));
}

/// Carapace S2: pinta el sustrato en la capa de fondo. Maximizada o en
/// pantalla completa la ventana no lleva esquinas redondeadas.
fn paint_substrate(ctx: &egui::Context, theme: &crate::theme::Theme) {
    let square = ctx.input(|i| {
        i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)
    });
    let rounding = if square { 0.0 } else { crate::theme::radius::WINDOW };
    ctx.layer_painter(egui::LayerId::background())
        .rect_filled(ctx.screen_rect(), rounding, theme.substrate);
}

/// Carapace S4: aviso bajo el control de opacidad. En WSLg la transparencia
/// depende del compositor de Windows y puede no verse.
pub fn appearance_opacity_hint(wsl: bool) -> &'static str {
    if wsl {
        "Transparency depends on your compositor. On WSLg it may have no effect."
    } else {
        "Transparency depends on your compositor."
    }
}

pub fn cutout_dark_background(img: &image::RgbaImage) -> egui::ColorImage {
    let (w, h) = (img.width(), img.height());
    let mut pixels = Vec::with_capacity((w * h) as usize);
    for p in img.pixels() {
        let max_c = p[0].max(p[1]).max(p[2]);
        if max_c <= 5 {
            // Fondo oscuro / negro: 100% transparente para eliminar cualquier contorno rectangular
            pixels.push(egui::Color32::TRANSPARENT);
        } else if max_c < 25 {
            // Borde anti-alias del arte: desvanecimiento suave (feathering) respetando
            // la premultiplicación nativa de Color32
            let alpha = ((max_c as f32 - 5.0) / (25.0 - 5.0) * 255.0).round() as u8;
            pixels.push(egui::Color32::from_rgba_premultiplied(
                p[0], p[1], p[2], alpha,
            ));
        } else {
            // Arte / cangrejo visible: opaco con su color original
            pixels.push(egui::Color32::from_rgb(p[0], p[1], p[2]));
        }
    }
    egui::ColorImage {
        size: [w as usize, h as usize],
        pixels,
    }
}

/// Genera el `IconData` con fondo transparente recortado para la ventana del SO (taskbar / dock).
pub fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(LOGO_BYTES).ok()?.to_rgba8();
    let (width, height) = (img.width(), img.height());
    let mut raw = img.into_raw();
    for chunk in raw.as_chunks_mut::<4>().0 {
        let max_c = chunk[0].max(chunk[1]).max(chunk[2]);
        if max_c <= 5 {
            chunk[0] = 0;
            chunk[1] = 0;
            chunk[2] = 0;
            chunk[3] = 0;
        } else if max_c < 25 {
            let alpha = ((max_c as f32 - 5.0) / (25.0 - 5.0) * 255.0).round() as u8;
            chunk[3] = alpha;
        } else {
            chunk[3] = 255;
        }
    }
    Some(egui::IconData { rgba: raw, width, height })
}

impl eframe::App for EditorApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        // S10 y S5: persistir zoom y tema visual
        storage.set_string("editor_font_size", crate::app::font_size_to_string(self.font_size));
        storage.set_string("editor_theme", self.theme_mode.to_storage_str().to_string());
        storage.set_string("editor_extension_theme", self.extension_theme_storage_key());
        storage.set_string("window_opacity", crate::app::opacity_to_string(self.window_opacity));
        storage.set_string("reduce_motion", self.reduce_motion.to_string());
    }

    /// Carapace S4: el fondo GL queda transparente; el sustrato y las
    /// placas pintan su propio alfa según la opacidad elegida.
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // S2 (v0.2.81): si el tema cambió (File → Theme o Command
        // Palette), sus colores pasan a los widgets de egui en este frame.
        self.sync_theme_visuals(ctx);

        // Fluidez de scroll global (v0.2.57):
        // En Linux/X11/Wayland, los eventos de rueda de mouse discretos entregan deltas muy reducidos
        // (~14-24 pt), lo que provoca que el desplazamiento en listas de modales (Quick Open,
        // Command Palette, extensiones, explorador) se sienta duro, pesado y a los tirones.
        // Escalamos el delta por 2.2x y aseguramos repintado continuo mientras haya movimiento.
        let is_scrolling_or_zooming = ctx.input_mut(|i| {
            let has_scroll = i.smooth_scroll_delta != egui::Vec2::ZERO;
            if has_scroll {
                i.smooth_scroll_delta *= 2.2;
                i.raw_scroll_delta *= 2.2;
            }
            has_scroll || (i.zoom_delta() - 1.0).abs() > 0.001
        });
        if is_scrolling_or_zooming {
            ctx.request_repaint();
        }

        if !self.ipc_waker_installed {
            if let Some(ref server) = self.ipc_server {
                let ctx_clone = ctx.clone();
                server.set_waker(move || {
                    ctx_clone.request_repaint();
                });
            }
            self.ipc_waker_installed = true;
        }

        self.show_save_progress(ctx);
        // v0.2.48 (Tarea B): comandos IPC de instancias secundarias
        // (`karkinos <path>`) — abrir pestaña y pedir foco, por frame.
        self.poll_ipc_events(ctx);
        // S1: comprobación externa de disco (limitada a 1 stat/seg
        // dentro del método; aquí solo es invocarla por frame).
        self.doc.check_external_changes();
        // v0.2.44: watcher periódico (1.5 s) de Git y de archivos abiertos
        // modificados por fuera del editor.
        self.poll_external_changes();
        // v0.2.51: journaling de buffers dirty con debounce de 1.5 s.
        self.poll_recovery_autosave();
        // S2 (Rust IDE): Procesar respuestas pendientes del LSP (definición, hover)
        self.poll_lsp_results();
        // S3 (Roadmap v0.2.9): resultados del worker de Tree-sitter en
        // fondo — si aplicó spans nuevos, se repinta en seguida (soft).
        if self.poll_ast_results() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        // F1 (Roadmap v0.2.27): marcas de diff contra HEAD — el worker corre
        // `git` en fondo; acá solo se pide al abrir/guardar y se aplica lo
        // que llegó.
        self.request_git_diff_if_needed();
        if self.poll_git_diff_results() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        // F8 (Roadmap v0.2.35): blame inline (consulta perezosa). La rama se
        // refresca solo en el watcher periódico (poll_external_changes, 1.5 s)
        // y al abrir/cambiar de carpeta — nunca por frame.
        if self.poll_blame_results() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        self.update_inline_blame();
        // Solo despertar para cumplir el dwell de 300 ms del blame si el
        // cursor se movió hace menos de 300 ms; una vez cumplido, reposo.
        if let Some(remaining) = self.blame_repaint_remaining() {
            ctx.request_repaint_after(remaining);
        }
        // F6 (Roadmap v0.2.32): debounce de 250 ms + streaming del worker.
        if self.workspace_search.open {
            if let Some(at) = self.workspace_search.last_edit_at {
                if at.elapsed() >= std::time::Duration::from_millis(250) {
                    self.workspace_search.last_edit_at = None;
                    self.trigger_workspace_search();
                }
            }
            if self.poll_workspace_search() {
                ctx.request_repaint_after(std::time::Duration::from_millis(16));
            }
            if self.workspace_search.searching {
                ctx.request_repaint_after(std::time::Duration::from_millis(50));
            }
        }
        // S4 (Roadmap v0.2.9): resultados del worker de Quick Open (escaneo
        // + scoring en fondo) — si aplicó algo nuevo, repintado suave.
        if self.quick_open.poll(&mut self.quick_open_services) {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        // S3 (Rust IDE): Procesar respuestas pendientes de Open VSX
        if let Some(file_name) = self.extensions.poll_open_vsx(&mut self.doc) {
            self.on_vsix_downloaded(&file_name);
        }
        // S4 (Rust IDE): Procesar respuestas y eventos del DAP (debugger)
        self.poll_dap_results();

        // S3: consolidación de chunks de undo por timeout de inactividad (~700ms).
        let now = std::time::Instant::now();
        if self.doc.chunk_tracker.check_idle_timeout(now) {
            self.doc.snapshot_if_changed();
        }
        if let Some(remaining) = self.doc.chunk_tracker.remaining_time(now) {
            ctx.request_repaint_after(remaining);
        }
        // T2 (S1): AST y LSP diferidos. Mientras haya una edición
        // pendiente se pide un repintado a tiempo para que se apliquen
        // aunque el usuario no vuelva a tocar nada (mismo patrón que el
        // chunk_tracker de arriba).
        if let Some(remaining) = self.poll_full_text_sync(now) {
            ctx.request_repaint_after(remaining);
        }
        // S1 (auto-actualización): chequeo del último release al iniciar y
        // cada 6 h, en un hilo aparte. Sin red o con error de la API no se
        // muestra nada. El despertador evita quedarse dormido hasta el
        // próximo chequeo programado.
        self.updates.check_due(now);
        if self.updates.poll() {
            ctx.request_repaint();
        }
        if let Some(remaining) = self.updates.next_check_in(now) {
            ctx.request_repaint_after(remaining);
        }
        // T4 (S2/S5): el click del botón deja un pedido pendiente; acá se
        // convierte en descarga + verificación + instalación en un hilo
        // aparte (una sola vez por pedido). El resultado, cuando llega,
        // abre el diálogo de reinicio o el del error.
        if self.updates.begin_install() {
            ctx.request_repaint();
        }
        // S4 (T5): si el gestor de paquetes instaló Karkinos, el click no
        // descargó nada: acá se abre la terminal integrada con el comando
        // de `yay`/`paru` preparado.
        if self.take_package_update_command() {
            ctx.request_repaint();
        }
        if self.updates.poll_install() {
            ctx.request_repaint();
        }

        // Atajos de teclado globales
        let (
            want_save,
            want_save_as,
            want_undo,
            want_redo,
            want_quit,
            want_goto,
            want_find,
            want_new,
            want_quick_open,
            want_new_tab,
            want_close_tab,
            want_next_tab,
            want_prev_tab,
        ) = ctx.input(|i| {
            (
                i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::S),
                i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::S),
                i.modifiers.ctrl && i.key_pressed(egui::Key::Z),
                i.modifiers.ctrl && i.key_pressed(egui::Key::Y),
                i.modifiers.ctrl && i.key_pressed(egui::Key::Q),
                i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::G),
                i.modifiers.ctrl && i.key_pressed(egui::Key::F),
                i.modifiers.ctrl && i.key_pressed(egui::Key::N),
                i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::P),
                i.modifiers.ctrl && i.key_pressed(egui::Key::T),
                i.modifiers.ctrl && i.key_pressed(egui::Key::W),
                i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::Tab),
                i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::Tab),
            )
        });
        if want_new {
            self.try_new_document();
        }
        if want_new_tab {
            self.new_tab();
        }
        if want_close_tab {
            self.try_close_tab(self.doc.active_tab);
        }
        if want_next_tab {
            self.next_tab();
        }
        if want_prev_tab {
            self.prev_tab();
        }
        // v0.2.40: Ctrl+Shift+P (y F1) abren el Command Palette.
        if ctx.input(|i| {
            i.key_pressed(egui::Key::F1)
                || (i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::P))
        }) {
            self.open_command_palette();
        }
        if want_quick_open {
            if self.quick_open.open {
                self.quick_open.close();
            } else {
                self.quick_open
                    .request_open(&self.doc.browse_dir, &mut self.quick_open_services);
            }
        }
        if want_save {
            self.save_document();
        }
        if want_save_as {
            self.save_document_as();
        }
        if want_undo {
            self.undo();
        }
        if want_redo {
            self.redo();
        }
        let (
            want_cargo_check,
            want_cargo_run,
            want_cargo_toggle,
            want_goto_def,
            want_hover,
            want_code_action,
            want_file_rename,
            want_symbol_rename,
            want_breakpoint_toggle,
            want_debug_step_over,
            want_debug_step_in,
            want_debug_step_out,
            want_debug_stop,
        ) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::F7),
                i.key_pressed(egui::Key::F5) && !i.modifiers.shift,
                // F5: la consola pasa a Ctrl+`; Ctrl+\ / Ctrl+Shift+\ son split.
                i.modifiers.ctrl && i.key_pressed(egui::Key::Backtick),
                i.key_pressed(egui::Key::F12),
                // v0.2.40: F1 queda para el Command Palette; hover/documentación es Ctrl+K.
                i.modifiers.ctrl && i.key_pressed(egui::Key::K),
                (i.modifiers.ctrl && i.key_pressed(egui::Key::Period))
                    || (i.modifiers.alt && i.key_pressed(egui::Key::Enter)),
                i.key_pressed(egui::Key::F2),
                i.modifiers.shift && i.key_pressed(egui::Key::F6),
                i.key_pressed(egui::Key::F9),
                i.key_pressed(egui::Key::F10),
                i.key_pressed(egui::Key::F11) && !i.modifiers.shift,
                i.key_pressed(egui::Key::F11) && i.modifiers.shift,
                i.key_pressed(egui::Key::F5) && i.modifiers.shift,
            )
        });
        if want_cargo_check {
            self.run_cargo(karkinos_core::cargo::CargoAction::Check);
        }
        if want_cargo_run {
            self.run_cargo(karkinos_core::cargo::CargoAction::Run);
        }
        if want_cargo_toggle {
            self.cargo.panel_open = !self.cargo.panel_open;
        }
        // F5 (Roadmap v0.2.31): Ctrl+\ parte vertical, Ctrl+Shift+\ horizontal.
        {
            let (split_vertical, split_horizontal) = ctx.input(|i| {
                (
                    i.modifiers.ctrl && !i.modifiers.shift && i.key_pressed(egui::Key::Backslash),
                    i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::Backslash),
                )
            });
            if split_vertical {
                self.toggle_split(crate::app::SplitDirection::Vertical);
            } else if split_horizontal {
                self.toggle_split(crate::app::SplitDirection::Horizontal);
            }
        }
        // F6 (Roadmap v0.2.32): Ctrl+Shift+F abre la búsqueda global.
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::F)) {
            self.open_workspace_search();
        }
        // v0.2.43: Ctrl+Shift+H abre la búsqueda con el reemplazo desplegado.
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::H)) {
            self.open_workspace_replace();
        }
        // F7 (Roadmap v0.2.34): Ctrl+Shift+O abre el selector de símbolos.
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::O)) {
            self.open_symbol_picker();
        }
        // v0.2.42: Ctrl+Shift+G abre la pestaña Source Control.
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::G)) {
            self.open_source_control();
        }
        // UI-7 (v0.2.38): Ctrl+Shift+M alterna el minimap.
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::M)) {
            self.toggle_minimap();
        }
        // v0.2.56: Ctrl+Shift+X abre la pestaña Extensions en la barra lateral unificada.
        if ctx.input(|i| i.modifiers.ctrl && i.modifiers.shift && i.key_pressed(egui::Key::X)) {
            self.open_extensions();
        }
        if want_goto_def {
            self.goto_definition();
        }
        if want_hover {
            self.request_hover();
        }
        if want_code_action {
            self.request_code_actions();
        }
        if want_file_rename {
            self.begin_rename_active_file();
        }
        if want_symbol_rename {
            self.lsp.rename_input.clear();
            self.lsp.rename_dialog_open = true;
        }
        if want_breakpoint_toggle {
            let line = self.editor_state.cursor_line;
            self.toggle_breakpoint(line);
        }
        if want_debug_step_over {
            self.step_over();
        }
        if want_debug_step_in {
            self.step_in();
        }
        if want_debug_step_out {
            self.step_out();
        }
        if want_debug_stop {
            self.stop_debugging();
        }
        if want_quit {
            self.try_close(ctx);
        }
        // S4: Ctrl+G abre "Ir a línea" — precargado con la línea
        // actual para editar el número en vez de escribirlo de cero.
        if want_goto && !self.doc.close_pending {
            self.goto_input = format!("{}", self.editor_state.cursor_line + 1);
            self.goto_pending = true;
        }
        // S2: Ctrl+F abre/cierra la barra de búsqueda.
        if want_find {
            self.find_open = !self.find_open;
            if self.find_open {
                self.find_update_matches();
            }
        }
        // S2: Esc cierra la barra de búsqueda cuando está abierta.
        if self.find_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.find_open = false;
        }
        // v0.2.44: Esc también cierra el visor de diff.
        if self.git_diff_modal.is_some() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.close_git_diff();
        }

        // S10: Ctrl+= (y Ctrl+Plus) agranda, Ctrl+- achica, Ctrl+0 restablece la fuente.
        let (want_zoom_in, want_zoom_out, want_zoom_reset) = ctx.input(|i| {
            (
                i.modifiers.ctrl
                    && (i.key_pressed(egui::Key::Equals) || i.key_pressed(egui::Key::Plus)),
                i.modifiers.ctrl && i.key_pressed(egui::Key::Minus),
                i.modifiers.ctrl && i.key_pressed(egui::Key::Num0),
            )
        });
        if want_zoom_in {
            self.zoom(true);
        }
        if want_zoom_out {
            self.zoom(false);
        }
        if want_zoom_reset {
            self.reset_zoom();
        }

        // Lo mismo si el cierre vino del botón X de la ventana o de
        // Alt+F4 (no solo de nuestros botones/atajos): con cambios
        // sin guardar try_close lo CANCELA y planta el diálogo.
        let x_close_requested = ctx.input(|i| i.viewport().close_requested());
        if x_close_requested {
            self.try_close(ctx);
        }

        self.ensure_logo_texture(ctx);

        let theme = self.theme();

        // Carapace S2/S5: el sustrato cubre toda la ventana; las placas
        // flotan encima y las costuras de 6 px lo dejan ver. Con la ventana
        // sin maximizar, las esquinas se redondean (12 px).
        paint_substrate(ctx, &theme);

        // Le sacamos la decoración nativa a la ventana (ver main()),
        // así que esta barra ocupa exactamente el lugar donde antes
        // estaba la barra nativa del sistema operativo — con nuestro
        // logo, "Karkinos", y los mismos botones de siempre.
        // UI-2 (v0.2.20): Tier 1 — barra de título unificada (36 px). Logo y
        // nombre a la izquierda; a la derecha las acciones de Cargo (Run …
        // Clippy) y los controles de ventana. El menú File, la búsqueda y los
        // temas viven en la franja de pestañas. Toda la barra arrastra la
        // ventana y el doble clic la maximiza.
        egui::TopBottomPanel::top("custom_title_bar")
            // Carapace: las costuras separan las placas; sin líneas de egui.
            .show_separator_line(false)
            .exact_height(crate::title_bar::TITLE_BAR_HEIGHT)
            // Carapace S5.1: zona de título sobre el sustrato, sin relleno.
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                let bar_rect = ui.max_rect();
                let drag_response =
                    ui.interact(bar_rect, ui.id().with("title_bar_drag"), egui::Sense::click_and_drag());
                if drag_response.double_clicked() {
                    let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                }
                if drag_response.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }

                ui.horizontal_centered(|ui| {
                    ui.add_space(10.0);
                    if let Some(tex) = &self.logo_texture {
                        ui.add(egui::Image::new((tex.id(), egui::vec2(18.0, 18.0))));
                    }
                    ui.add_space(6.0);
                    crate::title_bar::bold_label(
                        ui,
                        "Karkinos",
                        theme.text,
                        crate::theme::type_scale::BODY,
                        egui::Sense::hover(),
                    );

                    // Lado derecho: lo primero agregado queda más a la derecha.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if title_bar_icon_button(ui, TitleBarIcon::Close, &theme).clicked() {
                            self.try_close(ctx);
                        }
                        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                        let icon = if is_maximized { TitleBarIcon::Restore } else { TitleBarIcon::Maximize };
                        if title_bar_icon_button(ui, icon, &theme).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                        }
                        if title_bar_icon_button(ui, TitleBarIcon::Minimize, &theme).clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }
                        ui.add_space(6.0);

                        // S5: acciones de Cargo a la izquierda de los controles
                        // de ventana. Como el layout va de derecha a izquierda,
                        // se agregan al revés para que se vean Run … Clippy.
                        if ui.button("Clippy").on_hover_text("Run cargo clippy").clicked() {
                            self.run_cargo(karkinos_core::cargo::CargoAction::Clippy);
                        }
                        if ui.button("Test").on_hover_text("Run cargo test").clicked() {
                            self.run_cargo(karkinos_core::cargo::CargoAction::Test);
                        }
                        if ui.button("Check").on_hover_text("Run cargo check (F7)").clicked() {
                            self.run_cargo(karkinos_core::cargo::CargoAction::Check);
                        }
                        if ui.button("🐞 Debug").on_hover_text("Start / Resume Debugger (F5)").clicked() {
                            self.cargo.panel_open = true;
                            self.cargo.active_tab = 2;
                            self.start_debugging();
                        }
                        // Run es la acción principal: relleno de acento.
                        if crate::ui_components::primary_button(ui, &theme, "▶ Run")
                            .on_hover_text("Run cargo run (F5)")
                            .clicked()
                        {
                            self.run_cargo(karkinos_core::cargo::CargoAction::Run);
                        }

                        // S1 (auto-actualización): botón que solo existe
                        // cuando hay un release más nuevo con el binario de
                        // esta plataforma, con el tooltip de la versión.
                        // Un segundo click no repite el pedido: queda
                        // pendiente hasta que el bucle lo ejecute (spinner)
                        // y mientras descarga no se puede volver a apretar.
                        // S4: si el gestor de paquetes instaló Karkinos el
                        // click abre la terminal con `yay`/`paru` en vez de
                        // descargar nada (ver `update_service`).
                        if self.update_button_visible() {
                            let installing = self.update_installing();
                            let pending = self.update_pending();
                            let hover = match (
                                installing,
                                pending,
                                self.updates.available_version(),
                            ) {
                                (true, _, Some(version)) => format!("Installing {}", version),
                                (true, _, None) => "Installing update".to_string(),
                                (false, true, _) => "Update pending".to_string(),
                                (false, false, Some(version)) => format!("Update to {}", version),
                                (false, false, None) => "Update available".to_string(),
                            };
                            let icon = if installing {
                                TitleBarIcon::UpdateSpinner
                            } else {
                                TitleBarIcon::Update
                            };
                            let response = title_bar_icon_button(ui, icon, &theme)
                                .on_hover_text(hover);
                            if installing {
                                // El spinner se mueve con el reloj de egui.
                                ui.ctx().request_repaint_after(
                                    std::time::Duration::from_millis(80),
                                );
                            } else if response.clicked() {
                                self.start_update();
                            }
                        }
                    });
                });
            });

        draw_resize_handles(ctx);

        // UI-4 (v0.2.22): barra de estado refinada de 22 px con micro-píldoras e indicadores claros.
        egui::TopBottomPanel::bottom("status")
            // Carapace: las costuras separan las placas; sin líneas de egui.
            .show_separator_line(false)
            .exact_height(crate::title_bar::STATUS_BAR_HEIGHT)
            // Carapace S5.8: la barra de estado vive en la costura inferior,
            // directamente sobre el sustrato.
            .frame(egui::Frame::none().inner_margin(egui::Margin::symmetric(crate::theme::SEAM, 0.0)))
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.add_space(4.0);

                    // Indicador de guardado / dirty
                    if self.doc.dirty {
                        crate::title_bar::status_pill(
                            ui,
                            egui::RichText::new("Modified ●").color(theme.accent).size(crate::theme::type_scale::STATUS),
                            &theme,
                        );
                    } else {
                        crate::title_bar::status_pill(
                            ui,
                            egui::RichText::new("Saved").color(theme.success).size(crate::theme::type_scale::STATUS),
                            &theme,
                        );
                    }

                    // F8 (Roadmap v0.2.35): rama actual del repo.
                    if let Some(branch) = &self.git_status.branch {
                        crate::title_bar::status_pill(
                            ui,
                            egui::RichText::new(format!("git: {branch}"))
                                .color(theme.seam_text)
                                .size(crate::theme::type_scale::STATUS),
                            &theme,
                        );
                    }

                    // UI-8 (v0.2.38): chip cliqueable del minimap.
                    let map_color = if self.editor_state.show_minimap {
                        theme.accent
                    } else {
                        theme.seam_text
                    };
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("MAP").color(map_color).size(crate::theme::type_scale::STATUS),
                            )
                            .fill(theme.badge_bg)
                            .rounding(egui::Rounding::same(4.0)),
                        )
                        .on_hover_text("Toggle Minimap (Ctrl+Shift+M)")
                        .clicked()
                    {
                        self.toggle_minimap();
                    }

                    let path_str = self
                        .doc
                        .current_file
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "(unsaved)".to_string());
                    crate::title_bar::status_pill(
                        ui,
                        egui::RichText::new(&path_str).color(theme.text).size(crate::theme::type_scale::STATUS),
                        &theme,
                    );

                    crate::title_bar::status_pill(
                        ui,
                        egui::RichText::new(format!(
                            "Ln {}, Col {}",
                            self.editor_state.cursor_line + 1,
                            self.editor_state.cursor_col + 1
                        ))
                        .color(theme.seam_text)
                        .size(crate::theme::type_scale::STATUS),
                        &theme,
                    );

                    crate::title_bar::status_pill(
                        ui,
                        egui::RichText::new(format_size(self.doc.view_bytes))
                            .color(theme.seam_text)
                            .size(crate::theme::type_scale::STATUS),
                        &theme,
                    );

                    if self.doc.external_changed && !self.doc.dirty && self.doc.save_progress.is_none() {
                        crate::title_bar::status_pill(
                            ui,
                            egui::RichText::new("⚠ Changed on disk")
                                .color(theme.warning)
                                .size(crate::theme::type_scale::STATUS),
                            &theme,
                        );
                        if ui.small_button("Reload").clicked() {
                            self.reload();
                        }
                    }

                    if !self.doc.status.is_empty() {
                        crate::title_bar::status_pill(
                            ui,
                            egui::RichText::new(&self.doc.status).color(theme.text).size(crate::theme::type_scale::STATUS),
                            &theme,
                        );
                    }

                    // Grupo alineado a la derecha
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(4.0);

                        // Encoding
                        crate::title_bar::status_pill(
                            ui,
                            egui::RichText::new("UTF-8").color(theme.seam_text).size(crate::theme::type_scale::STATUS),
                            &theme,
                        );

                        // Line Ending
                        crate::title_bar::status_pill(
                            ui,
                            egui::RichText::new(self.doc.line_ending.as_str()).color(theme.seam_text).size(crate::theme::type_scale::STATUS),
                            &theme,
                        );

                        // Language badge
                        let lang = self.current_language();
                        let lang_badge = match lang {
                            crate::syntax::Language::Rust => "Rust 2021".to_string(),
                            crate::syntax::Language::JavaScript => format!("JS {}", lang.name()),
                            crate::syntax::Language::Html => format!("🌐 {}", lang.name()),
                            crate::syntax::Language::Css => format!("🎨 {}", lang.name()),
                            crate::syntax::Language::Java => format!("☕ {}", lang.name()),
                            crate::syntax::Language::Json => format!("{{ }} {}", lang.name()),
                            crate::syntax::Language::Markdown => format!("📝 {}", lang.name()),
                            crate::syntax::Language::Sql => format!("🗄 {}", lang.name()),
                            _ => format!("📄 {}", lang.name()),
                        };
                        crate::title_bar::status_pill(
                            ui,
                            egui::RichText::new(lang_badge).color(theme.text).size(crate::theme::type_scale::STATUS),
                            &theme,
                        );

                        // LSP Status pill
                        if lang == crate::syntax::Language::Rust {
                            let (lsp_text, lsp_color) = if self.lsp.client.is_some() {
                                ("● LSP Ready", theme.success)
                            } else {
                                ("LSP Off", theme.seam_text)
                            };
                            crate::title_bar::status_pill(
                                ui,
                                egui::RichText::new(lsp_text).color(lsp_color).size(crate::theme::type_scale::STATUS),
                                &theme,
                            );
                        }
                    });
                });
            });

        // S2: barra de búsqueda justo arriba de la barra de estado.
        self.show_find_bar(ctx);
        // S1 (Rust IDE): panel inferior de ejecución y diagnósticos de Cargo (F7 / F5 / Ctrl+`).
        self.show_cargo_panel(ctx, &theme);
        // Barra lateral unificada (v0.2.39): actividad y panel lateral compartido.
        self.show_activity_bar(ctx, &theme);
        self.show_sidebar_panel(ctx, &theme);

        // Carapace S5.2: la franja de pestañas se arma después de los paneles
        // laterales para que ocupe solo el ancho de la placa del editor y la
        // pestaña activa caiga justo sobre ella.
        // UI-2 (v0.2.20): Tier 2 — franja de pestañas y breadcrumb (30 px).
        // Menú File a la izquierda (abrir/guardar, búsqueda y temas);
        // breadcrumb del archivo activo a la derecha. Pestaña activa: fondo
        // del canvas, acento inferior de 2 px y nombre en negrita; las
        // inactivas quedan transparentes y en gris.
        egui::TopBottomPanel::top("tab_bar")
            // Carapace: las costuras separan las placas; sin líneas de egui.
            .show_separator_line(false)
            .exact_height(crate::title_bar::TAB_STRIP_HEIGHT)
            // Carapace S5.2: zona de pestañas sobre el sustrato, sin relleno;
            // queda alineada sobre la placa del editor.
            .frame(egui::Frame::none().outer_margin(egui::Margin {
                left: crate::theme::SEAM,
                right: crate::theme::SEAM,
                top: 0.0,
                bottom: 0.0,
            }))
            .show(ctx, |ui| {
                let strip = ui.max_rect();

                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.add_space(6.0);

                    // T2 (S4): menú File — abrir/guardar, búsqueda y temas en
                    // un solo desplegable. La acción elegida se acumula y se
                    // aplica después del closure (que ya presta `self`), igual
                    // que switch_to/close_target. El popup del selector de
                    // archivos se sigue anclando a este botón.
                    let mut file_action: Option<FileMenuAction> = None;
                    let file_menu = egui::menu::menu_button(ui, "📂 File", |ui| {
                        if ui
                            .add(egui::Button::new("New Tab").shortcut_text("Ctrl+T"))
                            .clicked()
                        {
                            file_action = Some(FileMenuAction::NewTab);
                            ui.close_menu();
                        }
                        if ui.add(egui::Button::new("Open File…")).clicked() {
                            file_action = Some(FileMenuAction::OpenFile);
                            ui.close_menu();
                        }
                        if ui.add(egui::Button::new("Open Folder…")).clicked() {
                            file_action = Some(FileMenuAction::OpenFolder);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .add(egui::Button::new("Save").shortcut_text("Ctrl+S"))
                            .clicked()
                        {
                            file_action = Some(FileMenuAction::Save);
                            ui.close_menu();
                        }
                        if ui.add(egui::Button::new("Save As…")).clicked() {
                            file_action = Some(FileMenuAction::SaveAs);
                            ui.close_menu();
                        }
                        ui.separator();
                        if ui
                            .add(egui::Button::new("Search Files…").shortcut_text("Ctrl+P"))
                            .clicked()
                        {
                            file_action = Some(FileMenuAction::SearchFiles);
                            ui.close_menu();
                        }
                        if ui
                            .add(
                                egui::Button::new("Search in Workspace…")
                                    .shortcut_text("Ctrl+Shift+F"),
                            )
                            .clicked()
                        {
                            file_action = Some(FileMenuAction::SearchInWorkspace);
                            ui.close_menu();
                        }
                        ui.separator();
                        ui.menu_button("🎨 Appearance", |ui| {
                            self.appearance_controls(ui);
                        });
                        ui.separator();
                        if ui
                            .add(egui::Button::new("Close Tab").shortcut_text("Ctrl+W"))
                            .clicked()
                        {
                            file_action = Some(FileMenuAction::CloseTab);
                            ui.close_menu();
                        }
                        if ui.add(egui::Button::new("Exit")).clicked() {
                            file_action = Some(FileMenuAction::Exit);
                            ui.close_menu();
                        }
                    });
                    self.picker_button_rect = Some(file_menu.response.interact_rect);
                    if let Some(action) = file_action {
                        self.apply_file_menu_action(action, Some(ctx));
                    }
                    ui.add_space(6.0);

                    let mut switch_to = None;
                    let mut close_target = None;

                    for (idx, tab) in self.doc.tabs.iter().enumerate() {
                        let is_active = idx == self.doc.active_tab;
                        let title = if is_active {
                            if let Some(ref p) = self.doc.current_file {
                                p.file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or("file")
                                    .to_string()
                            } else if !self.doc.file_path_input.is_empty() {
                                self.doc.file_path_input.clone()
                            } else {
                                "Untitled".to_string()
                            }
                        } else {
                            tab.display_title()
                        };
                        let dirty = is_active && self.doc.dirty;
                        let text_color = if is_active { theme.text } else { theme.seam_text };
                        let tab_rounding = egui::Rounding { nw: 6.0, ne: 6.0, sw: 0.0, se: 0.0 };

                        // Reservamos el slot del hover antes del contenido: se pinta
                        // debajo del texto cuando ya conocemos el rectángulo.
                        let hover_slot = ui.painter().add(egui::Shape::Noop);
                        let tab_frame = egui::Frame::none()
                            .inner_margin(egui::Margin::symmetric(10.0, 4.0))
                            .rounding(tab_rounding);

                        let tab_response = tab_frame.show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let label = if is_active {
                                    crate::title_bar::bold_label(
                                        ui,
                                        &title,
                                        text_color,
                                        crate::theme::type_scale::BODY,
                                        egui::Sense::click(),
                                    )
                                } else {
                                    ui.add(
                                        egui::Label::new(egui::RichText::new(&title).color(text_color))
                                            .sense(egui::Sense::click()),
                                    )
                                };
                                if label.clicked() {
                                    switch_to = Some(idx);
                                }
                                if dirty {
                                    ui.label(egui::RichText::new("●").color(theme.accent).size(crate::theme::type_scale::STATUS));
                                }

                                // v0.2.52: trazos vectoriales (sin glifo de fuente),
                                // igual que el botón de cierre de title_bar.rs.
                                let (x_rect, x_response) =
                                    ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::click());
                                let x_color = if x_response.hovered() {
                                    theme.danger
                                } else {
                                    theme.seam_text
                                };
                                let x_center = x_rect.center();
                                let h = 4.5;
                                let x_stroke = egui::Stroke::new(1.2_f32, x_color);
                                ui.painter().line_segment(
                                    [
                                        x_center + egui::vec2(-h, -h),
                                        x_center + egui::vec2(h, h),
                                    ],
                                    x_stroke,
                                );
                                ui.painter().line_segment(
                                    [
                                        x_center + egui::vec2(-h, h),
                                        x_center + egui::vec2(h, -h),
                                    ],
                                    x_stroke,
                                );
                                if x_response.on_hover_text("Close Tab (Ctrl+W)").clicked() {
                                    close_target = Some(idx);
                                }
                            });
                        });

                        let tab_rect = tab_response.response.rect;
                        if is_active {
                            // Carapace S5.2: la pestaña activa es un labio de la
                            // placa del editor: mismo relleno, baja hasta el borde
                            // de la franja sin costura y lleva el acento arriba.
                            let lip = active_tab_lip_rect(tab_rect, strip);
                            ui.painter().set(
                                hover_slot,
                                egui::Shape::Vec(vec![
                                    egui::Shape::rect_filled(lip, tab_rounding, theme.bg),
                                    egui::Shape::rect_filled(
                                        egui::Rect::from_min_max(
                                            lip.left_top() + egui::vec2(4.0, 0.0),
                                            egui::pos2(lip.right() - 4.0, lip.top() + 2.0),
                                        ),
                                        egui::Rounding::same(1.0),
                                        theme.accent,
                                    ),
                                ]),
                            );
                        } else if ui.rect_contains_pointer(tab_rect) {
                            ui.painter().set(
                                hover_slot,
                                egui::Shape::rect_filled(tab_rect, tab_rounding, theme.badge_bg),
                            );
                        }
                    }

                    // Nueva pestaña: botón redondo y discreto.
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("+").color(theme.seam_text))
                                .fill(egui::Color32::TRANSPARENT)
                                .rounding(egui::Rounding::same(10.0))
                                .min_size(egui::vec2(22.0, 22.0)),
                        )
                        .on_hover_text("New Tab (Ctrl+T)")
                        .clicked()
                    {
                        self.new_tab();
                    }

                    // Breadcrumb del archivo activo, alineado a la derecha.
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(10.0);
                        let crumb = match &self.doc.current_file {
                            Some(path) => {
                                let segments =
                                    crate::title_bar::breadcrumb_segments(path, &self.doc.browse_dir);
                                if segments.is_empty() {
                                    "Untitled".to_string()
                                } else {
                                    segments.join(" > ")
                                }
                            }
                            None => "Untitled".to_string(),
                        };
                        ui.label(egui::RichText::new(crumb).color(theme.seam_text).size(crate::theme::type_scale::SECONDARY));
                    });

                    if let Some(idx) = switch_to {
                        self.switch_tab(idx);
                    }
                    if let Some(idx) = close_target {
                        self.try_close_tab(idx);
                    }
                });
            });

        // Dropdown con el listado de carpetas/archivos
        self.show_picker_popup(ctx);


        // Sin márgenes propios: así el área de texto puede ocupar
        // el panel central entero, sin ese borde gris alrededor.
        // Carapace S5.5: la placa del editor, con costura a los lados. Las
        // esquinas superiores quedan rectas bajo el labio de la pestaña.
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(theme.bg)
                    .rounding(egui::Rounding {
                        nw: 0.0,
                        ne: 0.0,
                        sw: crate::theme::radius::PLATE,
                        se: crate::theme::radius::PLATE,
                    })
                    .outer_margin(egui::Margin {
                        left: crate::theme::SEAM,
                        right: crate::theme::SEAM,
                        top: 0.0,
                        bottom: 0.0,
                    }),
            )
            .show(ctx, |ui| {
                // Fondo minimalista con el logo, SOLO mientras el
                // buffer está vacío — apenas empezás a escribir,
                // desaparece (queda "detrás" del cursor).
                let plate_rect = ui.max_rect();
                let show_empty_state = show_empty_editor(
                    self.doc.current_file.is_none(),
                    self.doc.is_empty_buffer(),
                    self.doc.dirty,
                );

                // Editor propio (ver editor_widget.rs): dibuja SOLO
                // las líneas visibles en vez de relayoutear el texto
                // entero en cada tecla como hacía egui::TextEdit —
                // eso era lo que volvía lento al editor con archivos
                // grandes (1MB+).
                // S10: la fuente de verdad del zoom es App.font_size
                // (atajos Ctrl+=/- y botones +/- la tocaron mas
                // arriba en este MISMO frame): sincronizo el
                // EditorState justo antes de dibujar, para que el
                // tamaño aplique SIN esperar el frame siguiente.
                if (self.editor_state.font_size - self.font_size).abs() > f32::EPSILON {
                    self.editor_state.set_font_size(self.font_size);
                    if let Some(split) = self.split.as_mut() {
                        split.secondary.set_font_size(self.font_size);
                    }
                }
                // F5 (Roadmap v0.2.31): uno o dos paneles, con su propio
                // cursor y scroll sobre el mismo buffer.
                let response = self.show_editor_panes(ui, &theme);
                if show_empty_state {
                    self.draw_empty_editor(ui, plate_rect, &theme);
                }
                // S10: el Ctrl+Scroll zoomea DIRECTO en el EditorState
                // mientras dibuja; escribo el resultado de vuelta en
                // App (fuente de verdad) y aviso en la barra de estado.
                // OJO: este mirror es solo para lo que cambió DENTRO
                // de show() — los botones/atajos ya dejaron App nuevo
                // mas arriba y el state ya lo tomó arriba.
                let new_zoom_size = if (self.editor_state.font_size - self.font_size).abs() > f32::EPSILON {
                    Some(self.editor_state.font_size)
                } else if let Some(split) = self.split.as_ref() {
                    if (split.secondary.font_size - self.font_size).abs() > f32::EPSILON {
                        Some(split.secondary.font_size)
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(size) = new_zoom_size {
                    self.set_font_size(size);
                }
                // S3: corte previo si la acción fue estructural (Enter / Paste).
                if let Some(prev) = response.pre_break_snapshot {
                    self.doc.snapshot_text(&prev);
                }
                if response.changed {
                    self.doc.dirty = true;
                    // Una vez por edición real (no por frame): refresca
                    // el tamaño de la barra de estado.
                    self.doc.recalc_view_bytes();
                    // T2 (S1): el AST y el LSP necesitan el texto completo;
                    // recalcularlos en cada tecla trababa el editor. Se
                    // difieren y el bucle por frame los aplica tras 120 ms
                    // de calma (o al guardar / cambiar de pestaña / LSP).
                    self.mark_full_text_sync_pending();
                    // El debounce se revisa al principio de cada frame,
                    // así que hay que asegurar el frame siguiente desde
                    // acá: sin esto, al dejar de teclear no habría más
                    // eventos y el AST/LSP quedaría viejo.
                    ctx.request_repaint_after(crate::app::FULL_TEXT_SYNC_DEBOUNCE);
                    if self.find_open {
                        self.find_update_matches();
                    }
                    if response.force_snapshot {
                        self.doc.snapshot_if_changed();
                    } else {
                        self.doc.chunk_tracker.on_edit(crate::undo::EditAction::Typing, std::time::Instant::now());
                    }
                }
                // Al perder el foco (click afuera, etc.) tomamos un
                // snapshot para el historial de undo/redo.
                if response.lost_focus {
                    self.doc.snapshot_if_changed();
                }
                // S2: Sincronizar estado completo solo si hubo edición real;
                // si no, solo sincronizar metadatos ligeros para no clonar líneas ni undo_stack en cada frame.
                if response.changed {
                    self.sync_active_to_tab();
                } else {
                    self.sync_active_metadata_to_tab();
                }
            });

        // S1: al final, para que el diálogo SIEMPRE pinte por encima
        // de todos los paneles ya dibujados este frame.
        self.show_close_confirm(ctx);
        // T4 (S2/S5): resultado de la actualización (pregunta de reinicio
        // o el error de verificación), por encima de todo.
        self.show_update_result(ctx);
        // S8: confirmación de cierre de pestaña con cambios sin guardar
        self.show_tab_close_confirm(ctx);
        // S4: igual que el confirm, arriba de todo (los paneles
        // dibujados antes no le pisan al campo de entrada).
        self.show_goto_line(ctx);
        // UI-3 (v0.2.21): velo de fondo mientras haya un modal de búsqueda, acciones o rename.
        if self.quick_open.open
            || self.lsp.code_actions_menu_open
            || self.lsp.rename_dialog_open
            || self.command_palette.open
            || self.open_folder_modal.is_some()
            || self.show_recovery_modal
        {
            Self::paint_modal_backdrop(ctx, &self.theme());
        }
        // S7: diálogo modal de búsqueda rápida de archivos (Ctrl+P).
        self.show_quick_open(ctx);
        // Diálogo modal para nombrar archivo al guardar si no tiene nombre.
        self.show_save_name_dialog(ctx);
        // S4 (Rust IDE): Quick Fix / Code Actions (Ctrl+.)
        self.show_code_actions_modal(ctx);
        // S4 (Rust IDE): Symbol Rename (Shift+F6)
        self.show_rename_dialog(ctx);
        // F7 (Roadmap v0.2.34): selector de símbolos del documento.
        self.show_symbol_picker(ctx, &theme);
        // v0.2.44: visor de diff del Source Control.
        self.show_git_diff_modal(ctx, &theme);
        // v0.2.40: Command Palette por encima del resto de los modales.
        self.show_command_palette(ctx, &theme);
        // v0.2.45 (Tarea C): "Open Folder / Change Workspace", por encima de todo.
        self.show_open_folder_modal(ctx, &theme);
        // v0.2.51: Crash Recovery, por encima de todo al arrancar.
        self.show_recovery_modal(ctx, &theme);
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cutout_dark_background_removes_contours_and_preserves_artwork() {
        let img = image::load_from_memory(LOGO_BYTES).expect("logo.png debe decodificar").to_rgba8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let color_img = cutout_dark_background(&img);

        assert_eq!(color_img.size, [w, h]);
        assert_eq!(color_img.pixels.len(), w * h);

        // Las cuatro esquinas deben ser completamente transparentes
        assert_eq!(color_img.pixels[0], egui::Color32::TRANSPARENT);
        assert_eq!(color_img.pixels[w - 1], egui::Color32::TRANSPARENT);
        assert_eq!(color_img.pixels[(h - 1) * w], egui::Color32::TRANSPARENT);
        assert_eq!(color_img.pixels[h * w - 1], egui::Color32::TRANSPARENT);

        // Todo el perímetro de la imagen debe ser transparente (sin recuadro)
        for x in 0..w {
            assert_eq!(color_img.pixels[x], egui::Color32::TRANSPARENT, "borde superior en x={x}");
            assert_eq!(color_img.pixels[(h - 1) * w + x], egui::Color32::TRANSPARENT, "borde inferior en x={x}");
        }
        for y in 0..h {
            assert_eq!(color_img.pixels[y * w], egui::Color32::TRANSPARENT, "borde izquierdo en y={y}");
            assert_eq!(color_img.pixels[y * w + (w - 1)], egui::Color32::TRANSPARENT, "borde derecho en y={y}");
        }

        // El arte del centro debe conservar visibilidad y alfa
        let mut visible_pixels = 0usize;
        for p in &color_img.pixels {
            if p.a() > 0 {
                visible_pixels += 1;
            }
        }
        assert!(visible_pixels > 350_000, "el logo debe conservar sus píxeles visibles");
    }

    // ---- T1 (v0.2.78): altura compartida del dock inferior ----

    /// Corre tres frames del dock inferior con una pantalla de 1200×800.
    /// Tres frames alcanzan para que la altura persistida deje de ser la
    /// inicial y refleje lo que egui guardó del contenido.
    fn frames_del_dock(app: &mut EditorApp, ctx: &egui::Context, theme: &crate::theme::Theme) {
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            ..Default::default()
        };
        for _ in 0..3 {
            ctx.begin_frame(raw.clone());
            app.show_cargo_panel(ctx, theme);
            let _ = ctx.end_frame();
        }
    }

    /// Altura que egui persistió para el panel `"cargo_panel"`.
    fn altura_persistida_del_dock(ctx: &egui::Context) -> f32 {
        egui::containers::panel::PanelState::load(ctx, egui::Id::new("cargo_panel"))
            .expect("el panel del dock debe persistir su estado")
            .rect
            .height()
    }

    #[test]
    fn dock_conserva_altura_default_en_diagnostics_y_debugger() {
        let ctx = egui::Context::default();
        let theme = crate::theme::ThemeMode::default().theme();
        let mut app = EditorApp::default();
        app.cargo.panel_open = true;

        // Sólo pestañas sin PTY: la 0 arrancaría la terminal real.
        for tab in [1usize, 2] {
            app.cargo.active_tab = tab;
            frames_del_dock(&mut app, &ctx, &theme);
            let height = altura_persistida_del_dock(&ctx);
            assert!(
                (height - 200.0).abs() <= 1.0,
                "la pestaña {tab} debe conservar el alto por defecto de 200 px, pero persistió {height}"
            );
        }
    }

    #[test]
    fn dock_misma_altura_al_cambiar_de_pestana() {
        let ctx = egui::Context::default();
        let theme = crate::theme::ThemeMode::default().theme();
        let mut app = EditorApp::default();
        app.cargo.panel_open = true;

        app.cargo.active_tab = 1;
        frames_del_dock(&mut app, &ctx, &theme);
        let en_diagnostics = altura_persistida_del_dock(&ctx);

        app.cargo.active_tab = 2;
        frames_del_dock(&mut app, &ctx, &theme);
        let en_debugger = altura_persistida_del_dock(&ctx);

        assert!(
            (en_diagnostics - en_debugger).abs() <= 1.0,
            "el alto debe ser el mismo en las tres pestañas: diagnostics {en_diagnostics}, debugger {en_debugger}"
        );
    }

    /// Carapace S6.2: la búsqueda vacía invita a escribir; sin resultados
    /// nombra la consulta.
    #[test]
    fn estado_vacio_de_busqueda() {
        assert_eq!(search_empty_state("  ").0, "Type to search across the workspace");
        assert_eq!(search_empty_state("foo").0, "No matches for \u{201c}foo\u{201d}");
    }

    /// Carapace S6.1: el estado vacío solo aparece sin archivo, sin texto y
    /// sin cambios.
    #[test]
    fn estado_vacio_solo_en_buffer_sin_titulo_vacio_y_limpio() {
        assert!(show_empty_editor(true, true, false));
        assert!(!show_empty_editor(false, true, false), "con archivo abierto no");
        assert!(!show_empty_editor(true, false, false), "con texto no");
        assert!(!show_empty_editor(true, true, true), "con cambios no");
    }

    /// Carapace S6.1: la columna arranca al 12 % / 22 % de la placa y el
    /// asterismo de cinco estrellas queda dentro de la placa, en el
    /// cuadrante inferior derecho, con ~45 % de alto.
    #[test]
    fn asterismo_de_cancer_en_el_cuadrante_inferior_derecho() {
        let plate = egui::Rect::from_min_size(egui::pos2(100.0, 50.0), egui::vec2(1000.0, 800.0));
        let layout = empty_editor_layout(plate);
        assert_eq!(layout.column_origin, egui::pos2(220.0, 226.0));
        let (stars, links) = layout.asterism.expect("hay espacio para el asterismo");
        assert_eq!(stars.len(), 5);
        assert_eq!(links, vec![(4, 3), (3, 2), (2, 1), (2, 0)]);
        let top = stars.iter().map(|(p, _)| p.y).fold(f32::MAX, f32::min);
        let bottom = stars.iter().map(|(p, _)| p.y).fold(f32::MIN, f32::max);
        assert!(((bottom - top) - 360.0).abs() < 0.5, "alto del 45 %: {}", bottom - top);
        for (pos, _) in &stars {
            assert!(plate.contains(*pos));
            assert!(pos.x > plate.center().x, "a la derecha");
        }
        assert!(bottom > plate.center().y, "llega a la mitad inferior");
    }

    /// Carapace S6.1: en una placa de menos de 520 px solo quedan las acciones.
    #[test]
    fn asterismo_se_oculta_en_placas_angostas() {
        let plate = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(519.0, 600.0));
        assert!(empty_editor_layout(plate).asterism.is_none());
    }

    /// Carapace S5.3: el botón de opacidad del rail recorre 100 → 85 → 70 → 100.
    #[test]
    fn preset_de_opacidad_cicla_100_85_70() {
        assert_eq!(next_opacity_preset(1.0), 0.85);
        assert_eq!(next_opacity_preset(0.85), 0.70);
        assert_eq!(next_opacity_preset(0.70), 1.0);
        assert_eq!(next_opacity_preset(0.55), 1.0, "un valor fuera del ciclo vuelve a 100 %");
    }

    /// Carapace S5.2: el labio de la pestaña activa baja hasta el borde de
    /// la franja para unirse a la placa del editor.
    #[test]
    fn labio_de_pestana_llega_al_borde_de_la_franja() {
        let strip = egui::Rect::from_min_max(egui::pos2(0.0, 36.0), egui::pos2(800.0, 66.0));
        let tab = egui::Rect::from_min_max(egui::pos2(40.0, 40.0), egui::pos2(140.0, 62.0));
        let lip = active_tab_lip_rect(tab, strip);
        assert_eq!(lip.left(), 40.0);
        assert_eq!(lip.right(), 140.0);
        assert_eq!(lip.top(), 40.0);
        assert_eq!(lip.bottom(), 66.0);
    }

    /// Carapace S4: el aviso de opacidad menciona el compositor y en WSLg
    /// advierte que la transparencia puede no verse.
    #[test]
    fn aviso_de_opacidad_menciona_el_compositor() {
        assert_eq!(
            appearance_opacity_hint(false),
            "Transparency depends on your compositor."
        );
        assert!(appearance_opacity_hint(true).contains("WSLg"));
    }

    /// Carapace S4: los controles de apariencia se dibujan sin cambiar el
    /// estado cuando nadie los toca.
    #[test]
    fn controles_de_apariencia_no_cambian_nada_sin_input() {
        let ctx = egui::Context::default();
        let mut app = EditorApp::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| app.appearance_controls(ui));
        });
        assert_eq!(app.window_opacity, 1.0);
        assert_eq!(app.theme_mode, crate::theme::ThemeMode::Tidepool);
        assert!(!app.reduce_motion);
    }

    #[test]
    fn test_load_window_icon_has_transparency() {
        let icon = load_window_icon().expect("el ícono de ventana debe cargarse correctamente");
        assert!(icon.width > 0);
        assert!(icon.height > 0);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);

        // Esquina superior izquierda en RGBA (4 bytes): debe tener alpha = 0
        assert_eq!(icon.rgba[3], 0, "alpha de la esquina superior izquierda debe ser 0");
    }
}
