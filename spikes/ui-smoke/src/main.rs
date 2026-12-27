//! Minimal UI stack probe for gate G1 (AGENT.md §5.3). Not product code.

use eframe::egui;

struct SmokeApp {
    count: u32,
}

impl eframe::App for SmokeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("Deezly UI smoke spike");
            if ui.button("Increment").clicked() {
                self.count += 1;
            }
            ui.label(format!("count = {}", self.count));
        });
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "Deezly UI smoke spike",
        eframe::NativeOptions::default(),
        Box::new(|_cc| Ok(Box::new(SmokeApp { count: 0 }))),
    )
}
