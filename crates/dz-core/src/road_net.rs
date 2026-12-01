//! Generated roads: a network of nodes and edges whose models the editor makes itself,
//! instead of fitting the game's fixed road parts. It lives apart from the classic routes,
//! so either way of making roads can be used, or both.
//!
//! What the game needs of a road model, as its own parts (`dz\structures\roads\parts`) show:
//! - a visual LOD (0) of flat faces at height 0 whose points carry the "on surface" flag, so
//!   the game lays them on the terrain, with the named properties `class=road` and
//!   `map=<kind>` (`main road`, `road`, `track`), which also draw it on the in-game map;
//! - a geometry LOD (1e13) with no faces, the same two properties and `#Mass#`;
//! - a memory LOD (1e15) with the points LB and PB (left and right where the road begins)
//!   and LE and PE (where it ends);
//! - a roadway LOD (3e15) with the same faces and a `dz\surfaces\data\roadway\*_ext.tga`
//!   texture, which sets the sound and grip of the surface.
//!
//! The visual texture spans the whole width of the road, shoulders included (u 0 on the left,
//! 1 on the right), and repeats along it every `period` metres (v falls as the road goes on).
//! The parts are 6, 12 and 25 m long and bend only at fixed radii; crossroads (`kr_*`) only
//! come at right angles and for a few pairs of road types. Generated models follow any line
//! and meet at any angle.
//!
//! The models are written unturned (their axes are the map's) and centred on their bounding
//! box, so binarising does not move them.

use crate::fsutil::atomic_write;
use anyhow::{Context, Result};
use forest_core::mlod::{Lod, Model, LOD_GEOMETRY, LOD_MEMORY, LOD_ROADWAY, POINT_ON_SURFACE};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::f64::consts::PI;
use std::path::Path;

/// Roads made of generated models: where they meet and what joins what.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RoadNet {
    #[serde(default)]
    pub nodes: Vec<NetNode>,
    #[serde(default)]
    pub edges: Vec<NetEdge>,
    #[serde(default)]
    pub next_id: u64,
}

/// An end of a road, a point it bends through, or a junction.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetNode {
    pub id: u64,
    pub pos: [f32; 2],
    /// Radius of the rounded corners where roads meet here, m.
    #[serde(default = "default_corner")]
    pub corner: f32,
}

/// A road between two nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct NetEdge {
    pub id: u64,
    pub a: u64,
    pub b: u64,
    /// Road type, as the game's part names have it: `asf1`, `asf2`, `grav`...
    pub family: String,
}

pub const DEFAULT_CORNER: f32 = 6.0;

fn default_corner() -> f32 {
    DEFAULT_CORNER
}

/// Folder of the generated models in the map's folder on the work drive.
pub const MODEL_FOLDER: &str = "data\\generated_roads";

/// Distance between the cross-sections of a road, m.
const STEP: f64 = 2.0;
/// Longest model a road is cut into, in cross-sections.
const SECTIONS_PER_MODEL: usize = 60;

impl RoadNet {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty()
    }

    fn new_id(&mut self) -> u64 {
        let top = self.nodes.iter().map(|n| n.id).chain(self.edges.iter().map(|e| e.id)).max().unwrap_or(0);
        self.next_id = self.next_id.max(top) + 1;
        self.next_id
    }

    pub fn add_node(&mut self, pos: [f32; 2]) -> u64 {
        let id = self.new_id();
        self.nodes.push(NetNode { id, pos, corner: DEFAULT_CORNER });
        id
    }

    /// Joins two nodes with a road; nothing when they are the same or already joined.
    pub fn connect(&mut self, a: u64, b: u64, family: &str) -> Option<u64> {
        if a == b || self.node(a).is_none() || self.node(b).is_none() || self.edges.iter().any(|e| (e.a == a && e.b == b) || (e.a == b && e.b == a)) {
            return None;
        }
        let id = self.new_id();
        self.edges.push(NetEdge { id, a, b, family: family.to_string() });
        Some(id)
    }

    pub fn node(&self, id: u64) -> Option<&NetNode> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: u64) -> Option<&mut NetNode> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn edge(&self, id: u64) -> Option<&NetEdge> {
        self.edges.iter().find(|e| e.id == id)
    }

    /// Takes a node away with the roads that reach it.
    pub fn remove_node(&mut self, id: u64) {
        self.nodes.retain(|n| n.id != id);
        self.edges.retain(|e| e.a != id && e.b != id);
    }

    /// Takes a road away, and the nodes it leaves alone.
    pub fn remove_edge(&mut self, id: u64) {
        self.edges.retain(|e| e.id != id);
        let used: BTreeSet<u64> = self.edges.iter().flat_map(|e| [e.a, e.b]).collect();
        self.nodes.retain(|n| used.contains(&n.id));
    }

    /// Puts a new node into a road at `pos`; the road becomes two of the same type.
    pub fn split_edge(&mut self, id: u64, pos: [f32; 2]) -> Option<u64> {
        let e = self.edge(id)?.clone();
        let n = self.add_node(pos);
        self.edges.retain(|x| x.id != id);
        let first = self.new_id();
        self.edges.push(NetEdge { id: first, a: e.a, b: n, family: e.family.clone() });
        let second = self.new_id();
        self.edges.push(NetEdge { id: second, a: n, b: e.b, family: e.family });
        Some(n)
    }

    pub fn degree(&self, id: u64) -> usize {
        self.edges.iter().filter(|e| e.a == id || e.b == id).count()
    }

    /// The nearest node within `max` metres.
    pub fn nearest_node(&self, p: [f32; 2], max: f32) -> Option<u64> {
        self.nodes
            .iter()
            .map(|n| (n.id, (n.pos[0] - p[0]).hypot(n.pos[1] - p[1])))
            .filter(|(_, d)| *d <= max)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(id, _)| id)
    }
}

/// How a road type looks and what it is in the game.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadStyle {
    /// Whole width, shoulders included, m.
    pub width: f32,
    pub texture: String,
    pub material: String,
    pub roadway: String,
    /// `map` property: how the in-game map draws it.
    pub map: String,
    /// Length of road one repeat of the texture covers, m.
    pub period: f32,
}

const PARTS: &str = "dz\\structures\\roads\\parts";

impl RoadStyle {
    /// The road types of the game as their 25 m parts have them, for when those cannot be read.
    pub fn builtin(family: &str) -> RoadStyle {
        let data = |name: &str| format!("{PARTS}\\data\\{name}");
        let roadway = |name: &str| format!("dz\\surfaces\\data\\roadway\\{name}_ext.tga");
        let (width, texture, material, surface, map, period) = match dayz_road_tool::roads::base_family(family).as_str() {
            "asf1" => (12.0, "asf1_dashedline_ca.tga", "asf1_dashedline.rvmat", "asphalt", "main road", 12.5),
            "asf3" => (7.0, "asf3_clear_ca.tga", "asf3_clear.rvmat", "concrete", "road", 25.0 / 3.0),
            "city" => (10.0, "city_dashedline_ca.tga", "city_clear.rvmat", "concrete", "main road", 12.5),
            "grav" => (6.0, "grav_dirt_ca.tga", "grav_dirt.rvmat", "dirt", "track", 25.0 / 3.0),
            "mud" => (5.15, "mud_gravel_ca.tga", "mud_gravel.rvmat", "dirt", "track", 6.25),
            _ => (9.0, "asf2_dashedline_ca.tga", "asf2_dashedline.rvmat", "asphalt", "main road", 25.0 / 3.0),
        };
        RoadStyle { width, texture: data(texture), material: data(material), roadway: roadway(surface), map: map.into(), period }
    }

    /// The look of a road part model: its width, texture and how often the texture repeats.
    pub fn from_model(m: &Model) -> Option<RoadStyle> {
        let visual = m.lods.iter().filter(|l| l.resolution < 1000.0 && !l.faces.is_empty()).min_by(|a, b| a.resolution.total_cmp(&b.resolution))?;
        let face = visual.faces.first()?;
        let span = |k: usize| visual.points.iter().map(|p| p.0[k]).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)));
        let (x, z) = (span(0), span(2));
        let v = visual.faces.iter().flat_map(|f| f.vertices[..f.count.min(4) as usize].iter().map(|v| v.uv[1])).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)));
        let (width, length, repeats) = (x.1 - x.0, z.1 - z.0, v.1 - v.0);
        if !(width > 0.5 && length > 0.5 && repeats > 0.01) {
            return None;
        }
        let roadway = m.lod(LOD_ROADWAY).and_then(|l| l.faces.first()).map(|f| f.texture.clone()).filter(|t| !t.is_empty());
        Some(RoadStyle {
            width,
            texture: face.texture.clone(),
            material: face.material.clone(),
            roadway: roadway.unwrap_or_else(|| "dz\\surfaces\\data\\roadway\\asphalt_ext.tga".into()),
            map: m.property("map").unwrap_or_else(|| "road".into()),
            period: length / repeats,
        })
    }

    /// The look of a road type, read from its 25 m part on the work drive when it is there.
    pub fn of(root: Option<&Path>, family: &str) -> RoadStyle {
        root.and_then(|r| std::fs::read(r.join(PARTS).join(format!("{family}_25.p3d"))).ok())
            .and_then(|b| Model::read(&b).ok())
            .and_then(|m| Self::from_model(&m))
            .unwrap_or_else(|| Self::builtin(family))
    }
}

/// The looks of the road types a network uses.
pub fn styles(root: Option<&Path>, net: &RoadNet) -> HashMap<String, RoadStyle> {
    net.edges.iter().map(|e| e.family.clone()).collect::<BTreeSet<_>>().into_iter().map(|f| (f.clone(), RoadStyle::of(root, &f))).collect()
}

type P = [f64; 2];

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}
fn add(a: P, b: P) -> P {
    [a[0] + b[0], a[1] + b[1]]
}
fn mul(a: P, t: f64) -> P {
    [a[0] * t, a[1] * t]
}
fn len(a: P) -> f64 {
    a[0].hypot(a[1])
}
fn unit(a: P) -> P {
    let l = len(a).max(1e-12);
    [a[0] / l, a[1] / l]
}
fn dot(a: P, b: P) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn cross(a: P, b: P) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}
/// A quarter turn anticlockwise (x east, z north): the left of a road heading `d`.
fn left(d: P) -> P {
    [-d[1], d[0]]
}

/// A line sampled densely, walked by distance along it.
#[derive(Clone, Debug)]
struct Curve {
    pts: Vec<P>,
    dist: Vec<f64>,
    /// The exact headings at the two ends, so roads meeting at a node share their last
    /// cross-section.
    ends: (P, P),
}

impl Curve {
    fn new(pts: Vec<P>, ends: (P, P)) -> Curve {
        let mut dist = Vec::with_capacity(pts.len());
        let mut d = 0.0;
        for (i, p) in pts.iter().enumerate() {
            if i > 0 {
                d += len(sub(*p, pts[i - 1]));
            }
            dist.push(d);
        }
        Curve { pts, dist, ends }
    }
    fn length(&self) -> f64 {
        *self.dist.last().unwrap_or(&0.0)
    }
    /// The point at distance `s` and the way the line heads there.
    fn at(&self, s: f64) -> (P, P) {
        let s = s.clamp(0.0, self.length());
        if s <= 1e-9 {
            return (self.pts[0], self.ends.0);
        }
        if s >= self.length() - 1e-9 {
            return (self.pts[self.pts.len() - 1], self.ends.1);
        }
        let i = self.dist.partition_point(|d| *d < s).clamp(1, self.pts.len() - 1);
        let (a, b) = (self.pts[i - 1], self.pts[i]);
        let seg = (self.dist[i] - self.dist[i - 1]).max(1e-12);
        let t = ((s - self.dist[i - 1]) / seg).clamp(0.0, 1.0);
        (add(a, mul(sub(b, a), t)), unit(sub(b, a)))
    }
}

/// A road of the network as laid: its line, how wide it is, and the part of it between the
/// junctions at its ends.
#[derive(Clone, Debug)]
pub struct EdgeShape {
    pub edge: u64,
    pub half: f64,
    curve: Curve,
    pub from: f64,
    pub to: f64,
}

impl EdgeShape {
    /// Distances of the cross-sections of the road between its junctions.
    fn stations(&self) -> Vec<f64> {
        let mut s = vec![self.from];
        let n = ((self.to - self.from) / STEP).ceil().max(1.0) as usize;
        for k in 1..=n {
            s.push(self.from + (self.to - self.from) * k as f64 / n as f64);
        }
        s
    }
    /// Left and right edge of the road at distance `s`.
    fn section(&self, s: f64) -> (P, P) {
        let (p, d) = self.curve.at(s);
        let l = left(d);
        (add(p, mul(l, self.half)), sub(p, mul(l, self.half)))
    }
    /// The centre line between the junctions, for drawing and picking.
    pub fn centre(&self) -> Vec<[f32; 2]> {
        self.stations().into_iter().map(|s| self.curve.at(s).0).map(|p| [p[0] as f32, p[1] as f32]).collect()
    }
    /// The outline of the road between the junctions: its left edge, then the right back.
    pub fn outline(&self) -> Vec<[f32; 2]> {
        let st = self.stations();
        let sides: Vec<(P, P)> = st.iter().map(|s| self.section(*s)).collect();
        sides.iter().map(|s| s.0).chain(sides.iter().rev().map(|s| s.1)).map(|p| [p[0] as f32, p[1] as f32]).collect()
    }
}

/// The paved area where three or more roads meet.
#[derive(Clone, Debug)]
pub struct JunctionShape {
    pub node: u64,
    pub center: [f32; 2],
    /// Anticlockwise.
    pub outline: Vec<[f32; 2]>,
    /// The road type its surface takes: the widest of its roads.
    pub family: String,
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub edges: Vec<EdgeShape>,
    pub junctions: Vec<JunctionShape>,
}

/// One road end at a node: the edge, whether it starts there, and the way it leaves.
#[derive(Clone, Copy)]
struct Arm {
    edge: usize,
    starts: bool,
    out: P,
}

/// Where the roads of the network lie: smooth lines through the nodes, cut back where they
/// meet so the junction's own surface can join them.
pub fn layout(net: &RoadNet, styles: &HashMap<String, RoadStyle>) -> Layout {
    let pos: HashMap<u64, P> = net.nodes.iter().map(|n| (n.id, [n.pos[0] as f64, n.pos[1] as f64])).collect();
    let edges: Vec<&NetEdge> = net.edges.iter().filter(|e| matches!((pos.get(&e.a), pos.get(&e.b)), (Some(a), Some(b)) if len(sub(*a, *b)) > 0.1)).collect();
    let mut arms: HashMap<u64, Vec<Arm>> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        let (a, b) = (pos[&e.a], pos[&e.b]);
        arms.entry(e.a).or_default().push(Arm { edge: i, starts: true, out: unit(sub(b, a)) });
        arms.entry(e.b).or_default().push(Arm { edge: i, starts: false, out: unit(sub(a, b)) });
    }
    // The way each road leaves its ends: through a node joining two roads the line goes on
    // smoothly; elsewhere it heads straight for its other end.
    let mut tangent: HashMap<(usize, bool), P> = HashMap::new();
    for list in arms.values() {
        for (k, arm) in list.iter().enumerate() {
            let t = if list.len() == 2 {
                let other = list[1 - k].out;
                let t = sub(arm.out, other);
                if len(t) < 1e-3 { arm.out } else { unit(t) }
            } else {
                arm.out
            };
            tangent.insert((arm.edge, arm.starts), t);
        }
    }
    let half = |e: &NetEdge| styles.get(&e.family).map_or(4.5, |s| s.width as f64 * 0.5);
    let mut shapes: Vec<EdgeShape> = edges
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let (a, b) = (pos[&e.a], pos[&e.b]);
            let chord = len(sub(b, a));
            let (m0, m1) = (mul(tangent[&(i, true)], chord), mul(tangent[&(i, false)], -chord));
            let n = ((chord / 0.5).ceil() as usize).max(4);
            let pts = (0..=n)
                .map(|k| {
                    let t = k as f64 / n as f64;
                    let (t2, t3) = (t * t, t * t * t);
                    let (h00, h10, h01, h11) = (2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, -2.0 * t3 + 3.0 * t2, t3 - t2);
                    add(add(mul(a, h00), mul(m0, h10)), add(mul(b, h01), mul(m1, h11)))
                })
                .collect();
            let curve = Curve::new(pts, (tangent[&(i, true)], mul(tangent[&(i, false)], -1.0)));
            let to = curve.length();
            EdgeShape { edge: e.id, half: half(e), curve, from: 0.0, to }
        })
        .collect();
    let mut junctions = Vec::new();
    for node in &net.nodes {
        let Some(list) = arms.get(&node.id).filter(|l| l.len() >= 3) else { continue };
        if let Some(j) = junction(node, list, &edges, &mut shapes) {
            junctions.push(j);
        }
    }
    Layout { edges: shapes, junctions }
}

/// Cuts the roads meeting at `node` back and makes the surface between them: corners rounded
/// with the node's radius between neighbouring roads, straight across where they part by
/// half a turn or more.
fn junction(node: &NetNode, list: &[Arm], edges: &[&NetEdge], shapes: &mut [EdgeShape]) -> Option<JunctionShape> {
    let c = [node.pos[0] as f64, node.pos[1] as f64];
    let r = node.corner.max(0.0) as f64;
    let mut arms = list.to_vec();
    arms.sort_by(|a, b| a.out[1].atan2(a.out[0]).total_cmp(&b.out[1].atan2(b.out[0])));
    let n = arms.len();
    // For each gap between an arm and the next one anticlockwise: how far along each the
    // corner reaches, and the points of the rounded corner.
    let mut reach_left = vec![0.0f64; n];
    let mut reach_right = vec![0.0f64; n];
    let mut corners: Vec<Vec<P>> = vec![Vec::new(); n];
    for i in 0..n {
        let j = (i + 1) % n;
        let (di, dj) = (arms[i].out, arms[j].out);
        let (hi, hj) = (shapes[arms[i].edge].half, shapes[arms[j].edge].half);
        let mut theta = cross(di, dj).atan2(dot(di, dj));
        if theta <= 0.0 {
            theta += 2.0 * PI;
        }
        if theta >= PI - 0.05 {
            continue;
        }
        // The left edge of arm i meets the right edge of arm j.
        let rhs = sub(mul(left(dj), -hj), mul(left(di), hi));
        let det = -cross(di, dj);
        let s = cross(rhs, mul(dj, -1.0)) / det;
        let u = cross(di, rhs) / det;
        let corner = add(c, add(mul(left(di), hi), mul(di, s)));
        let tan_len = r / (theta * 0.5).tan();
        let (ti, tj) = (add(corner, mul(di, tan_len)), add(corner, mul(dj, tan_len)));
        reach_left[i] = s + tan_len;
        reach_right[j] = u + tan_len;
        let mut pts = vec![ti];
        if r > 0.01 {
            let centre = add(corner, mul(unit(add(di, dj)), r / (theta * 0.5).sin()));
            let (a0, a1) = ((ti[1] - centre[1]).atan2(ti[0] - centre[0]), (tj[1] - centre[1]).atan2(tj[0] - centre[0]));
            let mut sweep = a1 - a0;
            while sweep > PI {
                sweep -= 2.0 * PI;
            }
            while sweep < -PI {
                sweep += 2.0 * PI;
            }
            let steps = ((sweep.abs() / 0.15).ceil() as usize).max(2);
            for k in 1..steps {
                let a = a0 + sweep * k as f64 / steps as f64;
                pts.push(add(centre, [r * a.cos(), r * a.sin()]));
            }
        }
        pts.push(tj);
        corners[i] = pts;
    }
    let widest = arms.iter().map(|a| shapes[a.edge].half).fold(0.0, f64::max);
    let mut outline: Vec<P> = Vec::new();
    for (i, arm) in arms.iter().enumerate() {
        let shape = &mut shapes[arm.edge];
        let length = shape.curve.length();
        let reach = (reach_left[i].max(reach_right[i]) + 1.0).max(widest).min(length * 0.45);
        // The cut across the road, on its own line.
        let (p, d) = shape.curve.at(if arm.starts { reach } else { length - reach });
        let out = if arm.starts { d } else { mul(d, -1.0) };
        let l = left(out);
        if arm.starts {
            shape.from = reach;
        } else {
            shape.to = length - reach;
        }
        outline.push(sub(p, mul(l, shape.half)));
        outline.push(add(p, mul(l, shape.half)));
        // Along the left edge back to the rounded corner, round it, then out along the right
        // edge of the next road up to its cut.
        outline.extend(corners[i].iter().copied());
    }
    let family = arms.iter().max_by(|a, b| shapes[a.edge].half.total_cmp(&shapes[b.edge].half)).map(|a| edges[a.edge].family.clone())?;
    let f = |p: P| [p[0] as f32, p[1] as f32];
    Some(JunctionShape { node: node.id, center: f(c), outline: outline.into_iter().map(f).collect(), family })
}

/// A generated model and where it stands: its origin on the map.
pub struct Piece {
    pub origin: [f32; 2],
    pub model: Model,
}

/// The model of flat road faces: `points` on the map, the same texture coordinates in every
/// face's LODs, and LB, PB, LE and PE when the piece has ends.
fn road_model(points: &[P], uv: &[[f32; 2]], triangles: &[[u32; 3]], style: &RoadStyle, ports: Option<[u32; 4]>) -> Piece {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in points {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let origin = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let local: Vec<[f32; 3]> = points.iter().map(|p| [(p[0] - origin[0]) as f32, 0.0, (p[1] - origin[1]) as f32]).collect();
    let mut visual = Lod::new(0.0);
    visual.add_triangles(&local, uv, triangles, POINT_ON_SURFACE, &style.texture, &style.material);
    visual.set_property("class", "road");
    visual.set_property("map", &style.map);
    visual.add_uv_set();
    let mut geometry = Lod::new(LOD_GEOMETRY);
    geometry.set_property("class", "road");
    geometry.set_property("map", &style.map);
    geometry.add_empty_tag("#Mass#");
    geometry.add_uv_set();
    let mut lods = vec![visual, geometry];
    if let Some(ports) = ports {
        let mut memory = Lod::new(LOD_MEMORY);
        memory.add_points(&ports.map(|i| local[i as usize]), POINT_ON_SURFACE);
        for (k, name) in ["LB", "PB", "LE", "PE"].iter().enumerate() {
            memory.add_selection(name, &[k as u32]);
        }
        memory.add_uv_set();
        lods.push(memory);
    }
    let mut roadway = Lod::new(LOD_ROADWAY);
    roadway.add_triangles(&local, uv, triangles, POINT_ON_SURFACE, &style.roadway, "");
    roadway.add_uv_set();
    lods.push(roadway);
    Piece { origin: [origin[0] as f32, origin[1] as f32], model: Model { lods } }
}

/// The models of the whole network: each road cut into pieces of about a hundred metres, and
/// one for each junction.
pub fn pieces(net: &RoadNet, styles: &HashMap<String, RoadStyle>) -> Vec<Piece> {
    let lay = layout(net, styles);
    let fallback = RoadStyle::builtin("asf2");
    let style_of = |family: &str| styles.get(family).unwrap_or(&fallback);
    let mut out = Vec::new();
    for shape in &lay.edges {
        let Some(edge) = net.edge(shape.edge) else { continue };
        let style = style_of(&edge.family);
        let stations = shape.stations();
        if shape.to - shape.from < 0.05 {
            continue;
        }
        let mut start = 0;
        while start + 1 < stations.len() {
            let end = (start + SECTIONS_PER_MODEL).min(stations.len() - 1);
            let mut points = Vec::new();
            let mut uv = Vec::new();
            for &s in &stations[start..=end] {
                let (l, r) = shape.section(s);
                let v = (-s / style.period as f64) as f32;
                points.extend([l, r]);
                uv.extend([[0.0, v], [1.0, v]]);
            }
            let mut triangles = Vec::new();
            for k in 0..(end - start) as u32 {
                let (l0, r0, l1, r1) = (2 * k, 2 * k + 1, 2 * k + 2, 2 * k + 3);
                triangles.push([l0, r0, r1]);
                triangles.push([l0, r1, l1]);
            }
            let last = 2 * (end - start) as u32;
            out.push(road_model(&points, &uv, &triangles, style, Some([0, 1, last, last + 1])));
            start = end;
        }
    }
    for j in &lay.junctions {
        let style = style_of(&j.family);
        let c = [j.center[0] as f64, j.center[1] as f64];
        let mut points = vec![c];
        points.extend(j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]));
        // Asphalt without markings: the texture's plain band, stretched across.
        let uv: Vec<[f32; 2]> = points.iter().map(|p| [(0.3 + (p[0] - c[0]) / 150.0) as f32, (-(p[1] - c[1]) / style.period as f64) as f32]).collect();
        let n = j.outline.len() as u32;
        let triangles: Vec<[u32; 3]> = (0..n).map(|k| [0, 1 + k, 1 + (k + 1) % n]).collect();
        out.push(road_model(&points, &uv, &triangles, style, None));
    }
    out
}

/// FNV-1a: the same name for the same model in every run and version.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The work drive path a generated model is saved under, from its contents.
pub fn model_path(map_id: &str, bytes: &[u8]) -> String {
    format!("{}\\{MODEL_FOLDER}\\r_{:016x}.p3d", map_id.to_ascii_lowercase(), fnv(bytes))
}

/// Writes the models of the network into the map's folder on the work drive, and takes away
/// the ones an earlier build left there that are no longer used. Returns each piece's model
/// path (relative to the work drive) and origin.
pub fn write_models(net: &RoadNet, styles: &HashMap<String, RoadStyle>, root: &Path, map_id: &str) -> Result<Vec<(String, [f32; 2])>> {
    let dir = root.join(map_id).join(MODEL_FOLDER);
    let mut placed = Vec::new();
    let mut names = BTreeSet::new();
    let pieces = pieces(net, styles);
    if !pieces.is_empty() {
        std::fs::create_dir_all(&dir).with_context(|| dir.display().to_string())?;
    }
    for p in pieces {
        let bytes = p.model.write();
        let path = model_path(map_id, &bytes);
        let name = path.rsplit('\\').next().unwrap_or(&path).to_string();
        let file = dir.join(&name);
        if std::fs::read(&file).ok().as_deref() != Some(&bytes[..]) {
            atomic_write(&file, &bytes)?;
        }
        names.insert(name.to_ascii_lowercase());
        placed.push((path, p.origin));
    }
    if let Ok(rd) = std::fs::read_dir(&dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            if name.ends_with(".p3d") && !names.contains(&name) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    Ok(placed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A T: a straight road east to west through the middle, and one going north.
    fn tee() -> RoadNet {
        let mut n = RoadNet::default();
        let c = n.add_node([100.0, 100.0]);
        let e = n.add_node([160.0, 100.0]);
        let w = n.add_node([40.0, 100.0]);
        let s = n.add_node([100.0, 170.0]);
        n.connect(c, e, "asf2");
        n.connect(c, w, "asf2");
        n.connect(c, s, "asf3");
        n
    }

    fn style_book(n: &RoadNet) -> HashMap<String, RoadStyle> {
        n.edges.iter().map(|e| (e.family.clone(), RoadStyle::builtin(&e.family))).collect()
    }

    fn signed_area(pts: &[[f32; 3]]) -> f32 {
        (pts[1][0] - pts[0][0]) * (pts[2][2] - pts[0][2]) - (pts[2][0] - pts[0][0]) * (pts[1][2] - pts[0][2])
    }

    #[test]
    fn roads_meeting_at_a_node_are_cut_back_for_the_junction() {
        let n = tee();
        let lay = layout(&n, &style_book(&n));
        assert_eq!(lay.junctions.len(), 1);
        let j = &lay.junctions[0];
        assert_eq!(j.family, "asf2");
        // Each road stops short of the middle, past the width of the others.
        for e in &lay.edges {
            assert!(e.from > 4.5 && e.from < 20.0, "{}", e.from);
            assert!((e.to - e.curve.length()).abs() < 1e-6);
        }
        // The outline goes round anticlockwise and holds the middle.
        let area: f32 = (0..j.outline.len()).map(|k| {
            let (a, b) = (j.outline[k], j.outline[(k + 1) % j.outline.len()]);
            a[0] * b[1] - b[0] * a[1]
        }).sum();
        assert!(area > 0.0);
        // The cut of each road is the edge of the junction: no gap between them.
        for e in &lay.edges {
            let (l, r) = e.section(e.from);
            for q in [l, r] {
                assert!(j.outline.iter().any(|p| (p[0] as f64 - q[0]).hypot(p[1] as f64 - q[1]) < 1e-3), "{q:?}");
            }
        }
    }

    #[test]
    fn a_road_bends_smoothly_through_a_node_of_two() {
        let mut n = RoadNet::default();
        let a = n.add_node([0.0, 0.0]);
        let b = n.add_node([50.0, 0.0]);
        let c = n.add_node([90.0, 40.0]);
        n.connect(a, b, "asf2");
        n.connect(b, c, "asf2");
        let lay = layout(&n, &style_book(&n));
        assert!(lay.junctions.is_empty());
        let (first, second) = (&lay.edges[0], &lay.edges[1]);
        // Both end in the same cross-section at the shared node.
        let (l1, r1) = first.section(first.to);
        let (l2, r2) = second.section(second.from);
        assert!(len(sub(l1, l2)) < 1e-3 && len(sub(r1, r2)) < 1e-3, "{l1:?} {l2:?} {r1:?} {r2:?}");
    }

    #[test]
    fn generated_models_are_road_parts_the_game_understands() {
        let n = tee();
        let pieces = pieces(&n, &style_book(&n));
        assert_eq!(pieces.len(), 4);
        for p in &pieces {
            let m = Model::read(&p.model.write()).unwrap();
            assert_eq!(m.property("class").as_deref(), Some("road"));
            let visual = m.lod(0.0).unwrap();
            let roadway = m.lod(LOD_ROADWAY).unwrap();
            assert_eq!(visual.faces.len(), roadway.faces.len());
            assert!(roadway.faces[0].texture.starts_with("dz\\surfaces\\data\\roadway\\"));
            assert!(visual.points.iter().all(|(q, f)| q[1] == 0.0 && *f == POINT_ON_SURFACE));
            // Centred, so binarising leaves it where it is.
            for k in [0, 2] {
                let (lo, hi) = visual.points.iter().map(|q| q.0[k]).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)));
                assert!((lo + hi).abs() < 1e-3);
            }
            // Every face is anticlockwise from above, as the game's parts are.
            for f in &visual.faces {
                let tri: Vec<[f32; 3]> = f.vertices[..3].iter().map(|v| visual.points[v.point as usize].0).collect();
                assert!(signed_area(&tri) > 0.0);
            }
        }
        // The road pieces have their ends where Terrain Builder looks for them.
        let road = pieces.iter().find(|p| p.model.lod(LOD_MEMORY).is_some()).unwrap();
        let memory = road.model.lod(LOD_MEMORY).unwrap();
        for name in ["LB", "PB", "LE", "PE"] {
            assert_eq!(memory.selection(name).len(), 1, "{name}");
        }
    }

    #[test]
    fn styles_are_read_from_the_game_parts() {
        let Ok(b) = std::fs::read("P:/dz/structures/roads/parts/asf3_25.p3d") else { return };
        let s = RoadStyle::from_model(&Model::read(&b).unwrap()).unwrap();
        assert_eq!(s, RoadStyle::builtin("asf3"));
    }

    #[test]
    fn building_again_keeps_only_the_models_in_use() {
        let d = tempfile::tempdir().unwrap();
        let mut n = tee();
        let styles = style_book(&n);
        let first = write_models(&n, &styles, d.path(), "MyMap").unwrap();
        assert_eq!(first.len(), 4);
        assert!(first.iter().all(|(p, _)| p.starts_with("mymap\\data\\generated_roads\\r_")));
        let dir = d.path().join("MyMap").join(MODEL_FOLDER);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 4);
        // Taking the road north away leaves one straight road: its pieces only.
        let north = n.edges.iter().find(|e| e.family == "asf3").unwrap().id;
        n.remove_edge(north);
        let second = write_models(&n, &styles, d.path(), "MyMap").unwrap();
        assert_eq!(second.len(), 2);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    }

    #[test]
    fn editing_keeps_the_network_whole() {
        let mut n = tee();
        let e = n.edges[0].id;
        let mid = n.split_edge(e, [130.0, 100.0]).unwrap();
        assert_eq!(n.degree(mid), 2);
        assert_eq!(n.edges.len(), 4);
        assert_eq!(n.nearest_node([131.0, 101.0], 3.0), Some(mid));
        n.remove_node(mid);
        assert_eq!(n.edges.len(), 2);
        assert!(n.connect(n.nodes[0].id, n.nodes[0].id, "asf2").is_none());
    }
}
