//! Generated tunnels: a road of the network through a hill, in a lined tube with a portal at
//! each end.
//!
//! The terrain of the game has no caves: where its surface would run through the tube, cells of
//! the heightmap are taken out (`class Holes` of the world's config, see `crate::holes`). Only
//! whole cells can go, so the ground round the tube is put back as a model: the same surface,
//! cut along the tube's walls, with a texture painted from the surfaces and the satellite image
//! of the spot. The game's own tunnels (`dz\structures\roads\tunnels`) do it the same way, with
//! grass on the outside of their models.
//!
//! The cells follow from the network and the ground, so they are never saved: they are worked
//! out for the views and again at Build, beside the holes painted by hand.

use super::junction::{self, Textures};
use super::structure::{hump, material, opaque_band, penetration, road_surface, roadway, runs, steps, up, v_add, v_len, v_mul, v_sub, Builder, Ground, RoadLook, Row, Run, Skin, KERB, LIFT, V};
use super::{add, cross, left, mul, sub, Layout, Piece, RoadNet, RoadStyle, P};
use crate::holes::Holes;
use crate::world::World;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// How a tunnel is made. Kinds and materials are names, so a project from a newer version with
/// kinds this one does not know still opens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tunnel {
    /// One of `KINDS`.
    pub kind: String,
    /// A material of `structure::MATERIALS` for the inside; empty for the kind's own.
    pub material: String,
    /// One of `PORTALS`.
    pub portal: String,
    /// The material of the portals; empty for the kind's own.
    pub portal_material: String,
    /// Height over the road, m.
    pub height: f32,
    /// Metres of walkway added on each side.
    pub walk: f32,
    /// How much lower than a straight line from end to end its middle is, m.
    pub dip: f32,
    /// Metres between lamps; 0 for none.
    pub lamps: f32,
    /// The road goes into the hill between walls and the tube begins where there is enough
    /// earth over it; otherwise the tube is as long as the road.
    pub cutting: bool,
}

impl Default for Tunnel {
    fn default() -> Self {
        Tunnel::new("vault")
    }
}

pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    pub material: &'static str,
    pub portal: &'static str,
}

pub const KINDS: &[Kind] = &[
    Kind { id: "vault", name: "Vaulted", material: "stone", portal: "stone" },
    Kind { id: "box", name: "Rectangular", material: "concrete_old", portal: "concrete" },
    Kind { id: "round", name: "Round", material: "concrete_panels", portal: "concrete" },
];

pub const PORTALS: &[(&str, &str)] = &[("wall", "Wall"), ("stepped", "Stepped wall"), ("frame", "Frame")];

pub fn kind(id: &str) -> &'static Kind {
    KINDS.iter().find(|k| k.id == id).unwrap_or(&KINDS[0])
}

impl Tunnel {
    /// A tunnel of the kind `id` as it is usually built.
    pub fn new(id: &str) -> Tunnel {
        Tunnel { kind: kind(id).id.into(), material: String::new(), portal: "wall".into(), portal_material: String::new(), height: 5.5, walk: 0.3, dip: 0.0, lamps: 0.0, cutting: true }
    }
}

/// Thickness of the lining, m.
const LINING: f64 = 0.4;
/// How far the walls of a cutting stand over the ground beside them, m.
const COPING: f64 = 0.25;
/// Thickness of the portals, m.
const PORTAL: f64 = 0.6;

/// The tunnels of a network, with the height of their roads.
pub fn tunnels(net: &RoadNet, lay: &Layout, ground: &Ground) -> Vec<Run> {
    let mut list = runs(net, lay, |e| e.tunnel.is_some() && e.bridge.is_none());
    for r in &mut list {
        let Some(t) = settings(net, lay, r) else { continue };
        let end = |t: f64| ground.height(r.at(lay, t).0) + LIFT;
        let (a, z) = (end(0.0), end(r.length));
        let (length, dip) = (r.length, t.dip.max(0.0) as f64);
        r.buried = true;
        r.set_level(|t| a + (z - a) * t / length - hump(t, length, dip));
    }
    list
}

/// The settings a tunnel of several roads takes: those of its first.
fn settings<'a>(net: &'a RoadNet, lay: &Layout, r: &Run) -> Option<&'a Tunnel> {
    net.edge(lay.edges[r.parts.first()?.shape].edge)?.tunnel.as_ref()
}

/// The shape of a tunnel seen along it: the inside from its left foot over to its right one, as
/// metres to the left of the middle and up from the road. Convex.
fn profile(kind: &str, half: f64, height: f64) -> Vec<P> {
    let foot = -0.3;
    let mut out = vec![[half, foot]];
    match kind {
        "box" => out.extend([[half, height - 0.45], [half - 0.45, height], [0.45 - half, height], [-half, height - 0.45]]),
        "round" => {
            // A circle through both feet and the top, or standing on walls when it is tall.
            let wall = (height - half).max(0.8);
            let rise = height - wall;
            let r = (half * half + rise * rise) / (2.0 * rise);
            let a = (half / r).min(1.0).asin();
            out.extend((0..=18).map(|k| {
                let x = a - 2.0 * a * k as f64 / 18.0;
                [r * x.sin(), height - r + r * x.cos()]
            }));
        }
        _ => {
            let wall = height * 0.48;
            out.extend((0..=18).map(|k| {
                let x = std::f64::consts::PI * k as f64 / 18.0;
                [half * x.cos(), wall + (height - wall) * x.sin()]
            }));
        }
    }
    out.push([-half, foot]);
    out
}

/// The same line `by` metres further out.
fn grown(p: &[P], by: f64) -> Vec<P> {
    (0..p.len())
        .map(|k| {
            // The line runs anticlockwise over the top, so its outside is on its right.
            let way = |a: P, b: P| {
                let d = super::unit(sub(b, a));
                [d[1], -d[0]]
            };
            if k == 0 || k + 1 == p.len() {
                return [p[k][0] + by * p[k][0].signum(), p[k][1]];
            }
            let (n1, n2) = (way(p[k - 1], p[k]), way(p[k], p[k + 1]));
            let n = super::unit(add(n1, n2));
            add(p[k], mul(n, by / super::dot(n, n1).max(0.4)))
        })
        .collect()
}

/// Everything the parts of one tunnel need.
struct Site<'a> {
    run: &'a Run,
    lay: &'a Layout,
    ground: &'a Ground,
    half: f64,
    inner: Vec<P>,
    outer: Vec<P>,
    /// Where the tube begins and ends; outside it the road runs in a cutting.
    tube: (f64, f64),
}

impl<'a> Site<'a> {
    fn new(run: &'a Run, lay: &'a Layout, ground: &'a Ground, t: &Tunnel) -> Site<'a> {
        let half = run.parts.iter().map(|p| lay.edges[p.shape].half).fold(0.0, f64::max) + t.walk.max(0.0) as f64;
        let inner = profile(&t.kind, half, (t.height as f64).clamp(2.2, 30.0));
        let outer = grown(&inner, LINING);
        let mut s = Site { run, lay, ground, half, inner, outer, tube: (0.0, run.length) };
        if t.cutting {
            let n = (run.length / 0.5).ceil() as usize;
            let at = |k: usize| run.length * k as f64 / n as f64;
            let deep = |k: &usize| s.low(at(*k)) > run.level(at(*k)) + s.top() + 0.2;
            if let (Some(a), Some(z)) = ((0..=n).find(deep), (0..=n).rev().find(deep)) {
                if at(z) - at(a) > 4.0 {
                    s.tube = (at(a), at(z));
                }
            }
        }
        s
    }
    /// Whether the road runs in a cutting at `t`.
    fn open(&self, t: f64) -> bool {
        t < self.tube.0 || t > self.tube.1
    }
    /// The top of the cutting's wall on one side (1 the left, -1 the right) at `t`: over the
    /// ground there, or level with the kerb where the ground is lower.
    fn wall(&self, t: f64, side: f64) -> f64 {
        let h = [0.0, LINING * 0.5, LINING + 0.15].map(|o| self.ground.height(self.run.beside(self.lay, t, side * (self.half + o))));
        let kerb = self.run.floor(self.lay, self.ground, t, side * self.half) + KERB;
        // Rises out of the kerb rather than jumping up from it.
        let over = h.into_iter().fold(f64::MIN, f64::max) - kerb;
        kerb + (over + COPING * ((over + 0.3) / 0.3).clamp(0.0, 1.0)).max(0.0)
    }
    fn point(&self, t: f64, q: P) -> V {
        up(self.run.beside(self.lay, t, q[0]), self.run.level(t) + q[1])
    }
    fn heading(&self, t: f64) -> V {
        let h = self.run.at(self.lay, t).1;
        [h[0], 0.0, h[1]]
    }
    fn top(&self) -> f64 {
        self.outer.iter().map(|p| p[1]).fold(f64::MIN, f64::max)
    }
    /// The lowest ground across the tunnel at `t`.
    fn low(&self, t: f64) -> f64 {
        let w = self.half + LINING + 0.5;
        (-2..=2).map(|i| self.ground.height(self.run.beside(self.lay, t, w * i as f64 * 0.5))).fold(f64::MAX, f64::min)
    }

    /// Where `p` is on the map seen from the tunnel: how far along it (below 0 before it begins,
    /// more than its length past its end) and how far to the left.
    fn locate(&self, p: P) -> P {
        let mut best = ([0.0, f64::MAX], f64::MAX);
        for part in &self.run.parts {
            let s = &self.lay.edges[part.shape];
            let (d, off) = super::structure::nearest(&s.curve, p);
            if off < best.1 {
                let d = d.clamp(s.from, s.to);
                let t = part.start + if part.forward { d - s.from } else { s.to - d };
                let (q, h) = self.run.at(self.lay, t);
                let v = sub(p, q);
                let past = super::dot(v, h);
                let t = if t < 1e-6 && past < 0.0 || t > self.run.length - 1e-6 && past > 0.0 { t + past } else { t };
                best = ([t, cross(h, v)], off);
            }
        }
        best.0
    }

    /// How far inside the tube the ground at `p` runs (below 0: outside), m: measured to the
    /// middle of its walls and to just under its road.
    fn inside(&self, p: P) -> f64 {
        self.within(p, LINING * 0.5)
    }
    /// The same measured to `wall` metres into its walls.
    fn within(&self, p: P, wall: f64) -> f64 {
        let [t, d] = self.locate(p);
        let along = (t - 0.02).min(self.run.length - 0.02 - t);
        if along < -8.0 || d.abs() > self.half + 12.0 {
            return along.min(self.half - d.abs());
        }
        let q = [d, self.ground.height(p) - self.run.level(t)];
        let over = along.min(q[1] - (self.floor(t, d) - 0.02));
        let (a, z) = self.tube;
        let mut m = over.min(t - a).min(z - t);
        for w in self.inner.windows(2) {
            let e = super::unit(sub(w[1], w[0]));
            m = m.min(wall + cross(e, sub(q, w[0])));
        }
        // A cutting is open to the sky, up to inside the portal.
        for (from, to) in [(-9.0, a + PORTAL * 0.5), (z - PORTAL * 0.5, self.run.length + 9.0)] {
            if from < 0.0 && a > 0.0 || from > 0.0 && z < self.run.length {
                m = m.max(over.min(t - from).min(to - t).min(self.half + wall - d.abs()));
            }
        }
        m
    }
    /// Height of the road over its level at `t`, `d` metres to the left.
    fn floor(&self, t: f64, d: f64) -> f64 {
        let t = t.clamp(0.0, self.run.length);
        self.run.floor(self.lay, self.ground, t, d.clamp(-self.half, self.half)) - self.run.level(t)
    }

    /// The cells of the heightmap the ground runs through the tube in.
    fn cells(&self) -> Vec<[u32; 2]> {
        let cell = self.ground.cell();
        let mut near: std::collections::BTreeSet<[i64; 2]> = Default::default();
        let reach = self.half + LINING + cell;
        for t in steps(0.0, self.run.length, cell * 0.5) {
            let p = self.run.at(self.lay, t).0;
            let r = (reach / cell).ceil() as i64;
            let (i, j) = ((p[0] / cell).floor() as i64, (p[1] / cell).floor() as i64);
            near.extend((i - r..=i + r).flat_map(|i| (j - r..=j + r).map(move |j| [i, j])));
        }
        near.into_iter()
            .filter(|c| c[0] >= 0 && c[1] >= 0)
            .filter(|c| {
                let n = (cell / 0.4).ceil() as usize;
                let at = |k: usize| k as f64 / n as f64 * cell;
                // With the ground right behind the walls: grass growing there would come through.
                (0..=n).any(|a| (0..=n).any(|b| self.within([c[0] as f64 * cell + at(a), c[1] as f64 * cell + at(b)], LINING + 0.25) > 0.0))
            })
            .map(|c| [c[0] as u32, c[1] as u32])
            .collect()
    }
}

/// The terrain cells taken out for the tunnels of the network.
pub fn holes(net: &RoadNet, lay: &Layout, ground: &Ground) -> Holes {
    tunnels(net, lay, ground).iter().filter_map(|r| Some((r, settings(net, lay, r)?))).flat_map(|(r, t)| Site::new(r, lay, ground, t).cells()).collect()
}

/// Every terrain hole of a map as the game gets them: the ones painted by hand and the ones its
/// tunnels need, with the road types as the work drive `root` has them.
pub fn all_holes(w: &World, root: Option<&Path>) -> Holes {
    let mut out = w.holes.clone();
    if w.road_net.edges.iter().any(|e| e.tunnel.is_some()) {
        let lay = super::layout(&w.road_net, &super::styles(root, &w.road_net));
        out.extend(holes(&w.road_net, &lay, &Ground::around(&w.road_net, &lay, &w.height)));
    }
    out
}

/// The models of every tunnel of the network.
pub fn pieces(net: &RoadNet, lay: &Layout, styles: &HashMap<String, RoadStyle>, textures: Option<&Textures>, ground: &Ground, map_id: &str) -> Vec<Piece> {
    let mut out = Vec::new();
    for run in tunnels(net, lay, ground) {
        let Some(t) = settings(net, lay, &run) else { continue };
        let site = Site::new(&run, lay, ground, t);
        out.extend(tube(net, styles, map_id, &site, t));
        out.extend(around(textures, map_id, &site));
    }
    for p in &mut out {
        p.underground = true;
    }
    out
}

fn tube(net: &RoadNet, styles: &HashMap<String, RoadStyle>, map_id: &str, s: &Site, t: &Tunnel) -> Vec<Piece> {
    let (run, lay, ground) = (s.run, s.lay, s.ground);
    let kind = kind(&t.kind);
    let stuff = material(&t.material, kind.material);
    let mut out = Builder::new(map_id, run.length, penetration(stuff));
    let lining = out.skin(stuff);
    let face = out.skin(material(&t.portal_material, kind.portal));
    let concrete = out.skin(material("concrete", ""));
    let fallback = RoadStyle::builtin("asf2");
    let width = s.half - t.walk.max(0.0) as f64;
    for (k, part) in run.parts.iter().enumerate() {
        let Some(edge) = net.edge(lay.edges[part.shape].edge) else { continue };
        let style = styles.get(&edge.family).unwrap_or(&fallback);
        let half = lay.edges[part.shape].half;
        let band = opaque_band(&edge.family);
        let rows: Vec<Row> = run.stations(lay, k).into_iter().map(|t| Row { t, left: left(run.at(lay, t).1), road: half * (1.0 - 2.0 * band.unwrap_or(0.1)), whole: half + s.half - width }).collect();
        let look = RoadLook {
            road: band.map(|u| (style, u)),
            bare: concrete,
            kerb: concrete,
            surface: if band.is_some() { road_surface(style, true) } else { "concrete_int".into() },
            kerb_surface: "concrete_int".into(),
        };
        roadway(&mut out, run, lay, ground, &rows, k, &look);
    }
    let (from, to) = s.tube;
    if from > 0.0 {
        cutting(&mut out, s, face, 0.0, from);
    }
    if to < run.length {
        cutting(&mut out, s, face, to, run.length);
    }
    let ts = steps(from, to, 2.0);
    let round = |line: &[P]| {
        let mut v = vec![0.0];
        for w in line.windows(2) {
            v.push(v[v.len() - 1] + super::len(sub(w[1], w[0])));
        }
        v
    };
    // The lining, and its outside where it could be seen: where the ground is not well over it.
    let vi = round(&s.inner);
    for w in ts.windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let seen = !s.open(w[0] - 2.0) && !s.open(w[1] + 2.0) && s.low(w[0]).min(s.low(w[1])) < run.level(mid) + s.top() + 0.5;
        let centre = s.point(mid, [0.0, 1.0]);
        for k in 1..s.inner.len() {
            let quad = |line: &[P], low: f64| [s.point(w[0], line[k - 1]), s.point(w[1], line[k - 1]), s.point(w[1], line[k]), s.point(w[0], line[k])].map(|p| [p[0], p[1].max(low), p[2]]);
            let uv = |v: &[f64]| [[w[0], -v[k - 1]], [w[1], -v[k - 1]], [w[1], -v[k]], [w[0], -v[k]]];
            let q = quad(&s.inner, f64::MIN);
            let c = v_mul(v_add(q[0], q[2]), 0.5);
            out.face(mid, lining, &q, &uv(&vi), v_sub(centre, c), false);
            if seen {
                let mut q = quad(&s.outer, f64::MIN);
                // The outer walls reach down into the ground.
                let foot = s.low(w[0]).min(s.low(w[1])) - 0.8;
                if k == 1 {
                    q[0][1] = q[0][1].min(foot);
                    q[1][1] = q[1][1].min(foot);
                }
                if k + 1 == s.inner.len() {
                    q[2][1] = q[2][1].min(foot);
                    q[3][1] = q[3][1].min(foot);
                }
                let c = v_mul(v_add(q[0], q[2]), 0.5);
                let uv = [[w[0], -q[0][1]], [w[1], -q[1][1]], [w[1], -q[1][1] - v_len(v_sub(q[2], q[1]))], [w[0], -q[0][1] - v_len(v_sub(q[3], q[0]))]];
                out.face(mid, face, &q, &uv, v_sub(c, centre), false);
            }
        }
    }
    // The edge of the road where it begins over the ground.
    for (t, dir) in [(0.0, -1.0), (run.length, 1.0)] {
        let h = v_mul(s.heading(t), dir);
        for c in steps(-s.half, s.half, s.half * 0.25).windows(2) {
            let p = |d: f64, o: f64| up(run.beside(lay, t, d), run.floor(lay, ground, t, d) + o);
            let q = [p(c[0], -0.4), p(c[1], -0.4), p(c[1], -0.002), p(c[0], -0.002)];
            out.face(t, concrete, &q, &[[c[0], 0.4], [c[1], 0.4], [c[1], 0.0], [c[0], 0.0]], h, false);
        }
    }
    // What is solid: the lining in a few blocks round, and the floor.
    for w in steps(0.0, run.length, 4.0).windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let o = s.half + LINING;
        let p = |t: f64, d: f64, y: f64| s.point(t, [d, y]);
        out.hull(mid, [p(w[0], -o, -0.7), p(w[1], -o, -0.7), p(w[1], o, -0.7), p(w[0], o, -0.7), p(w[0], -o, -0.04), p(w[1], -o, -0.04), p(w[1], o, -0.04), p(w[0], o, -0.04)]);
    }
    for w in steps(from, to, 4.0).windows(2) {
        let mid = (w[0] + w[1]) * 0.5;
        let n = s.inner.len() - 1;
        let step = if n > 8 { 4 } else { 1 };
        let mut k = 0;
        while k < n {
            // The walls end where the arch begins.
            let e = if k == 0 || k == n - 1 { k + 1 } else { (k + step).min(n - 1) };
            let [a, b, c, d] = [s.inner[k], s.inner[e], s.outer[e], s.outer[k]];
            out.hull(mid, [s.point(w[0], a), s.point(w[1], a), s.point(w[1], b), s.point(w[0], b), s.point(w[0], d), s.point(w[1], d), s.point(w[1], c), s.point(w[0], c)]);
            k = e;
        }
    }
    // Lamps down the middle of the ceiling.
    if t.lamps >= 1.0 {
        let lamp = out.glow();
        let y = s.inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
        let n = ((to - from) / t.lamps as f64).floor().max(1.0);
        for k in 0..n as usize {
            let at = from + (to - from) * (k as f64 + 0.5) / n;
            let end = |o: f64, h: f64| s.point((at + o).clamp(from, to), [0.0, y - h]);
            out.beam(at, concrete, end(-0.75, 0.05), end(0.75, 0.05), 0.34, 0.12, true);
            out.beam(at, lamp, end(-0.7, 0.12), end(0.7, 0.12), 0.2, 0.06, true);
        }
    }
    for (at, dir) in [(from, -1.0), (to, 1.0)] {
        portal(&mut out, s, t, face, at, dir);
    }
    out.pieces("road", "hide")
}

/// The walls that hold the hill back on both sides of the road from `from` to `to`.
fn cutting(out: &mut Builder, s: &Site, skin: Skin, from: f64, to: f64) {
    let ts = steps(from, to, 1.0);
    for side in [1.0, -1.0] {
        let tops: Vec<f64> = ts.iter().map(|&t| s.wall(t, side)).collect();
        let foot: Vec<f64> = ts.iter().map(|&t| s.run.floor(s.lay, s.ground, t, side * s.half)).collect();
        let at = |k: usize, o: f64, y: f64| up(s.run.beside(s.lay, ts[k], side * (s.half + o)), y);
        for k in 1..ts.len() {
            let mid = (ts[k - 1] + ts[k]) * 0.5;
            let l = left(s.run.at(s.lay, mid).1);
            let inwards = [-side * l[0], 0.0, -side * l[1]];
            let wall = |o: f64, y0: [f64; 2], y1: [f64; 2]| ([at(k - 1, o, y0[0]), at(k, o, y0[1]), at(k, o, y1[1]), at(k - 1, o, y1[0])], [[ts[k - 1], -y0[0]], [ts[k], -y0[1]], [ts[k], -y1[1]], [ts[k - 1], -y1[0]]]);
            let (t, f) = ([tops[k - 1], tops[k]], [foot[k - 1], foot[k]]);
            let lip = t.map(|y| y - 0.18);
            let (q, uv) = wall(0.0, f, t);
            out.face(mid, skin, &q, &uv, inwards, false);
            // The coping stands out a little over the road, where the wall is high enough.
            let o = [k - 1, k].map(|k| -0.06 * ((tops[k] - foot[k] - KERB - 0.25) / 0.5).clamp(0.0, 1.0));
            if o[0].min(o[1]) < 0.0 {
                let q = [at(k - 1, o[0], lip[0]), at(k, o[1], lip[1]), at(k, o[1], t[1]), at(k - 1, o[0], t[0])];
                out.face(mid, skin, &q, &[[ts[k - 1], -lip[0]], [ts[k], -lip[1]], [ts[k], -t[1]], [ts[k - 1], -t[0]]], inwards, true);
                out.face(mid, skin, &[q[0], q[1], at(k, 0.0, lip[1]), at(k - 1, 0.0, lip[0])], &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], 0.06], [ts[k - 1], 0.06]], [0.0, -1.0, 0.0], true);
            }
            out.face(mid, skin, &[at(k - 1, o[0], t[0]), at(k, o[1], t[1]), at(k, LINING, t[1]), at(k - 1, LINING, t[0])], &[[ts[k - 1], 0.0], [ts[k], 0.0], [ts[k], LINING], [ts[k - 1], LINING]], [0.0, 1.0, 0.0], false);
            let low = |k: usize| s.ground.height(s.run.beside(s.lay, ts[k], side * (s.half + LINING))).min(tops[k]) - 0.3;
            let (q, uv) = wall(LINING, [low(k - 1), low(k)], t);
            out.face(mid, skin, &q, &uv, v_mul(inwards, -1.0), false);
        }
        // Where the wall begins.
        for (k, dir) in [(0, -1.0), (ts.len() - 1, 1.0)] {
            if ts[k] < 0.01 || ts[k] > s.run.length - 0.01 {
                let y = foot[k] - 0.5;
                let h = v_mul(s.heading(ts[k]), dir);
                out.face(ts[k], skin, &[at(k, 0.0, y), at(k, LINING, y), at(k, LINING, tops[k]), at(k, 0.0, tops[k])], &[[0.0, -y], [LINING, -y], [LINING, -tops[k]], [0.0, -tops[k]]], h, false);
            }
        }
        for a in (0..ts.len() - 1).step_by(2) {
            let b = (a + 2).min(ts.len() - 1);
            if tops[a].max(tops[b]) > foot[a].max(foot[b]) + KERB + 0.1 {
                let y = foot[a].min(foot[b]) - 0.5;
                out.hull((ts[a] + ts[b]) * 0.5, [at(a, 0.0, y), at(b, 0.0, y), at(b, LINING, y), at(a, LINING, y), at(a, 0.0, tops[a]), at(b, 0.0, tops[b]), at(b, LINING, tops[b]), at(a, LINING, tops[a])]);
            }
        }
    }
}

/// The wall the tunnel opens in. `dir` is the way out along it.
fn portal(out: &mut Builder, s: &Site, t: &Tunnel, skin: Skin, at: f64, dir: f64) {
    let wide = s.half + LINING;
    let top = s.top();
    // At the end of a cutting the wall is as high as the ground behind it, and leans with it.
    let dug = at > 0.01 && at < s.run.length - 0.01;
    let behind = |d: f64| s.ground.height(s.run.beside(s.lay, at - dir * PORTAL, d)) - s.run.level(at);
    let (l, r) = (behind(wide), behind(-wide));
    let line = |d: f64| r + (l - r) * (d + wide) / (2.0 * wide);
    let over = (-4..=4).map(|i| wide * i as f64 * 0.25).map(|d| behind(d) - line(d)).fold(0.0, f64::max) + 0.35;
    let (l, r) = ((l + over).max(top + 0.5), (r + over).max(top + 0.5));
    let line = |d: f64| r + (l - r) * (d + wide) / (2.0 * wide);
    let foot = (s.low(at).min(s.low(at - dir * PORTAL)) - s.run.level(at) - 1.0).min(-0.8);
    // The outline over the opening, from its left foot to its right one.
    let outline: Vec<P> = match t.portal.as_str() {
        kind if dug => {
            // Between the walls of a cutting there is nothing but wall round the opening.
            let steps: &[(f64, f64)] = match kind {
                "frame" => &[(0.0, 0.0)],
                "stepped" => &[(1.8, 0.0), (0.2, 0.0), (0.2, 0.6), (-wide * 0.45, 0.6), (-wide * 0.45, 1.2)],
                _ => &[(1.8, 0.0)],
            };
            let side = |k: f64| steps.iter().map(move |(o, y)| [k * (wide + o), line(k * (wide + o)) + y]);
            let mut o = vec![[wide + steps[0].0, foot]];
            o.extend(side(1.0));
            o.extend(side(-1.0).collect::<Vec<_>>().into_iter().rev());
            o.push([-wide - steps[0].0, foot]);
            o
        }
        "frame" => {
            let mut o = grown(&s.inner, LINING + 0.25);
            let n = o.len();
            o[0][1] = foot;
            o[n - 1][1] = foot;
            o
        }
        "stepped" => {
            let (w, h) = (wide + 2.6, top + 0.7);
            let side = [[w, foot], [w, h * 0.42], [w - 1.3, h * 0.42], [w - 1.3, h * 0.74], [w - 2.6, h * 0.74], [w - 2.6, h]];
            side.into_iter().chain(side.into_iter().rev().map(|p| [-p[0], p[1]])).collect()
        }
        _ => {
            let (w, h) = (wide + 1.8, top + 0.8);
            vec![[w, foot], [w, h], [-w, h], [-w, foot]]
        }
    };
    let h = s.heading(at);
    let outwards = v_mul(h, dir);
    let place = |q: P, depth: f64| v_sub(s.point(at, q), v_mul(outwards, depth));
    // The wall with its opening: the outline, and back along the inside.
    let mut poly = outline.clone();
    let n = s.inner.len();
    poly.push([s.inner[n - 1][0], foot]);
    poly.extend(s.inner[1..n - 1].iter().rev());
    poly.push([s.inner[0][0], foot]);
    let area: f64 = (0..poly.len()).map(|k| cross(poly[k], poly[(k + 1) % poly.len()])).sum();
    if area < 0.0 {
        poly.reverse();
    }
    for tri in super::triangulate(&poly) {
        let q = tri.map(|i| poly[i as usize]);
        let uv = q.map(|p| [p[0], -p[1]]);
        out.face(at, skin, &q.map(|p| place(p, 0.0)), &uv, outwards, false);
        out.face(at, skin, &q.map(|p| place(p, PORTAL)), &uv, v_mul(outwards, -1.0), false);
    }
    // Its top and sides, with a coping standing out a little over a wall.
    for w in outline.windows(2) {
        let q = [place(w[0], 0.0), place(w[1], 0.0), place(w[1], PORTAL), place(w[0], PORTAL)];
        let long = super::len(sub(w[1], w[0]));
        let n = [w[1][1] - w[0][1], w[0][0] - w[1][0]];
        let l = left(s.run.at(s.lay, at).1);
        out.face(at, skin, &q, &[[0.0, 0.0], [long, 0.0], [long, PORTAL], [0.0, PORTAL]], [l[0] * n[0], n[1], l[1] * n[0]], false);
        if (dug || t.portal != "frame") && (w[0][0] - w[1][0]).abs() > 0.5 {
            let out_by = 0.1 * (w[0][0] - w[1][0]).signum();
            let (a, b) = ([w[0][0] + out_by, w[0][1]], [w[1][0] - out_by, w[1][1]]);
            let c = |p: P, depth: f64, o: f64| place([p[0], p[1] + o], depth);
            let (f, r) = (-0.12, PORTAL + 0.1);
            let c = [c(a, f, -0.02), c(b, f, -0.02), c(b, r, -0.02), c(a, r, -0.02), c(a, f, 0.2), c(b, f, 0.2), c(b, r, 0.2), c(a, r, 0.2)];
            out.solid(at, skin, &c, 0, false);
        }
    }
    // A ring round the opening, standing out of the wall.
    let (inner, ring) = (&s.inner, grown(&s.inner, 0.45));
    let mut v = 0.0;
    for k in 1..inner.len() {
        let long = super::len(sub(ring[k], ring[k - 1]));
        let low = |p: P| [p[0], if p[1] < 0.0 { foot } else { p[1] }];
        let (a, b, c, d) = (low(inner[k - 1]), low(inner[k]), low(ring[k]), low(ring[k - 1]));
        let uv = [[v, 0.0], [v + long, 0.0], [v + long, 0.45], [v, 0.45]];
        out.face(at, skin, &[place(a, -0.1), place(b, -0.1), place(c, -0.1), place(d, -0.1)], &uv, outwards, true);
        let centre = s.point(at, [0.0, 1.0]);
        let m = v_mul(v_add(place(c, 0.0), place(d, 0.0)), 0.5);
        out.face(at, skin, &[place(d, -0.1), place(c, -0.1), place(c, 0.02), place(d, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, 0.12], [v, 0.12]], v_sub(m, centre), true);
        out.face(at, skin, &[place(a, -0.1), place(b, -0.1), place(b, 0.02), place(a, 0.02)], &[[v, 0.0], [v + long, 0.0], [v + long, 0.12], [v, 0.12]], v_sub(centre, m), true);
        v += long;
    }
    // Solid beside the opening and over it.
    let w = outline.iter().map(|p| p[0]).fold(0.0, f64::max);
    let high = outline.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    let side_high = if t.portal == "stepped" { high * 0.74 } else { high };
    let block = |d0: f64, d1: f64, y0: f64, y1: f64| {
        let c = |d: f64, depth: f64, y: f64| place([d, y], depth);
        [c(d0, 0.0, y0), c(d1, 0.0, y0), c(d1, PORTAL, y0), c(d0, PORTAL, y0), c(d0, 0.0, y1), c(d1, 0.0, y1), c(d1, PORTAL, y1), c(d0, PORTAL, y1)]
    };
    out.hull(at, block(s.half, w, foot, side_high));
    out.hull(at, block(-w, -s.half, foot, side_high));
    let clear = s.inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max);
    out.hull(at, block(-s.half, s.half, clear, high.max(clear + 0.1)));
}

/// The ground of the cells taken out, all but what runs through the tube: one model for each
/// group of cells that touch.
fn around(textures: Option<&Textures>, map_id: &str, s: &Site) -> Vec<Piece> {
    let cells: Holes = s.cells().into_iter().collect();
    let cell = s.ground.cell();
    let mut out = Vec::new();
    for group in crate::holes::groups(&cells) {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for c in &group {
            for k in 0..2 {
                lo[k] = lo[k].min(c[k] as f64 * cell);
                hi[k] = hi[k].max((c[k] + 1) as f64 * cell);
            }
        }
        let size = [hi[0] - lo[0], hi[1] - lo[1]];
        let mut b = Builder::new(map_id, 1.0, "dirt");
        let (texture, image) = s.ground.picture(textures, map_id, lo, size);
        let material = format!("{}\\{}\\s_ground.rvmat", map_id.to_ascii_lowercase(), super::MODEL_FOLDER);
        let skin = b.add_skin(&texture, &material, 1.0, Some(super::structure::ground_material()));
        for c in &group {
            let (x, z) = (c[0] as f64 * cell, c[1] as f64 * cell);
            // The two triangles of the cell, as the game has them.
            for tri in [[[x, z], [x + cell, z], [x, z + cell]], [[x + cell, z + cell], [x, z + cell], [x + cell, z]]] {
                let lift = |p: P| up(p, s.ground.height(p) - under_road(s, p));
                let mut solid = Vec::new();
                cut(s, tri, true, &mut solid, &mut |poly: &[P]| {
                    let uv = |p: P| [(p[0] - lo[0]) / size[0], (hi[1] - p[1]) / size[1]];
                    // A few millimetres over one another, so no crack opens where big pieces meet
                    // small ones.
                    let mid = mul(poly.iter().fold([0.0; 2], |s, p| add(s, *p)), 1.0 / poly.len() as f64);
                    let poly: Vec<P> = poly.iter().map(|p| add(*p, mul(super::unit(sub(*p, mid)), 0.006))).collect();
                    for k in 1..poly.len() - 1 {
                        let t = [poly[0], poly[k], poly[k + 1]];
                        b.face(0.5, skin, &t.map(lift), &t.map(uv), [0.0, 1.0, 0.0], false);
                        let q = [t[0], t[1], t[2], t[2]].map(lift);
                        b.walk(0.5, "dirt_ext", q);
                    }
                });
                for t in solid {
                    b.wedge(0.5, t.map(|p| v_sub(lift(p), [0.0, 0.3, 0.0])), t.map(lift));
                }
            }
        }
        for mut p in b.pieces("", "hide") {
            if let Some(i) = &image {
                p.textures.push((texture.clone(), i.clone()));
            }
            out.push(p);
        }
    }
    out
}

/// The ground put back lies a little lower where a road comes to the tunnel over it.
fn under_road(s: &Site, p: P) -> f64 {
    let [t, d] = s.locate(p);
    let out = t.min(s.run.length - t);
    // What is left of it on the first steps of the tunnel's own road goes down under that.
    if out > 0.0 && out < 0.4 && d.abs() < s.half + LINING * 0.5 && s.ground.height(p) - s.run.level(t) - s.floor(t, d) < 0.3 {
        return 0.002 + out;
    }
    if out > 0.1 || out < -60.0 {
        return 0.0;
    }
    // Only under the paving itself, which hides the step down.
    let road = s.run.parts.iter().map(|p| s.lay.edges[p.shape].half).fold(f64::MAX, f64::min);
    (0.002 - out * 0.006).clamp(0.002, 0.005) * ((road * 0.7 - d.abs()) / 0.5).clamp(0.0, 1.0)
}

/// Hands the parts of triangle `tri` that are outside the tube to `keep`, in triangles as big
/// as they can be and, along the walls, small pieces cut on the line. The bigger ones, up to
/// inside the walls, go to `solid` too when it is `open` to them: the game minds many parts.
fn cut(s: &Site, tri: [P; 3], mut open: bool, solid: &mut Vec<[P; 3]>, keep: &mut dyn FnMut(&[P])) {
    let centre = mul(add(add(tri[0], tri[1]), tri[2]), 1.0 / 3.0);
    let reach = tri.iter().map(|p| super::len(sub(*p, centre))).fold(0.0, f64::max);
    // How fast the ground can come to the wall, with how steep it is here.
    let h = tri.map(|p| s.ground.height(p));
    let run = super::len(sub(tri[1], tri[0])).min(super::len(sub(tri[2], tri[1]))).min(super::len(sub(tri[0], tri[2])));
    let steep = (h[0].max(h[1]).max(h[2]) - h[0].min(h[1]).min(h[2])) / run.max(1e-9);
    let f = s.inside(centre);
    if f.abs() > reach * (1.3 + steep) {
        if f < 0.0 {
            keep(&tri);
            if open {
                solid.push(tri);
            }
        }
        return;
    }
    if open && reach < 1.2 {
        open = false;
        if f < 0.0 && tri.iter().all(|p| s.inside(*p) < LINING * 0.4) {
            solid.push(tri);
        }
    }
    if reach > 0.22 {
        let m = [[0, 1], [1, 2], [2, 0]].map(|[a, b]| mul(add(tri[a], tri[b]), 0.5));
        for t in [[tri[0], m[0], m[2]], [m[0], tri[1], m[1]], [m[2], m[1], tri[2]], [m[0], m[1], m[2]]] {
            cut(s, t, open, solid, keep);
        }
        return;
    }
    let v = tri.map(|p| s.inside(p));
    let mut poly = Vec::with_capacity(4);
    for k in 0..3 {
        let (a, b) = (k, (k + 1) % 3);
        if v[a] <= 0.0 {
            poly.push(tri[a]);
        }
        if (v[a] <= 0.0) != (v[b] <= 0.0) {
            poly.push(add(tri[a], mul(sub(tri[b], tri[a]), v[a] / (v[a] - v[b]))));
        }
    }
    if poly.len() >= 3 {
        keep(&poly);
    }
}

/// The surface of the ground in a picture: each surface's own texture, tinted by the satellite
/// image as the game tints it close up.
pub(super) fn paint(textures: &Textures, look: &super::structure::Look, lo: P, size: P) -> junction::Image {
    let side = |m: f64| ((m / 0.02) as u32).next_power_of_two().clamp(64, 1024);
    let (w, h) = (side(size[0]), side(size[1]));
    let layers: Vec<_> = look.layers.iter().enumerate().map(|(k, t)| if look.ids.contains(&(k as u8)) { textures.surface(t, look.tile / size[0] * w as f64) } else { None }).collect();
    junction::paint(w, h, |x, y| {
        let p = [lo[0] + (x as f64 + 0.5) / w as f64 * size[0], lo[1] + (1.0 - (y as f64 + 0.5) / h as f64) * size[1]];
        let (mut c, mut whole) = ([0.0f64; 3], 0.0);
        for (id, sat, share) in look.at(p) {
            let own = layers.get(id as usize).and_then(|l| l.as_ref());
            let colour = match (own, sat) {
                (Some((t, mean)), sat) => {
                    // Surfaces run east and south over the ground.
                    let raw = t.texel(p[0] / look.tile, -p[1] / look.tile);
                    let tinted = |k: usize| sat.map_or(raw[k], |s| s[k] * (raw[k] / mean[k].max(0.05)).clamp(0.4, 1.6));
                    [0, 1, 2].map(|k| raw[k] * 0.55 + tinted(k) * 0.45)
                }
                (None, Some(sat)) => sat,
                (None, None) => continue,
            };
            for k in 0..3 {
                c[k] += colour[k] * share;
            }
            whole += share;
        }
        let c = c.map(|v| (v / whole.max(1e-6) * 255.0).clamp(0.0, 255.0) as u8);
        [c[0], c[1], c[2], 255]
    })
}

#[cfg(test)]
mod tests {
    use super::super::{layout, pieces as all, styles};
    use super::*;
    use crate::terrain::Heightmap;

    /// A road through a ridge 20 m high.
    fn ridge(t: Tunnel) -> (RoadNet, Heightmap) {
        let mut h = Heightmap::new(64, 64, 4.0, 50.0);
        for j in 0..64 {
            for i in 0..64 {
                let d = (i as f32 * 4.0 - 128.0).abs();
                h.set(i, j, 50.0 + ((60.0 - d) * 0.8).clamp(0.0, 20.0));
            }
        }
        let mut n = RoadNet::default();
        let a = n.add_node([66.0, 100.0]);
        let e = n.add_node([190.0, 101.0]);
        let id = n.connect(a, e, "asf2").unwrap();
        n.edges.iter_mut().find(|e| e.id == id).unwrap().tunnel = Some(t);
        (n, h)
    }

    #[test]
    fn profiles_are_convex_and_as_high_as_asked() {
        for k in KINDS {
            for (half, height) in [(4.5, 5.5), (3.0, 8.0), (7.0, 4.5)] {
                let p = profile(k.id, half, height);
                assert!((p.iter().map(|q| q[1]).fold(f64::MIN, f64::max) - height).abs() < 1e-9, "{}", k.id);
                for w in p.windows(3) {
                    assert!(cross(sub(w[1], w[0]), sub(w[2], w[1])) > -1e-9, "{} {w:?}", k.id);
                }
                let o = grown(&p, 0.4);
                assert!(o.iter().all(|q| q[1].is_finite()) && o.iter().map(|q| q[1]).fold(f64::MIN, f64::max) > height + 0.35);
            }
        }
    }

    #[test]
    fn the_ground_is_taken_out_where_it_runs_through_the_tube_and_put_back_round_it() {
        for k in KINDS {
            let (n, h) = ridge(Tunnel::new(k.id));
            let st = styles(None, &n);
            let lay = layout(&n, &st);
            let g = Ground::around(&n, &lay, &h);
            let cells = holes(&n, &lay, &g);
            assert!(!cells.is_empty() && cells.len() < 60, "{}", cells.len());
            // At both ends and not in the middle, where the tunnel is deep.
            assert!(cells.iter().all(|c| c[0] < 24 || c[0] > 40), "{cells:?}");
            let run = &tunnels(&n, &lay, &g)[0];
            let t = n.edges[0].tunnel.clone().unwrap();
            let site = Site::new(run, &lay, &g, &t);
            let models = around(None, "m", &site);
            assert_eq!(models.len(), 2);
            // Every bit of the cells is either in the tube or covered by the ground put back.
            let mut tris = Vec::new();
            for p in &models {
                let l = &p.model.lods[0];
                for f in &l.faces {
                    let q: Vec<P> = f.vertices[..f.count as usize].iter().map(|v| l.points[v.point as usize].0).map(|q| [(q[0] + p.origin[0]) as f64, (q[2] + p.origin[1]) as f64]).collect();
                    // Slivers on the line cover nothing.
                    if cross(sub(q[1], q[0]), sub(q[2], q[0])).abs() > 1e-3 {
                        tris.push([q[0], q[1], q[2]]);
                    }
                }
            }
            let covered = |p: P| {
                tris.iter().any(|t| {
                    let s = [0, 1, 2].map(|k| cross(sub(t[(k + 1) % 3], t[k]), sub(p, t[k])));
                    s.iter().all(|v| *v > -1e-3) || s.iter().all(|v| *v < 1e-3)
                })
            };
            for c in &cells {
                for a in 0..7 {
                    for b in 0..7 {
                        let p = [(c[0] as f64 + (a as f64 + 0.37) / 7.0) * 4.0, (c[1] as f64 + (b as f64 + 0.41) / 7.0) * 4.0];
                        let f = site.inside(p);
                        if f.abs() > 0.12 {
                            assert_eq!(covered(p), f < 0.0, "{} {p:?} {f}", k.id);
                        }
                    }
                }
            }
            let list = all(&n, &st, None, &g, "m");
            assert!(list.iter().filter(|p| p.height.is_some()).all(|p| p.underground));
        }
    }

    #[test]
    fn tunnels_are_kept_by_the_project_and_unknown_kinds_still_open() {
        let (n, _) = ridge(Tunnel { dip: 2.0, ..Tunnel::new("box") });
        let json = serde_json::to_string(&n).unwrap();
        assert_eq!(serde_json::from_str::<RoadNet>(&json).unwrap(), n);
        let newer = json.replace("\"box\"", "\"of the future\"");
        let read: RoadNet = serde_json::from_str(&newer).unwrap();
        assert_eq!(kind(&read.edges[0].tunnel.as_ref().unwrap().kind).id, "vault");
    }
}
