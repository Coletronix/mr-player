//! The showcase views and slide-over configure drawer.
pub mod configure;
pub mod game;
pub mod home;
pub mod library;
pub mod settings;

use eframe::egui::{Margin, Ui};

/// A centered scrolling page container with generous showcase margins.
pub fn column(ui: &mut Ui, id: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    eframe::egui::ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let side = ((ui.available_width() - width) * 0.5).clamp(24.0, 220.0) as i8;
            eframe::egui::Frame::new()
                .inner_margin(Margin { left: side, right: side, top: 16, bottom: 28 })
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    add(ui);
                });
        });
}
