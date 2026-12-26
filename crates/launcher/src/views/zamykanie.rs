use crate::app::App;
use crate::theme;

/// Awaryjne zamykanie gry, która się zawiesiła.
///
/// Pokazywane na ekranie głównym i w podglądzie logu, bo na jednym z nich
/// gracz ląduje, gdy przywróci launcher w trakcie gry.
pub fn przycisk(app: &mut App, ui: &mut egui::Ui, wyglad: impl Fn(&str) -> egui::Button<'static>) {
    if app.gra_sie_zamyka() {
        ui.add_enabled(false, wyglad("Zamykam grę…"));
    } else if ui
        .add(wyglad("Zamknij grę"))
        .on_hover_text("Gdy Minecraft się zawiesił i nie da się go zamknąć normalnie.")
        .clicked()
    {
        app.pyta_o_zamkniecie_gry = true;
    }
}

/// Pytamy, bo przypadkowe kliknięcie w trakcie zwykłej gry kosztowałoby
/// gracza postępy od ostatniego zapisu świata.
pub fn okno(app: &mut App, ctx: &egui::Context) {
    egui::Window::new("zamykanie-gry")
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .frame(
            egui::Frame::NONE
                .fill(theme::PANEL)
                .stroke(egui::Stroke::new(1.0_f32, theme::AKCENT))
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(egui::Margin::same(20)),
        )
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.label(theme::naglowek("Zamknąć Minecrafta?", 17.0));
            ui.add_space(theme::S1);
            ui.label(
                egui::RichText::new(
                    "Użyj tego, gdy gra się zawiesiła. W świecie lokalnym możesz stracić \
                     to, co zdarzyło się od ostatniego zapisu. Jeśli gra działa, lepiej \
                     wyjdź z niej przez menu.",
                )
                .size(13.0)
                .color(theme::TEKST),
            );
            ui.add_space(theme::S2);
            ui.horizontal(|ui| {
                if ui.add(theme::przycisk_zwykly("Zamknij grę")).clicked() {
                    app.zamknij_gre();
                }
                if ui.add(theme::przycisk_zwykly("Anuluj")).clicked() {
                    app.pyta_o_zamkniecie_gry = false;
                }
            });
        });
}
