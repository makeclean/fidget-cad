use eframe::egui;
use fidget_cad::ui::FidgetCadApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Fidget CAD — Hierarchical Geant4 F-Rep Engine")
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Fidget CAD",
        options,
        Box::new(|cc| Ok(Box::new(FidgetCadApp::new(cc)))),
    )
}
