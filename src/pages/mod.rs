//! The pages the sidebar leads to.
pub mod game;
pub mod library;
pub mod settings;

use eframe::egui::{Margin, Ui};

/// A page's content in a column of comfortable width, matching Mr. Ripper.
pub fn column(ui: &mut Ui, id: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    eframe::egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let side = ((ui.available_width() - width) * 0.5).clamp(26.0, 200.0) as i8;
            eframe::egui::Frame::new()
                .inner_margin(Margin { left: side, right: side, top: 2, bottom: 20 })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    add(ui);
                });
        });
}
