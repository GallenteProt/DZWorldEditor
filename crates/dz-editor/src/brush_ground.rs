//! Where the surface and satellite brushes paint: only on ground that meets conditions (height,
//! slope, hollows, wetness, water and roads near by), as the rules of the generators.
use crate::app::{App, Mode};
use crate::i18n::{t, tf};
use dz_core::analysis::{downsample, Conditions, GroundMask, Landmarks, Needs, TerrainMaps, HOLLOW_RADIUS, MAX_SIDE};
use eframe::egui;
use std::hash::{Hash, Hasher};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::sync::Arc;

/// The maps the conditions of the brushes need. They are worked out in the background once a
/// condition is switched on, and again when the terrain, water or roads change.
#[derive(Default)]
pub struct GroundMaps {
    maps: Arc<TerrainMaps>,
    /// What the maps were made from; see [`key`].
    key: u64,
    work: Option<(u64, Receiver<TerrainMaps>)>,
    /// The revisions the key was last worked out at, and the key.
    seen: Option<((u64, u64, Needs), u64)>,
}

/// Stands for everything the maps are made from.
fn key(app: &mut App, needs: Needs) -> Option<u64> {
    let d = app.doc.as_ref()?;
    let height = app.renderer.lock().unwrap().height_rev;
    let now = (height, d.history.revision, needs);
    if let Some((_, key)) = app.ground.seen.filter(|s| s.0 == now) {
        return Some(key);
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (height, d.world.meta.sea_level.to_bits(), needs.hollow, needs.wetness, needs.water, needs.roads).hash(&mut h);
    if needs.water {
        d.world.objects.revision.hash(&mut h);
    }
    if needs.roads {
        for r in d.world.road_lines() {
            for p in &r.line {
                (p[0].to_bits(), p[1].to_bits()).hash(&mut h);
            }
        }
    }
    let key = h.finish();
    app.ground.seen = Some((now, key));
    Some(key)
}

/// Brings the maps up to date: in the background, or at once with `wait`.
fn update(app: &mut App, wait: bool) {
    let needs = app.paint.conditions.needs().or(app.sat.conditions.needs());
    if !needs.any() {
        return;
    }
    let Some(key) = key(app, needs) else { return };
    while app.ground.key != key {
        if let Some((made, rx)) = app.ground.work.take() {
            let done = if wait { rx.recv().map_err(|_| TryRecvError::Disconnected) } else { rx.try_recv() };
            match done {
                Ok(maps) => (app.ground.maps, app.ground.key) = (Arc::new(maps), made),
                Err(TryRecvError::Empty) => {
                    app.ground.work = Some((made, rx));
                    return;
                }
                Err(TryRecvError::Disconnected) => return,
            }
            continue;
        }
        let Some(d) = &app.doc else { return };
        let marks = if needs.water || needs.roads { Landmarks::of(&d.world) } else { Default::default() };
        let (small, sea) = (downsample(&d.world.height, MAX_SIDE), d.world.meta.sea_level);
        let (tx, rx) = channel();
        let ctx = app.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(TerrainMaps::of(&small, sea, &marks, needs, HOLLOW_RADIUS));
            ctx.request_repaint();
        });
        app.ground.work = Some((key, rx));
    }
}

/// Keeps the maps ready while one of the brushes is in use, so a stroke starts at once.
pub fn keep(app: &mut App) {
    if matches!(app.mode, Mode::Paint | Mode::Satellite) {
        update(app, false);
    }
}

/// Where a stroke with these conditions may paint on an image of the map of `width` by `height`
/// pixels; `None` for everywhere.
pub fn mask(app: &mut App, conditions: &Conditions, width: usize, height: usize) -> Option<GroundMask> {
    if conditions.is_empty() {
        return None;
    }
    update(app, true);
    Some(GroundMask::new(conditions.clone(), app.ground.maps.clone(), width, height))
}

/// Tells that a stroke or fill with conditions painted nothing.
pub fn warn_nothing(app: &mut App) {
    app.warn(t("Nothing was painted: no ground here meets the conditions of the brush"));
}

/// The conditions of the brush in its panel, with what the ground under the cursor is like.
pub fn panel(app: &App, ui: &mut egui::Ui, c: &mut Conditions) {
    // The tick shows that the brush has conditions while they are folded away.
    let title = t("Paint only where") + if c.is_empty() { "" } else { " ✔" };
    crate::theme::subsection(ui, &title, !c.is_empty(), |ui| {
        crate::library_ui::condition_rows(ui, c, true);
        let (Some(p), Some(d)) = (app.cursor_ground, &app.doc) else { return };
        let (x, z, h, maps) = (p[0], p[2], &d.world.height, &app.ground.maps);
        let mut text = tf("Under the cursor: {0} m high, slope {1}°", &[&format!("{:.0}", h.sample(x, z)), &format!("{:.0}", h.slope(x, z))]);
        let distance = |v: f32| if v < 1e9 { format!("{v:.0}") } else { "-".into() };
        for (on, label, value) in [
            (c.hollow.is_some() && !maps.hollow.is_empty(), "Hollows and ridges m", format!("{:.1}", maps.hollow_at(x, z))),
            (c.wetness.is_some() && !maps.wetness.is_empty(), "Wetness", format!("{:.2}", maps.wetness_at(x, z))),
            (c.water_dist.is_some() && !maps.water_dist.is_empty(), "Distance to water m", distance(maps.water_dist_at(x, z))),
            (c.road_dist.is_some() && !maps.road_dist.is_empty(), "Distance to roads m", distance(maps.road_dist_at(x, z))),
        ] {
            if on {
                text += &format!("\n{}: {value}", t(label));
            }
        }
        ui.weak(text);
    });
}
