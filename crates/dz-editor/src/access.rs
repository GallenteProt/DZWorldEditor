use eframe::egui;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct State {
    value: String,
    input: String,
    message: String,
}

fn path() -> std::path::PathBuf {
    crate::settings::data_dir().join("access.dat")
}

fn current() -> Option<u64> {
    SystemTime::now().duration_since(UNIX_EPOCH).ok().map(|d| d.as_secs())
}

impl State {
    pub fn load() -> Self {
        let value = std::fs::read_to_string(path()).unwrap_or_default();
        Self { value, input: String::new(), message: String::new() }
    }

    pub fn ready(&self) -> bool {
        current().is_some_and(|n| dz_core::access::check(&self.value, n))
    }

    pub fn show(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.25).max(16.0));
                ui.heading("DayZ World Craft");
                ui.add_space(12.0);
                ui.label("License activation / Активация лицензии");
                ui.add_space(12.0);
                let r = ui.add(egui::TextEdit::singleline(&mut self.input)
                    .hint_text("License key").desired_width(420.0));
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button("Activate / Активировать").clicked() || enter {
                    let v = self.input.trim();
                    if current().is_some_and(|n| dz_core::access::check(v, n)) {
                        match dz_core::fsutil::atomic_write(&path(), v.as_bytes()) {
                            Ok(()) => {
                                self.value = v.to_owned();
                                self.input.clear();
                                self.message.clear();
                                ctx.request_repaint();
                            }
                            Err(e) => self.message = format!("Could not save license: {e}"),
                        }
                    } else {
                        self.message = "Invalid or expired license / Недействительный или просроченный ключ".into();
                    }
                }
                if !self.message.is_empty() {
                    ui.colored_label(egui::Color32::LIGHT_RED, &self.message);
                }
                ui.add_space(12.0);
                if ui.button("Exit / Выход").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }
}
