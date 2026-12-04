//! Generated roads in the editor: drawing and editing the road network, and its models in the
//! views. A second way of making roads, next to the classic roads of game parts; the Roads
//! panel switches between the two. They are drawn and edited as classic roads are: the same
//! points (`app.line.points`), keys, angle snap and tools (New road, Edit routes); points put
//! on a road or one of its points join it there.
//!
//! The views show the very models a build writes (`dz_core::road_net::pieces`), read back
//! from their bytes, so what is seen is what the game gets.
use crate::app::App;
use crate::camera::View;
use crate::i18n::{t, tf};
use crate::panels::{about, hint};
use crate::theme::{self, row, section};
use dz_core::edit::Change;
use dz_core::road_net::{self, bed::RoadGrade, structure, RoadNet, RoadStyle};
use eframe::egui::{self, vec2, Color32, Pos2, Stroke};
use std::collections::{BTreeSet, HashMap};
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
    /// Height of the origin of models that keep their shape (bridges, tunnels).
    pub height: Option<f32>,
    pub lies: crate::models::Lies,
    /// Farthest point from the origin, m.
    pub radius: f32,
    pub mesh: Arc<dayz_road_tool::mesh3d::ModelMesh>,
    /// The textures made for it (ends of roads in a junction, road paint).
    pub textures: Vec<(String, Arc<road_net::junction::Image>)>,
    /// The materials made for it.
    pub materials: Vec<(String, String)>,
}

#[derive(Default)]
pub struct NetTool {
    pub system: RoadSystem,
    /// Road type of new roads; the first one known when empty.
    pub family: String,
    /// New roads are laid through the clicked points when they are all there (and may be searched
    /// across the terrain), instead of being shown while they are drawn.
    pub by_points: bool,
    /// The kind of bridges such a road gets over gaps and water.
    pub new_bridge: String,
    /// The selected node and road.
    pub selected: Option<u64>,
    pub selected_edge: Option<u64>,
    /// More nodes marked along with the selected one.
    more: BTreeSet<u64>,
    /// The selected road is meant from junction to junction, not only its one part.
    whole: bool,
    /// The marked nodes being raised: where the mouse began, metres per point of the screen and
    /// the network before.
    lift: Option<(f32, f32, RoadNet)>,
    /// The node being dragged and the network before the drag.
    drag: Option<(u64, RoadNet)>,
    /// The network before a change in the panel that lasts several frames.
    edit_before: Option<RoadNet>,
    /// The same for the place of a line where a road enters.
    mark_before: Option<RoadNet>,
    /// The same for the terrain under a road.
    grade_before: Option<RoadNet>,
    /// The network and the step of the history the terrain was last shaped for.
    bedded: Option<(u64, RoadNet)>,
    /// The network the pieces were made for, and the one the layout was made for.
    made_for: Option<RoadNet>,
    laid_for: Option<RoadNet>,
    /// The ground its bridges and tunnels were made on.
    made_on: structure::Ground,
    /// When the ground was last looked at for changes.
    looked: Option<std::time::Instant>,
    /// The models being made in the background.
    job: Option<Job>,
    /// The road textures read for junctions, kept for the next changes.
    textures: Option<Arc<road_net::junction::Textures>>,
    pub layout: road_net::Layout,
    pub pieces: Vec<NetPiece>,
    /// The paved ground of the network as triangles on the map, to keep clutter off it.
    pub ground: Vec<[[f32; 2]; 3]>,
    /// The terrain holes of its tunnels.
    holes: dz_core::holes::Holes,
    /// The same under the ends of bridges and tunnels, where no grass grows either.
    pub under: Vec<[[f32; 2]; 3]>,
    /// The middle of every road on a bridge or in a tunnel, with its height.
    pub decks: Vec<(u64, Vec<[f32; 3]>)>,
    /// The network's roads from junction to junction, for what follows or lists them.
    pub roads: Vec<dz_core::world::RoadLine>,
    /// The parts of each of them.
    parts: Vec<Vec<u64>>,
    /// How the terrain under each of them is shaped, if it is.
    grades: Vec<Option<RoadGrade>>,
    styles: HashMap<String, RoadStyle>,
    /// Renderer ids of the models made so far, by their contents.
    keys: HashMap<u64, u32>,
    /// Goes up whenever the pieces change, so the views list them again.
    pub rev: u64,
    /// The signs beside the roads where they stand, by the index of their model in
    /// `sign_models`, and what is known of those models.
    pub signs: Vec<(u32, road_net::signs::PlacedSign)>,
    /// Renderer ids of the pieces lying over the roads (their markings), drawn after them.
    pub over_roads: std::collections::HashSet<u32>,
    pub sign_models: Vec<String>,
    pub sign_infos: Vec<dz_core::model_info::ModelInfo>,
}

impl NetTool {
    /// The terrain under the roads has to be shaped again.
    pub fn forget_beds(&mut self) {
        self.bedded = None;
    }

    /// Every marked node.
    pub fn marked(&self) -> Vec<u64> {
        self.selected.into_iter().chain(self.more.iter().copied().filter(|n| Some(*n) != self.selected)).collect()
    }

    /// Every selected part of a road.
    fn parts_marked(&self) -> Vec<u64> {
        let Some(e) = self.selected_edge else { return Vec::new() };
        self.parts.iter().find(|p| self.whole && p.contains(&e)).cloned().unwrap_or_else(|| vec![e])
    }

    /// Marks one node, or none.
    pub fn mark(&mut self, node: Option<u64>) {
        self.selected = node;
        self.more.clear();
        self.whole = false;
    }

    /// Adds a node to the marked ones, or takes it from them.
    fn toggle(&mut self, node: u64) {
        let mut all: BTreeSet<u64> = self.marked().into_iter().collect();
        if all.remove(&node) {
            self.selected = self.selected.filter(|n| *n != node).or_else(|| all.first().copied());
        } else {
            all.insert(node);
            self.selected = Some(node);
        }
        self.more = all;
        self.whole = false;
    }

    /// Selects the whole road `edge` is part of, with its points between the junctions.
    pub fn select_whole(&mut self, net: &RoadNet, edge: u64) {
        self.mark(None);
        self.selected_edge = Some(edge);
        self.whole = true;
        let parts = self.parts_marked();
        let ends = net.edges.iter().filter(|e| parts.contains(&e.id)).flat_map(|e| [e.a, e.b]);
        self.more = ends.filter(|n| net.degree(*n) < 3).collect();
        self.selected = self.more.first().copied();
    }

    /// The whole road that `edge` is part of.
    pub fn road_of(&self, edge: u64) -> Option<&dz_core::world::RoadLine> {
        self.parts.iter().position(|p| p.contains(&edge)).and_then(|k| self.roads.get(k))
    }
}

/// Model ids of the signs beside generated roads in the renderer.
pub const SIGN_BASE: u32 = 0x7A00_0000;

/// The road selected for what follows one: a route, or a whole generated road while those are edited.
pub fn selected_road(app: &App) -> Option<u64> {
    let made = || app.net.selected_edge.and_then(|e| app.net.road_of(e)).map(|r| r.id);
    let route = || app.doc.as_ref()?.world.routes.get(app.line.selected_route?).map(|r| r.id);
    if app.net.system == RoadSystem::Generated { made().or_else(route) } else { route().or_else(made) }
}

/// The whole generated road under the mouse.
pub fn road_at(app: &App, v: &View, mouse: Pos2, hit: [f32; 3]) -> Option<u64> {
    let (edge, _) = edge_at(&app.net, &app.doc.as_ref()?.world, v, mouse, [hit[0], hit[2]])?;
    app.net.road_of(edge).map(|r| r.id)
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

/// A model made in the background, ready for the views.
struct Made {
    hash: u64,
    origin: [f32; 2],
    height: Option<f32>,
    radius: f32,
    lies: crate::models::Lies,
    over_roads: bool,
    mesh: Arc<dayz_road_tool::mesh3d::ModelMesh>,
    textures: Vec<(String, Arc<road_net::junction::Image>)>,
    materials: Vec<(String, String)>,
}

/// What is made for a network.
struct Built {
    models: Vec<Made>,
    /// The terrain holes its tunnels need.
    holes: dz_core::holes::Holes,
    /// The ground close under bridges and tunnels.
    under: Vec<[[f32; 2]; 3]>,
    decks: Vec<(u64, Vec<[f32; 3]>)>,
}

/// Models being made in the background for a network.
struct Job {
    net: RoadNet,
    ground: structure::Ground,
    done: std::sync::mpsc::Receiver<Built>,
}

/// The models of network `net`, as the views draw them.
fn make(net: &RoadNet, styles: &HashMap<String, RoadStyle>, textures: &road_net::junction::Textures, ground: &structure::Ground, map_id: &str) -> Vec<Made> {
    use rayon::prelude::*;
    use crate::models::Lies;
    let pieces = road_net::pieces(net, styles, Some(textures), ground, map_id);
    let joints = road_net::joints(net, styles, ground, &pieces);
    let mut pieces: Vec<_> = pieces
        .into_iter()
        .map(|p| {
            let lies = match p.height {
                None => Lies::OnGround,
                Some(_) if p.over_roads => Lies::OnDeck,
                Some(_) => Lies::Solid,
            };
            (p, lies)
        })
        .collect();
    pieces.extend(joints.into_iter().map(|p| (p, Lies::OnDeck)));
    pieces
        .into_par_iter()
        .filter_map(|(p, lies)| {
            let bytes = p.model.write();
            let mesh = dayz_road_tool::mesh3d::parse(&bytes).ok()?;
            let hash = {
                use std::hash::{Hash, Hasher};
                let mut h = std::collections::hash_map::DefaultHasher::new();
                bytes.hash(&mut h);
                h.finish()
            };
            let radius = mesh.surfaces.iter().flat_map(|s| &s.positions).map(|q| q[0].hypot(q[2])).fold(0.0, f32::max);
            Some(Made { hash, origin: p.origin, height: p.height, radius, lies, over_roads: p.over_roads, mesh: Arc::new(mesh), textures: p.textures, materials: p.materials })
        })
        .collect()
}

/// Finds where the signs stand.
fn place_signs(tool: &mut NetTool, net: &RoadNet, ground: &structure::Ground, db: &dz_core::model_info::ModelDb) {
    tool.signs.clear();
    for s in road_net::signs::placed(net, &tool.layout, ground) {
        let k = match tool.sign_models.iter().position(|m| m.eq_ignore_ascii_case(&s.model)) {
            Some(k) => k,
            None => {
                tool.sign_models.push(s.model.clone());
                tool.sign_infos.push(db.get(&s.model));
                tool.sign_models.len() - 1
            }
        };
        tool.signs.push((k as u32, s));
    }
}

/// Makes the layout again when the network changed, and its models in the background: their
/// textures take a while, and the editor goes on meanwhile, showing the models made before.
pub fn refresh(app: &mut App) {
    let Some(doc) = &mut app.doc else {
        app.net.job = None;
        if !app.net.pieces.is_empty() || app.net.laid_for.is_some() {
            app.net.pieces.clear();
            app.net.ground.clear();
            app.net.under.clear();
            app.net.decks.clear();
            app.net.holes.clear();
            app.net.signs.clear();
            app.net.layout = Default::default();
            app.net.roads.clear();
            app.net.parts.clear();
            app.net.grades.clear();
            app.net.made_for = None;
            app.net.laid_for = None;
            app.net.rev += 1;
        }
        app.net.bedded = None;
        return;
    };
    // The terrain under the roads follows them and the ground. While a point is dragged it waits.
    let now = doc.history.revision;
    if app.net.drag.is_none() && app.net.bedded.as_ref().is_none_or(|(r, n)| *r != now || *n != doc.world.road_net) {
        app.net.bedded = Some((now, doc.world.road_net.clone()));
        if let Some(r) = doc.world.lay_road_beds() {
            app.height_changed(r);
        }
    }
    let Some(doc) = &mut app.doc else { return };
    let net = &doc.world.road_net;
    let tool = &mut app.net;
    let root = app.db.root();

    // The layout, the ground and the signs at once: they are quick, and editing needs them.
    if tool.laid_for.as_ref() != Some(net) {
        for e in &net.edges {
            if !tool.styles.contains_key(&e.family) {
                tool.styles.insert(e.family.clone(), RoadStyle::of(Some(root), &e.family));
            }
        }
        tool.layout = road_net::layout(net, &tool.styles);
        tool.ground = ground_triangles(net, &tool.layout);
        let whole = net.whole_roads();
        tool.parts = whole.iter().map(|r| r.edges.clone()).collect();
        let grades: HashMap<u64, RoadGrade> = net.edges.iter().filter_map(|e| Some((e.id, e.grade?))).collect();
        tool.grades = tool.parts.iter().map(|p| p.iter().find_map(|e| grades.get(e).copied())).collect();
        tool.roads = whole.into_iter().map(Into::into).collect();
        place_signs(tool, net, &structure::Ground::around(net, &tool.layout, &doc.world.height), &app.db);
        tool.laid_for = Some(net.clone());
        tool.rev += 1;
    }

    // Models made: shown, whether or not the network changed again meanwhile.
    if let Some(job) = &tool.job {
        use std::sync::mpsc::TryRecvError;
        // A script waits for them (unless it measures frame times, which the user sees without waiting).
        let got = if app.autoscript.is_some() && app.perf.is_none() { job.done.recv().map_err(|_| TryRecvError::Disconnected) } else { job.done.try_recv() };
        let gone = matches!(got, Err(TryRecvError::Disconnected));
        if let Ok(Built { models: made, holes, under, decks }) = got {
            let job = tool.job.take().unwrap();
            tool.pieces.clear();
            tool.over_roads.clear();
            for m in made {
                let next = GEN_BASE + tool.keys.len() as u32;
                let key = *tool.keys.entry(m.hash).or_insert(next);
                if m.over_roads {
                    tool.over_roads.insert(key);
                }
                tool.pieces.push(NetPiece { key, origin: m.origin, height: m.height, lies: m.lies, radius: m.radius, mesh: m.mesh, textures: m.textures, materials: m.materials });
            }
            tool.made_for = Some(job.net);
            tool.made_on = job.ground;
            tool.under = under;
            tool.decks = decks;
            tool.holes = holes;
            tool.rev += 1;
        } else if gone {
            tool.job = None;
            tool.made_for = Some(net.clone());
        }
    }
    // Those that go with the models shown, also when a project is opened again and nothing has to
    // be made for it.
    if doc.world.tunnel_holes != tool.holes {
        doc.world.tunnel_holes = tool.holes.clone();
        doc.world.holes_rev += 1;
    }
    // Bridges and tunnels follow the ground they stand in.
    let net = &doc.world.road_net;
    let changed = tool.made_for.as_ref() != Some(net);
    let built = net.edges.iter().any(|e| e.bridge.is_some() || e.tunnel.is_some());
    let due = built && tool.looked.is_none_or(|t| t.elapsed().as_millis() > 250) || app.autoscript.is_some() && app.perf.is_none();
    if tool.job.is_some() || !changed && !due {
        return;
    }
    tool.looked = Some(std::time::Instant::now());
    let ground = structure::Ground::of(&doc.world, &tool.layout);
    if changed || tool.made_on != ground {
        place_signs(tool, net, &ground, &app.db);
        let textures = tool.textures.get_or_insert_with(|| Arc::new(road_net::junction::Textures::new(root))).clone();
        textures.set_pictures(&doc.world.pictures);
        let (tx, rx) = std::sync::mpsc::channel();
        let (net, styles, map_id, ctx) = (net.clone(), tool.styles.clone(), doc.world.meta.map_id.clone(), app.ctx.clone());
        tool.job = Some(Job { net: net.clone(), ground: ground.clone(), done: rx });
        std::thread::Builder::new()
            .name("generated roads".into())
            .spawn(move || {
                let made = make(&net, &styles, &textures, &ground, &map_id);
                let lay = road_net::layout(&net, &styles);
                let holes = road_net::tunnel::holes(&net, &lay, &ground);
                let mut under = Vec::new();
                for (road, stations) in road_net::built_on_ground(&net, &lay, &ground) {
                    band(&road.outline_at(&stations), &mut under);
                }
                let decks = structure::Decks::of(&net, &lay, &ground).lines();
                let _ = tx.send(Built { models: made, holes, under, decks });
                ctx.request_repaint();
            })
            .ok();
        if app.autoscript.is_some() && app.perf.is_none() {
            refresh(app);
        }
    }
}

/// The triangles of an outline that runs up the left side and back down the right.
fn band(o: &[[f32; 2]], out: &mut Vec<[[f32; 2]; 3]>) {
    let n = o.len() / 2;
    for i in 0..n.saturating_sub(1) {
        let (l0, l1, r0, r1) = (o[i], o[i + 1], o[2 * n - 1 - i], o[2 * n - 2 - i]);
        out.push([l0, r0, r1]);
        out.push([l0, r1, l1]);
    }
}

/// The roads and junctions of a layout lying on the ground, as triangles on the map.
fn ground_triangles(net: &RoadNet, lay: &road_net::Layout) -> Vec<[[f32; 2]; 3]> {
    let mut out = Vec::new();
    for e in &lay.edges {
        // Grass grows under bridges and over tunnels.
        if net.edge(e.edge).is_some_and(|e| e.bridge.is_some() || e.tunnel.is_some()) {
            continue;
        }
        band(&e.outline(), &mut out);
    }
    for j in &lay.junctions {
        for k in 0..j.outline.len() {
            out.push([j.center, j.outline[k], j.outline[(k + 1) % j.outline.len()]]);
        }
    }
    out
}

/// Height of road `edge` at `p` (of any road there without one): of its bridge or tunnel, or else
/// of the ground.
fn level(tool: &NetTool, world: &dz_core::world::World, edge: Option<u64>, p: [f32; 2]) -> f32 {
    let far = |q: &[f32; 3]| (q[0] - p[0]).hypot(q[2] - p[1]);
    let near = tool.decks.iter().filter(|d| edge.is_none_or(|e| e == d.0)).flat_map(|d| &d.1).min_by(|a, b| far(a).total_cmp(&far(b)));
    let reach = if edge.is_some() { 30.0 } else { 1.0 };
    near.filter(|q| far(q) < reach).map_or_else(|| world.height.sample(p[0], p[1]), |q| q[1])
}

/// The node under the mouse, within a few points of it.
fn node_at(tool: &NetTool, world: &dz_core::world::World, v: &View, mouse: Pos2) -> Option<u64> {
    world.road_net.nodes
        .iter()
        .filter_map(|n| {
            let s = screen(tool, world, v, None, n.pos)?;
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
        let screen: Vec<Option<Pos2>> = line.iter().map(|p| screen(tool, world, v, Some(e.edge), *p)).collect();
        for k in 1..line.len() {
            let (Some(a), Some(b)) = (screen[k - 1], screen[k]) else { continue };
            let ab = b - a;
            let t = ((mouse - a).dot(ab) / ab.length_sq().max(1e-6)).clamp(0.0, 1.0);
            let d = mouse.distance(a + ab * t);
            if d < 8.0 && best.is_none_or(|x| d < x.2) {
                // The point on the line nearest the ground under the mouse.
                best = Some((e.edge, nearest(line[k - 1], line[k], at).1, d));
            }
        }
    }
    // Anywhere on the surface of a road near the camera, not only at its middle.
    best.map(|b| (b.0, b.1)).or_else(|| {
        let on = |e: &road_net::EdgeShape| {
            let line = e.centre();
            let (_, p) = line.windows(2).map(|w| nearest(w[0], w[1], at)).min_by(|a, b| a.0.total_cmp(&b.0)).filter(|(d, _)| *d < e.half as f32)?;
            Some((e.edge, p))
        };
        tool.layout.edges.iter().filter(|e| !tool.decks.iter().any(|d| d.0 == e.edge)).find_map(on)
    })
}

/// How far `p` is from the line from `a` to `b`, and the nearest point of it.
fn nearest(a: [f32; 2], b: [f32; 2], p: [f32; 2]) -> (f32, [f32; 2]) {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let s = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-6)).clamp(0.0, 1.0);
    let q = [a[0] + ab[0] * s, a[1] + ab[1] * s];
    ((p[0] - q[0]).hypot(p[1] - q[1]), q)
}

/// A point being drawn, put on the node or the road under the mouse when there is one, so
/// the new road joins it.
pub fn snap(app: &App, v: &View, mouse: Pos2, p: [f32; 2]) -> [f32; 2] {
    let Some(doc) = &app.doc else { return p };
    let world = &doc.world;
    if let Some(n) = node_at(&app.net, world, v, mouse).and_then(|id| world.road_net.node(id)) {
        return n.pos;
    }
    edge_at(&app.net, world, v, mouse, p).map_or(p, |(_, q)| q)
}

/// Lays the road drawn with the points of `app.line.points`: a point on a node or a road joins
/// it, as Enter finishes a classic road. Drawn by points, its line is worked out in the
/// background first: across the terrain, or along the points with bridges.
pub fn finish(app: &mut App) {
    if app.line.points.len() < 2 || app.task.is_some() {
        return;
    }
    let points = std::mem::take(&mut app.line.points);
    if !app.net.by_points {
        lay(app, road_net::route::Path::along(points));
        return;
    }
    let req = app.route_request(family(app), points, app.line.route, app.line.routing.clone());
    let Some(doc) = &app.doc else { return };
    let water = dz_core::gen::InlandWater::of(&doc.world, &app.db);
    let lite = doc.world.lite();
    app.spawn(t("Building road"), move |job| {
        let found = road_net::route::find(&lite, &req, &water, job);
        Ok(Box::new(move |app: &mut App| match found {
            Ok(path) => lay(app, path),
            Err(e) => {
                // The points stay, to be moved or given other settings.
                if app.line.points.is_empty() {
                    app.line.points = req.points;
                }
                app.error(format!("{e:#}"));
            }
        }) as crate::app::Finish)
    });
}

/// The settings of the terrain under new roads, whether or not it is shaped.
fn shaped_as_new(app: &App) -> RoadGrade {
    RoadGrade { width: app.line.grade_width, falloff: app.line.grade_falloff, grading: app.line.grading, off: false }
}

/// How the terrain under new roads is shaped, if it is.
fn new_grade(app: &App) -> Option<RoadGrade> {
    let l = &app.line;
    let mut g = shaped_as_new(app);
    // A road searched with cuttings and embankments needs them to keep to its grade.
    let earthworks = app.net.by_points && l.route && l.routing.max_cut + l.routing.max_fill > 0.0;
    if earthworks && (g.grading.max_grade <= 0.0 || g.grading.max_grade > l.routing.max_grade as f32) {
        g.grading.max_grade = l.routing.max_grade as f32;
    }
    (l.grade || earthworks).then_some(g)
}

fn lay(app: &mut App, path: road_net::route::Path) {
    let (fam, grade) = (family(app), new_grade(app));
    let road = road_net::route::NewRoad { family: &fam, bridge: road_net::bridge::Bridge::new(&app.net.new_bridge), grade };
    let Some(doc) = &mut app.doc else { return };
    let before = doc.world.road_net.clone();
    let made = doc.world.road_net.lay_road(&app.net.styles, path, &road);
    if before != doc.world.road_net {
        doc.history.push(t("New road"), Change::RoadNet(before));
    }
    app.net.selected_edge = made;
    app.net.selected = None;
}

/// Where the + of the selected road is: the middle of its line.
fn plus_of(tool: &NetTool, edge: u64) -> Option<[f32; 2]> {
    let line = tool.layout.edges.iter().find(|e| e.edge == edge)?.centre();
    line.get(line.len() / 2).copied()
}

/// Where a point of the network (of road `edge`) is on the screen.
fn screen(tool: &NetTool, world: &dz_core::world::World, v: &View, edge: Option<u64>, p: [f32; 2]) -> Option<Pos2> {
    v.project([p[0], level(tool, world, edge, p) + 0.2, p[1]])
}

/// Where the marked nodes are taken to raise them, above the selected one: the foot and the top of
/// the handle on the screen, and the metres a point of the screen is there.
fn lift_handle(tool: &NetTool, world: &dz_core::world::World, v: &View) -> Option<(Pos2, Pos2, f32)> {
    let p = tool.selected.and_then(|n| world.road_net.node(n)).filter(|_| !v.ortho)?.pos;
    let y = level(tool, world, None, p) + 0.2;
    let (foot, up) = (v.project([p[0], y, p[1]])?, v.project([p[0], y + 1.0, p[1]])?);
    // Seen from straight above there is no up to drag it.
    let long = foot.y - up.y;
    (long > 0.5).then(|| (foot, foot - vec2(0.0, 46.0), 1.0 / long))
}

/// Editing generated roads, as classic routes are edited: click a road to select it, drag its
/// points, the + adds a point, Ctrl+click beyond an end goes on from it, Delete or Backspace
/// removes the marked point (or the road when no point is marked), Esc lets go.
pub fn edit_input(app: &mut App, ctx: &egui::Context, resp: &egui::Response, v: &View, hit: Option<[f32; 3]>, mouse: Pos2) {
    let grade = shaped_as_new(app);
    let Some(doc) = &mut app.doc else { return };
    let typing = ctx.wants_keyboard_input();
    let (down, shift, esc, del, back, press, ctrl) = ctx.input(|i| (i.pointer.primary_down(), i.modifiers.shift, i.key_pressed(egui::Key::Escape), i.key_pressed(egui::Key::Delete), i.key_pressed(egui::Key::Backspace), i.pointer.press_origin(), i.modifiers.command));
    let snap_held = app.settings.keys.held(crate::keys::Hold::AngleSnap, app.modifiers_now);
    let step = app.settings.angle_step;
    let tool = &mut app.net;
    if tool.selected_edge.is_some_and(|e| doc.world.road_net.edge(e).is_none()) {
        tool.selected_edge = None;
    }
    tool.more.retain(|n| doc.world.road_net.node(*n).is_some());
    if tool.selected.is_some_and(|n| doc.world.road_net.node(n).is_none()) {
        tool.selected = tool.more.first().copied();
    }
    if let Some((from, per_point, before)) = tool.lift.take() {
        let by = (from - mouse.y) * per_point;
        doc.world.road_net = before.clone();
        doc.world.road_net.raise_nodes(&tool.marked(), by, grade);
        if down {
            tool.lift = Some((from, per_point, before));
            ctx.request_repaint();
        } else if before != doc.world.road_net {
            doc.history.push(t("Raise the road"), Change::RoadNet(before));
        }
        return;
    }
    // A box (or a line) drawn round the nodes to mark.
    if let Some((_, b, _)) = &mut app.box_select {
        *b = mouse;
        if app.settings.lasso && app.lasso_points.last().is_none_or(|p| (*p - mouse).length() > 3.0) {
            app.lasso_points.push(mouse);
        }
        ctx.request_repaint();
        if down {
            return;
        }
        let Some((a, b, op)) = app.box_select.take() else { return };
        let drawn: Vec<[f32; 2]> = std::mem::take(&mut app.lasso_points).iter().map(|p| [p.x, p.y]).collect();
        let area = egui::Rect::from_two_pos(a, b);
        let inside = |p: Pos2| if drawn.len() >= 3 { dz_core::shapes::point_in_polygon(&drawn, p.x, p.y) } else { area.contains(p) };
        let world = &doc.world;
        let found: Vec<u64> = world.road_net.nodes.iter().filter(|n| screen(tool, world, v, None, n.pos).is_some_and(inside)).map(|n| n.id).collect();
        let mut all: BTreeSet<u64> = if op == crate::viewport::BoxOp::Replace { BTreeSet::new() } else { tool.marked().into_iter().collect() };
        for n in found {
            if op == crate::viewport::BoxOp::Remove {
                all.remove(&n);
            } else {
                all.insert(n);
            }
        }
        tool.selected_edge = None;
        tool.mark(all.first().copied());
        tool.more = all;
        return;
    }
    if let Some((id, before)) = &tool.drag {
        let id = *id;
        if down {
            if let Some(h) = hit {
                let net = &mut doc.world.road_net;
                // With the snap key held the point keeps a whole angle step from its neighbour on the road.
                let mut at = [h[0], h[2]];
                if snap_held {
                    let other = tool.selected_edge.and_then(|e| net.edge(e)).map(|e| if e.a == id { e.b } else { e.a }).and_then(|o| net.node(o)).map(|n| n.pos);
                    if let Some(o) = other {
                        at = crate::viewport::snap_direction(o, at, step);
                    }
                }
                // All the marked nodes go with it.
                let from = before.node(id).map_or(at, |n| n.pos);
                for m in tool.marked() {
                    if let (Some(was), Some(n)) = (before.node(m), net.node_mut(m)) {
                        n.pos = if m == id { at } else { [was.pos[0] + at[0] - from[0], was.pos[1] + at[1] - from[1]] };
                    }
                }
            }
            ctx.request_repaint();
            return;
        }
        let (_, before) = tool.drag.take().unwrap();
        if before != doc.world.road_net {
            doc.history.push(t("Edit route"), Change::RoadNet(before));
        }
        return;
    }
    let world = &doc.world;
    if resp.drag_started_by(egui::PointerButton::Primary) {
        let handle = lift_handle(tool, world, v);
        if let (Some(p), Some((_, _, per_point))) = (press, handle.filter(|h| press.is_some_and(|p| h.1.distance(p) < 12.0))) {
            tool.lift = Some((p.y, per_point, world.road_net.clone()));
        } else if let Some(id) = press.and_then(|p| node_at(tool, world, v, p)) {
            if !tool.marked().contains(&id) {
                tool.mark(Some(id));
            }
            tool.drag = Some((id, world.road_net.clone()));
        } else if let Some(p) = press {
            use crate::viewport::BoxOp;
            app.box_select = Some((p, mouse, if ctrl { BoxOp::Remove } else if shift { BoxOp::Add } else { BoxOp::Replace }));
            app.lasso_points = if app.settings.lasso { vec![p] } else { Vec::new() };
        }
        return;
    }
    if resp.clicked() {
        let on_node = node_at(tool, world, v, mouse);
        let on_plus = tool.selected_edge.and_then(|e| Some((e, plus_of(tool, e)?))).filter(|(e, p)| screen(tool, world, v, Some(*e), *p).is_some_and(|s| s.distance(mouse) < 9.0));
        let before = world.road_net.clone();
        let on_handle = lift_handle(tool, world, v).is_some_and(|h| h.1.distance(mouse) < 12.0);
        let net = &mut doc.world.road_net;
        if on_handle {
            // A click that did not become a drag.
        } else if let Some(id) = on_node {
            if shift {
                tool.toggle(id);
            } else {
                tool.mark(Some(id));
            }
        } else if let Some((e, at)) = on_plus {
            if let Some(id) = net.split_edge(e, at) {
                tool.mark(Some(id));
                tool.selected_edge = net.edges.iter().find(|x| x.a == id || x.b == id).map(|x| x.id);
                doc.history.push(t("Edit route"), Change::RoadNet(before));
            }
        } else if let (true, Some(e), Some(h)) = (ctrl, tool.selected_edge.and_then(|e| net.edge(e)).cloned(), hit) {
            // Beyond the nearer end of the selected road.
            let at = [h[0], h[2]];
            let dist = |id: u64| net.node(id).map_or(f32::MAX, |n| (n.pos[0] - at[0]).hypot(n.pos[1] - at[1]));
            let end = if dist(e.a) <= dist(e.b) { e.a } else { e.b };
            let from = net.node(end).map_or(at, |n| n.pos);
            let at = if snap_held { crate::viewport::snap_direction(from, at, step) } else { at };
            let id = net.add_node(at);
            tool.selected_edge = net.connect(end, id, &e.family).or(tool.selected_edge);
            tool.mark(Some(id));
            doc.history.push(t("Edit route"), Change::RoadNet(before));
        } else if let Some((e, at)) = hit.and_then(|h| edge_at(tool, &doc.world, v, mouse, [h[0], h[2]])) {
            if resp.double_clicked() {
                let net = &doc.world.road_net;
                tool.select_whole(net, e);
                // The handle is at the point nearest the click.
                let far = |n: &u64| net.node(*n).map_or(f32::MAX, |n| (n.pos[0] - at[0]).hypot(n.pos[1] - at[1]));
                tool.selected = tool.more.iter().copied().min_by(|a, b| far(a).total_cmp(&far(b)));
            } else {
                tool.selected_edge = Some(e);
                tool.mark(None);
            }
        } else {
            tool.selected_edge = None;
            tool.mark(None);
        }
        return;
    }
    if (del || back) && !typing {
        let before = doc.world.road_net.clone();
        let (nodes, parts) = (tool.marked(), tool.parts_marked());
        if tool.whole || nodes.is_empty() {
            return crate::deleting::request(app, crate::deleting::Target::NetRoad(parts));
        }
        nodes.into_iter().for_each(|n| doc.world.road_net.remove_node(n));
        tool.mark(None);
        if before != doc.world.road_net {
            doc.history.push(t("Delete road node"), Change::RoadNet(before));
        }
    }
    if esc {
        tool.mark(None);
        tool.selected_edge = None;
    }
}

/// The network over the view: road outlines and their points, the road being drawn at its
/// width, and the handles of the selected road.
pub fn draw(app: &App, painter: &egui::Painter, v: &View, world: &dz_core::world::World, cursor: Option<[f32; 2]>) {
    let tool = &app.net;
    let net = &world.road_net;
    let editing = app.line.action == crate::app::LineAction::Edit;
    let (marked, parts) = if editing { (tool.marked(), tool.parts_marked()) } else { Default::default() };
    let edge_colour = Color32::from_rgba_unmultiplied(255, 190, 90, 110);
    for e in &tool.layout.edges {
        let selected = parts.contains(&e.edge);
        let mut outline = e.outline();
        if let Some(first) = outline.first().copied() {
            outline.push(first);
        }
        let stroke = if selected { Stroke::new(2.0_f32, Color32::from_rgb(255, 170, 40)) } else { Stroke::new(1.0_f32, edge_colour) };
        if tool.decks.iter().any(|d| d.0 == e.edge) {
            let line: Vec<Option<Pos2>> = outline.iter().map(|p| screen(tool, world, v, Some(e.edge), *p)).collect();
            for w in line.windows(2) {
                if let [Some(a), Some(b)] = w {
                    painter.line_segment([*a, *b], stroke);
                }
            }
            continue;
        }
        crate::viewport::draw_polyline(painter, v, world, &outline, stroke);
    }
    for j in &tool.layout.junctions {
        let mut outline = j.outline.clone();
        if let Some(first) = outline.first().copied() {
            outline.push(first);
        }
        let selected = marked.contains(&j.node);
        crate::viewport::draw_polyline(painter, v, world, &outline, Stroke::new(if selected { 2.0_f32 } else { 1.0 }, Color32::from_rgb(120, 190, 255)));
    }
    // The road being drawn, at its width, up to the mouse.
    if !editing && !tool.by_points && !app.line.points.is_empty() {
        let mut pts = app.line.points.clone();
        if let Some(c) = cursor {
            pts.push(c);
        }
        let fam = family(app);
        let mut preview = RoadNet::default();
        let ids: Vec<u64> = pts.iter().map(|p| preview.add_node(*p)).collect();
        for w in ids.windows(2) {
            preview.connect(w[0], w[1], &fam);
        }
        let styles: HashMap<String, RoadStyle> = [(fam.clone(), tool.styles.get(&fam).cloned().unwrap_or_else(|| RoadStyle::builtin(&fam)))].into();
        for e in road_net::layout(&preview, &styles).edges {
            let mut outline = e.outline();
            if let Some(first) = outline.first().copied() {
                outline.push(first);
            }
            crate::viewport::draw_polyline(painter, v, world, &outline, Stroke::new(1.5_f32, Color32::from_rgb(255, 230, 90)));
        }
    }
    let ends: Vec<u64> = tool.selected_edge.filter(|_| editing).and_then(|e| net.edge(e)).map_or(Vec::new(), |e| vec![e.a, e.b]);
    for n in &net.nodes {
        let Some(s) = screen(tool, world, v, None, n.pos) else { continue };
        if !v.rect.expand(20.0).contains(s) {
            continue;
        }
        let marked = marked.contains(&n.id);
        let handle = ends.contains(&n.id);
        let junction = net.degree(n.id) >= 3;
        let colour = if marked { Color32::WHITE } else if junction { Color32::from_rgb(120, 190, 255) } else { Color32::from_rgb(255, 170, 40) };
        painter.circle_filled(s, if marked { 7.0 } else if handle { 5.0 } else { 3.5 }, colour);
    }
    // The handle that raises the marked nodes.
    if let Some((foot, top, _)) = lift_handle(tool, world, v).filter(|_| editing) {
        let col = if tool.lift.is_some() { Color32::WHITE } else { Color32::from_rgb(110, 220, 120) };
        painter.line_segment([foot - vec2(0.0, 8.0), top], Stroke::new(2.0_f32, col));
        for (y, way) in [(-7.0, -1.0), (7.0, 1.0)] {
            let c = top + vec2(0.0, y);
            painter.add(egui::Shape::convex_polygon(vec![c + vec2(0.0, 6.0 * way), c + vec2(-6.0, 0.0), c + vec2(6.0, 0.0)], col, Stroke::NONE));
        }
        if tool.lift.is_some() {
            let raised = tool.selected.and_then(|n| net.node(n)).map_or(0.0, |n| n.raise);
            painter.text(top + vec2(14.0, 0.0), egui::Align2::LEFT_CENTER, format!("{raised:+.2} m"), egui::FontId::proportional(14.0), Color32::WHITE);
        }
    }
    // The + adding a point in the middle of the selected road, as on a classic route.
    if let Some(c) = tool.selected_edge.filter(|_| editing).and_then(|e| screen(tool, world, v, Some(e), plus_of(tool, e)?)) {
        let col = Color32::from_rgb(255, 170, 40);
        painter.circle_stroke(c, 6.0, Stroke::new(1.0_f32, col));
        painter.text(c, egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(12.0), col);
    }
}

/// Opens a whole generated road for editing.
fn open_road(app: &mut App, id: u64) {
    app.leave_browser();
    app.mode = crate::app::Mode::Lines;
    app.net.system = RoadSystem::Generated;
    app.line.action = crate::app::LineAction::Edit;
    if let Some(d) = &app.doc {
        app.net.select_whole(&d.world.road_net, id);
    }
}

/// How many generated roads shape the terrain under them.
pub fn graded_roads(app: &App) -> usize {
    app.net.grades.iter().flatten().count()
}

/// The generated roads in the Outliner: those that shape the terrain, among its modifiers
/// (`terrain`), or all of them among the routes. They are switched off and taken away as other
/// modifiers and routes are. Returns where to fly.
pub fn outliner(app: &mut App, ui: &mut egui::Ui, filter: &str, terrain: bool) -> Option<dz_core::goto::Spot> {
    let (mut open, mut fly, mut set) = (None, None, None);
    let mut delete = None;
    let team = crate::team_ui::active(app);
    for k in 0..app.net.roads.len() {
        let grade = app.net.grades[k];
        if terrain && grade.is_none() {
            continue;
        }
        let (id, name) = (app.net.roads[k].id, &app.net.roads[k].name);
        let name = if terrain { tf("Under the road {0}", &[name]) } else { name.clone() };
        if !name.to_ascii_lowercase().contains(filter) {
            continue;
        }
        let author = app.doc.as_ref().map_or("", |d| d.world.net_road_author(id));
        if !crate::team_ui::shown(app, author) {
            continue;
        }
        let name = crate::team_ui::with_author(team, &name, author);
        let selected = app.net.selected_edge.is_some_and(|e| app.net.parts[k].contains(&e));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let on = !grade.is_some_and(|g| g.off);
            if terrain && theme::row_switch(ui, on, crate::icons::EYE, crate::icons::EYE_SLASH, t("Visible")).clicked() {
                set = grade.map(|g| (id, Some(RoadGrade { off: on, ..g })));
            }
            let row = if terrain {
                let label = egui::RichText::new(name);
                theme::list_row(ui, selected, crate::icons::MOUNTAINS, if on { theme::KIND_TERRAIN } else { theme::TEXT_DIM }, if on { label } else { label.weak() }, "")
            } else {
                theme::list_row(ui, selected, crate::icons::ROAD_HORIZON, theme::KIND_ROAD, name, &t("generated"))
            };
            if row.clicked() {
                open = Some(id);
            }
            row.context_menu(|ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                if let Some(s) = crate::goto::menu(ui, dz_core::goto::line_spot(&app.net.roads[k].line)) {
                    fly = Some(s);
                }
                if terrain && ui.button(t("Leave the terrain as it was")).clicked() {
                    set = Some((id, None));
                    ui.close_menu();
                }
                let keys: Vec<u64> = if team { app.net.parts[k].iter().map(|e| dz_core::world::NET_ROAD_AUTHOR | e).collect() } else { Vec::new() };
                crate::team_ui::author_menu_of(app, ui, &keys);
                if !terrain && ui.button(t("Delete road")).clicked() {
                    delete = Some(k);
                    ui.close_menu();
                }
            });
        });
    }
    if let Some(doc) = app.doc.as_mut().filter(|_| set.is_some()) {
        let before = doc.world.road_net.clone();
        if let Some((road, grade)) = set {
            doc.world.road_net.set_grade(road, grade);
        }
        doc.history.push(t("Terrain under the road"), Change::RoadNet(before));
    }
    if let Some(parts) = delete.and_then(|k: usize| app.net.parts.get(k)).cloned() {
        crate::deleting::request(app, crate::deleting::Target::NetRoad(parts));
    }
    if let Some(id) = open {
        open_road(app, id);
    }
    fly
}

/// The models of the network for the views: what is in reach of the camera, and what still
/// has to be loaded.
pub fn instances(tool: &NetTool, v: &View, world: &dz_core::world::World, mut found: impl FnMut(&NetPiece, [f32; 3])) {
    let half = (v.rect.width().max(v.rect.height()) * v.mpp * 0.75).max(10.0);
    for p in &tool.pieces {
        let (dx, dz) = (p.origin[0] - v.eye[0], p.origin[1] - v.eye[2]);
        let far = if v.ortho { dx.abs() - p.radius > half || dz.abs() - p.radius > half } else { dx.hypot(dz) - p.radius > 3000.0 };
        if !far {
            found(p, [p.origin[0], p.height.unwrap_or_else(|| world.height.sample(p.origin[0], p.origin[1])), p.origin[1]]);
        }
    }
}

/// The Roads panel while generated roads are made: the same tools as for classic roads.
pub fn panel(app: &mut App, ui: &mut egui::Ui) {
    use crate::app::LineAction;
    if !matches!(app.line.action, LineAction::Road | LineAction::Edit) {
        app.line.action = LineAction::Road;
    }
    section(ui, &crate::icons::with(crate::icons::PATH, &t("Draw")), true, |ui| {
        ui.horizontal_wrapped(|ui| {
            for (a, glyph, n) in [(LineAction::Road, crate::tool_icons::Glyph::RoadNew, "New road"), (LineAction::Edit, crate::tool_icons::Glyph::RoadEdit, "Edit routes")] {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                if crate::tool_icons::tile(ui, app.line.action == a, glyph, &t(n), t(n)).clicked() {
                    app.line.action = a;
                    app.line.points.clear();
                }
            }
        });
        ui.add_space(4.0);
        about(ui, &t("Roads made of models the editor generates: they follow any line and meet at any angle. Build (F7) writes the models into the map."));
        if app.line.action == LineAction::Road {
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
            let methods = [
                (true, crate::tool_icons::Glyph::DrawPoints, "By points", "Click the points of the road; Enter lays it through them."),
                (false, crate::tool_icons::Glyph::DrawLive, "Live", "The road is shown as it will be while you draw it; Enter finishes it."),
            ];
            ui.horizontal_wrapped(|ui| {
                for (by_points, glyph, name, tip) in methods {
                    ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                    if crate::tool_icons::tile(ui, app.net.by_points == by_points, glyph, &t(name), t(tip)).clicked() {
                        app.net.by_points = by_points;
                    }
                }
            });
            about(ui, &t(methods.iter().find(|m| m.0 == app.net.by_points).map_or("", |m| m.3)));
            ui.add_space(4.0);
            crate::panels::drawing_status(app, ui);
            hint(ui, &t("A road begun, ended or bent on another road or on one of its points joins it there; where three or more roads meet, a junction is made."));
            if app.net.by_points {
                crate::panels::route_across_fields(app, ui);
                let searched = app.line.route;
                crate::theme::subsection(ui, &t(if searched { "Route settings" } else { "Bridge settings" }), false, |ui| {
                    if searched {
                        crate::panels::routing_search_fields(ui, &mut app.line.routing);
                    }
                    crate::panels::routing_bridge_fields(ui, &mut app.line.routing);
                    let mut kind = road_net::bridge::kind(&app.net.new_bridge).id.to_string();
                    choice(ui, "net_new_bridge", &t("Bridges"), &mut kind, false, &road_net::bridge::KINDS.iter().map(|k| (k.id, k.name)).collect::<Vec<_>>());
                    app.net.new_bridge = kind;
                });
            }
        } else {
            hint(ui, &t("Click a route to edit it. Drag its points; the + between two points adds one; Ctrl+click beyond an end extends it; Delete or Backspace removes the marked point."));
            hint(ui, &t("Shift+click or a box marks more points; a double click on a road selects it from junction to junction. The green arrows over a marked point raise it with its terrain."));
        }
    });
    if app.line.action != LineAction::Edit {
        crate::panels::new_road_grading(app, ui);
        return;
    }
    let mut delete = None;
    let mut tunnel_sync: Option<bool> = None;
    if let (Some(doc), Some(edge)) = (&mut app.doc, app.net.selected_edge) {
        if let Some(e) = doc.world.road_net.edge(edge).cloned() {
            section(ui, &crate::icons::with(crate::icons::PATH, &t("Selected road")), true, |ui| {
                let families = app.road_families.clone();
                let mut current = e.family.clone();
                row(ui, &t("Road type"), |ui| {
                    let w = ui.available_width();
                    egui::ComboBox::from_id_salt("net_edge_family").selected_text(current.clone()).width(w).truncate().show_ui(ui, |ui| {
                        let list = if families.is_empty() { vec!["asf1".into(), "asf2".into(), "asf3".into(), "city".into(), "grav".into(), "mud".into()] } else { families };
                        for f in list {
                            ui.selectable_value(&mut current, f.clone(), f);
                        }
                    });
                });
                let parts = app.net.parts_marked();
                if current != e.family {
                    let before = doc.world.road_net.clone();
                    doc.world.road_net.edges.iter_mut().filter(|x| parts.contains(&x.id)).for_each(|x| x.family = current.clone());
                    doc.history.push(t("Road type"), Change::RoadNet(before));
                }
                tunnel_sync = built_rows(ui, &mut doc.world.road_net, &mut doc.history, &mut app.net.mark_before, edge);
                let length = app.net.layout.edges.iter().find(|s| s.edge == edge).map_or(50.0, |s| s.length() as f32);
                let half = app.net.styles.get(&e.family).map_or(4.5, |s| s.width * 0.5);
                mark_rows(ui, &mut doc.world.road_net, &mut doc.history, &mut app.net.mark_before, edge, length, half, &mut doc.world.pictures, &mut app.status);
                if !app.net.whole && ui.button(t("Select the whole road")).on_hover_text(t("From junction to junction, with all its points.")).clicked() {
                    app.net.select_whole(&doc.world.road_net, edge);
                }
                if ui.button(t("Delete road")).clicked() {
                    delete = Some(parts);
                }
            });
        }
    }
    if let Some(trigger_enabled) = tunnel_sync {
        let root = app.settings.tools.work_drive.clone();
        let has_mission = app.doc.as_ref().is_some_and(|d| d.world.mission.is_some());
        if has_mission {
            if let Some(doc) = &mut app.doc {
                if let Some(mut m) = doc.world.mission.take() {
                    dz_core::road_net::tunnel::sync_mission_triggers(&doc.world, root.is_dir().then_some(root.as_path()), &mut m);
                    doc.world.mission = Some(m);
                }
            }
        } else if trigger_enabled {
            app.warn(t("This project has no mission; underground triggers for tunnels will not be written to cfgundergroundtriggers.json until you add one."));
        }
    }
    if let Some(parts) = delete {
        crate::deleting::request(app, crate::deleting::Target::NetRoad(parts));
    }
    grade_section(app, ui);
    let (marked, grade) = (app.net.marked(), shaped_as_new(app));
    let Some(doc) = &mut app.doc else { return };
    if let Some(id) = app.net.selected.filter(|id| doc.world.road_net.node(*id).is_some()) {
        section(ui, &crate::icons::with(crate::icons::CIRCLE_DASHED, &t("Selected node")), true, |ui| {
            let degree = doc.world.road_net.degree(id);
            if marked.len() > 1 {
                ui.label(tf("{0} points marked: what is set here goes for all of them.", &[&marked.len().to_string()]));
            }
            shape_rows(ui, &mut doc.world.road_net, &mut doc.history, &mut app.net.edit_before, &app.net.layout, &marked, id, grade);
            if marked.len() > 1 {
                if ui.button(t("Delete the marked points")).clicked() {
                    let before = doc.world.road_net.clone();
                    marked.iter().for_each(|n| doc.world.road_net.remove_node(*n));
                    doc.history.push(t("Delete road node"), Change::RoadNet(before));
                    app.net.mark(None);
                }
                return;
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
                    for (label, value, range) in [
                        (t("Distance from the edge"), &mut place.offset, 0.0..=12.0),
                        (t("Angle"), &mut place.angle, -60.0..=60.0),
                        (t("Sideways"), &mut place.shift, -10.0..=10.0),
                        (t("Length (0: the lane)"), &mut place.length, 0.0..=30.0),
                        (t("Thickness"), &mut place.thick, 0.2..=4.0),
                    ] {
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
            let picked = app.browser.selected.iter().find_map(|p| match p {
                crate::asset_browser::Pick::Model(m) => Some(m.clone()),
                _ => None,
            });
            sign_rows(ui, &mut doc.world.road_net, &mut doc.history, &mut app.net.mark_before, id, picked);
            if ui.button(t("Delete node")).clicked() {
                let before = doc.world.road_net.clone();
                doc.world.road_net.remove_node(id);
                doc.history.push(t("Delete road node"), Change::RoadNet(before));
                app.net.mark(None);
            }
        });
    }
    let lay = &app.net.layout;
    ui.add_space(4.0);
    ui.label(egui::RichText::new(tf("{0} roads, {1} junctions, {2} models", &[&lay.edges.len().to_string(), &lay.junctions.len().to_string(), &app.net.pieces.len().to_string()])).small().color(theme::TEXT_DIM));
    ui.add_space(2.0);
}

/// The shape of the road at the marked nodes: how high it lies, how it bends, and how the corners
/// of junctions are rounded. `id` is the one whose values are shown.
#[allow(clippy::too_many_arguments)]
fn shape_rows(ui: &mut egui::Ui, net: &mut RoadNet, history: &mut dz_core::edit::History, before: &mut Option<RoadNet>, lay: &road_net::Layout, marked: &[u64], id: u64, grade: RoadGrade) {
    let Some(node) = net.node(id).cloned() else { return };
    let mut settled = true;
    let mut changed = net.clone();
    let mut number = |ui: &mut egui::Ui, label: String, tip: String, value: &mut f32, range: std::ops::RangeInclusive<f32>| {
        let mut new = false;
        row(ui, &label, |ui| {
            let r = ui.add(crate::theme::ValueField::new(value, range)).on_hover_text(tip);
            settled &= !r.dragged() && !r.has_focus();
            new = r.changed();
        });
        new
    };
    let mut raise = node.raise;
    if number(ui, t("Raised by"), t("Metres the road and the terrain under it are raised here. It comes down to the next points on both sides."), &mut raise, -30.0..=30.0) {
        changed.raise_nodes(marked, raise - node.raise, grade);
    }
    let junctions = marked.iter().filter(|n| net.degree(**n) >= 3).count();
    let mut bend = node.bend;
    if junctions < marked.len() && number(ui, t("Bend"), t("How wide the road bends here: 1 as usual, more for a gentler bend."), &mut bend, 0.2..=2.0) {
        changed.nodes.iter_mut().filter(|n| marked.contains(&n.id)).for_each(|n| n.bend = bend);
    }
    let mut corner = node.corner;
    if junctions > 0 && number(ui, t("Corner radius"), t("Metres. Sets all corners of the junction."), &mut corner, 0.0..=40.0) {
        for n in changed.nodes.iter_mut().filter(|n| marked.contains(&n.id)) {
            n.corner = corner;
            n.corners.clear();
        }
    }
    // Each corner on its own, named by the two roads it lies between.
    if let Some(j) = lay.junctions.iter().find(|j| j.node == id).filter(|_| marked.len() == 1) {
        for k in 0..j.arms.len() {
            let (a, b) = (&j.arms[k], &j.arms[(k + 1) % j.arms.len()]);
            // Straight on and round the outside there is no corner.
            if a.out[0] * b.out[1] - a.out[1] * b.out[0] < 0.02 {
                continue;
            }
            let way = |a: &road_net::JunctionArm| compass(a.out[0] as f32, a.out[1] as f32);
            let mut r = node.corner_of(a.edge, b.edge);
            if number(ui, format!("    {} – {}", way(a), way(b)), t("The radius of this corner alone, in metres."), &mut r, 0.0..=40.0) {
                if let Some(n) = changed.node_mut(id) {
                    n.set_corner(a.edge, b.edge, Some(r));
                }
            }
        }
    }
    if changed != *net {
        before.get_or_insert_with(|| net.clone());
        *net = changed;
    }
    settle(net, history, before, settled, "Edit route");
}

/// The terrain under the selected road, up to the junctions at its ends: the same settings as
/// for a classic route, and one step of the history for a whole drag of them.
fn grade_section(app: &mut App, ui: &mut egui::Ui) {
    let settled = !ui.ctx().input(|i| i.pointer.any_down()) && !ui.ctx().wants_keyboard_input();
    let Some(doc) = &mut app.doc else { return };
    settle(&doc.world.road_net, &mut doc.history, &mut app.net.grade_before, settled, "Terrain under the road");
    let Some(e) = app.net.selected_edge.and_then(|e| doc.world.road_net.edge(e)).cloned() else { return };
    section(ui, &crate::icons::with(crate::icons::MOUNTAINS, &t("Terrain under the road")), false, |ui| {
        let mut on = e.grade.is_some();
        // Switched on again it is as the settings of new roads say.
        let mut g = e.grade.unwrap_or(RoadGrade { width: app.line.grade_width, falloff: app.line.grade_falloff, grading: app.line.grading, off: false });
        crate::theme::check_row(ui, &mut on, t("Grade the terrain under the road"));
        ui.add_enabled_ui(on, |ui| {
            let w = ui.available_width();
            let button = egui::Button::new(crate::icons::with(crate::icons::RULER, &t("Take the width from the road model"))).min_size(vec2(w, 24.0));
            if ui.add(button).clicked() {
                g.width = app.net.styles.get(&e.family).map_or(g.width, |s| s.width);
            }
            ui.add_space(2.0);
            crate::panels::grading_ui(ui, &mut g.grading, &mut g.width, &mut g.falloff, false);
        });
        if e.bridge.is_some() || e.tunnel.is_some() {
            hint(ui, &t("The ground under bridges and over tunnels stays as it is; the rest of the road is graded up to them."));
        }
        let new = on.then_some(g);
        if new != e.grade {
            if app.net.grade_before.is_none() {
                app.net.grade_before = Some(doc.world.road_net.clone());
            }
            doc.world.road_net.set_grade(e.id, new);
        }
    });
}

/// A change made in the panel over several frames (a value dragged or typed) goes into the
/// history once, when it settles.
fn settle(net: &RoadNet, history: &mut dz_core::edit::History, before: &mut Option<RoadNet>, settled: bool, what: &str) {
    if settled {
        if let Some(b) = before.take().filter(|b| b != net) {
            history.push(t(what), Change::RoadNet(b));
        }
    }
}

/// The signs where each road comes to node `node`: what they are, where they stand, and a sign
/// to add (one of the game's, or the model `picked` in the Content Browser).
fn sign_rows(ui: &mut egui::Ui, net: &mut RoadNet, history: &mut dz_core::edit::History, before: &mut Option<RoadNet>, node: u64, picked: Option<String>) {
    use road_net::signs::{preset_model, preset_name, PRESETS};
    ui.add_space(4.0);
    ui.label(egui::RichText::new(t("Signs where the roads come in")).small().color(theme::TEXT_DIM));
    let here = net.node(node).map_or([0.0; 2], |n| n.pos);
    let roads: Vec<(u64, String)> = net
        .edges
        .iter()
        .filter(|e| e.a == node || e.b == node)
        .filter_map(|e| {
            let other = net.node(if e.a == node { e.b } else { e.a })?;
            Some((e.id, format!("{} · {}", compass(other.pos[0] - here[0], other.pos[1] - here[1]), e.family)))
        })
        .collect();
    let mut settled = true;
    for (edge, name) in roads {
        let mut signs = net.signs(edge, node);
        let mut remove = None;
        ui.label(egui::RichText::new(name).small());
        for (k, sign) in signs.iter_mut().enumerate() {
            let title = preset_name(&sign.model).map(t).unwrap_or_else(|| sign.model.rsplit(['\\', '/']).next().unwrap_or(&sign.model).to_string());
            ui.horizontal(|ui| {
                ui.label(format!("    {title}"));
                if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() {
                    remove = Some(k);
                }
            });
            for (label, value, range) in [(t("Before the line"), &mut sign.back, 0.0..=300.0), (t("Beside the road"), &mut sign.out, -2.0..=15.0), (t("Turn"), &mut sign.turn, -180.0..=180.0)] {
                row(ui, &format!("        {label}"), |ui| {
                    let r = ui.add(crate::theme::ValueField::new(value, range));
                    settled &= !r.dragged() && !r.has_focus();
                });
            }
            row(ui, &format!("        {}", t("On the left")), |ui| {
                ui.checkbox(&mut sign.left, "");
            });
        }
        let mut add: Option<String> = None;
        row(ui, &format!("    {}", t("Add a sign")), |ui| {
            let w = ui.available_width();
            egui::ComboBox::from_id_salt(("net_sign_add", edge, node)).selected_text(t("Choose...")).width(w).show_ui(ui, |ui| {
                for (name, file) in PRESETS {
                    if ui.selectable_label(false, t(name)).clicked() {
                        add = Some(preset_model(file));
                    }
                }
                let other = ui.add_enabled(picked.is_some(), egui::Button::new(t("The model chosen in the Content Browser")).frame(false));
                if other.clicked() {
                    add = picked.clone();
                }
            });
        });
        if let Some(k) = remove {
            signs.remove(k);
        }
        if let Some(m) = add {
            signs.push(road_net::RoadSign::new(&m));
        }
        if signs != net.signs(edge, node) {
            if before.is_none() {
                *before = Some(net.clone());
            }
            net.set_signs(edge, node, signs);
        }
    }
    settle(net, history, before, settled, "Road signs");
}

/// A choice of one of `list` (id and name), kept by its id; `usual` is offered for none of them.
fn choice(ui: &mut egui::Ui, salt: &str, label: &str, value: &mut String, usual: bool, list: &[(&str, &str)]) {
    row(ui, label, |ui| {
        let w = ui.available_width();
        let name = |id: &str| list.iter().find(|x| x.0 == id).map_or_else(|| t("As usual"), |x| t(x.1));
        egui::ComboBox::from_id_salt(salt).selected_text(name(value)).width(w).truncate().show_ui(ui, |ui| {
            if usual {
                ui.selectable_value(value, String::new(), t("As usual"));
            }
            for (id, n) in list {
                ui.selectable_value(value, id.to_string(), t(n));
            }
        });
    });
}

/// Whether road `edge` lies on the ground, on a bridge or in a tunnel, and how those are built.
/// Returns `Some(trigger_enabled)` when tunnel settings changed so the mission's underground
/// triggers can be synced (or warned about when there is no mission).
fn built_rows(ui: &mut egui::Ui, net: &mut RoadNet, history: &mut dz_core::edit::History, before: &mut Option<RoadNet>, edge: u64) -> Option<bool> {
    use road_net::{bridge, tunnel};
    let Some((mut b, mut u)) = net.edge(edge).map(|e| (e.bridge.clone(), e.tunnel.clone())) else { return None };
    let prev_tunnel = u.clone();
    let materials: Vec<(&str, &str)> = structure::MATERIALS.iter().map(|m| (m.id, m.name)).collect();
    let mut settled = true;
    let mut number = |ui: &mut egui::Ui, label: String, tip: String, value: &mut f32, range: std::ops::RangeInclusive<f32>| {
        row(ui, &label, |ui| {
            let r = ui.add(crate::theme::ValueField::new(value, range)).on_hover_text(tip);
            settled &= !r.dragged() && !r.has_focus();
        });
    };
    let mut way = if b.is_some() { "bridge" } else if u.is_some() { "tunnel" } else { "ground" }.to_string();
    choice(ui, "net_built", &t("The road runs"), &mut way, false, &[("ground", "On the ground"), ("bridge", "On a bridge"), ("tunnel", "Through a tunnel")]);
    match way.as_str() {
        "bridge" => (b, u) = (b.or_else(|| Some(bridge::Bridge::default())), None),
        "tunnel" => (b, u) = (None, u.or_else(|| Some(tunnel::Tunnel::default()))),
        _ => (b, u) = (None, None),
    }
    if let Some(b) = &mut b {
        let mut kind = bridge::kind(&b.kind).id.to_string();
        choice(ui, "net_bridge_kind", &t("Kind"), &mut kind, false, &bridge::KINDS.iter().map(|k| (k.id, k.name)).collect::<Vec<_>>());
        if kind != bridge::kind(&b.kind).id {
            *b = bridge::Bridge { rise: b.rise, walk: b.walk, ..bridge::Bridge::new(&kind) };
        }
        choice(ui, "net_bridge_material", &t("Material"), &mut b.material, true, &materials);
        choice(ui, "net_bridge_rail", &t("Railing"), &mut b.rail, true, bridge::RAILS);
        number(ui, t("Between piers"), t("Metres from pier to pier."), &mut b.span, 4.0..=80.0);
        number(ui, t("Rise"), t("How much higher than its ends the middle of the bridge is, in metres: for a road over another road."), &mut b.rise, 0.0..=30.0);
        number(ui, t("Walkways"), t("Metres added on each side of the road."), &mut b.walk, 0.0..=8.0);
        number(ui, t("Solid below"), t("Where there is less room than this under the bridge, in metres, it is filled with a wall."), &mut b.solid, 0.2..=12.0);
        row(ui, &t("Surface of its own"), |ui| {
            ui.checkbox(&mut b.bare, "").on_hover_text(t("Planks, stone or concrete instead of the road's own surface."));
        });
    }
    if let Some(u) = &mut u {
        let mut kind = tunnel::kind(&u.kind).id.to_string();
        choice(ui, "net_tunnel_kind", &t("Kind"), &mut kind, false, &tunnel::KINDS.iter().map(|k| (k.id, k.name)).collect::<Vec<_>>());
        u.kind = kind;
        choice(ui, "net_tunnel_material", &t("Walls"), &mut u.material, true, &materials);
        choice(ui, "net_tunnel_portal", &t("Entrance"), &mut u.portal, false, tunnel::PORTALS);
        choice(ui, "net_tunnel_portal_material", &t("Entrance material"), &mut u.portal_material, true, &materials);
        number(ui, t("Height"), t("Metres over the road."), &mut u.height, 2.2..=20.0);
        number(ui, t("Walkways"), t("Metres added on each side of the road."), &mut u.walk, 0.0..=8.0);
        number(ui, t("Dip"), t("How much lower than its ends the middle of the tunnel is, in metres."), &mut u.dip, 0.0..=40.0);
        number(ui, t("Lamps every"), t("Metres between lamps; 0 for none."), &mut u.lamps, 0.0..=100.0);
        row(ui, &t("Dug into the slope"), |ui| {
            ui.checkbox(&mut u.cutting, "").on_hover_text(t("The road goes into the hill between walls, and the tunnel begins where there is enough earth over it. Without it the tunnel is as long as the road."));
        });
        row(ui, &t("Underground trigger"), |ui| {
            ui.checkbox(&mut u.underground_trigger, "").on_hover_text(t("Adds underground triggers to the project's mission (cfgundergroundtriggers.json) so the tunnel is dark inside."));
        });
        hint(ui, &t("Put the ends of the road at the foot of the hill, on both sides. The terrain holes it needs are made by themselves."));
    }
    let tunnel_changed = prev_tunnel != u;
    let trigger_turned_on = u.as_ref().is_some_and(|t| t.underground_trigger) && !prev_tunnel.as_ref().is_some_and(|t| t.underground_trigger);
    if net.edge(edge).is_some_and(|e| (&e.bridge, &e.tunnel) != (&b, &u)) {
        if before.is_none() {
            *before = Some(net.clone());
        }
        net.set_built(edge, b, u);
    }
    settle(net, history, before, settled, "Bridge or tunnel");
    tunnel_changed.then_some(trigger_turned_on)
}

/// The markings painted along road `edge` (`length` m long, `half` its half width): where each
/// lies and how big it is, and a marking to add, one of the editor's or a picture of one's own.
/// A picture of one's own is taken into the project (`pictures`), so it goes with it; what went
/// wrong goes to `status`.
#[allow(clippy::too_many_arguments)]
fn mark_rows(ui: &mut egui::Ui, net: &mut RoadNet, history: &mut dz_core::edit::History, before: &mut Option<RoadNet>, edge: u64, length: f32, half: f32, pictures: &mut dz_core::pictures::Pictures, status: &mut String) {
    use road_net::marks::{kind, KINDS};
    let Some(mut marks) = net.edge(edge).map(|e| e.marks.clone()) else { return };
    ui.add_space(4.0);
    ui.label(egui::RichText::new(t("Markings on the road")).small().color(theme::TEXT_DIM));
    let mut remove = None;
    let mut settled = true;
    for (k, m) in marks.iter_mut().enumerate() {
        let title = kind(&m.kind).map(|k| t(k.name)).unwrap_or_else(|| dz_core::pictures::shown_name(&m.kind));
        ui.horizontal(|ui| {
            ui.label(title);
            if ui.small_button(crate::icons::TRASH).on_hover_text(t("Delete")).clicked() {
                remove = Some(k);
            }
        });
        for (label, value, range) in [
            (t("Along the road"), &mut m.along, 0.0..=length.max(1.0)),
            (t("From the middle"), &mut m.across, -2.0 * half..=2.0 * half),
            (t("Angle"), &mut m.angle, -180.0..=180.0),
            (t("Width (0: the road)"), &mut m.width, 0.0..=40.0),
            (t("Length"), &mut m.length, 0.1..=200.0),
        ] {
            row(ui, &format!("    {label}"), |ui| {
                let r = ui.add(crate::theme::ValueField::new(value, range));
                settled &= !r.dragged() && !r.has_focus();
            });
        }
    }
    let mut add: Option<road_net::RoadMark> = None;
    // New markings come in the middle of the road.
    let new = |kind: &str, width: f32, size: f32, across: f32| road_net::RoadMark { kind: kind.to_string(), along: length * 0.5, across, angle: 0.0, width, length: size };
    row(ui, &t("Add a marking"), |ui| {
        let w = ui.available_width();
        egui::ComboBox::from_id_salt(("net_mark_add", edge)).selected_text(t("Choose...")).width(w).show_ui(ui, |ui| {
            for k in KINDS {
                if ui.selectable_label(false, t(k.name)).clicked() {
                    // Arrows on the right-hand lane, the rest on the middle.
                    let across = if k.id.starts_with("arrow") { half * 0.5 } else { 0.0 };
                    add = Some(new(k.id, k.width, k.length, across));
                }
            }
            if ui.selectable_label(false, t("Picture of one's own...")).clicked() {
                if let Some(file) = rfd::FileDialog::new().add_filter(t("Pictures"), &dz_core::pictures::EXTENSIONS).pick_file() {
                    match dz_core::pictures::import(pictures, &file) {
                        Ok(kind) => {
                            // 2 m wide, as long as the picture's sides say.
                            let (w, h) = dz_core::pictures::name_in(&kind).and_then(|n| dz_core::pictures::decode(n, pictures.get(n)?)).map_or((1, 1), |i| i.dimensions());
                            add = Some(new(&kind, 2.0, 2.0 * h as f32 / w.max(1) as f32, 0.0));
                        }
                        Err(e) => *status = format!("{e:#}"),
                    }
                }
            }
        });
    });
    if let Some(k) = remove {
        marks.remove(k);
    }
    if let Some(m) = add {
        marks.push(m);
    }
    if net.edge(edge).is_some_and(|e| e.marks != marks) {
        if before.is_none() {
            *before = Some(net.clone());
        }
        if let Some(e) = net.edges.iter_mut().find(|e| e.id == edge) {
            e.marks = marks;
        }
    }
    settle(net, history, before, settled, "Road markings");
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
                app.line.points.clear();
            }
        }
    });
    ui.add_space(4.0);
}
