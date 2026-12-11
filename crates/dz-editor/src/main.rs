#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
//! DayZ World Craft: terrain, objects and roads for DayZ maps.
mod app;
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
mod linked_dze;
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
mod preview;
mod project_mods;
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
    app: app::App,
    last: std::time::Instant,
    monitor_scale: Option<f32>,
    focus_on_open: bool,
}

impl eframe::App for Host {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.focus_on_open {
            if ctx.cumulative_pass_nr() == 0 {
                // eframe shows the native window after painting the first pass.
                ctx.request_repaint();
            } else {
                self.focus_on_open = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        let app = &mut self.app;
        let monitor_scale = ctx.native_pixels_per_point();
        if self.monitor_scale != monitor_scale {
            theme::apply_interface_scale(ctx, app.settings.ui_scale);
            self.monitor_scale = monitor_scale;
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
        raw.events.append(&mut self.app.synthetic);
        if self.app.autoscript.is_some() {
            raw.modifiers = self.app.synthetic_modifiers;
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.app.settings.save();
        self.app.updater.on_exit();
    }
}

fn main() -> eframe::Result<()> {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--version")) {
        #[cfg(target_os = "windows")]
        {
            #[link(name = "kernel32")]
            extern "system" {
                fn GetStdHandle(kind: u32) -> *mut std::ffi::c_void;
                fn AttachConsole(process_id: u32) -> i32;
            }
            // Preserve a redirected stdout, or use the caller's existing console.
            unsafe {
                let stdout = GetStdHandle(-11_i32 as u32);
                if stdout.is_null() || stdout as isize == -1 {
                    AttachConsole(u32::MAX);
                }
            }
        }
        println!("DayZ World Craft {}", updater::version());
        return Ok(());
    }

    let settings = settings::Settings::load();
    let options = eframe::NativeOptions {
        // Without the Windows title bar when the editor draws its own.
        viewport: egui::ViewportBuilder::default().with_title(format!("DayZ World Craft {}", updater::version())).with_inner_size([1600.0, 950.0]).with_min_inner_size([1000.0, 600.0]).with_maximized(std::env::var_os("DZWE_AUTO").is_none()).with_decorations(!settings.own_title_bar).with_icon(icons::window_icon()),
        depth_buffer: 24,
        multisampling: 0,
        renderer: eframe::Renderer::Glow,
        vsync: true,
        ..Default::default()
    };
    eframe::run_native("DayZ World Craft", options, Box::new(|cc| {
        let mut app = app::App::new(cc.egui_ctx.clone());
        let script = std::env::var("DZWE_AUTO").ok();
        let focus_on_open = cfg!(target_os = "windows") && script.is_none();
        if let Some(script) = script {
            app.autoscript = Some(viewport::AutoScript { steps: script.split(';').map(str::to_string).collect(), wait: 3 });
        }
        Ok(Box::new(Host { app, last: std::time::Instant::now(), monitor_scale: None, focus_on_open }))
    }))
}
