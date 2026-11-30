//! S9 (Roadmap v0.2.72): pestaña Extensions de la barra lateral.
//! T5 (S4): panel moderno de tarjetas — control segmentado, buscador propio,
//! estados vacíos/carga y hover animado con los mismos tokens del tema.

use eframe::egui;

use crate::app::EditorApp;
use crate::title_bar::icon_close_button;
use crate::ui_components::{
    empty_state, extension_card, loading_skeleton, pill_button, search_field, section_label,
    segmented_control, CardAction, CardState, ExtensionCard, PillKind,
};

/// S2: texto y color de la línea de compatibilidad de una tarjeta del
/// Marketplace. Lo que funciona va en `success`, lo parcial en `warning` y el
/// resto en `text_muted`.
fn compatibility_line(
    state: &crate::extensions_service::CompatState,
    theme: &crate::theme::Theme,
) -> (String, egui::Color32) {
    use crate::extension_themes::{
        compatibility_label, COMPATIBILITY_CHECKING, COMPATIBILITY_UNKNOWN,
    };
    use crate::extensions_service::CompatState;
    use karkinos_core::extension_manifest::Compatibility;
    match state {
        CompatState::Pending => (COMPATIBILITY_CHECKING.to_string(), theme.text_muted),
        CompatState::Failed => (COMPATIBILITY_UNKNOWN.to_string(), theme.text_muted),
        CompatState::Ready(compatibility) => {
            let color = match compatibility {
                Compatibility::Themes { partial: false, .. } => theme.success,
                Compatibility::Themes { partial: true, .. } => theme.warning,
                _ => theme.text_muted,
            };
            (compatibility_label(compatibility), color)
        }
    }
}

/// Versión a partir del nombre `<name>-<version>.vsix`, para los paquetes
/// cuyo manifiesto no se pudo leer.
fn version_from_file_name(file_name: &str) -> String {
    file_name
        .trim_end_matches(".vsix")
        .rsplit_once('-')
        .map(|(_, version)| version.to_string())
        .unwrap_or_else(|| "?".to_string())
}

impl EditorApp {
    /// Pestaña de Extensiones en la barra lateral unificada (v0.2.56):
    /// gestiona plugins instalados, catálogo Open VSX y sugerencias comunitarias
    /// en el mismo panel lateral que el explorador de archivos.
    pub(crate) fn render_extensions_tab(
        &mut self,
        ui: &mut egui::Ui,
        theme: &crate::theme::Theme,
        close_panel: &mut bool,
    ) {
        let mut do_search = false;
        let mut retry = false;
        let mut open_marketplace = false;
        let mut download_target: Option<karkinos_core::open_vsx::OpenVsxExtension> = None;
        let mut vsix_to_uninstall: Option<String> = None;
        let mut plugin_to_uninstall: Option<String> = None;
        let mut cmd_to_execute: Option<String> = None;
        let mut theme_to_apply: Option<String> = None;

        // T3 (S3): encabezado con el mismo lenguaje visual que Explorer,
        // Search y Source Control: título en versalitas y cierre a la derecha.
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new("Extensions")
                    .color(theme.text)
                    .font(crate::fonts::ui_semibold(ui, crate::theme::type_scale::BODY)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_close_button(ui, "Close", theme).clicked() {
                    *close_panel = true;
                }
            });
        });
        ui.add_space(2.0);

        // Línea de contexto debajo del título, como el nombre del workspace
        // en el Explorer; el contador deja de competir con el cierre.
        let counter = match self.extensions_tab {
            0 => format!(
                "{} installed",
                self.plugin_manager.len() + self.extension_catalog.packages.len()
            ),
            2 => format!("{} results", self.extensions.open_vsx_results.len()),
            _ => "4 curated".to_string(),
        };
        ui.label(
            egui::RichText::new(counter)
                .size(crate::theme::type_scale::STATUS)
                .color(theme.text_muted),
        );
        ui.add_space(4.0);

        // Control segmentado. Los índices de `extensions_tab` se mantienen
        // (0 = Installed, 2 = Marketplace, 1 = Showcase) y el mapeo queda acá.
        let mut segment = match self.extensions_tab {
            1 => 2,
            2 => 1,
            _ => 0,
        };
        if segmented_control(
            ui,
            theme,
            &mut segment,
            &["Installed", "Marketplace", "Showcase"],
        ) {
            self.extensions_tab = match segment {
                1 => 2,
                2 => 1,
                _ => 0,
            };
            // Al abrir Installed se relee la carpeta (por si cambió afuera).
            if self.extensions_tab == 0 {
                self.reload_extension_catalog();
            }
            if self.extensions_tab == 2
                && self.extensions.open_vsx_results.is_empty()
                && !self.extensions.open_vsx_searching
            {
                self.extensions.search_open_vsx("rust");
            }
        }
        ui.add_space(10.0);

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                match self.extensions_tab {
                    0 => {
                        let plugins = self.plugin_manager.installed_plugins();
                        let packages = &self.extension_catalog.packages;

                        if plugins.is_empty() && packages.is_empty() {
                            empty_state(
                                ui,
                                theme,
                                "🧩",
                                "No extensions yet",
                                "Browse the Marketplace to download packages.",
                            );
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                if pill_button(
                                    ui,
                                    theme,
                                    "Open Marketplace",
                                    PillKind::Primary,
                                )
                                .clicked()
                                {
                                    open_marketplace = true;
                                }
                            });
                        } else {
                            if !plugins.is_empty() {
                                section_label(ui, theme, "PLUGINS");
                                // Tarjetas apiladas sin separación: las divide su línea de 1 px.
                                let gap = ui.spacing().item_spacing.y;
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for plugin in &plugins {
                                    let card = ExtensionCard {
                                        title: plugin.name.clone(),
                                        publisher: "Builtin".to_string(),
                                        version: plugin.version.clone(),
                                        description: plugin.description.clone(),
                                        downloads: None,
                                        state: CardState::Active,
                                    };
                                    if extension_card(ui, theme, &card) == CardAction::Delete {
                                        plugin_to_uninstall = Some(plugin.name.clone());
                                    }
                                    if !plugin.commands.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            for cmd in &plugin.commands {
                                                if pill_button(
                                                    ui,
                                                    theme,
                                                    &format!("⚡ {}", cmd.title),
                                                    PillKind::Secondary,
                                                )
                                                .clicked()
                                                {
                                                    cmd_to_execute = Some(cmd.id.clone());
                                                }
                                            }
                                        });
                                    }
                                }
                                ui.spacing_mut().item_spacing.y = gap;
                            }

                            if !packages.is_empty() {
                                section_label(ui, theme, "DOWNLOADED PACKAGES");
                                // Tarjetas apiladas sin separación: las divide su línea de 1 px.
                                let gap = ui.spacing().item_spacing.y;
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for package in packages {
                                    // Spec S8: cada paquete dice qué aporta y si se
                                    // puede usar; los temas se aplican desde acá.
                                    let usable: Vec<_> = self
                                        .extension_catalog
                                        .themes_in(&package.file_name)
                                        .collect();
                                    let (title, publisher, version) = match &package.manifest {
                                        Ok(m) => (
                                            m.display_name.clone(),
                                            m.publisher.clone(),
                                            m.version.clone(),
                                        ),
                                        Err(_) => (
                                            package.file_name.clone(),
                                            "Unknown publisher".to_string(),
                                            version_from_file_name(&package.file_name),
                                        ),
                                    };
                                    let card = ExtensionCard {
                                        title,
                                        publisher,
                                        version,
                                        description: crate::extension_themes::package_summary(
                                            package,
                                            usable.len(),
                                        ),
                                        downloads: None,
                                        state: if usable.is_empty()
                                            && package.superseded_by.is_none()
                                        {
                                            CardState::Unsupported
                                        } else {
                                            CardState::Downloaded
                                        },
                                    };
                                    if extension_card(ui, theme, &card) == CardAction::Delete {
                                        vsix_to_uninstall = Some(package.file_name.clone());
                                    }
                                    if !usable.is_empty() {
                                        ui.horizontal_wrapped(|ui| {
                                            for ext_theme in &usable {
                                                let kind = if self.theme_mode == ext_theme.mode {
                                                    PillKind::Primary
                                                } else {
                                                    PillKind::Secondary
                                                };
                                                if pill_button(
                                                    ui,
                                                    theme,
                                                    &format!("Apply {}", ext_theme.label),
                                                    kind,
                                                )
                                                .clicked()
                                                {
                                                    theme_to_apply = Some(ext_theme.key.clone());
                                                }
                                            }
                                        });
                                    }
                                }
                                ui.spacing_mut().item_spacing.y = gap;
                            }
                        }
                    }
                    1 => {
                        section_label(ui, theme, "COMMUNITY SHOWCASE");
                        let showcase = [
                            (
                                "Git Lens & Blame",
                                "0.3.0",
                                "Inline git blame annotations, commit diff inspection, and file history.",
                            ),
                            (
                                "Markdown Live Preview",
                                "0.4.1",
                                "Real-time side-by-side formatted preview for Markdown and CommonMark files.",
                            ),
                            (
                                "Code Formatter & Linter",
                                "0.2.5",
                                "Automated code formatting for Rust, C/C++, Python, JS/TS, and Go on save.",
                            ),
                            (
                                "Snippet Expansion Pack",
                                "1.1.0",
                                "Fast boilerplate expansion and productivity snippets for popular languages.",
                            ),
                        ];
                        // Tarjetas apiladas sin separación: las divide su línea de 1 px.
                        let gap = ui.spacing().item_spacing.y;
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (name, version, description) in showcase {
                            let card = ExtensionCard {
                                title: name.to_string(),
                                publisher: "Community".to_string(),
                                version: version.to_string(),
                                description: description.to_string(),
                                downloads: None,
                                state: CardState::ComingSoon,
                            };
                            extension_card(ui, theme, &card);
                        }
                        ui.spacing_mut().item_spacing.y = gap;
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(
                                "💡 Implement `karkinos_core::plugin::Plugin` and submit a PR to contribute!",
                            )
                            .italics()
                            .size(crate::theme::type_scale::STATUS)
                            .color(theme.text_muted),
                        );
                    }
                    _ => {
                        let response = search_field(
                            ui,
                            theme,
                            &mut self.extensions.open_vsx_query_input,
                            "Search extensions…",
                        );
                        if response.lost_focus()
                            && ui.input(|i| i.key_pressed(egui::Key::Enter))
                        {
                            do_search = true;
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if pill_button(ui, theme, "Search", PillKind::Primary).clicked() {
                                do_search = true;
                            }
                            // Spec S9: solo temas (category=Themes, búsqueda vacía permitida).
                            if ui
                                .checkbox(&mut self.extensions.themes_only, "Themes only")
                                .changed()
                            {
                                do_search = true;
                            }
                            if !self.extensions.open_vsx_searching {
                                if let Some(ref status) = self.extensions.open_vsx_status {
                                    ui.label(
                                        egui::RichText::new(status)
                                            .size(crate::theme::type_scale::STATUS)
                                            .color(theme.text_muted),
                                    );
                                }
                            }
                        });
                        ui.add_space(8.0);

                        if self.extensions.open_vsx_searching {
                            loading_skeleton(ui, theme, 4);
                        } else if let Some(ref err) = self.extensions.open_vsx_error {
                            empty_state(ui, theme, "⚠", "Couldn't reach Open VSX", err);
                            ui.add_space(8.0);
                            ui.vertical_centered(|ui| {
                                if pill_button(ui, theme, "Retry", PillKind::Secondary).clicked()
                                {
                                    retry = true;
                                }
                            });
                        } else if self.extensions.open_vsx_results.is_empty() {
                            empty_state(ui, theme, "🔍", "No results", "Try another search term.");
                        } else {
                            let downloading = self.extensions.downloading.clone();
                            // Tarjetas apiladas sin separación: las divide su línea de 1 px.
                            let gap = ui.spacing().item_spacing.y;
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for ext in &self.extensions.open_vsx_results {
                                let ext_id = ext.id();
                                let state = if downloading.as_deref() == Some(ext_id.as_str()) {
                                    CardState::Downloading
                                } else if ext
                                    .vsix_file_name()
                                    .is_some_and(|name| self.extension_catalog.contains_file(&name))
                                {
                                    CardState::Downloaded
                                } else if ext.download_url.is_empty() {
                                    // Sin URL de descarga: tratamos la entrada como
                                    // no instalable, sin ofrecer un botón que falle.
                                    CardState::ComingSoon
                                } else {
                                    CardState::Available
                                };
                                let card = ExtensionCard {
                                    title: if ext.display_name.is_empty() {
                                        ext.name.clone()
                                    } else {
                                        ext.display_name.clone()
                                    },
                                    publisher: ext.namespace.clone(),
                                    version: ext.version.clone(),
                                    description: ext.description.clone(),
                                    downloads: if ext.download_count > 0 {
                                        Some(ext.download_count)
                                    } else {
                                        None
                                    },
                                    state,
                                };
                                match extension_card(ui, theme, &card) {
                                    CardAction::Download => {
                                        download_target = Some(ext.clone());
                                    }
                                    CardAction::Delete => {
                                        if let Some(name) = ext.vsix_file_name() {
                                            vsix_to_uninstall = Some(name);
                                        }
                                    }
                                    CardAction::None => {}
                                }
                                // S2: si funciona en Karkinos, antes de descargarla.
                                let (line, color) = compatibility_line(
                                    &self.extensions.compatibility(ext),
                                    theme,
                                );
                                ui.horizontal(|ui| {
                                    ui.add_space(12.0);
                                    ui.label(
                                        egui::RichText::new(line)
                                            .size(crate::theme::type_scale::STATUS)
                                            .color(color),
                                    );
                                });
                                ui.add_space(4.0);
                            }
                            ui.spacing_mut().item_spacing.y = gap;
                        }
                    }
                }
            });

        if open_marketplace {
            self.extensions_tab = 2;
            if self.extensions.open_vsx_results.is_empty()
                && !self.extensions.open_vsx_searching
            {
                self.extensions.search_open_vsx("rust");
            }
        }
        if do_search || retry {
            let q = self.extensions.open_vsx_query_input.clone();
            self.extensions.search_open_vsx(&q);
        }
        if let Some(target) = download_target {
            self.extensions.download_open_vsx_extension(&target);
        }
        if let Some(filename) = vsix_to_uninstall {
            self.delete_vsix_package(&filename);
        }
        if let Some(key) = theme_to_apply {
            self.apply_extension_theme(&key);
        }
        if let Some(name) = plugin_to_uninstall {
            self.uninstall_plugin(&name);
        }
        if let Some(cmd_id) = cmd_to_execute {
            self.execute_plugin_command(&cmd_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::ThemeMode;
    use karkinos_core::open_vsx::OpenVsxExtension;

    fn sample_results() -> Vec<OpenVsxExtension> {
        vec![
            OpenVsxExtension {
                namespace: "rust-lang".to_string(),
                name: "rust-analyzer".to_string(),
                version: "0.4.3101".to_string(),
                display_name: "rust-analyzer".to_string(),
                description: "Rust language support: completion, diagnostics and more.".to_string(),
                download_url: "https://example.com/rust-analyzer.vsix".to_string(),
                download_count: 1_200_000,
                manifest_url: String::new(),
            },
            OpenVsxExtension {
                namespace: "esbenp".to_string(),
                name: "prettier".to_string(),
                version: "10.1.0".to_string(),
                display_name: "Prettier".to_string(),
                description: "Code formatter using prettier.".to_string(),
                download_url: "https://example.com/prettier.vsix".to_string(),
                download_count: 34_500,
                manifest_url: String::new(),
            },
            OpenVsxExtension {
                namespace: "vadimcn".to_string(),
                name: "vscode-lldb".to_string(),
                version: "1.9.2".to_string(),
                display_name: "CodeLLDB".to_string(),
                description: "Native debugger based on LLDB.".to_string(),
                download_url: "https://example.com/lldb.vsix".to_string(),
                download_count: 812,
                manifest_url: String::new(),
            },
        ]
    }

    /// Recorre las formas pintadas y junta las de texto, para poder inspeccionar
    /// lo que egui realmente dibujó (texto, tamaño y color).
    fn collect_text<'a>(
        shapes: &'a [egui::epaint::ClippedShape],
        out: &mut Vec<&'a egui::epaint::TextShape>,
    ) {
        for clipped in shapes {
            collect_text_from_shape(&clipped.shape, out);
        }
    }

    fn collect_text_from_shape<'a>(
        shape: &'a egui::epaint::Shape,
        out: &mut Vec<&'a egui::epaint::TextShape>,
    ) {
        match shape {
            egui::epaint::Shape::Text(text) => out.push(text),
            egui::epaint::Shape::Vec(shapes) => {
                for shape in shapes {
                    collect_text_from_shape(shape, out);
                }
            }
            _ => {}
        }
    }

    /// Carapace S3.2/S5.4: el encabezado usa el mismo lenguaje visual que
    /// "Explorer": sentence case, 13.5 px y `text`.
    #[test]
    fn encabezado_extensions_usa_el_estilo_del_explorer() {
        let theme = ThemeMode::Dark.theme();
        let ctx = egui::Context::default();
        let mut app = EditorApp::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(320.0, 800.0),
            )),
            ..Default::default()
        };
        let mut closed = false;
        let output = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.render_extensions_tab(ui, &theme, &mut closed);
            });
        });

        let mut texts = Vec::new();
        collect_text(&output.shapes, &mut texts);
        let header = texts
            .iter()
            .find(|text| text.galley.text() == "Extensions")
            .unwrap_or_else(|| {
                let painted: Vec<_> = texts.iter().map(|t| t.galley.text()).collect();
                panic!("no se pintó el encabezado Extensions; textos pintados: {painted:?}")
            });
        let format = &header.galley.job.sections[0].format;
        assert_eq!(format.font_id.size, 13.5, "el encabezado debe medir 13.5 px");
        assert_eq!(format.color, theme.text, "el encabezado debe usar theme.text");
    }

    /// T5 (S4): el panel se renderiza sin pánico en las 3 pestañas y en todos
    /// los temas, con listas vacías y con resultados de ejemplo.
    #[test]
    fn render_extensions_tab_sin_panico_en_los_3_tabs_y_temas() {
        for mode in ThemeMode::ALL {
            let theme = mode.theme();
            for tab in [0usize, 1, 2] {
                for with_results in [false, true] {
                    let ctx = egui::Context::default();
                    let mut app = EditorApp::default();
                    app.extensions_tab = tab;
                    app.plugin_manager = karkinos_core::plugin::PluginManager::new();
                    if with_results {
                        app.extensions.open_vsx_results = sample_results();
                    }

                    let raw = egui::RawInput {
                        screen_rect: Some(egui::Rect::from_min_size(
                            egui::Pos2::ZERO,
                            egui::vec2(320.0, 800.0),
                        )),
                        ..Default::default()
                    };
                    let mut closed = false;
                    let _ = ctx.run(raw, |ctx| {
                        egui::CentralPanel::default().show(ctx, |ui| {
                            app.render_extensions_tab(ui, &theme, &mut closed);
                        });
                    });
                }
            }
        }
    }

    /// S2: cada tarjeta del Marketplace dice, debajo de la descripción, si
    /// la extensión funciona en Karkinos, con el color que le toca.
    #[test]
    fn marketplace_muestra_la_compatibilidad_de_cada_resultado() {
        use crate::extensions_service::CompatState;
        use karkinos_core::extension_manifest::Compatibility;

        let theme = ThemeMode::Dark.theme();
        let mut results = sample_results();
        for ext in &mut results {
            ext.manifest_url = format!("https://example.com/{}/package.json", ext.name);
        }
        let mut pending = results[0].clone();
        pending.name = "pending".to_string();
        pending.display_name = "Pending".to_string();
        let mut bare = results[0].clone();
        bare.name = "bare".to_string();
        bare.display_name = "Bare".to_string();
        bare.manifest_url = String::new();
        results.push(pending);
        results.push(bare);

        let mut app = EditorApp::default();
        app.plugin_manager = karkinos_core::plugin::PluginManager::new();
        app.extensions_tab = 2;
        app.extensions.set_compatibility(
            &results[0],
            CompatState::Ready(Compatibility::NeedsExtensionHost),
        );
        app.extensions.set_compatibility(
            &results[1],
            CompatState::Ready(Compatibility::Themes { count: 2, partial: false }),
        );
        app.extensions.set_compatibility(
            &results[2],
            CompatState::Ready(Compatibility::Themes { count: 1, partial: true }),
        );
        app.extensions.open_vsx_results = results;

        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(360.0, 1600.0),
            )),
            ..Default::default()
        };
        let mut closed = false;
        let output = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.render_extensions_tab(ui, &theme, &mut closed);
            });
        });

        let mut shapes = Vec::new();
        collect_text(&output.shapes, &mut shapes);
        let painted: Vec<&str> = shapes.iter().map(|t| t.galley.text()).collect();
        for (expected, color) in [
            ("Not supported yet: needs the VS Code extension host (JavaScript)", theme.text_muted),
            ("Works in Karkinos: 2 color themes", theme.success),
            ("Partly works: 1 color theme; other features need VS Code", theme.warning),
            ("Checking compatibility…", theme.text_muted),
            ("Couldn't check compatibility", theme.text_muted),
        ] {
            let shape = shapes
                .iter()
                .find(|t| t.galley.text() == expected)
                .unwrap_or_else(|| panic!("falta {expected:?}; se pintó: {painted:?}"));
            let format = &shape.galley.job.sections[0].format;
            assert_eq!(format.color, color, "color de {expected:?}");
            assert_eq!(format.font_id.size, crate::theme::type_scale::STATUS, "tamaño de {expected:?}");
        }
    }

    /// Spec S8: Installed dice qué aporta cada paquete descargado y ofrece
    /// aplicar sus temas; los que no se pueden usar lo dicen.
    #[test]
    fn installed_muestra_que_aporta_cada_paquete() {
        use crate::extension_themes::tests::{stored_zip, theme_package, TempDir};

        let dir = TempDir::new("ext-ui");
        std::fs::write(dir.0.join("tides-1.0.0.vsix"), theme_package("1.0.0", "#101820")).unwrap();
        // Una versión vieja del mismo paquete no se marca como no compatible.
        std::fs::write(dir.0.join("tides-0.9.0.vsix"), theme_package("0.9.0", "#202020")).unwrap();
        let code = stored_zip(&[(
            "extension/package.json",
            br#"{ "publisher": "acme", "name": "linter", "version": "2.0.0", "main": "./x.js" }"#,
        )]);
        std::fs::write(dir.0.join("linter-2.0.0.vsix"), code).unwrap();
        std::fs::write(dir.0.join("broken-0.1.0.vsix"), b"nope").unwrap();

        let theme = ThemeMode::Dark.theme();
        let ctx = egui::Context::default();
        let mut app = EditorApp::default();
        app.plugin_manager = karkinos_core::plugin::PluginManager::new();
        app.extensions = crate::extensions_service::ExtensionsService::with_dir(dir.0.clone());
        app.reload_extension_catalog();
        app.extensions_tab = 0;

        let raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(360.0, 1400.0),
            )),
            ..Default::default()
        };
        let mut closed = false;
        let output = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                app.render_extensions_tab(ui, &theme, &mut closed);
            });
        });

        let mut shapes = Vec::new();
        collect_text(&output.shapes, &mut shapes);
        let texts: Vec<&str> = shapes.iter().map(|t| t.galley.text()).collect();
        for expected in [
            "4 installed",
            "2 color themes. Version 1.0.0 is installed and used instead.",
            "Tides",
            "2 color themes",
            "Apply Tides Night",
            "Apply Tides Day",
            "Not supported: needs the VS Code extension host (JavaScript).",
            "Not supported",
            "broken-0.1.0.vsix",
        ] {
            assert!(texts.contains(&expected), "falta {expected:?}; se pintó: {texts:?}");
        }
        assert!(
            texts.iter().any(|t| t.starts_with("Couldn't read this package:")),
            "el paquete roto dice por qué; se pintó: {texts:?}"
        );
        let unsupported = texts.iter().filter(|t| **t == "Not supported").count();
        assert_eq!(unsupported, 2, "solo linter y el paquete roto; se pintó: {texts:?}");
    }
}
