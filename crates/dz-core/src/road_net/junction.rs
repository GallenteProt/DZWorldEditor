//! The model of a junction: the roads meeting there laid over one another, each with the
//! game's own textures at their own scale, as the game's crossroads (`kr_*`) are made: one
//! model holding a main road and the arm of a side road over it.
//!
//! Its faces come in the order they are drawn, bottom first (and a centimetre apart, for
//! views that do not keep the order):
//! 1. the rounded corners: strips along each arc with the edge of a road's texture at the arc
//!    (shoulder, edge line, the fade into the terrain) and its plain asphalt inside, mirrored
//!    back and forth across the band beside the centre line so no markings show;
//! 2. the main road, straight across when a road of its type goes on there: its own strip
//!    along both roads' lines up to the middle, so its markings run through;
//! 3. every other road, carried in from its cut up to the edge of the road it enters (gravel
//!    and dirt stop a little short of it), its end fading out over a metre or two with a
//!    small texture made from its own (`e_*_ca.paa`): the rows of its texture the end covers,
//!    see-through towards the end with noise. Without a road going on straight across, the
//!    main road reaches over the middle the same way;
//! 4. the lines where the roads enter (P-12, P-13, P-14) as their own faces with a plain
//!    paint texture (`paint_ca.paa`).
//!
//! The roadway LOD is the outline of the junction with the main road's surface.

use super::{add, cross, dot, left, len, mul, sub, triangulate, unit, JunctionArm, JunctionShape, Layout, Marking, Piece, RoadStyle, MODEL_FOLDER, P, STEP};
use crate::noise::Perlin;
use forest_core::mlod::{Lod, Model, LOD_GEOMETRY, LOD_ROADWAY, POINT_ON_SURFACE};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// A texture made for a junction, RGBA, rows from v 0 to v 1.
#[derive(Debug)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// A road texture read from the work drive.
struct Tex {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Tex {
    /// The pixel of column `x` at v (repeating), blended between the two nearest rows.
    fn pixel(&self, x: usize, v: f64) -> [f32; 4] {
        let y = v.rem_euclid(1.0) * self.h as f64 - 0.5;
        let y0 = y.floor();
        let f = (y - y0) as f32;
        let (a, b) = ((y0 as isize).rem_euclid(self.h as isize) as usize, (y0 as isize + 1).rem_euclid(self.h as isize) as usize);
        let at = |row: usize, k: usize| self.rgba[(row * self.w + x) * 4 + k] as f32;
        std::array::from_fn(|k| at(a, k) * (1.0 - f) + at(b, k) * f)
    }
}

/// The road textures read so far, kept for the next junctions.
pub struct Textures {
    root: PathBuf,
    cache: Mutex<HashMap<String, Option<Arc<Tex>>>>,
}

impl Textures {
    /// Reads the textures from the work drive `root`.
    pub fn new(root: &Path) -> Textures {
        Textures { root: root.to_path_buf(), cache: Default::default() }
    }

    fn get(&self, name: &str) -> Option<Arc<Tex>> {
        let key = name.trim().to_ascii_lowercase();
        if let Some(t) = self.cache.lock().unwrap().get(&key) {
            return t.clone();
        }
        let file = self.root.join(name.trim().trim_start_matches(['\\', '/'])).with_extension("paa");
        let t = std::fs::read(file).ok().and_then(|b| forest_core::paa::decode(&b, 1024).ok()).filter(|t| t.width > 1 && t.height > 1).map(|t| Arc::new(Tex { w: t.width as usize, h: t.height as usize, rgba: t.rgba }));
        self.cache.lock().unwrap().insert(key, t.clone());
        t
    }
}

/// The band of a road texture beside its centre line with no markings, as u.
const PLAIN: (f64, f64) = (0.16, 0.42);
/// Where the asphalt of a road ends at its sides, as u: its edge line is about here.
pub(super) const PAVED: f64 = 0.12;
/// How far into the road's texture its edge reaches, as u.
const EDGE: f64 = 0.2;

/// `u` mirrored back and forth into the plain band of the texture.
fn fold(u: f64) -> f64 {
    let (lo, hi) = PLAIN;
    if u <= lo {
        return u;
    }
    let w = hi - lo;
    let t = (u - lo).rem_euclid(2.0 * w);
    lo + if t > w { 2.0 * w - t } else { t }
}

fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Faces of one texture and material, lifted a little above those drawn before them.
struct Group {
    texture: String,
    material: String,
    lift: f32,
    pts: Vec<P>,
    uv: Vec<[f32; 2]>,
    tris: Vec<[u32; 3]>,
}

impl Group {
    fn new(texture: &str, material: &str, lift: f32) -> Group {
        Group { texture: texture.into(), material: material.into(), lift, pts: Vec::new(), uv: Vec::new(), tris: Vec::new() }
    }
    fn point(&mut self, p: P, uv: [f32; 2]) -> u32 {
        self.pts.push(p);
        self.uv.push(uv);
        (self.pts.len() - 1) as u32
    }
    /// A triangle, turned anticlockwise; none when it has no area.
    fn tri(&mut self, a: u32, b: u32, c: u32) {
        let (pa, pb, pc) = (self.pts[a as usize], self.pts[b as usize], self.pts[c as usize]);
        let area = cross(sub(pb, pa), sub(pc, pa));
        if area > 1e-6 {
            self.tris.push([a, b, c]);
        } else if area < -1e-6 {
            self.tris.push([a, c, b]);
        }
    }
    /// A strip through rows of (left, right) points with their texture coordinates.
    fn strip(&mut self, rows: &[((P, P), ([f32; 2], [f32; 2]))]) {
        let mut last: Option<(u32, u32)> = None;
        for ((l, r), (ul, ur)) in rows {
            let (a, b) = (self.point(*l, *ul), self.point(*r, *ur));
            if let Some((pl, pr)) = last {
                self.tri(pl, pr, b);
                self.tri(pl, b, a);
            }
            last = Some((a, b));
        }
    }
}

/// Asphalt over the four-sided patch from `near` (left, right) to `far`, as a short piece of
/// a road `width` wide: its texture's edges at the patch's sides and the band beside its
/// centre line mirrored back and forth between them, so its scale stays the road's.
fn plain_patch(g: &mut Group, near: [P; 2], far: [P; 2], width: f64, period: f64, edges: [bool; 2]) {
    let span = len(sub(near[1], near[0])).max(len(sub(far[1], far[0]))).max(1e-6);
    let edge = PLAIN.0 * width;
    // Columns (metres across, u): the left edge, the plain band folded where it turns, the
    // right edge.
    let mut cols: Vec<(f64, f64, f64)> = vec![(0.0, 0.0, 0.0), (PAVED * width, PAVED, PAVED), (edge, PLAIN.0, PLAIN.0)];
    let step = (PLAIN.1 - PLAIN.0) * width;
    let mut x = edge + step;
    while x < span - edge {
        cols.push((x, fold(PLAIN.0 + (x - edge) / width), fold(PLAIN.0 + (x - edge) / width)));
        x += step;
    }
    // Where the folded band meets the right edge the texture jumps: two u at one place.
    let last = fold(PLAIN.0 + (span - 2.0 * edge).max(0.0) / width);
    cols.push((span - edge, last, 1.0 - PLAIN.0));
    cols.push((span - PAVED * width, 1.0 - PAVED, 1.0 - PAVED));
    cols.push((span, 1.0, 1.0));
    cols.retain(|c| c.0 >= 0.0 && c.0 <= span);
    // A side with a rounded corner beside it has no edge of its own: the corner's is there.
    if !edges[0] {
        cols.retain(|c| c.0 >= edge - 1e-6);
        if let Some(c) = cols.first_mut() {
            c.0 = 0.0;
        }
    }
    if !edges[1] {
        cols.retain(|c| c.0 <= span - edge + 1e-6);
        if let Some(c) = cols.last_mut() {
            c.0 = span;
        }
    }
    let depth = len(sub(mul(add(far[0], far[1]), 0.5), mul(add(near[0], near[1]), 0.5)));
    let lerp = |p: P, q: P, t: f64| add(p, mul(sub(q, p), t));
    let v1 = (depth / period) as f32;
    for w in cols.windows(2) {
        let ((x0, _, u0), (x1, u1, _)) = (w[0], w[1]);
        if x1 - x0 < 1e-4 {
            continue;
        }
        let (t0, t1) = (x0 / span, x1 / span);
        let a = g.point(lerp(near[0], near[1], t0), [u0 as f32, 0.0]);
        let b = g.point(lerp(near[0], near[1], t1), [u1 as f32, 0.0]);
        let c = g.point(lerp(far[0], far[1], t1), [u1 as f32, v1]);
        let d = g.point(lerp(far[0], far[1], t0), [u0 as f32, v1]);
        g.tri(a, b, c);
        g.tri(a, c, d);
    }
}

/// Distances from `from` to `to` at most `STEP` apart, both included.
fn stations(from: f64, to: f64) -> Vec<f64> {
    let n = ((to - from).abs() / STEP).ceil().max(1.0) as usize;
    (0..=n).map(|k| from + (to - from) * k as f64 / n as f64).collect()
}

/// FNV-1a, as the model names are made.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// The plain paint of road markings: white, a little worn.
fn paint_image() -> Image {
    let n = 64u32;
    let noise = Perlin::new(7);
    let mut rgba = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let w = 0.9 + 0.1 * noise.fbm(x as f32 / 9.0, y as f32 / 9.0, 3, 0.5, 2.0);
            rgba.extend([(232.0 * w) as u8, (232.0 * w) as u8, (224.0 * w) as u8, (235.0 + 20.0 * w) as u8]);
        }
    }
    Image { width: n, height: n, rgba }
}

/// The end of a road fading out: its texture from v `from[0]` to `to[0]` at u 0 and from
/// `from[1]` to `to[1]` at u 1 (an end cut at a slant), see-through towards `to` with noise.
fn end_image(t: &Tex, from: [f64; 2], to: [f64; 2], seed: u64) -> Image {
    let span = (to[0] - from[0]).abs().max((to[1] - from[1]).abs());
    let rows = (span * t.h as f64).ceil() as u32;
    let h = rows.next_power_of_two().clamp(16, 512);
    let w = t.w as u32;
    let noise = Perlin::new(seed);
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        let k = (y as f64 + 0.5) / h as f64;
        for x in 0..w as usize {
            let u = (x as f64 + 0.5) / w as f64;
            let (v0, v1) = (from[0] + (from[1] - from[0]) * u, to[0] + (to[1] - to[0]) * u);
            let px = t.pixel(x, v0 + (v1 - v0) * k);
            let wobble = noise.fbm(x as f32 / 40.0, y as f32 * rows as f32 / h as f32 / 40.0, 3, 0.5, 2.0) as f64;
            let keep = 1.0 - smoothstep(0.2, 1.0, k + wobble * 0.3);
            rgba.extend([px[0] as u8, px[1] as u8, px[2] as u8, (px[3] as f64 * keep) as u8]);
        }
    }
    Image { width: w, height: h, rgba }
}

/// The lines where road `a` enters: polygons (anticlockwise) with their texture coordinates.
/// A line lies along the edge the road enters (`mark_at`, `mark_along`), `offset` metres back
/// from it, turned by `angle`, across the incoming lane only: the driver comes in heading
/// `-out` and keeps right, which is the left of `out`. Blocks and triangles stand in a row
/// centred on the lane, whole ones only, and nothing goes past the cut.
pub fn marking_polygons(a: &JunctionArm) -> Vec<(Vec<P>, Vec<[f32; 2]>)> {
    let thick = match a.marking {
        Marking::None => return Vec::new(),
        Marking::GiveWayTriangles => 0.6,
        _ => 0.5,
    };
    let half = a.width * 0.5;
    let side = left(a.out);
    let (start, end) = (0.15, half - a.width * EDGE * 0.75);
    let along0 = a.mark_along;
    let normal0 = if dot(left(along0), a.out) >= 0.0 { left(along0) } else { mul(left(along0), -1.0) };
    let mid = (start + end) * 0.5;
    let on_mid = add(a.center, mul(side, mid));
    let facing = dot(a.out, normal0).max(0.3);
    let t = (a.mark_place.offset as f64 - dot(sub(on_mid, a.mark_at), normal0)) / facing;
    let (sin, cos) = (a.mark_place.angle as f64).to_radians().sin_cos();
    let along = [along0[0] * cos - along0[1] * sin, along0[0] * sin + along0[1] * cos];
    let normal = if dot(left(along), a.out) >= 0.0 { left(along) } else { mul(left(along), -1.0) };
    let slant = (end - start) * 0.5 * dot(along, a.out).abs() / dot(normal, a.out).abs().max(0.3);
    let t = t.min(-0.2 - thick - slant);
    let pivot = add(on_mid, mul(a.out, t));
    // The point `back` metres from the line towards the driver where the lane is `across`
    // from the road's middle line.
    let across_of = |p: P| dot(sub(p, a.center), side);
    let slide = dot(along, side);
    if slide.abs() < 0.2 {
        return Vec::new();
    }
    let at = |across: f64, back: f64| {
        let base = add(pivot, mul(normal, back));
        add(base, mul(along, (across - across_of(base)) / slide))
    };
    let x_of = |across: f64| (across - across_of(pivot)) / slide;
    let on = |x: f64, back: f64| add(add(pivot, mul(along, x)), mul(normal, back));
    let quad = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    match a.marking {
        Marking::None => Vec::new(),
        Marking::Stop => vec![(vec![at(start, 0.0), at(end, 0.0), at(end, thick), at(start, thick)], quad.to_vec())],
        Marking::GiveWayBlocks | Marking::GiveWayTriangles => {
            let (size, period) = if a.marking == Marking::GiveWayBlocks { (0.5, 1.0) } else { (0.5, 0.75) };
            let (x0, x1) = (x_of(start).min(x_of(end)), x_of(start).max(x_of(end)));
            let count = ((x1 - x0 - size) / period).floor() + 1.0;
            if count < 1.0 {
                return Vec::new();
            }
            let first = (x0 + x1) * 0.5 - (count - 1.0) * period * 0.5;
            (0..count as usize)
                .map(|k| {
                    let m = first + k as f64 * period;
                    if a.marking == Marking::GiveWayBlocks {
                        (vec![on(m - size * 0.5, 0.0), on(m + size * 0.5, 0.0), on(m + size * 0.5, thick), on(m - size * 0.5, thick)], quad.to_vec())
                    } else {
                        // Bases nearer the junction, points towards the driver.
                        (vec![on(m - size * 0.5, 0.0), on(m + size * 0.5, 0.0), on(m, thick)], vec![[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]])
                    }
                })
                .collect()
        }
    }
}

/// The model of junction `j` of the layout, and the textures made for it. Without the road
/// textures (`textures` `None`, or not on the drive) the ends of the roads do not fade.
pub fn model(j: &JunctionShape, lay: &Layout, styles: &HashMap<String, RoadStyle>, textures: Option<&Textures>, map_id: &str) -> Piece {
    let fallback = RoadStyle::builtin("asf2");
    let style = |a: &JunctionArm| styles.get(&a.family).unwrap_or(&fallback);
    let folder = format!("{}\\{MODEL_FOLDER}", map_id.to_ascii_lowercase());
    let main = &j.arms[j.main];
    let center = [j.center[0] as f64, j.center[1] as f64];
    let in_pair = |k: usize| k == j.main && j.through.is_some() || Some(k) == j.through;
    let paved = |a: &JunctionArm| {
        let b = dayz_road_tool::roads::base_family(&a.family);
        b.starts_with("asf") || b.starts_with("city")
    };
    let mut groups: Vec<Group> = Vec::new();
    let mut made: Vec<(String, Arc<Image>)> = Vec::new();

    // Where a road's side meets a rounded corner, in metres from the middle along the road:
    // from there in, the corner's own edge takes over from the road's shoulder.
    // (Between where the two roads' edges meet and where the arc leaves the road.)
    let corner_at = |k: usize, out_left: bool| -> Option<(f64, f64)> {
        let c = j.corners.iter().find(|c| if out_left { c.arms.0 == k } else { c.arms.1 == k })?;
        let t = if out_left { c.arc.first()? } else { c.arc.last()? };
        let along = |p: P| dot(sub(p, center), j.arms[k].out);
        Some((along(c.point), along(*t)))
    };
    // A road's cross-section `d_left`, `d_right` metres from the middle (by its own line's left
    // and right edge), its shoulders left off where a corner takes over: the points and their u.
    let row_at = |k: usize, d_left: f64, d_right: f64| -> ((P, P), (f32, f32)) {
        let a = &j.arms[k];
        let e = &lay.edges[a.index];
        let length = e.length();
        let at_dist = |d: f64| if a.starts { d } else { length - d };
        let (ul, ur) = e.u_pair();
        // The line's left edge is the road's left (as it leaves the junction) when it starts here.
        let inset_l = corner_at(k, a.starts).is_some_and(|(from, to)| d_left > from + 0.3 && d_left < to - 0.05);
        let inset_r = corner_at(k, !a.starts).is_some_and(|(from, to)| d_right > from + 0.3 && d_right < to - 0.05);
        let (left_edge, across_l) = e.section_ext(at_dist(d_left));
        let (across_r, right_edge) = e.section_ext(at_dist(d_right));
        let lerp = |p: P, q: P, t: f64| add(p, mul(sub(q, p), t));
        let lerpf = |a: f32, b: f32, t: f64| a + (b - a) * t as f32;
        let left = if inset_l { lerp(left_edge, across_l, PAVED) } else { left_edge };
        let right = if inset_r { lerp(right_edge, across_r, PAVED) } else { right_edge };
        let u_left = if inset_l { lerpf(ul, ur, PAVED) } else { ul };
        let u_right = if inset_r { lerpf(ur, ul, PAVED) } else { ur };
        ((left, right), (u_left, u_right))
    };
    let unpaved_into_paved = |k: usize| !paved(&j.arms[k]) && paved(main) && j.through.is_some();

    // 1. The rounded corners.
    for c in &j.corners {
        let (ia, ib) = c.arms;
        let k = match (in_pair(ia), in_pair(ib)) {
            // Gravel and dirt joining asphalt are paved at the corners.
            (true, false) if unpaved_into_paved(ib) => ia,
            (false, true) if unpaved_into_paved(ia) => ib,
            (true, false) => ib,
            (false, true) => ia,
            _ if j.arms[ia].width >= j.arms[ib].width => ia,
            _ => ib,
        };
        let s = style(&j.arms[k]);
        let width = s.width as f64;
        let mut g = Group::new(&s.texture, &s.material, 0.0);
        let mid = c.arc[c.arc.len() / 2];
        // Inwards, from the arc towards where the roads' edges meet and on into the roads.
        let toward = unit(sub(c.point, mid));
        let deepest = len(sub(c.point, mid)) + 2.5;
        // Rows from the arc inwards: the texture's edge, then its plain band back and forth.
        let mut rows = vec![0.0, 0.04, 0.08, 0.12, 0.16];
        while rows.last().unwrap() * width < deepest {
            let next = rows.last().unwrap() + (PLAIN.1 - PLAIN.0) * 0.5;
            rows.push(next);
        }
        let mut along = vec![0.0];
        for w in c.arc.windows(2) {
            along.push(along.last().unwrap() + len(sub(w[1], w[0])));
        }
        let mut ids: Vec<Vec<u32>> = Vec::new();
        let last = c.arc.len() - 1;
        for (i, q) in c.arc.iter().enumerate() {
            // Square to the arc, turned inwards.
            let tangent = unit(sub(c.arc[(i + 1).min(last)], c.arc[i.saturating_sub(1)]));
            let normal = if dot(left(tangent), toward) >= 0.0 { left(tangent) } else { mul(left(tangent), -1.0) };
            let v = (along[i] / s.period as f64) as f32;
            // No further than a metre into the first road the row meets, so it does not come
            // out on its far side.
            let reach = [c.ways.0, c.ways.1]
                .iter()
                .filter_map(|w| {
                    let det = cross(normal, *w);
                    (det.abs() > 1e-6).then(|| cross(sub(c.point, *q), *w) / det).filter(|t| *t > -1e-6)
                })
                .fold(f64::MAX, f64::min)
                .min(deepest)
                + 2.0;
            ids.push(rows.iter().map(|u| g.point(add(*q, mul(normal, (u * width).min(reach))), [fold(*u) as f32, v])).collect());
        }
        for i in 1..ids.len() {
            for r in 1..rows.len() {
                let (a, b, cc, d) = (ids[i - 1][r - 1], ids[i][r - 1], ids[i][r], ids[i - 1][r]);
                g.tri(a, b, cc);
                g.tri(a, cc, d);
            }
        }
        groups.push(g);
    }

    // 2. The main road straight across, along both roads' lines to the middle.
    if let Some(t) = j.through {
        let s = style(main);
        let mut g = Group::new(&s.texture, &s.material, 0.01);
        for k in [j.main, t] {
            let a = &j.arms[k];
            let e = &lay.edges[a.index];
            let length = e.length();
            let cut_dist = if a.starts { e.from } else { length - e.to };
            let rows: Vec<_> = stations(cut_dist, 0.0).into_iter().map(|d| {
                let v = e.v_at(if a.starts { d } else { length - d }) as f32;
                let (pts, (ul, ur)) = row_at(k, d, d);
                (pts, ([ul, v], [ur, v]))
            }).collect();
            g.strip(&rows);
        }
        groups.push(g);
    }

    // 3. The other roads carried in, their ends fading out.
    let widest_other = j.arms.iter().enumerate().filter(|(k, _)| *k != j.main).map(|(_, a)| a.width * 0.5).fold(0.0, f64::max);
    let order: Vec<usize> = std::iter::once(j.main).chain((0..j.arms.len()).filter(|k| *k != j.main)).collect();
    for k in order {
        let a = &j.arms[k];
        if in_pair(k) {
            continue;
        }
        let s = style(a);
        let e = &lay.edges[a.index];
        let length = e.length();
        let cut = if a.starts { e.from } else { e.to };
        // Distances are from the middle of the junction, along the road.
        let at_dist = |d: f64| if a.starts { d } else { length - d };
        let cut_dist = if a.starts { cut } else { length - cut };
        // Where the end and the start of its fading lie, for the road's left and right edge
        // (as its line runs): across the road square to it, or along the edge it enters.
        let first_side = if a.starts { 1.0 } else { -1.0 };
        let ends: [[f64; 2]; 2] = if j.through.is_none() {
            // With no road going on straight across, every road reaches over the middle, the
            // main one furthest, drawn first.
            let (stop, fade) = if k == j.main { (-(widest_other + 0.6), 1.0) } else { (-a.width * 0.25, 1.5) };
            [[stop + fade; 2], [stop; 2]]
        } else {
            // Metres out from the edge it enters (square to that edge): asphalt ends a little
            // past it, over the road it enters; gravel and dirt thin out before its asphalt.
            let (stop, fade) = if paved(a) || !paved(main) { (-0.4, 1.0) } else { (0.6, 1.8) };
            let normal = if dot(left(a.mark_along), a.out) >= 0.0 { left(a.mark_along) } else { mul(left(a.mark_along), -1.0) };
            let facing = dot(a.out, normal).max(0.2);
            let edge = a.join * facing;
            let side = |o: f64, sign: f64| (edge + o - sign * a.width * 0.5 * dot(left(a.out), normal)) / facing;
            [[side(stop + fade, first_side), side(stop + fade, -first_side)], [side(stop, first_side), side(stop, -first_side)]]
        };
        // Never past the cut, where the road's own model begins.
        let ends = ends.map(|pair| pair.map(|d| d.min(cut_dist - 0.2)));
        let [fade_from, stop] = ends;
        let (ul, _) = e.u_pair();
        let rows_between = |from: [f64; 2], to: [f64; 2]| -> Vec<(f64, f64)> {
            let n = ((from[0] - to[0]).abs().max((from[1] - to[1]).abs()) / STEP).ceil().max(1.0) as usize;
            (0..=n).map(|i| {
                let t = i as f64 / n as f64;
                (from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t)
            }).collect()
        };
        let lift = if k == j.main { 0.015 } else { 0.02 };
        // Gravel and dirt meeting asphalt get an apron of that asphalt to fade onto.
        if unpaved_into_paved(k) {
            let ms = style(main);
            let normal = if dot(left(a.mark_along), a.out) >= 0.0 { left(a.mark_along) } else { mul(left(a.mark_along), -1.0) };
            let facing = dot(a.out, normal).max(0.2);
            let edge = a.join * facing;
            let side = |o: f64, sign: f64| ((edge + o - sign * a.width * 0.5 * dot(left(a.out), normal)) / facing).min(cut_dist - 0.2);
            let near = [side(-0.4, first_side), side(-0.4, -first_side)];
            let far = [side(3.0, first_side), side(3.0, -first_side)];
            let mut apron = Group::new(&ms.texture, &ms.material, lift - 0.003);
            let edges = [corner_at(k, a.starts).is_none(), corner_at(k, !a.starts).is_none()];
            plain_patch(&mut apron, [e.section_ext(at_dist(near[0])).0, e.section_ext(at_dist(near[1])).1], [e.section_ext(at_dist(far[0])).0, e.section_ext(at_dist(far[1])).1], ms.width as f64, ms.period as f64, edges);
            groups.push(apron);
        }
        let mut g = Group::new(&s.texture, &s.material, lift);
        let solid: Vec<_> = rows_between([cut_dist; 2], fade_from)
            .into_iter()
            .map(|(dl, dr)| {
                let (pts, (ul, ur)) = row_at(k, dl, dr);
                (pts, ([ul, e.v_at(at_dist(dl)) as f32], [ur, e.v_at(at_dist(dr)) as f32]))
            })
            .collect();
        if fade_from[0] < cut_dist - 1e-6 || fade_from[1] < cut_dist - 1e-6 {
            g.strip(&solid);
        }
        groups.push(g);
        let tex = textures.and_then(|t| t.get(&s.texture));
        // The texture's v at its u 0 and u 1 edges, where the fading starts and where it ends.
        let v = |pair: [f64; 2]| {
            let (l, r) = (e.v_at(at_dist(pair[0])), e.v_at(at_dist(pair[1])));
            if ul == 0.0 { [l, r] } else { [r, l] }
        };
        let rows = rows_between(fade_from, stop);
        match tex {
            Some(tex) => {
                let image = end_image(&tex, v(fade_from), v(stop), a.edge.wrapping_add(j.node));
                let name = format!("{folder}\\e_{:016x}_ca.paa", fnv(&image.rgba));
                let mut fade_g = Group::new(&name, &s.material, lift + 0.005);
                let n = rows.len().max(2) - 1;
                let strip: Vec<_> = rows.iter().enumerate().map(|(i, (dl, dr))| {
                    let t = (i as f64 / n as f64) as f32;
                    let (pts, (ul, ur)) = row_at(k, *dl, *dr);
                    (pts, ([ul, t], [ur, t]))
                }).collect();
                fade_g.strip(&strip);
                groups.push(fade_g);
                made.push((name, Arc::new(image)));
            }
            None => {
                // No texture to fade with: the road goes on to its stop as it is.
                let mut rest = Group::new(&s.texture, &s.material, lift);
                let strip: Vec<_> = rows.iter().map(|(dl, dr)| {
                    let (pts, (ul, ur)) = row_at(k, *dl, *dr);
                    (pts, ([ul, e.v_at(at_dist(*dl)) as f32], [ur, e.v_at(at_dist(*dr)) as f32]))
                }).collect();
                rest.strip(&strip);
                groups.push(rest);
            }
        }
    }

    // 4. The lines where the roads enter.
    let marks: Vec<_> = j.arms.iter().flat_map(marking_polygons).collect();
    if !marks.is_empty() {
        let name = format!("{folder}\\paint_ca.paa");
        let mut g = Group::new(&name, &style(main).material, 0.035);
        for (poly, uv) in marks {
            let ids: Vec<u32> = poly.iter().zip(&uv).map(|(p, t)| g.point(*p, *t)).collect();
            for i in 1..ids.len() - 1 {
                g.tri(ids[0], ids[i], ids[i + 1]);
            }
        }
        groups.push(g);
        made.push((name, Arc::new(paint_image())));
    }

    // The roadway: the outline, of the main road's surface.
    let outline: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let tris = triangulate(&outline);
    let _ = center;
    let cuts: Vec<(P, P)> = j.cuts.iter().map(|&k| (outline[k], outline[(k + 1) % outline.len()])).collect();
    let mut piece = assemble(&groups, &outline, &tris, &cuts, &style(main).roadway, &style(main).map);
    piece.textures = made;
    piece
}

/// The model of the groups of faces, with `roadway` triangles of `outline` in its roadway LOD.
/// The layers' lift falls to nothing at the cuts, where the roads' own models are flat on the
/// ground, so no step shows between them.
fn assemble(groups: &[Group], outline: &[P], roadway: &[[u32; 3]], cuts: &[(P, P)], surface: &str, map: &str) -> Piece {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in groups.iter().flat_map(|g| g.pts.iter()).chain(outline.iter()) {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let origin = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let local = |p: &P, y: f32| [(p[0] - origin[0]) as f32, y, (p[1] - origin[1]) as f32];
    let mut visual = Lod::new(0.0);
    for g in groups.iter().filter(|g| !g.tris.is_empty()) {
        let pts: Vec<[f32; 3]> = g
            .pts
            .iter()
            .map(|p| {
                let near = cuts.iter().map(|(a, b)| {
                    let ab = sub(*b, *a);
                    let t = (dot(sub(*p, *a), ab) / dot(ab, ab).max(1e-9)).clamp(0.0, 1.0);
                    len(sub(*p, add(*a, mul(ab, t))))
                }).fold(f64::MAX, f64::min);
                local(p, g.lift * smoothstep(0.0, 1.5, near) as f32)
            })
            .collect();
        visual.add_triangles(&pts, &g.uv, &g.tris, POINT_ON_SURFACE, &g.texture, &g.material);
    }
    visual.set_property("class", "road");
    visual.set_property("map", map);
    visual.add_uv_set();
    let mut geometry = Lod::new(LOD_GEOMETRY);
    geometry.set_property("class", "road");
    geometry.set_property("map", map);
    // Its faces reach past its outline in places: binarising must not move it to their middle.
    geometry.set_property("autocenter", "0");
    geometry.add_empty_tag("#Mass#");
    geometry.add_uv_set();
    let mut road = Lod::new(LOD_ROADWAY);
    let pts: Vec<[f32; 3]> = outline.iter().map(|p| local(p, 0.0)).collect();
    let uv: Vec<[f32; 2]> = outline.iter().map(|p| [((p[0] - lo[0]) / 10.0) as f32, ((p[1] - lo[1]) / 10.0) as f32]).collect();
    road.add_triangles(&pts, &uv, roadway, POINT_ON_SURFACE, surface, "");
    road.add_uv_set();
    Piece { origin: [origin[0] as f32, origin[1] as f32], model: Model { lods: vec![visual, geometry, road] }, textures: Vec::new(), materials: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folding_keeps_to_the_plain_band() {
        for k in 0..200 {
            let u = k as f64 / 100.0;
            let f = fold(u);
            assert!(f <= PLAIN.1 + 1e-9, "{u} -> {f}");
            if u >= PLAIN.0 {
                assert!(f >= PLAIN.0 - 1e-9);
            }
        }
        // The edge and the band itself stay as they are.
        assert!((fold(0.08) - 0.08).abs() < 1e-9 && (fold(0.3) - 0.3).abs() < 1e-9);
    }

    fn arm(marking: Marking, place: super::super::MarkPlace) -> JunctionArm {
        // A road leaving north from a cut at the origin; the edge it enters runs east-west
        // 4 m south of the cut.
        JunctionArm { edge: 1, family: "asf2".into(), marking, center: [0.0, 0.0], out: [0.0, 1.0], u_axis: [1.0, 0.0], width: 9.0, v_cut: 0.0, v_per_out: -0.12, mark_at: [0.0, -4.0], mark_along: [1.0, 0.0], mark_place: place, join: 4.0, index: 0, starts: true }
    }

    fn area(p: &[P]) -> f64 {
        (0..p.len()).map(|k| cross(p[k], p[(k + 1) % p.len()])).sum::<f64>() * 0.5
    }

    #[test]
    fn lines_lie_on_the_incoming_lane_back_from_the_edge_entered() {
        let place = super::super::MarkPlace { offset: 0.5, angle: 0.0 };
        let stop = marking_polygons(&arm(Marking::Stop, place));
        assert_eq!(stop.len(), 1);
        let p = &stop[0].0;
        // West of the middle (the driver comes south and keeps right), 0.5 to 1 m north of the
        // edge at -4.
        assert!(p.iter().all(|q| q[0] <= -0.1 && q[0] >= -4.5 && q[1] >= -3.51 && q[1] <= -2.99), "{p:?}");
        assert!((area(p).abs() - 0.5 * (4.5 - 9.0 * EDGE * 0.75 - 0.15)).abs() < 1e-6);
        // Further back as asked, and never past the cut.
        let far = marking_polygons(&arm(Marking::Stop, super::super::MarkPlace { offset: 2.0, ..place }));
        assert!(far[0].0.iter().all(|q| (q[1] - -2.0).abs() < 0.51));
        let past = marking_polygons(&arm(Marking::Stop, super::super::MarkPlace { offset: 9.0, ..place }));
        assert!(past[0].0.iter().all(|q| q[1] < -0.19));
        // Turned: one end further back than the other.
        let turned = marking_polygons(&arm(Marking::Stop, super::super::MarkPlace { angle: 10.0, ..place }));
        let q = &turned[0].0;
        assert!((q[0][1] - q[1][1]).abs() > 0.3, "{q:?}");
        // Whole blocks and triangles only, in a row on the lane.
        let blocks = marking_polygons(&arm(Marking::GiveWayBlocks, place));
        assert_eq!(blocks.len(), 3);
        let tri = marking_polygons(&arm(Marking::GiveWayTriangles, place));
        assert!(tri.len() >= 3 && tri.iter().all(|(p, _)| p.len() == 3));
        // Points towards the driver: north of the bases.
        assert!(tri.iter().all(|(p, _)| p[2][1] > p[0][1]));
    }
}
