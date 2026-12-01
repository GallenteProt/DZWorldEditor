//! Generated roads in the editor: drawing and editing the road network, and its models in the
//! views. A second way of making roads, next to the classic roads of game parts; the Roads
//! panel switches between the two.
//!
//! The views show the very models a build writes (`dz_core::road_net::pieces`), read back
//! from their bytes, so what is seen is what the game gets.
use crate::app::App;
use crate::camera::View;
use crate::i18n::{t, tf};
use crate::panels::{about, hint, key_hints};
use crate::theme::{self, row, section};
use dz_core::edit::Change;
use dz_core::road_net::{self, RoadNet, RoadStyle};
use eframe::egui::{self, vec2, Color32, Pos2, Stroke};
use std::collections::HashMap;
use std::sync::Arc;

/// Model ids of the generated road pieces in the renderer: above the proxies, below the clutter.
pub const GEN_BASE: u32 = 0x7C00_0000;

/// Which way the Roads panel makes roads.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum RoadSystem {
    #[default]
    Classic,
    Generated,
}

/// A generated model as the views draw it.
pub struct NetPiece {
    pub key: u32,
    pub origin: [f32; 2],
    /// Farthest point from the origin, m.
    pub radius: f32,
    pub mesh: Arc<dayz_road_tool::mesh3d::ModelMesh>,
    /// The painted junction textures it uses.
    pub textures: Vec<(String, Arc<road_net::bake::Image>)>,
    /// The materials made for it.
    pub materials: Vec<(String, String)>,
}

#[derive(Default)]
pub struct NetTool {
    pub system: RoadSystem,
    /// Road type of new roads; the first one known when empty.
    pub family: String,
    /// The node the road being drawn goes on from.
    pub chain: Option<u64>,
    pub selected: Option<u64>,
    /// The node being dragged and the network before the drag.
    drag: Option<(u64, RoadNet)>,
    /// The network before a change in the panel that lasts several frames.
    edit_before: Option<RoadNet>,
    /// The same for the place of a line where a road enters.
    mark_before: Option<RoadNet>,
    /// The network the layout and the pieces were made for, and whether its junctions were
    /// painted coarsely, as they are while a node is dragged.
    made_for: Option<RoadNet>,
    made_coarse: bool,
    /// Painters of junction textures: fine, and coarse while dragging.
    bakers: Option<(Arc<road_net::bake::Baker>, Arc<road_net::bake::Baker>)>,
    pub layout: road_net::Layout,
    pub pieces: Vec<NetPiece>,
    /// The paved ground of the network as triangles on the map, to keep clutter off it.
    pub ground: Vec<[[f32; 2]; 3]>,
    styles: HashMap<String, RoadStyle>,
    /// Renderer ids of the models made so far, by their contents.
    keys: HashMap<u64, u32>,
    /// Goes up whenever the pieces change, so the views list them again.
    pub rev: u64,
}

/// The generated roads tool is in use.
pub fn active(app: &App) -> bool {
    app.mode == crate::app::Mode::Lines && app.settings.experimental && app.net.system == RoadSystem::Generated
}

fn family(app: &App) -> String {
    if !app.net.family.is_empty() {
        return app.net.family.clone();
    }
    let known = &app.road_families;
    ["asf2", "asf1", "asf3"].iter().map(|s| s.to_string()).find(|f| known.is_empty() || known.contains(f)).or_else(|| known.first().cloned()).unwrap_or_else(|| "asf2".into())
}

/// Makes the layout and the models again when the network changed.
pub fn refresh(app: &mut App) {
    let Some(doc) = &app.doc else {
        if !app.net.pieces.is_empty() {
            app.net.pieces.clear();
            app.net.ground.clear();
            app.net.layout = Default::default();
            app.net.made_for = None;
            app.net.rev += 1;
        }
        return;
    };
    let net = &doc.world.road_net;
    let coarse = app.net.drag.is_some();
    if app.net.made_for.as_ref() == Some(net) && app.net.made_coarse == coarse {
        return;
    }
    let tool = &mut app.net;
    let root = app.db.root();
    let (fine, rough) = tool.bakers.get_or_insert_with(|| (Arc::new(road_net::bake::Baker::new(root, 512)), Arc::new(road_net::bake::Baker::new(root, 128)))).clone();
    let baker = if coarse { rough } else { fine };
    for e in &net.edges {
        if !tool.styles.contains_key(&e.family) {
            tool.styles.insert(e.family.clone(), RoadStyle::of(Some(root), &e.family));
        }
    }
    tool.layout = road_net::layout(net, &tool.styles);
    tool.ground = ground_triangles(&tool.layout);
    tool.pieces.clear();
    for p in road_net::pieces(net, &tool.styles, Some(&baker), &doc.world.meta.map_id) {
        let bytes = p.model.write();
        let Ok(mesh) = dayz_road_tool::mesh3d::parse(&bytes) else { continue };
        let hash = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            bytes.hash(&mut h);
            h.finish()
        };
        let next = GEN_BASE + tool.keys.len() as u32;
        let key = *tool.keys.entry(hash).or_insert(next);
        let radius = mesh.surfaces.iter().flat_map(|s| &s.positions).map(|q| q[0].hypot(q[2])).fold(0.0, f32::max);
        tool.pieces.push(NetPiece { key, origin: p.origin, radius, mesh: Arc::new(mesh), textures: p.textures, materials: p.materials });
    }
    tool.made_for = Some(net.clone());
    tool.made_coarse = coarse;
    tool.rev += 1;
}

/// The roads and junctions of a layout as triangles on the map.
fn ground_triangles(lay: &road_net::Layout) -> Vec<[[f32; 2]; 3]> {
    let mut out = Vec::new();
    for e in &lay.edges {
        // The outline runs up the left side and back down the right.
        let o = e.outline();
        let n = o.len() / 2;
        for i in 0..n.saturating_sub(1) {
            let (l0, l1, r0, r1) = (o[i], o[i + 1], o[2 * n - 1 - i], o[2 * n - 2 - i]);
            out.push([l0, r0, r1]);
            out.push([l0, r1, l1]);
        }
    }
    for j in &lay.junctions {
        for k in 0..j.outline.len() {
            out.push([j.center, j.outline[k], j.outline[(k + 1) % j.outline.len()]]);
        }
    }
    out
}

/// The node under the mouse, within a few points of it.
fn node_at(net: &RoadNet, world: &dz_core::world::World, v: &View, mouse: Pos2) -> Option<u64> {
    net.nodes
        .iter()
        .filter_map(|n| {
            let s = v.project([n.pos[0], world.height.sample(n.pos[0], n.pos[1]) + 0.2, n.pos[1]])?;
            let d = s.distance(mouse);
            (d < 10.0).then_some((n.id, d))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|x| x.0)
}

/// The road under the mouse and the point of its centre line nearest the ground point `at`.
fn edge_at(tool: &NetTool, world: &dz_core::world::World, v: &View, mouse: Pos2, at: [f32; 2]) -> Option<(u64, [f32; 2])> {
    let mut best: Option<(u64, [f32; 2], f32)> = None;
    for e in &tool.layout.edges {
        let line = e.centre();
        let screen: Vec<Option<Pos2>> = line.iter().map(|p| v.project([p[0], world.height.sample(p[0], p[1]) + 0.2, p[1]])).collect();
        for k in 1..line.len() {
            let (Some(a), Some(b)) = (screen[k - 1], screen[k]) else { continue };
            let ab = b - a;
            let t = ((mouse - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
            let d = mouse.distance(a + ab * t);
            if d < 8.0 && best.is_none_or(|x| d < x.2) {
                // The point on the line nearest the ground under the mouse.
                let (p, q) = (line[k - 1], line[k]);
                let pq = [q[0] - p[0], q[1] - p[1]];
                let s = (((at[0] - p[0]) * pq[0] + (at[1] - p[1]) * pq[1]) / (pq[0] * pq[0] + pq[1] * pq[1]).max(1e-6)).clamp(0.0, 1.0);
                best = Some((e.edge, [p[0] + pq[0] * s, p[1] + pq[1] * s], d));
            }
        }
    }
    best.map(|b| (b.0, b.1))
}

/// Mouse and keys while the tool is in use: clicks lay a road from node to node, a click on a
/// node or a road joins it, a node is dragged to move it.
pub fn input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<[f32; 3]>, mouse: Pos2) {
    let fam = family(app);
    let Some(doc) = &mut app.doc else { return };
    let typing = ctx.wants_keyboard_input();
    let (down, esc, del, press) = ctx.input(|i| (i.pointer.primary_down(), i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Delete), i.pointer.press_origin()));
    let tool = &mut app.net;
    if let Some((id, _)) = tool.drag {
        if down {
            if let (Some(h), Some(n)) = (hit, doc.world.road_net.node_mut(id)) {
                n.pos = [h[0], h[2]];
            }
            return;
        }
        let (_, before) = tool.drag.take().unwrap();
        if before != doc.world.road_net {
            doc.history.push(t("Move road node"), Change::RoadNet(before));
        }
        return;
    }
    if esc || resp.secondary_clicked() {
        tool.chain = None;
    }
    if del && !typing {
        if let Some(id) = tool.selected.take() {
            let before = doc.world.road_net.clone();
            doc.world.road_net.remove_node(id);
            doc.history.push(t("Delete road node"), Change::RoadNet(before));
            tool.chain = None;
        }
    }
    if resp.drag_started_by(egui::PointerButton::Primary) {
        if let Some(id) = press.and_then(|p| node_at(&doc.world.road_net, &doc.world, v, p)) {
            tool.selected = Some(id);
            tool.drag = Some((id, doc.world.road_net.clone()));
        }
        return;
    }
    if !resp.clicked() {
        return;
    }
    let Some(h) = hit else { return };
    let at = [h[0], h[2]];
    let before = doc.world.road_net.clone();
    let on_node = node_at(&doc.world.road_net, &doc.world, v, mouse);
    let on_edge = if on_node.is_none() { edge_at(tool, &doc.world, v, mouse, at) } else { None };
    let net = &mut doc.world.road_net;
    let (node, what) = match (on_node, on_edge) {
        (Some(id), _) => (id, t("Join roads")),
        (None, Some((edge, p))) => match net.split_edge(edge, p) {
            Some(id) => (id, t("Join roads")),
            None => return,
        },
        _ => (net.add_node(at), t("Add road node")),
    };
    if let Some(from) = tool.chain.filter(|c| *c != node) {
        net.connect(from, node, &fam);
    }
    tool.chain = Some(node);
    tool.selected = Some(node);
    if before != doc.world.road_net {
        doc.history.push(what, Change::RoadNet(before));
    }
}

/// The network over the view: road outlines, nodes, and the road about to be laid.
pub fn draw(app: &App, painter: &egui::Painter, v: &View, world: &dz_core::world::World, cursor: Option<[f32; 2]>) {
    let tool = &app.net;
    let net = &world.road_net;
    let edge_colour = Color32::from_rgba_unmultiplied(255, 190, 90, 150);
    for e in &tool.layout.edges {
        let mut outline = e.outline();
        if let Some(first) = outline.first().copied() {
            outline.push(first);
        }
        crate::viewport::draw_polyline(painter, v, world, &outline, Stroke::new(1.0_f32, edge_colour));
        crate::viewport::draw_polyline(painter, v, world, &e.centre(), Stroke::new(1.5_f32, Color32::from_rgba_unmultiplied(255, 150, 40, 200)));
    }
    for j in &tool.layout.junctions {
        let mut outline = j.outline.clone();
        if let Some(first) = outline.first().copied() {
            outline.push(first);
        }
        crate::viewport::draw_polyline(painter, v, world, &outline, Stroke::new(1.5_f32, Color32::from_rgb(120, 190, 255)));
    }
    if let (Some(from), Some(c)) = (tool.chain.and_then(|c| net.node(c)), cursor) {
        crate::viewport::draw_polyline(painter, v, world, &[from.pos, c], Stroke::new(2.0_f32, Color32::from_rgb(255, 230, 90)));
    }
    for n in &net.nodes {
        let Some(s) = v.project([n.pos[0], world.height.sample(n.pos[0], n.pos[1]) + 0.2, n.pos[1]]) else { continue };
        if !v.rect.expand(20.0).contains(s) {
            continue;
        }
        let selected = tool.selected == Some(n.id);
        let colour = if selected {
            Color32::from_rgb(255, 230, 90)
        } else if net.degree(n.id) >= 3 {
            Color32::from_rgb(120, 190, 255)
        } else {
            Color32::from_rgb(255, 150, 40)
        };
        painter.circle(s, if selected { 6.0 } else { 4.5 }, colour, Stroke::new(1.0_f32, Color32::BLACK));
    }
}

/// The models of the network for the views: what is in reach of the camera, and what still
/// has to be loaded.
pub fn instances(tool: &NetTool, v: &View, world: &dz_core::world::World, mut found: impl FnMut(&NetPiece, [f32; 3])) {
    let half = (v.rect.width().max(v.rect.height()) * v.mpp * 0.75).max(10.0);
    for p in &tool.pieces {
        let (dx, dz) = (p.origin[0] - v.eye[0], p.origin[1] - v.eye[2]);
        let far = if v.ortho { dx.abs() - p.radius > half || dz.abs() - p.radius > half } else { dx.hypot(dz) - p.radius > 3000.0 };
        if !far {
            found(p, [p.origin[0], world.height.sample(p.origin[0], p.origin[1]), p.origin[1]]);
        }
    }
}

/// The Roads panel while generated roads are made.
pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    section(ui, &crate::icons::with(crate::icons::PATH, &t("Generated roads")), true, |ui| {
        about(ui, &t("Roads made of models the editor generates: they follow any line and meet at any angle. Build (F7) writes the models into the map."));
        let families = app.road_families.clone();
        let mut current = family(app);
        row(ui, &t("Road type"), |ui| {
            let w = ui.available_width();
            egui::ComboBox::from_id_salt("net_family").selected_text(current.clone()).width(w).truncate().show_ui(ui, |ui| {
                let list = if families.is_empty() { vec!["asf1".into(), "asf2".into(), "asf3".into(), "city".into(), "grav".into(), "mud".into()] } else { families };
                for f in list {
                    ui.selectable_value(&mut current, f.clone(), f);
                }
            });
        });
        app.net.family = current;
        ui.add_space(2.0);
        hint(ui, &t("Click on the map to lay a road point by point. Click a node or a road to join it: where three or more roads meet, a junction is made."));
        key_hints(ui, &[
            (t("Drag"), t("Move a node")),
            ("Delete".into(), t("Delete the selected node")),
            (format!("Esc / {}", t("Right click")), t("End the road")),
        ]);
    });
    let Some(doc) = &mut app.doc else { return };
    if let Some(id) = app.net.selected.filter(|id| doc.world.road_net.node(*id).is_some()) {
        section(ui, &crate::icons::with(crate::icons::CIRCLE_DASHED, &t("Selected node")), true, |ui| {
            let degree = doc.world.road_net.degree(id);
            let before = doc.world.road_net.clone();
            let mut corner = doc.world.road_net.node(id).map_or(road_net::DEFAULT_CORNER, |n| n.corner);
            let mut changed = false;
            row(ui, &t("Corner radius"), |ui| {
                let r = ui.add_enabled(degree >= 3, crate::theme::ValueField::new(&mut corner, 0.0..=40.0));
                changed = r.changed();
                if r.changed() && app.net.edit_before.is_none() {
                    app.net.edit_before = Some(before.clone());
                }
                if !r.dragged() && !r.has_focus() {
                    if let Some(b) = app.net.edit_before.take() {
                        if b != doc.world.road_net {
                            doc.history.push(t("Corner radius"), Change::RoadNet(b));
                        }
                    }
                }
            });
            if changed {
                if let Some(n) = doc.world.road_net.node_mut(id) {
                    n.corner = corner;
                }
            }
            if degree < 3 {
                hint(ui, &t("The corner radius rounds the corners of a junction of three or more roads."));
            } else {
                // The line painted where each road enters, named by the way the road leaves.
                ui.add_space(4.0);
                ui.label(egui::RichText::new(t("Lines where the roads enter")).small().color(theme::TEXT_DIM));
                let here = doc.world.road_net.node(id).map_or([0.0; 2], |n| n.pos);
                let arms: Vec<(u64, String, String)> = doc
                    .world
                    .road_net
                    .edges
                    .iter()
                    .filter(|e| e.a == id || e.b == id)
                    .filter_map(|e| {
                        let other = doc.world.road_net.node(if e.a == id { e.b } else { e.a })?;
                        Some((e.id, compass(other.pos[0] - here[0], other.pos[1] - here[1]), e.family.clone()))
                    })
                    .collect();
                for (edge, way, family) in arms {
                    let mut m = doc.world.road_net.marking(edge, id);
                    row(ui, &format!("{way} · {family}"), |ui| {
                        let w = ui.available_width();
                        egui::ComboBox::from_id_salt(("net_mark", edge)).selected_text(marking_name(m)).width(w).show_ui(ui, |ui| {
                            for k in dz_core::road_net::Marking::ALL {
                                ui.selectable_value(&mut m, k, marking_name(k));
                            }
                        });
                    });
                    if m != doc.world.road_net.marking(edge, id) {
                        let before = doc.world.road_net.clone();
                        doc.world.road_net.set_marking(edge, id, m);
                        doc.history.push(t("Road marking"), Change::RoadNet(before));
                    }
                    if m == dz_core::road_net::Marking::None {
                        continue;
                    }
                    // Where the line lies: back from the edge of the road it enters, and turned.
                    let mut place = doc.world.road_net.mark_place(edge, id);
                    let mut settled = true;
                    for (label, value, range) in [(t("Distance from the edge"), &mut place.offset, 0.0..=12.0), (t("Angle"), &mut place.angle, -60.0..=60.0)] {
                        row(ui, &format!("    {label}"), |ui| {
                            let r = ui.add(crate::theme::ValueField::new(value, range));
                            settled &= !r.dragged() && !r.has_focus();
                        });
                    }
                    if place != doc.world.road_net.mark_place(edge, id) {
                        if app.net.mark_before.is_none() {
                            app.net.mark_before = Some(doc.world.road_net.clone());
                        }
                        doc.world.road_net.set_mark_place(edge, id, place);
                    }
                    if settled {
                        if let Some(b) = app.net.mark_before.take().filter(|b| *b != doc.world.road_net) {
                            doc.history.push(t("Road marking"), Change::RoadNet(b));
                        }
                    }
                }
            }
            if ui.button(t("Delete node")).clicked() {
                doc.world.road_net.remove_node(id);
                doc.history.push(t("Delete road node"), Change::RoadNet(before));
                app.net.selected = None;
                app.net.chain = None;
            }
        });
    }
    let lay = &app.net.layout;
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tf("{0} roads, {1} junctions, {2} models", &[&lay.edges.len().to_string(), &lay.junctions.len().to_string(), &app.net.pieces.len().to_string()])).small().color(theme::TEXT_DIM));
    ui.add_space(2.0);
}

fn marking_name(m: dz_core::road_net::Marking) -> String {
    use dz_core::road_net::Marking as M;
    t(match m {
        M::None => "No line",
        M::Stop => "Stop line (P-12)",
        M::GiveWayTriangles => "Give way, triangles (P-13)",
        M::GiveWayBlocks => "Give way, blocks (P-14)",
    })
}

/// The way from a point, as on a compass (x east, z north).
fn compass(dx: f32, dz: f32) -> String {
    const WAYS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
    let a = dx.atan2(dz).to_degrees().rem_euclid(360.0);
    WAYS[((a + 22.5) / 45.0) as usize % 8].to_string()
}

/// The switch between the classic roads of game parts and generated roads.
pub fn system_switch(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
        for (s, name, tip) in [
            (RoadSystem::Classic, "Classic roads", "Roads laid from the game's road parts, as Terrain Builder lays them."),
            (RoadSystem::Generated, "Generated roads", "Roads made of models the editor generates: any curve, junctions at any angle. Experimental."),
        ] {
            if ui.selectable_label(app.net.system == s, t(name)).on_hover_text(t(tip)).clicked() {
                app.net.system = s;
                app.net.chain = None;
            }
        }
    });
    ui.add_space(4.0);
}
