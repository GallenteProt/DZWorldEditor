#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]
//! DayZ World Craft: terrain, objects and roads for DayZ maps.
mod app;
mod access;
mod asset_browser;
mod brush_ground;
mod brushes;
mod camera;
mod commands;
mod crossroads;
mod deleting;
mod exporting;
mod forest_tool;
mod i18n;
mod icons;
mod keys;
mod layout;
mod library_ui;
mod loot_proto_ui;
mod find_ui;
mod goto;
mod tool_icons;
mod map_check;
mod maskmods;
mod material_ui;
mod mission_ui;
mod models;
mod occlusion;
mod palette;
mod panels;
mod real_terrain_ui;
mod render;
mod satellite;
mod settings;
mod slots;
mod stamps_ui;
mod surfaces_ui;
mod theme;
mod proxies;
mod road_draw;
mod road_joins;
mod road_net_ui;
mod roundabouts;
mod team_ui;
mod updater;
mod viewport;

use eframe::egui;

struct Host {
    app: Option<app::App>,
    access: access::State,
    locked: bool,
    last: std::time::Instant,
}

impl eframe::App for Host {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        if !self.access.ready() {
            if !self.locked {
                if let Some(app) = &mut self.app {
                    if let Some(task) = &app.task { task.job.cancel(); }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(true));
                self.locked = true;
            }
            self.access.show(ctx);
            return;
        }
        if self.app.is_none() {
            let mut app = app::App::new(ctx.clone());
            if let Ok(s) = std::env::var("DZWE_AUTO") {
                app.autoscript = Some(viewport::AutoScript { steps: s.split(';').map(str::to_string).collect(), wait: 3 });
            }
            self.app = Some(app);
        }
        let app = self.app.as_mut().unwrap();
        if self.locked {
            ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(!app.settings.own_title_bar));
            self.last = std::time::Instant::now();
            self.locked = false;
        }
        let now = std::time::Instant::now();
        app.frame_ms = app.frame_ms * 0.9 + (now - self.last).as_secs_f32() * 100.0;
        if let Some(v) = &mut app.perf {
            v.push((now - self.last).as_secs_f32() * 1000.0);
        }
        self.last = now;
        // Road and track pieces are looked for on the work drive of the settings.
        dayz_road_tool::drive::set(&app.settings.tools.work_drive);
        app.tick();
        panels::ui(app, ctx);
        theme::follow_windows(ctx, &app.settings.theme);
        viewport::run_script(app, ctx);
        app.handle_screenshots(ctx);
    }
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        if !self.access.ready() { return; }
        if let Some(app) = &mut self.app {
            raw.events.append(&mut app.synthetic);
            if app.autoscript.is_some() { raw.modifiers = app.synthetic_modifiers; }
        }
    }
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(app) = &mut self.app {
            app.settings.save();
            app.updater.on_exit();
        }
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        // Without the Windows title bar when the editor draws its own.
        viewport: egui::ViewportBuilder::default().with_title(format!("DayZ World Craft {}", updater::version())).with_inner_size([1600.0, 950.0]).with_min_inner_size([1000.0, 600.0]).with_maximized(std::env::var_os("DZWE_AUTO").is_none()).with_decorations(true).with_icon(icons::window_icon()),
        depth_buffer: 24,
        multisampling: 0,
        renderer: eframe::Renderer::Glow,
        vsync: true,
        ..Default::default()
    };
    eframe::run_native("DayZ World Craft", options, Box::new(|cc| {
        let settings = settings::Settings::load();
        theme::apply(&cc.egui_ctx, settings.ui_scale, &settings.theme);
        Ok(Box::new(Host { app: None, access: access::State::load(), locked: true, last: std::time::Instant::now() }))
    }))
}
