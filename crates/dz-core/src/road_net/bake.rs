//! Textures of junctions, painted from the textures of the roads that meet there.
//!
//! The game's crossroads (`kr_*`) come with textures drawn for them. A generated junction gets
//! its own, painted in map metres, for each of the three maps a road material uses (all the
//! game's road materials are `NormalMapSpecularMap`: the colour texture of the faces, Stage1
//! `_nohq` normal map, Stage2 `_sm` specular map). The maps of the roads are read along each
//! road, so all three keep their scale and lie the way the road does; normals are turned from
//! the road's texture axes to the junction's. A road material's maps laid once over a whole
//! junction would light parts of it differently from the rest.
//!
//! Layer over layer:
//! 1. the main (widest) road's surface: its texture laid as the main road lies, with the band
//!    beside the centre line mirrored across, so no markings show;
//! 2. where the main road goes on straight across, its own texture between the cuts, so its
//!    centre line runs through;
//! 3. every other road owns the ground on its side beyond the main road's edge line, corners
//!    included, as a side road is paved up to the main one. Two kinds of asphalt meet in a
//!    ragged joint with a thin dark seam; gravel and dirt spill onto the asphalt over a metre
//!    or two. Near its cut a road's own markings and shoulders carry on and fade;
//! 4. along the outer edges of the paved area, the edge of the texture of the road owning it:
//!    shoulders, edge lines and the fade into the terrain follow the rounded corners;
//! 5. the line each road has where it enters (P-12 stop line, P-13 triangles, P-14 blocks),
//!    across its incoming lane: the right half, as traffic keeps right.
//!
//! The textures of the roads repeat along them (v) and span them across (u 0 on the left of
//! the road's line, 1 on the right); the outer tenth or so of each side is transparent.

use super::{add, dot, left, len, mul, sub, JunctionArm, JunctionShape, Marking, RoadStyle, P};
use crate::noise::Perlin;
use rayon::prelude::*;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A painted map: square, RGBA, rows from north to south.
#[derive(Debug)]
pub struct Image {
    pub size: u32,
    pub rgba: Vec<u8>,
}

/// Where a junction's maps lie on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub west: f64,
    pub north: f64,
    /// Side of the square in metres.
    pub side: f64,
}

impl Frame {
    /// The texture coordinates of a point on the map.
    pub fn uv(&self, p: P) -> [f32; 2] {
        [((p[0] - self.west) / self.side) as f32, ((self.north - p[1]) / self.side) as f32]
    }
}

/// The painted maps of a junction, and the material of its main road to copy.
#[derive(Debug)]
pub struct Baked {
    pub color: Arc<Image>,
    /// Missing when the main road's material has no normal (specular) map.
    pub nohq: Option<Arc<Image>>,
    pub sm: Option<Arc<Image>>,
    pub frame: Frame,
    /// The main road's material as text, when it is one.
    pub material: Option<String>,
}

/// A road texture and its smaller copies, each half the last.
struct Tex {
    levels: Vec<Level>,
}

struct Level {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Tex {
    fn new(w: usize, h: usize, rgba: Vec<u8>) -> Tex {
        let mut levels = vec![Level { w, h, rgba }];
        while let Some(l) = levels.last().filter(|l| l.w > 1 && l.h > 1) {
            let (w, h) = (l.w / 2, l.h / 2);
            let mut rgba = vec![0u8; w * h * 4];
            for y in 0..h {
                for x in 0..w {
                    for k in 0..4 {
                        let at = |dx: usize, dy: usize| l.rgba[((y * 2 + dy) * l.w + x * 2 + dx) * 4 + k] as u32;
                        rgba[(y * w + x) * 4 + k] = ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
                    }
                }
            }
            levels.push(Level { w, h, rgba });
        }
        Tex { levels }
    }

    /// The level whose pixels are as big as `metres` on the ground, with the texture spanning
    /// `width` metres across and `period` along: a fraction between two levels.
    fn lod(&self, metres: f64, width: f64, period: f64) -> f64 {
        let l = &self.levels[0];
        let texel = (width / l.w as f64).min(period / l.h as f64);
        (metres / texel).log2().clamp(0.0, (self.levels.len() - 1) as f64)
    }

    /// Between two levels, as the card filters a texture seen from afar.
    fn sample(&self, u: f64, v: f64, lod: f64) -> [f32; 4] {
        let k = (lod.floor() as usize).min(self.levels.len() - 1);
        let a = self.levels[k].sample(u, v);
        let f = (lod - k as f64) as f32;
        if f < 1e-3 || k + 1 >= self.levels.len() {
            return a;
        }
        let b = self.levels[k + 1].sample(u, v);
        std::array::from_fn(|i| a[i] + (b[i] - a[i]) * f)
    }
}

impl Level {
    /// Bilinear: u is held within the texture, v repeats.
    fn sample(&self, u: f64, v: f64) -> [f32; 4] {
        let x = (u.clamp(0.0, 1.0) * self.w as f64 - 0.5).clamp(0.0, (self.w - 1) as f64);
        let y = v.rem_euclid(1.0) * self.h as f64 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = ((x - x0) as f32, (y - y0) as f32);
        let (xa, xb) = (x0 as usize, (x0 as usize + 1).min(self.w - 1));
        let (ya, yb) = ((y0 as isize).rem_euclid(self.h as isize) as usize, (y0 as isize + 1).rem_euclid(self.h as isize) as usize);
        let px = |x: usize, y: usize| {
            let i = (y * self.w + x) * 4;
            [self.rgba[i] as f32, self.rgba[i + 1] as f32, self.rgba[i + 2] as f32, self.rgba[i + 3] as f32]
        };
        let (a, b, c, d) = (px(xa, ya), px(xb, ya), px(xa, yb), px(xb, yb));
        std::array::from_fn(|k| (a[k] * (1.0 - fx) + b[k] * fx) * (1.0 - fy) + (c[k] * (1.0 - fx) + d[k] * fx) * fy)
    }
}

/// Metres a texture pixel covers, aimed at; the maps are at most `max_px` on a side.
const TEXEL: f64 = 0.035;
/// The band of a road texture beside its centre line with no markings, as u.
const PLAIN: (f64, f64) = (0.16, 0.42);
/// How far into the road's texture its edge reaches, as u.
const EDGE: f64 = 0.2;
/// Where the asphalt of a road ends at its sides, as u: its edge line is about here.
pub(super) const PAVED: f64 = 0.12;
/// Road paint.
const PAINT: [f32; 3] = [228.0, 228.0, 220.0];
/// A flat normal and a dull specular map, for roads whose material has none.
const FLAT: [f32; 3] = [0.0, 0.0, 1.0];
const DULL: [f32; 4] = [64.0, 64.0, 64.0, 255.0];

/// The maps of one road type, read at the size of the painted pixels.
struct Road {
    color: Arc<Tex>,
    nohq: Option<Arc<Tex>>,
    sm: Option<Arc<Tex>>,
    lod: f64,
    period: f64,
    /// Asphalt or concrete; gravel and dirt are not.
    paved: bool,
}

/// What one painted pixel holds in the three maps. The normal is in the junction's texture
/// axes (x east, y south, z up), -1 to 1.
#[derive(Clone, Copy)]
struct Px {
    c: [f32; 4],
    n: [f32; 3],
    s: [f32; 4],
}

impl Px {
    fn mix(self, o: Px, t: f64) -> Px {
        let t = t.clamp(0.0, 1.0) as f32;
        Px {
            c: std::array::from_fn(|k| self.c[k] + (o.c[k] - self.c[k]) * t),
            n: std::array::from_fn(|k| self.n[k] + (o.n[k] - self.n[k]) * t),
            s: std::array::from_fn(|k| self.s[k] + (o.s[k] - self.s[k]) * t),
        }
    }
}

/// A road's maps at (u, v), with `u_dir` and `v_dir` the ways on the map its u and v grow.
fn take(r: &Road, u: f64, v: f64, u_dir: P, v_dir: P) -> Px {
    let c = r.color.sample(u, v, r.lod);
    let n = r.nohq.as_ref().map_or(FLAT, |t| {
        let s = t.sample(u, v, r.lod);
        let (x, y, z) = (s[0] as f64 / 127.5 - 1.0, s[1] as f64 / 127.5 - 1.0, s[2] / 127.5 - 1.0);
        let w = [u_dir[0] * x + v_dir[0] * y, u_dir[1] * x + v_dir[1] * y];
        // The junction's maps have u east and v south.
        [w[0] as f32, -w[1] as f32, z]
    });
    let s = r.sm.as_ref().map_or(DULL, |t| t.sample(u, v, r.lod));
    Px { c, n, s }
}

/// Paints junction maps, keeping the road maps it reads and what it painted.
pub struct Baker {
    root: PathBuf,
    max_px: u32,
    textures: Mutex<HashMap<String, Option<Arc<Tex>>>>,
    done: Mutex<HashMap<u64, Arc<Baked>>>,
}

impl Baker {
    /// Reads the road maps from the work drive `root`; painted maps at most `max_px` a side.
    pub fn new(root: &Path, max_px: u32) -> Baker {
        Baker { root: root.to_path_buf(), max_px: max_px.max(64), textures: Default::default(), done: Default::default() }
    }

    fn texture(&self, name: &str) -> Option<Arc<Tex>> {
        let name = name.trim();
        if name.is_empty() || name.starts_with('#') {
            return None;
        }
        let key = name.to_ascii_lowercase();
        if let Some(t) = self.textures.lock().unwrap().get(&key) {
            return t.clone();
        }
        let file = self.root.join(name.trim_start_matches(['\\', '/'])).with_extension("paa");
        let t = std::fs::read(file).ok().and_then(|b| forest_core::paa::decode(&b, 4096).ok()).filter(|t| t.width > 1 && t.height > 1).map(|t| Arc::new(Tex::new(t.width as usize, t.height as usize, t.rgba)));
        self.textures.lock().unwrap().insert(key, t.clone());
        t
    }

    /// The maps of a road type: its colour texture and the normal and specular maps of its
    /// material.
    fn road(&self, style: &RoadStyle, family: &str, width: f64, metres: f64) -> Option<Road> {
        let color = self.texture(&style.texture)?;
        let material = forest_core::rvmat::load(&self.root, &style.material);
        let stage = |k: usize| material.as_ref().and_then(|m| m.stages.get(k)).and_then(|s| self.texture(&s.texture));
        let period = style.period as f64;
        let lod = color.lod(metres, width, period);
        let base = dayz_road_tool::roads::base_family(family);
        let paved = base.starts_with("asf") || base.starts_with("city");
        Some(Road { color, nohq: stage(1), sm: stage(2), lod, period, paved })
    }

    /// The painted maps of a junction; `None` when the road textures cannot be read.
    pub fn junction(&self, j: &JunctionShape, styles: &HashMap<String, RoadStyle>) -> Option<Arc<Baked>> {
        let key = self.key(j, styles);
        if let Some(found) = self.done.lock().unwrap().get(&key) {
            return Some(found.clone());
        }
        let made = Arc::new(self.paint(j, styles)?);
        let mut done = self.done.lock().unwrap();
        // Dragging a node paints anew every frame; keep the latest few hundred.
        if done.len() > 256 {
            done.clear();
        }
        done.insert(key, made.clone());
        Some(made)
    }

    fn key(&self, j: &JunctionShape, styles: &HashMap<String, RoadStyle>) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.max_px.hash(&mut h);
        for p in &j.outline {
            (p[0].to_bits(), p[1].to_bits()).hash(&mut h);
        }
        (&j.cuts, j.main, j.through, j.node).hash(&mut h);
        for a in &j.arms {
            for v in [a.center[0], a.center[1], a.out[0], a.out[1], a.u_axis[0], a.u_axis[1], a.width, a.v_cut, a.v_per_out] {
                v.to_bits().hash(&mut h);
            }
            (&a.family, a.marking as u8).hash(&mut h);
            if let Some(s) = styles.get(&a.family) {
                (&s.texture, &s.material, s.period.to_bits()).hash(&mut h);
            }
        }
        h.finish()
    }

    fn paint(&self, j: &JunctionShape, styles: &HashMap<String, RoadStyle>) -> Option<Baked> {
        let main = j.arms.get(j.main)?;
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in &j.outline {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k] as f64);
                hi[k] = hi[k].max(p[k] as f64);
            }
        }
        let pad = 1.0;
        let side = (hi[0] - lo[0]).max(hi[1] - lo[1]) + 2.0 * pad;
        let n = ((side / TEXEL).ceil() as u32).next_power_of_two().clamp(64, self.max_px) as usize;
        let frame = Frame { west: lo[0] - pad, north: hi[1] + pad, side };
        let metres = side / n as f64;
        let roads: Vec<Option<Road>> = j.arms.iter().map(|a| self.road(styles.get(&a.family)?, &a.family, a.width, metres)).collect();
        let dom = roads[j.main].as_ref()?;
        // The outer edges of the paved area, with the distance along them where each starts.
        // An edge that ends at a cut runs on past it, as the road's own edge does.
        let pts: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        let m = pts.len();
        let mut edges: Vec<Edge> = Vec::new();
        let mut along = 0.0;
        for k in 0..m {
            let (a, b) = (pts[k], pts[(k + 1) % m]);
            let l = len(sub(b, a));
            if !j.cuts.contains(&k) && l > 1e-6 {
                edges.push(Edge { a, b, start: along, open_a: j.cuts.contains(&((k + m - 1) % m)), open_b: j.cuts.contains(&((k + 1) % m)) });
                along += l;
            }
        }
        let cuts: Vec<(P, P)> = j.cuts.iter().map(|&k| (pts[k], pts[(k + 1) % m])).collect();
        let scene = Scene { j, roads: &roads, edges: &edges, cuts: &cuts, outline: &pts, noise: Perlin::new(j.node), center: [j.center[0] as f64, j.center[1] as f64] };
        let mut color = vec![0u8; n * n * 4];
        let mut nohq = vec![0u8; n * n * 4];
        let mut sm = vec![0u8; n * n * 4];
        color.par_chunks_mut(n * 4).zip(nohq.par_chunks_mut(n * 4)).zip(sm.par_chunks_mut(n * 4)).enumerate().for_each(|(y, ((c_row, n_row), s_row))| {
            for x in 0..n {
                let p = [frame.west + (x as f64 + 0.5) * side / n as f64, frame.north - (y as f64 + 0.5) * side / n as f64];
                let px = scene.pixel(p);
                let byte = |v: f32| v.round().clamp(0.0, 255.0) as u8;
                let norm = (px.n[0] * px.n[0] + px.n[1] * px.n[1] + px.n[2] * px.n[2]).sqrt().max(1e-6);
                for k in 0..4 {
                    c_row[x * 4 + k] = byte(px.c[k]);
                    s_row[x * 4 + k] = byte(px.s[k]);
                    n_row[x * 4 + k] = if k == 3 { 255 } else { byte((px.n[k] / norm * 0.5 + 0.5) * 255.0) };
                }
            }
        });
        let size = n as u32;
        let material = styles.get(&main.family).and_then(|s| std::fs::read_to_string(self.root.join(s.material.trim_start_matches(['\\', '/']))).ok()).filter(|t| t.contains("Stage1"));
        Some(Baked {
            color: Arc::new(Image { size, rgba: color }),
            nohq: dom.nohq.as_ref().map(|_| Arc::new(Image { size, rgba: nohq })),
            sm: dom.sm.as_ref().map(|_| Arc::new(Image { size, rgba: sm })),
            frame,
            material,
        })
    }
}

/// A stretch of the outer edge of a junction.
struct Edge {
    a: P,
    b: P,
    /// Distance along the outline where it starts.
    start: f64,
    /// It goes on past `a` (or `b`) into a road: its edge runs on a little way there, so the
    /// shoulder does not round off at the cut.
    open_a: bool,
    open_b: bool,
}

/// How far a road's edge is carried on past its cut, m.
const EDGE_RUN_ON: f64 = 1.5;

/// The distance from `p` to the stretch `a`-`b`, the point of it nearest, and how far along.
fn to_segment(p: P, a: P, b: P, before: f64, after: f64) -> (f64, f64) {
    let ab = sub(b, a);
    let l = len(ab).max(1e-9);
    let t = (dot(sub(p, a), ab) / l).clamp(-before, l + after);
    let q = [a[0] + ab[0] * t / l, a[1] + ab[1] * t / l];
    (len(sub(p, q)), t)
}

/// Whether `p` is inside the outline, counting crossings.
fn inside(p: P, poly: &[P]) -> bool {
    let mut odd = false;
    for k in 0..poly.len() {
        let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            odd = !odd;
        }
    }
    odd
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// `u` mirrored back and forth into the plain band of the texture, so asphalt goes on with
/// no markings and no seam where the band itself is used; and whether it runs backwards.
fn fold(u: f64) -> (f64, f64) {
    let (lo, hi) = PLAIN;
    // The right half mirrors the left: roads are drawn alike on both sides.
    let (u, mut sign) = if u > 0.5 { (1.0 - u, -1.0) } else { (u, 1.0) };
    let w = hi - lo;
    let t = (u - lo).rem_euclid(2.0 * w);
    let f = if t > w {
        sign = -sign;
        2.0 * w - t
    } else {
        t
    };
    (lo + f, sign)
}

/// The way on the map a road's texture v grows.
fn v_dir(a: &JunctionArm) -> P {
    mul(a.out, a.v_per_out.signum())
}

/// Everything a pixel is painted from.
struct Scene<'a> {
    j: &'a JunctionShape,
    roads: &'a [Option<Road>],
    edges: &'a [Edge],
    /// The cuts across the roads, where their own models begin.
    cuts: &'a [(P, P)],
    outline: &'a [P],
    noise: Perlin,
    center: P,
}

impl Scene<'_> {
    /// The road other than the main one whose ground `p` is, and how much: 0 to 1 across the
    /// joint where it meets the main road's ground. Each other road has the ground in its
    /// direction from the middle; the main road keeps a band as wide as its asphalt, across the
    /// whole junction when it goes on straight across, else out from the middle only.
    fn owner(&self, p: P, wobble: f64) -> Option<(usize, f64)> {
        let j = self.j;
        let main = &j.arms[j.main];
        let dom = self.roads[j.main].as_ref()?;
        let to_p = sub(p, self.center);
        let dist = len(to_p).max(1e-6);
        let edge_line = main.width * (0.5 - PAVED);
        let along_main = dot(to_p, main.out);
        let across = dot(to_p, left(main.out)).abs();
        // Metres from the main road's band.
        let outside = if j.through.is_some() || along_main >= 0.0 { across - edge_line } else { dist - edge_line };
        let k = (0..j.arms.len())
            .filter(|&k| k != j.main && Some(k) != j.through && self.roads[k].is_some())
            .max_by(|&a, &b| dot(to_p, j.arms[a].out).total_cmp(&dot(to_p, j.arms[b].out)))?;
        let a = &j.arms[k];
        if dot(to_p, a.out) / dist < -0.2 {
            return None;
        }
        let road = self.roads[k].as_ref()?;
        // Gravel and dirt thin out onto asphalt before the main road's edge, not over it.
        let spill = !road.paved && dom.paved;
        let (soft, rag, reach) = if spill { (1.3, 0.6, -1.6) } else { (0.08, 0.3, 0.0) };
        let own = smoothstep(-soft, soft, outside + wobble * rag + reach);
        (own > 0.0).then_some((k, own))
    }

    /// Asphalt of the main road's type with no markings, its texture lying the way of the road
    /// of that type the point is towards, and handed over from road to road softly.
    fn plain_surface(&self, p: P) -> Px {
        let j = self.j;
        let main = &j.arms[j.main];
        let dom = self.roads[j.main].as_ref().unwrap();
        let to_p = sub(p, self.center);
        let d = len(to_p);
        let dir = if d > 1e-3 { mul(to_p, 1.0 / d) } else { [0.0, 0.0] };
        // Sharper with distance from the middle, where the roads are told apart.
        let sharp = 10.0 * smoothstep(0.0, main.width * 0.5, d);
        let arms: Vec<(&JunctionArm, f64)> = j.arms.iter().filter(|a| a.family == main.family).map(|a| (a, dot(dir, a.out))).collect();
        let top = arms.iter().map(|a| a.1).fold(f64::MIN, f64::max);
        let mut sum = Px { c: [0.0; 4], n: [0.0; 3], s: [0.0; 4] };
        let mut total = 0.0;
        for (a, f) in arms {
            let w = ((f - top) * sharp).exp();
            if w < 0.02 {
                continue;
            }
            let rel = sub(p, a.center);
            let (u, flip) = fold(0.5 + dot(rel, a.u_axis) / a.width);
            let px = take(dom, u, a.v_cut + a.v_per_out * dot(rel, a.out), mul(a.u_axis, flip), v_dir(a));
            let w32 = w as f32;
            for k in 0..4 {
                sum.c[k] += px.c[k] * w32;
                sum.s[k] += px.s[k] * w32;
            }
            for k in 0..3 {
                sum.n[k] += px.n[k] * w32;
            }
            total += w;
        }
        let t = (1.0 / total.max(1e-9)) as f32;
        let mut px = Px { c: sum.c.map(|v| v * t), n: sum.n.map(|v| v * t), s: sum.s.map(|v| v * t) };
        px.c[3] = 255.0;
        px
    }

    /// The main road's own texture between its cut and the cut of the road it goes on as, laid
    /// from each end and handed over in the middle, so it meets both where they bend.
    fn main_surface(&self, p: P) -> Px {
        let j = self.j;
        let dom = self.roads[j.main].as_ref().unwrap();
        let at = |a: &JunctionArm| {
            let rel = sub(p, a.center);
            let u = 0.5 + dot(rel, a.u_axis) / a.width;
            let v = a.v_cut + a.v_per_out * dot(rel, a.out);
            let mut px = take(dom, u, v, a.u_axis, v_dir(a));
            px.c[3] = 255.0;
            px
        };
        let main = &j.arms[j.main];
        match j.through {
            Some(t) => {
                let other = &j.arms[t];
                let span = sub(other.center, main.center);
                let k = (dot(sub(p, main.center), span) / dot(span, span).max(1e-6)).clamp(0.0, 1.0);
                let w = smoothstep(0.35, 0.65, k);
                if w <= 0.0 {
                    at(main)
                } else if w >= 1.0 {
                    at(other)
                } else {
                    at(main).mix(at(other), w)
                }
            }
            None => at(main),
        }
    }

    fn pixel(&self, p: P) -> Px {
        let j = self.j;
        let main = &j.arms[j.main];
        let dom = self.roads[j.main].as_ref().unwrap();
        // 1 and 2: the main road's surface, and its own markings straight through.
        let mut px = self.plain_surface(p);
        if let Some(t) = j.through {
            let (lo, _) = PLAIN;
            let u_of = |a: &JunctionArm| 0.5 + dot(sub(p, a.center), a.u_axis) / a.width;
            // In the band of the main road's markings, from both ends' point of view.
            let band = |u: f64| smoothstep(lo, lo + 0.03, u) * (1.0 - smoothstep(1.0 - lo - 0.03, 1.0 - lo, u));
            let k = band(u_of(main)).min(band(u_of(&j.arms[t])));
            if k > 0.0 {
                px = px.mix(self.main_surface(p), k);
            }
        }
        // 3: the ground of the other roads, met in a joint. Roads of the main road's type go
        // on as its own asphalt.
        let wobble = self.noise.fbm(p[0] as f32 * 0.6, p[1] as f32 * 0.6, 3, 0.5, 2.0) as f64;
        let owner = self.owner(p, wobble).filter(|(k, _)| j.arms[*k].family != main.family);
        if let Some((k, own)) = owner {
            let a = &j.arms[k];
            let road = self.roads[k].as_ref().unwrap();
            let rel = sub(p, a.center);
            let (uf, flip) = fold(0.5 + dot(rel, a.u_axis) / a.width);
            let mut ground = take(road, uf, a.v_cut + a.v_per_out * dot(rel, a.out), mul(a.u_axis, flip), v_dir(a));
            ground.c[3] = 255.0;
            px = px.mix(ground, own);
            // A thin dark seam where two kinds of asphalt meet.
            if road.paved && dom.paved {
                let seam = (4.0 * own * (1.0 - own)) as f32;
                for c in &mut px.c[..3] {
                    *c *= 1.0 - 0.28 * seam;
                }
            }
        }
        // 4: the edges of the paved area, as the edges of the road owning the ground there.
        let mut best = (f64::MAX, 0.0, [1.0, 0.0]);
        for e in self.edges {
            let (d, t) = to_segment(p, e.a, e.b, if e.open_a { EDGE_RUN_ON } else { 0.0 }, if e.open_b { EDGE_RUN_ON } else { 0.0 });
            if d < best.0 {
                let along = sub(e.b, e.a);
                best = (d, e.start + t, mul(along, 1.0 / len(along).max(1e-9)));
            }
        }
        let is_in = inside(p, self.outline);
        let near_cut = self.cuts.iter().map(|(a, b)| to_segment(p, *a, *b, 0.0, 0.0).0).fold(f64::MAX, f64::min);
        // Beyond a cut lies the road's own model: what is painted there only shows through the
        // filtering at the seam, so it is painted as if inside.
        let solid = is_in || near_cut < best.0;
        let d_in = if is_in { best.0 } else { -best.0 };
        let edge_of = |road: &Road, width: f64| {
            let ue = d_in / width;
            (ue < EDGE).then(|| (take(road, ue.max(0.0), best.1 / road.period, left(best.2), best.2), 1.0 - smoothstep(EDGE * 0.6, EDGE, ue)))
        };
        if solid {
            let main_edge = edge_of(dom, main.width);
            let side_edge = owner.and_then(|(k, own)| Some((edge_of(self.roads[k].as_ref()?, j.arms[k].width), own)));
            let (e, k) = match (main_edge, side_edge) {
                (m, Some((s, own))) => {
                    let (me, mk) = m.unwrap_or((px, 0.0));
                    let (se, sk) = s.unwrap_or((px, 0.0));
                    (me.mix(se, own), mk + (sk - mk) * own)
                }
                (Some(m), None) => m,
                (None, None) => (px, 0.0),
            };
            if k > 0.0 {
                px = px.mix(e, k);
            }
        }
        // Near the cuts, each road's own markings and shoulders carry on and fade out.
        for (k, a) in j.arms.iter().enumerate() {
            if j.through.is_some_and(|t| k == t || k == j.main) {
                continue;
            }
            let Some(road) = &self.roads[k] else { continue };
            let rel = sub(p, a.center);
            let uk = 0.5 + dot(rel, a.u_axis) / a.width;
            if !(0.0..=1.0).contains(&uk) {
                continue;
            }
            let inward = -dot(rel, a.out);
            let w = 1.0 - smoothstep(0.0, 1.0, (inward + wobble * 0.35) / 1.6);
            if w <= 0.0 {
                continue;
            }
            let own = take(road, uk, a.v_cut + a.v_per_out * dot(rel, a.out), a.u_axis, v_dir(a));
            let cover = own.c[3] as f64 / 255.0 * w;
            let alpha = if solid { px.c[3].max((cover * 255.0) as f32) } else { px.c[3] };
            px = px.mix(own, cover);
            px.c[3] = alpha;
        }
        if !solid {
            px.c[3] = 0.0;
        }
        // 5: the lines where the roads enter.
        for a in &j.arms {
            if a.marking == Marking::None {
                continue;
            }
            let cover = marking_cover(p, a);
            if cover > 0.0 {
                let wear = 0.82 + 0.18 * self.noise.get(p[0] as f32 * 2.3, p[1] as f32 * 2.3) as f64;
                let paint = Px { c: [PAINT[0], PAINT[1], PAINT[2], px.c[3]], n: FLAT, s: px.s };
                px = px.mix(paint, cover * wear * 0.95);
            }
        }
        px
    }
}

/// How much of the line painted where road `a` enters covers point `p`: 0 to 1, smoothed over
/// a few centimetres. The line lies along the edge the road enters (`mark_at`, `mark_along`),
/// `offset` metres back from it, turned by `angle`, across the incoming lane only: the driver
/// comes in heading `-out` and keeps right, which is the left of `out`.
fn marking_cover(p: P, a: &JunctionArm) -> f64 {
    let half = a.width * 0.5;
    let side = left(a.out);
    let (start, end) = (0.15, half - a.width * EDGE * 0.75);
    let soft = 0.03;
    let band = |lo: f64, hi: f64, x: f64| smoothstep(lo - soft, lo + soft, x) * (1.0 - smoothstep(hi - soft, hi + soft, x));
    let lane = band(start, end, dot(sub(p, a.center), side));
    if lane <= 0.0 {
        return 0.0;
    }
    let thick = match a.marking {
        Marking::None => return 0.0,
        Marking::GiveWayTriangles => 0.6,
        _ => 0.5,
    };
    // The normal of the edge towards the driver, and the line turned about the middle of the
    // lane where it crosses it.
    let along0 = a.mark_along;
    let normal0 = if dot(left(along0), a.out) >= 0.0 { left(along0) } else { mul(left(along0), -1.0) };
    let mid = (start + end) * 0.5;
    let on_mid = [a.center[0] + side[0] * mid, a.center[1] + side[1] * mid];
    let facing = dot(a.out, normal0).max(0.3);
    let t = (a.mark_place.offset as f64 - dot(sub(on_mid, a.mark_at), normal0)) / facing;
    let (sin, cos) = (a.mark_place.angle as f64).to_radians().sin_cos();
    let along = [along0[0] * cos - along0[1] * sin, along0[0] * sin + along0[1] * cos];
    let normal = if dot(left(along), a.out) >= 0.0 { left(along) } else { mul(left(along), -1.0) };
    // Kept inside the junction: a line past the cut would fall on the road's own model.
    let slant = (end - start) * 0.5 * dot(along, a.out).abs() / dot(normal, a.out).abs().max(0.3);
    let t = t.min(-0.2 - thick - slant);
    let pivot = [on_mid[0] + a.out[0] * t, on_mid[1] + a.out[1] * t];
    let rel = sub(p, pivot);
    // Metres from the line towards the driver, and along it.
    let back = dot(rel, normal);
    let x = dot(rel, along);
    // Blocks and triangles stand in a row centred on the lane, whole ones only.
    let whole = |size: f64, period: f64| -> Option<f64> {
        // As many as the lane holds: an odd number has one in the middle, an even one a gap.
        let length = (end - start) / dot(along, side).abs().max(0.3);
        let count = ((length - size) / period).floor() + 1.0;
        let phase = if count as i64 % 2 == 0 { period * 0.5 } else { 0.0 };
        let k = ((x - phase + size * 0.5) / period).floor();
        let middle = k * period + phase;
        let ends = [middle - size * 0.5, middle + size * 0.5].map(|e| dot(sub(add(pivot, mul(along, e)), a.center), side));
        ends.iter().all(|e| (start - 0.02..=end + 0.02).contains(e)).then_some(x - middle)
    };
    match a.marking {
        Marking::None => 0.0,
        Marking::Stop => lane * band(0.0, thick, back),
        Marking::GiveWayBlocks => whole(0.5, 1.0).map_or(0.0, |dx| band(0.0, thick, back) * band(-0.25, 0.25, dx)),
        Marking::GiveWayTriangles => whole(0.5, 0.75).map_or(0.0, |dx| {
            // Bases 0.5 m wide nearer the junction, points 0.6 m towards the driver, 0.25 m apart.
            let depth = 1.0 - (back / thick).clamp(0.0, 1.0);
            band(0.0, thick, back) * smoothstep(-soft, soft, 0.25 * depth - dx.abs())
        }),
    }
}

/// The material of a painted junction: the main road's material with the painted normal and
/// specular maps in its stages, or a plain one like the game's road materials.
pub fn material_text(road: Option<&str>, nohq: Option<&str>, sm: Option<&str>) -> String {
    let flat = "#(argb,8,8,3)color(0.5,0.5,1,1,NOHQ)";
    let dull = "#(argb,8,8,3)color(0.25,0.25,0.25,1,SM)";
    let (nohq, sm) = (nohq.unwrap_or(flat), sm.unwrap_or(dull));
    if let Some(text) = road {
        // Swap the textures of Stage1 and Stage2, keeping everything else.
        let mut out = String::with_capacity(text.len() + 128);
        let mut stage = 0;
        for line in text.lines() {
            let t = line.trim_start().to_ascii_lowercase();
            if t.starts_with("class stage1") {
                stage = 1;
            } else if t.starts_with("class stage2") {
                stage = 2;
            } else if t.starts_with("class stage") {
                stage = 0;
            }
            if t.starts_with("texture") && t.contains('=') && stage > 0 {
                let indent = &line[..line.len() - line.trim_start().len()];
                out.push_str(&format!("{indent}texture = \"{}\";\n", if stage == 1 { nohq } else { sm }));
            } else {
                out.push_str(line);
                out.push('\n');
            }
        }
        return out;
    }
    let stage = |k: u32, tex: &str| format!("class Stage{k}\n{{\n    texture = \"{tex}\";\n    uvSource = \"tex\";\n    class uvTransform\n    {{\n        aside[] = {{1, 0, 0}};\n        up[] = {{0, 1, 0}};\n        dir[] = {{0, 0, 0}};\n        pos[] = {{0, 0, 0}};\n    }};\n}};\n");
    format!(
        "ambient[] = {{1, 1, 1, 1}};\ndiffuse[] = {{1, 1, 1, 1}};\nforcedDiffuse[] = {{0, 0, 0, 0}};\nemmisive[] = {{0, 0, 0, 1}};\nspecular[] = {{0.1, 0.1, 0.1, 1}};\nspecularPower = 60;\nPixelShaderID = \"NormalMapSpecularMap\";\nVertexShaderID = \"NormalMap\";\n{}{}",
        stage(1, nohq),
        stage(2, sm)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_keeps_to_the_plain_band() {
        for k in 0..200 {
            // Off the exact folds, where either way is right.
            let u = k as f64 / 100.0 - 0.5 + 0.0037;
            let (f, s) = fold(u);
            assert!(f >= PLAIN.0 - 1e-9 && f <= PLAIN.1 + 1e-9, "{u} -> {f}");
            // Its direction flips with each mirror: a small step moves it by the same amount.
            let (g, _) = fold(u + 1e-6);
            if (g - f).abs() < 1e-5 {
                assert!(((g - f) / 1e-6 - s).abs() < 1e-3, "{u}: {s}");
            }
        }
        // Within the band nothing moves.
        assert!((fold(0.3).0 - 0.3).abs() < 1e-9);
    }

    fn arm(marking: Marking, place: super::super::MarkPlace) -> JunctionArm {
        // A road leaving north from a cut at the origin; the edge it enters runs east-west
        // 4 m south of the cut.
        JunctionArm { edge: 1, family: "asf2".into(), marking, center: [0.0, 0.0], out: [0.0, 1.0], u_axis: [1.0, 0.0], width: 9.0, v_cut: 0.0, v_per_out: -0.12, mark_at: [0.0, -4.0], mark_along: [1.0, 0.0], mark_place: place, index: 0, starts: true }
    }

    #[test]
    fn lines_cover_the_incoming_lane_back_from_the_edge_entered() {
        let place = super::super::MarkPlace { offset: 0.5, angle: 0.0 };
        let a = arm(Marking::Stop, place);
        // A driver comes south and keeps right: the west half. The line is 0.5 to 1 m north
        // of the edge at -4.
        assert!(marking_cover([-2.0, -3.25], &a) > 0.9);
        assert_eq!(marking_cover([2.0, -3.25], &a), 0.0);
        assert_eq!(marking_cover([-2.0, -3.7], &a), 0.0);
        assert_eq!(marking_cover([-2.0, -2.5], &a), 0.0);
        // Further back, as asked.
        let far = arm(Marking::Stop, super::super::MarkPlace { offset: 2.0, ..place });
        assert!(marking_cover([-2.0, -1.75], &far) > 0.9);
        // Turned: one end of the line is further back than the other.
        let turned = arm(Marking::Stop, super::super::MarkPlace { angle: 10.0, ..place });
        let back = |x: f64| (0..200).map(|k| -4.0 + k as f64 * 0.02).find(|&z| marking_cover([x, z], &turned) > 0.5).unwrap();
        assert!((back(-0.5) - back(-3.0)).abs() > 0.3, "{} {}", back(-0.5), back(-3.0));
        // Never past the cut, where the road's own model begins.
        let past = arm(Marking::Stop, super::super::MarkPlace { offset: 9.0, ..place });
        assert!((0..100).all(|k| marking_cover([-2.0, -0.1 + k as f64 * 0.01], &past) == 0.0));
        // Blocks leave gaps; triangles are wide nearer the junction and narrow towards the driver.
        let blocks = arm(Marking::GiveWayBlocks, place);
        let row: Vec<f64> = (0..40).map(|k| marking_cover([-0.15 - k as f64 * 0.05, -3.25], &blocks)).collect();
        assert!(row.iter().any(|v| *v > 0.9) && row.iter().any(|v| *v < 0.1));
        let tri = arm(Marking::GiveWayTriangles, place);
        let width = |z: f64| (0..300).filter(|k| marking_cover([-0.15 - *k as f64 * 0.01, z], &tri) > 0.5).count();
        assert!(width(-3.4) > width(-3.0), "{} {}", width(-3.4), width(-3.0));
    }

    #[test]
    fn junction_materials_keep_the_road_material_with_painted_maps() {
        let road = "specularPower = 130;\nPixelShaderID = \"NormalMapSpecularMap\";\nclass Stage1\n{\n    texture = \"dz\\a_nohq.paa\";\n    uvSource = \"tex\";\n};\nclass Stage2\n{\n    texture = \"dz\\a_sm.paa\";\n};\n";
        let text = material_text(Some(road), Some("m\\j_1_nohq.paa"), Some("m\\j_1_sm.paa"));
        assert!(text.contains("specularPower = 130;") && text.contains("texture = \"m\\j_1_nohq.paa\";") && text.contains("texture = \"m\\j_1_sm.paa\";"));
        assert!(!text.contains("a_nohq") && !text.contains("a_sm"));
        let m = forest_core::rvmat::material("j.rvmat", &forest_core::rvmat::parse_text(text.as_bytes()));
        assert_eq!(m.stages[1].texture, "m\\j_1_nohq.paa");
        // Without the road's material, a plain one of the same kind.
        let plain = material_text(None, None, None);
        let m = forest_core::rvmat::material("j.rvmat", &forest_core::rvmat::parse_text(plain.as_bytes()));
        assert_eq!(m.stages.len(), 3);
        assert!(m.stages[1].texture.starts_with('#'));
    }
}
