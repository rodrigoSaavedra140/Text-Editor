//! Carga de fuentes de la aplicación.
//!
//! La instalación vive en un módulo propio para que `main.rs` y los tests
//! tipografíen con la MISMA fuente. Sin esto, un test de layout correría
//! con la fuente de relleno de egui y no mediría el avance real de Geist
//! Mono, que es justo lo que el caret necesita seguir.

use eframe::egui;

/// Carapace S3.2: familia con nombre para el peso SemiBold de la UI.
pub const UI_SEMIBOLD: &str = "ui-semibold";
/// Carapace S3.2: familia con nombre para la negrita de código (Geist Mono Bold).
pub const MONO_BOLD: &str = "mono-bold";

/// Instala Geist (UI proporcional, Regular y SemiBold) y Geist Mono
/// (editor, terminal, logs; Regular y Bold). Es idempotente: llamarla dos
/// veces deja el mismo resultado, porque `set_fonts` reemplaza la
/// definición completa. Las fuentes por defecto de egui quedan detrás como
/// respaldo (emoji y símbolos).
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (name, bytes) in [
        ("GeistMono-Regular", &include_bytes!("../assets/fonts/GeistMono-Regular.ttf")[..]),
        ("GeistMono-Bold", &include_bytes!("../assets/fonts/GeistMono-Bold.ttf")[..]),
        ("Geist-Regular", &include_bytes!("../assets/fonts/Geist-Regular.ttf")[..]),
        ("Geist-SemiBold", &include_bytes!("../assets/fonts/Geist-SemiBold.ttf")[..]),
    ] {
        fonts
            .font_data
            .insert(name.to_owned(), egui::FontData::from_static(bytes));
    }

    let proportional_fallbacks = fonts
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let monospace_fallbacks = fonts
        .families
        .get(&egui::FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    fonts
        .families
        .entry(egui::FontFamily::Monospace)
        .or_default()
        .insert(0, "GeistMono-Regular".to_owned());
    fonts
        .families
        .entry(egui::FontFamily::Proportional)
        .or_default()
        .insert(0, "Geist-Regular".to_owned());

    let mut semibold = vec!["Geist-SemiBold".to_owned()];
    semibold.extend(proportional_fallbacks);
    fonts
        .families
        .insert(egui::FontFamily::Name(UI_SEMIBOLD.into()), semibold);

    let mut mono_bold = vec!["GeistMono-Bold".to_owned()];
    mono_bold.extend(monospace_fallbacks);
    fonts
        .families
        .insert(egui::FontFamily::Name(MONO_BOLD.into()), mono_bold);

    ctx.set_fonts(fonts);
}

/// Devuelve la familia con nombre si está instalada; si no (p. ej. en un
/// contexto de test sin `install_fonts`), la familia de respaldo.
fn named_or(ui: &egui::Ui, name: &str, fallback: egui::FontFamily) -> egui::FontFamily {
    let family = egui::FontFamily::Name(name.into());
    if ui.fonts(|f| f.families().contains(&family)) {
        family
    } else {
        fallback
    }
}

/// Carapace S3.2: `FontId` de Geist SemiBold para títulos y énfasis de la UI.
pub fn ui_semibold(ui: &egui::Ui, size: f32) -> egui::FontId {
    egui::FontId::new(size, named_or(ui, UI_SEMIBOLD, egui::FontFamily::Proportional))
}

/// Carapace S3.2: `FontId` de Geist Mono Bold (marca de palabra del editor vacío).
pub fn mono_bold(ui: &egui::Ui, size: f32) -> egui::FontId {
    egui::FontId::new(size, named_or(ui, MONO_BOLD, egui::FontFamily::Monospace))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Carapace S3.2: la UI usa Geist, el código Geist Mono, y las familias
    /// con nombre de los pesos fuertes quedan instaladas.
    #[test]
    fn install_fonts_registra_geist_y_las_familias_fuertes() {
        let ctx = egui::Context::default();
        install_fonts(&ctx);
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                let families = ui.fonts(|f| f.families());
                assert!(families.contains(&egui::FontFamily::Name(UI_SEMIBOLD.into())));
                assert!(families.contains(&egui::FontFamily::Name(MONO_BOLD.into())));
                assert_eq!(ui_semibold(ui, 13.5).family, egui::FontFamily::Name(UI_SEMIBOLD.into()));
                assert_eq!(mono_bold(ui, 44.0).family, egui::FontFamily::Name(MONO_BOLD.into()));
            });
        });
    }

    /// Sin `install_fonts`, los helpers caen a las familias por defecto en
    /// vez de pedir una familia inexistente (egui entra en pánico con eso).
    #[test]
    fn helpers_caen_a_la_familia_por_defecto_sin_fuentes_instaladas() {
        let ctx = egui::Context::default();
        let _ = ctx.run(Default::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                assert_eq!(ui_semibold(ui, 13.5).family, egui::FontFamily::Proportional);
                assert_eq!(mono_bold(ui, 13.5).family, egui::FontFamily::Monospace);
            });
        });
    }
}
