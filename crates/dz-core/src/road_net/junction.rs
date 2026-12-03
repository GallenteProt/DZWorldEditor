//! The model of a junction: the roads meeting there laid over one another, each with the
//! game's own textures at their own scale, as the game's crossroads (`kr_*`) are made: one
//! model holding a main road and the arm of a side road over it.
//!
//! Its faces come in the order they are drawn, bottom first (and a centimetre or so apart, for
//! views that do not keep the order; nothing at the cuts, where the roads' own models lie):
//! 1. plain paving under the whole junction, kept in from its outline by the roads' edge
//!    bands (their shoulders let the ground show through): the main road's texture, its even
//!    band (`EVEN`) laid side by side from different places along it and brought row by row and
//!    column by column to the colour of the whole asphalt, so its tracks and patches do not
//!    become stripes (`p_*`). Everything else fades out onto it, and no gap can open between the layers;
//! 2. the main road, straight across when a road of its type goes on there (turning up to
//!    45 degrees): its own strip along both roads' lines up to the middle, so its markings run
//!    through. Its edge band (cracks, worn edge) goes on beside it while the outline follows
//!    it, and fades across into the paving where a side road comes in (`s_*`);
//! 3. every other road, from its cut in, its end fading out with a texture made from its own
//!    rows (`e_*`). A road of the main road's kind ends past the main road's edge band; a road of
//!    another kind (gravel into asphalt, another asphalt) comes in whole with its shoulders,
//!    laid over the corners, drops its shoulders first and thins out onto the main road's
//!    asphalt (gravel and dirt before its edge). With no road going on straight across, every
//!    road fades out before the middle;
//! 4. the rounded corners over the roads: paving like the base, laid by distance in from the
//!    arc and along it (`c_*`), solid until inside the roads' asphalt, then fading; it comes in
//!    along the arc at both ends and stops short of the arc's centre, where lines square to it
//!    cross;
//! 5. the outer edge of the whole paved area, along its outline: each road's own shoulder and
//!    edge, and round each corner the edge going on from the road it begins at, giving way over
//!    its last metres to the edge of the road it ends at (`b_*`, its v going on from each road's).
//!
//! The lines where the roads enter (P-12, P-13, P-14) are a model of their own: see `marks`.
//!
//! The game takes that order from the names of the materials, not from the model: see `packing`.
//!
//! Every texture made here comes with a material (`*.rvmat`), the road's own with its normal and
//! specular maps laid to fit (`Shared`), so the light falls on the junction as on the roads, in
//! full detail. Only the plain paving has such maps of its own (`*_nohq`, `*_sm`), which the
//! corners take too. A texture drawn smaller than the road's is averaged, not sampled,
//! so it does not glitter.
//!
//! Roads and junctions are cut across into the same columns (`columns`), so where a road's
//! model meets a junction their points are the same and no crack opens between them.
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
pub(super) struct Tex {
    w: usize,
    h: usize,
    rgba: Vec<u8>,
}

impl Tex {
    /// Mean colour of row `y` from u `from` to `to`.
    fn row_mean(&self, y: usize, from: f64, to: f64) -> [f64; 3] {
        let (x0, x1) = (((from * self.w as f64) as usize).min(self.w - 1), ((to * self.w as f64) as usize).clamp(1, self.w));
        let mut sum = [0.0; 3];
        for x in x0..x1.max(x0 + 1) {
            let i = (y * self.w + x) * 4;
            for k in 0..3 {
                sum[k] += self.rgba[i + k] as f64;
            }
        }
        sum.map(|v| v / (x1.max(x0 + 1) - x0) as f64)
    }
    /// Mean colour of the columns from u `from` to `to`.
    pub(super) fn mean(&self, from: f64, to: f64) -> [f64; 3] {
        let (x0, x1) = (((from * self.w as f64) as usize).min(self.w - 1), ((to * self.w as f64) as usize).clamp(1, self.w));
        let mut sum = [0.0; 3];
        let mut n = 0.0f64;
        for y in (0..self.h).step_by(2) {
            for x in x0..x1.max(x0 + 1) {
                let i = (y * self.w + x) * 4;
                for k in 0..3 {
                    sum[k] += self.rgba[i + k] as f64;
                }
                n += 1.0;
            }
        }
        sum.map(|v| v / n.max(1.0))
    }
    /// The colour at (u, v), repeating both ways, from 0 to 1.
    pub(super) fn texel(&self, u: f64, v: f64) -> [f64; 3] {
        let at = |t: f64, n: usize| {
            let x = t.rem_euclid(1.0) * n as f64 - 0.5;
            let i = x.floor();
            ((i as isize).rem_euclid(n as isize) as usize, (i as isize + 1).rem_euclid(n as isize) as usize, x - i)
        };
        let ((x0, x1, a), (y0, y1, b)) = (at(u, self.w), at(v, self.h));
        let px = |x: usize, y: usize, k: usize| self.rgba[(y * self.w + x) * 4 + k] as f64;
        std::array::from_fn(|k| ((px(x0, y0, k) * (1.0 - a) + px(x1, y0, k) * a) * (1.0 - b) + (px(x0, y1, k) * (1.0 - a) + px(x1, y1, k) * a) * b) / 255.0)
    }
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

/// Which of a road's maps an image is made from: its colour (with what lets the ground show
/// through), its normal map or its specular map. Only the colour fades out; the normal map's
/// sideways tilt turns round where the paving is mirrored.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Map {
    Colour,
    Normal,
    Specular,
}

/// A road style's own maps as the game has them: its colour, the normal and specular maps its
/// material names (each with that name), and the material's text.
#[derive(Clone)]
pub(super) struct Source {
    /// The style's texture and material, which name these maps.
    name: String,
    /// The layers painted from these maps so far.
    layers: Arc<Mutex<Layers>>,
    colour: Arc<Tex>,
    normal: Option<(String, Arc<Tex>)>,
    specular: Option<(String, Arc<Tex>)>,
    material: Option<String>,
}

/// `text` with every `old` in it (any case) put as `new`.
fn replace_any_case(text: &str, old: &str, new: &str) -> String {
    let (lower, old) = (text.to_ascii_lowercase(), old.to_ascii_lowercase());
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(p) = lower[at..].find(&old) {
        out.push_str(&text[at..at + p]);
        out.push_str(new);
        at += p + old.len();
    }
    out.push_str(&text[at..]);
    out
}

/// The road textures read so far, kept for the next junctions.
pub struct Textures {
    root: PathBuf,
    /// Whether the paving of junctions is painted in the full detail of the game's textures, as
    /// it goes into the map; the editor shows it at half, which is made quickly.
    full: bool,
    cache: Mutex<HashMap<String, Option<Arc<Tex>>>>,
    /// Pictures of one's own markings, read so far, by their path.
    images: Mutex<HashMap<String, Option<Arc<Image>>>>,
    /// The pictures kept in the project.
    pictures: Mutex<crate::pictures::Pictures>,
    /// The maps of each road style read so far, by its texture and material.
    sources: Mutex<HashMap<String, Option<Source>>>,
    /// The game's textures and materials the layers were made from.
    used: Mutex<std::collections::BTreeSet<String>>,
    /// The layers painted so far, so a change to one junction or line paints again only what
    /// it changed.
    layers: Arc<Mutex<Layers>>,
}

/// One layer's textures and material as `layer` made them.
struct Layered {
    texture: String,
    material: String,
    made: Vec<(String, Arc<Image>)>,
    materials: Vec<(String, String)>,
}

/// Layers painted so far by what they were painted from, each with when it was last used.
/// The ones the last models used are kept (the models hold their images anyway); of the others,
/// those longest unused are let go past `UNUSED_KEPT` bytes of images.
#[derive(Default)]
pub(super) struct Layers {
    kept: HashMap<String, (Arc<Layered>, u64)>,
    tick: u64,
}

/// Bytes of painted layers no model uses any more, kept in case a change is taken back.
const UNUSED_KEPT: usize = 256 << 20;

fn bytes(l: &Layered) -> usize {
    l.made.iter().map(|m| m.1.rgba.len()).sum()
}

impl Layers {
    fn get(&mut self, key: &str) -> Option<Arc<Layered>> {
        let tick = self.tick;
        self.kept.get_mut(key).map(|e| {
            e.1 = tick;
            e.0.clone()
        })
    }
    fn put(&mut self, key: String, layer: Arc<Layered>) {
        self.kept.insert(key, (layer, self.tick));
    }
    /// Starts making models anew: what they use from now on is in use.
    fn start(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }
    /// Lets go of what the models made since `since` did not use, beyond `UNUSED_KEPT` bytes.
    fn settle(&mut self, since: u64) {
        let mut unused: Vec<(u64, usize, String)> = self.kept.iter().filter(|(_, v)| v.1 < since).map(|(k, v)| (v.1, bytes(&v.0), k.clone())).collect();
        let mut total: usize = unused.iter().map(|u| u.1).sum();
        unused.sort_unstable();
        for (_, b, k) in unused {
            if total <= UNUSED_KEPT {
                break;
            }
            self.kept.remove(&k);
            total -= b;
        }
    }
}

impl Textures {
    /// Reads the textures from the work drive `root`.
    pub fn new(root: &Path) -> Textures {
        Textures { root: root.to_path_buf(), full: false, cache: Default::default(), images: Default::default(), pictures: Default::default(), sources: Default::default(), used: Default::default(), layers: Default::default() }
    }

    /// Reads them from the work drive `root` to make what goes into the map.
    pub(super) fn in_full(root: &Path) -> Textures {
        Textures { full: true, ..Textures::new(root) }
    }

    /// The maps of road style `st` to paint plain paving from.
    fn paving(&self, st: &RoadStyle) -> Option<Source> {
        let src = self.source(st)?;
        if !self.full {
            return Some(src);
        }
        let name = format!("full|{}", src.name);
        let known = self.sources.lock().unwrap().get(&name).cloned();
        known.unwrap_or_else(|| {
            let s = self.read_source(st, name.clone(), 2048);
            self.sources.lock().unwrap().insert(name, s.clone());
            s
        })
    }

    /// Starts making a network's models: returns what `settled` takes when they are made.
    pub(super) fn start(&self) -> u64 {
        self.layers.lock().unwrap().start()
    }

    /// The models begun with `start` are made: painted layers they did not use are let go,
    /// all but the latest few.
    pub(super) fn settled(&self, since: u64) {
        self.layers.lock().unwrap().settle(since);
    }

    /// The pictures kept in the project, which markings name as `project:<name>`.
    pub fn set_pictures(&self, pictures: &crate::pictures::Pictures) {
        let mut mine = self.pictures.lock().unwrap();
        if *mine != *pictures {
            *mine = pictures.clone();
        }
    }

    /// The maps of road style `st`: its texture, and the normal and specular maps of its
    /// material (stages 1 and 2) when that is a text file that names them.
    pub(super) fn source(&self, st: &RoadStyle) -> Option<Source> {
        let name = format!("{}|{}", st.texture.trim().to_ascii_lowercase(), st.material.trim().to_ascii_lowercase());
        let known = self.sources.lock().unwrap().get(&name).cloned();
        let s = known.unwrap_or_else(|| {
            let s = self.read_source(st, name.clone(), 1024);
            self.sources.lock().unwrap().insert(name, s.clone());
            s
        });
        if let Some(src) = &s {
            let file = |n: &str| Path::new(n.trim().trim_start_matches(['\\', '/'])).with_extension("paa").to_string_lossy().to_ascii_lowercase();
            let mut used = self.used.lock().unwrap();
            used.insert(file(&st.texture));
            if src.material.is_some() {
                used.insert(st.material.trim().trim_start_matches(['\\', '/']).to_ascii_lowercase());
            }
            for (n, _) in src.normal.iter().chain(&src.specular) {
                used.insert(file(n));
            }
        }
        s
    }

    /// The game's textures and materials (paths on the work drive) that the textures and
    /// materials made so far come from.
    pub fn used(&self) -> Vec<String> {
        self.used.lock().unwrap().iter().cloned().collect()
    }

    fn read_source(&self, st: &RoadStyle, name: String, most: u32) -> Option<Source> {
        let colour = self.read(&st.texture, most)?;
        let text = std::fs::read(self.root.join(st.material.trim().trim_start_matches(['\\', '/']))).ok().and_then(|b| String::from_utf8(b).ok()).filter(|t| t.to_ascii_lowercase().contains("stage1"));
        let stages = text.as_ref().map(|t| forest_core::rvmat::material(&st.material, &forest_core::rvmat::parse_text(t.as_bytes())).stages).unwrap_or_default();
        let stage = |k: usize| {
            let name = stages.get(k)?.texture.trim().to_string();
            if name.is_empty() || name.starts_with('#') {
                return None;
            }
            let t = self.read(&name, most)?;
            Some((name, t))
        };
        let (normal, specular) = (stage(1), stage(2));
        Some(Source { name, layers: self.layers.clone(), colour, normal, specular, material: text })
    }

    /// A picture for a marking of one's own: a texture on the work drive (`path` relative to it)
    /// or any image file, at sides of a power of two up to 1024, as the game takes them.
    pub(super) fn image(&self, path: &str) -> Option<Arc<Image>> {
        let key = path.trim().to_ascii_lowercase();
        if let Some(i) = self.images.lock().unwrap().get(&key) {
            return i.clone();
        }
        let rgba = match crate::pictures::name_in(path.trim()) {
            // Kept in the project: never cached when missing, it may come with the next change.
            Some(name) => {
                let bytes = self.pictures.lock().unwrap().get(name).cloned()?;
                crate::pictures::decode(name, &bytes)
            }
            None => {
                let given = Path::new(path.trim());
                let file = if given.is_absolute() { given.to_path_buf() } else { self.root.join(path.trim().trim_start_matches(['\\', '/'])) };
                std::fs::read(&file).ok().and_then(|b| crate::pictures::decode(&file.to_string_lossy(), &b))
            }
        };
        let image = rgba.filter(|i| i.width() > 0 && i.height() > 0).map(|i| {
            let side = |v: u32| v.next_power_of_two().min(1024).max(4);
            let (w, h) = (side(i.width()), side(i.height()));
            let i = if (w, h) == i.dimensions() { i } else { image::imageops::resize(&i, w, h, image::imageops::FilterType::Lanczos3) };
            Arc::new(Image { width: w, height: h, rgba: i.into_raw() })
        });
        self.images.lock().unwrap().insert(key, image.clone());
        image
    }

    /// The ground of a tunnel's end as `tunnel::paint` paints it, from `lo` on; kept while it is
    /// in use, as the other layers.
    pub(super) fn ground(&self, look: &super::structure::Look, folder: &str, lo: P, size: P) -> (String, Arc<Image>) {
        let key = format!("ground|{folder}|{lo:?}|{size:?}|{:016x}", fnv(format!("{look:?}").as_bytes()));
        let found = self.layers.lock().unwrap().get(&key);
        let l = found.unwrap_or_else(|| {
            let image = Arc::new(super::tunnel::paint(self, look, lo, size));
            let texture = format!("{folder}\\g_{:016x}_co.paa", fnv(&image.rgba));
            let l = Arc::new(Layered { texture: texture.clone(), material: String::new(), made: vec![(texture, image)], materials: Vec::new() });
            self.layers.lock().unwrap().put(key, l.clone());
            l
        });
        l.made[0].clone()
    }

    /// The texture of a surface of the ground, as small as still shows it `pixels` across, and
    /// its mean colour (0 to 1).
    pub(super) fn surface(&self, name: &str, pixels: f64) -> Option<(Arc<Tex>, [f64; 3])> {
        let mut t = self.get(name)?;
        self.used.lock().unwrap().insert(Path::new(name.trim().trim_start_matches(['\\', '/'])).with_extension("paa").to_string_lossy().to_ascii_lowercase());
        while t.w as f64 * 0.5 >= pixels && t.w >= 16 && t.h >= 16 && t.w % 2 == 0 && t.h % 2 == 0 {
            let (w, h) = (t.w / 2, t.h / 2);
            let px = |x: usize, y: usize, k: usize| t.rgba[(y * t.w + x) * 4 + k] as u16;
            let rgba = (0..w * h * 4)
                .map(|i| {
                    let (x, y, k) = (i / 4 % w * 2, i / 4 / w * 2, i % 4);
                    ((px(x, y, k) + px(x + 1, y, k) + px(x, y + 1, k) + px(x + 1, y + 1, k) + 2) / 4) as u8
                })
                .collect();
            t = Arc::new(Tex { w, h, rgba });
        }
        let mean = t.mean(0.0, 1.0).map(|v| v / 255.0);
        Some((t, mean))
    }

    fn get(&self, name: &str) -> Option<Arc<Tex>> {
        self.read(name, 1024)
    }

    /// The texture `name`, at sides of at most `most`.
    fn read(&self, name: &str, most: u32) -> Option<Arc<Tex>> {
        let key = format!("{most}|{}", name.trim().to_ascii_lowercase());
        if let Some(t) = self.cache.lock().unwrap().get(&key) {
            return t.clone();
        }
        let file = self.root.join(name.trim().trim_start_matches(['\\', '/'])).with_extension("paa");
        let t = std::fs::read(file).ok().and_then(|b| forest_core::paa::decode(&b, most).ok()).filter(|t| t.width > 1 && t.height > 1).map(|t| Arc::new(Tex { w: t.width as usize, h: t.height as usize, rgba: t.rgba }));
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

/// A `w` by `h` image with each pixel from `f(x, y)`, its rows painted on all cores.
pub(super) fn paint(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4] + Sync) -> Image {
    use rayon::prelude::*;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    rgba.par_chunks_mut((w * 4).max(1) as usize).enumerate().for_each(|(y, row)| {
        for x in 0..w {
            row[x as usize * 4..x as usize * 4 + 4].copy_from_slice(&f(x, y as u32));
        }
    });
    Image { width: w, height: h, rgba }
}

/// The mean of `f` over an `nx` by `ny` grid of points across a pixel (each from -0.5 to 0.5),
/// so a texture drawn smaller than it is does not glitter.
fn average(nx: usize, ny: usize, f: impl Fn(f64, f64) -> [f32; 4]) -> [f32; 4] {
    let mut sum = [0.0f32; 4];
    for j in 0..ny {
        for i in 0..nx {
            let px = f((i as f64 + 0.5) / nx as f64 - 0.5, (j as f64 + 0.5) / ny as f64 - 0.5);
            for k in 0..4 {
                sum[k] += px[k];
            }
        }
    }
    sum.map(|v| v / (nx * ny) as f32)
}

/// How many samples a pixel `size` wide needs where the texture's own are `texel` wide.
fn samples(size: f64, texel: f64) -> usize {
    ((size / texel.max(1e-9)).ceil() as usize).clamp(1, 4)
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
    /// A strip through rows across a road: each its left and right point (as the road's line
    /// runs), their u, and their v. Each row is cut at the columns `cols` (u) between its ends.
    fn road_strip(&mut self, rows: &[Row], cols: &[f64]) {
        let mut last: Option<Vec<u32>> = None;
        // The least u between columns, for points `APART` metres apart.
        let least = rows.first().map_or(0.0, |(l, r, ul, ur, ..)| APART * (ur - ul).abs() as f64 / len(sub(*r, *l)).max(0.01));
        for &(l, r, ul, ur, vl, vr) in rows {
            let (lo, hi) = (ul.min(ur) as f64, ul.max(ur) as f64);
            let mut inner: Vec<f64> = Vec::new();
            for u in cols.iter().copied().filter(|u| *u < hi - least) {
                if u > inner.last().copied().unwrap_or(lo) + least {
                    inner.push(u);
                }
            }
            if ul > ur {
                inner.reverse();
            }
            let us: Vec<f64> = std::iter::once(ul as f64).chain(inner).chain(std::iter::once(ur as f64)).collect();
            let ids: Vec<u32> = us
                .iter()
                .map(|u| {
                    let t = if (ur - ul).abs() < 1e-9 { 0.0 } else { (u - ul as f64) / (ur - ul) as f64 };
                    self.point(add(l, mul(sub(r, l), t)), [*u as f32, vl + (vr - vl) * t as f32])
                })
                .collect();
            if let Some(prev) = last.as_ref().filter(|p| p.len() == ids.len()) {
                for c in 1..ids.len() {
                    self.tri(prev[c - 1], prev[c], ids[c]);
                    self.tri(prev[c - 1], ids[c], ids[c - 1]);
                }
            }
            last = Some(ids);
        }
    }
}

/// A row across a road: its left and right point, their u, and their v.
pub(super) type Row = (P, P, f32, f32, f32, f32);

/// How far apart the points of a road's model must be, m. The game moves points of the same
/// model nearer than about a third of a metre onto one another, also those of different layers,
/// and leaves their texture coordinates: that tears holes and smears the texture (measured in
/// the game).
const APART: f64 = 0.36;

/// Moves points of the layers nearer than `APART` onto one another as the game would, but with
/// the texture moved along, and the edges seen (at the `cuts`, the roads' and the corners' edge
/// bands) left where they are.
fn settle(groups: &mut [Group], cuts: &[(P, P)]) {
    let at_cut = |p: P| {
        cuts.iter().any(|(a, b)| {
            let ab = sub(*b, *a);
            let t = (dot(sub(p, *a), ab) / dot(ab, ab).max(1e-9)).clamp(0.0, 1.0);
            len(sub(p, add(*a, mul(ab, t)))) < 1e-3
        })
    };
    let rank = |g: &Group| match painted_kind(&g.texture) {
        Some("b_") => 1,
        // The edges that go on along the roads, laid over everything else.
        None if g.lift > 0.0295 => 1,
        Some("p_") => 3,
        _ => 2,
    };
    let mut order: Vec<(usize, usize, usize)> = groups.iter().enumerate().flat_map(|(k, g)| g.pts.iter().enumerate().map(move |(i, _)| (k, i))).map(|(k, i)| (if at_cut(groups[k].pts[i]) { 0 } else { rank(&groups[k]) }, k, i)).collect();
    order.sort();
    let mut kept: Vec<P> = Vec::new();
    let mut moved: Vec<Vec<P>> = groups.iter().map(|g| g.pts.clone()).collect();
    for (_, k, i) in order {
        let p = groups[k].pts[i];
        match kept.iter().map(|q| (len(sub(*q, p)), *q)).min_by(|a, b| a.0.total_cmp(&b.0)) {
            Some((d, q)) if d < APART => moved[k][i] = q,
            _ => kept.push(p),
        }
    }
    for (g, to) in groups.iter_mut().zip(moved) {
        // Where a point goes, the texture is that of the face it goes into.
        let mut uv = g.uv.clone();
        let mut best = vec![f64::MIN; g.pts.len()];
        for t in &g.tris {
            let [a, b, c] = t.map(|i| g.pts[i as usize]);
            let area = cross(sub(b, a), sub(c, a));
            for &i in t {
                let p = to[i as usize];
                let w = [cross(sub(c, b), sub(p, b)) / area, cross(sub(a, c), sub(p, c)) / area, cross(sub(b, a), sub(p, a)) / area];
                let inside = w.iter().copied().fold(f64::MAX, f64::min);
                if inside > best[i as usize] {
                    best[i as usize] = inside;
                    uv[i as usize] = std::array::from_fn(|k| (0..3).map(|v| w[v] * g.uv[t[v] as usize][k] as f64).sum::<f64>() as f32);
                }
            }
        }
        if painted_kind(&g.texture).is_some_and(|k| k != "p_") {
            uv.iter_mut().for_each(|uv| *uv = uv.map(|x| x.clamp(0.0, 1.0)));
        }
        (g.pts, g.uv) = (to, uv);
        let pts = &g.pts;
        g.tris.retain(|t| {
            let [a, b, c] = t.map(|i| pts[i as usize]);
            cross(sub(b, a), sub(c, a)) > 1e-4
        });
    }
}

/// The kind of a texture painted for a junction (`b_`, `c_`, `e_`, `p_` or `s_`).
fn painted_kind(texture: &str) -> Option<&'static str> {
    let file = texture.contains(MODEL_FOLDER).then(|| texture.rsplit('\\').next())??;
    ["b_", "c_", "e_", "p_", "s_"].into_iter().find(|k| file.starts_with(k))
}

/// The u a road `width` wide is cut at across: where its texture's shoulder, edge line and
/// plain band begin, and every two metres or so between. Roads and junctions use the same, so
/// where they meet their points are the same.
pub(super) fn columns(width: f64) -> Vec<f64> {
    let mut u = vec![0.0, PAVED, PLAIN.0];
    let inner = 1.0 - 2.0 * PLAIN.0;
    let n = ((inner * width / STEP).ceil() as usize).max(1);
    u.extend((1..n).map(|k| PLAIN.0 + inner * k as f64 / n as f64));
    u.extend([1.0 - PLAIN.0, 1.0 - PAVED, 1.0]);
    u
}

/// The points, texture coordinates and triangles of a strip of rows cut at `cols`.
pub(super) fn strip_mesh(rows: &[Row], cols: &[f64]) -> (Vec<P>, Vec<[f32; 2]>, Vec<[u32; 3]>) {
    let mut g = Group::new("", "", 0.0);
    g.road_strip(rows, cols);
    (g.pts, g.uv, g.tris)
}

/// The polygon `poly` (anticlockwise) moved in by `by` metres: each corner along the line
/// halfway between its two sides.
fn inset_polygon(poly: &[P], by: f64) -> Vec<P> {
    let mut pts: Vec<P> = Vec::with_capacity(poly.len());
    for p in poly {
        if pts.last().is_none_or(|q| len(sub(*p, *q)) > 1e-4) {
            pts.push(*p);
        }
    }
    while pts.len() > 2 && len(sub(pts[0], pts[pts.len() - 1])) <= 1e-4 {
        pts.pop();
    }
    let n = pts.len();
    if n < 3 {
        return Vec::new();
    }
    (0..n)
        .map(|i| {
            let (prev, p, next) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let (n1, n2) = (left(unit(sub(p, prev))), left(unit(sub(next, p))));
            let sum = add(n1, n2);
            let b = if len(sum) < 1e-6 { n1 } else { unit(sum) };
            add(p, mul(b, by / dot(b, n1).max(0.35)))
        })
        .collect()
}

/// Distances from `from` to `to` at most `STEP` apart, both included.
fn stations(from: f64, to: f64) -> Vec<f64> {
    let n = ((to - from).abs() / STEP).ceil().max(1.0) as usize;
    (0..=n).map(|k| from + (to - from) * k as f64 / n as f64).collect()
}

/// Whether roads of `family` are asphalt (or city streets), not gravel or dirt.
pub(super) fn paved(family: &str) -> bool {
    let b = dayz_road_tool::roads::base_family(family);
    b.starts_with("asf") || b.starts_with("city")
}

/// FNV-1a, as the model names are made.
pub(super) fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x0100_0000_01b3))
}

/// Paints one layer's maps with `draw` from the road style's own and names them after the
/// colour: `<stem>_ca.paa`, the normal and specular maps `<stem>_nohq.paa` and `<stem>_sm.paa`,
/// and `<stem>.rvmat`, the style's material using them, so the light falls on the layer as on
/// the road. Returns the texture and the material its faces take.
pub(super) fn layer(src: &Source, material: &str, folder: &str, prefix: &str, key: &str, draw: &(dyn Fn(&Tex, Map) -> Image + Sync), shared: Option<&Shared>, made: &mut Vec<(String, Arc<Image>)>, materials: &mut Vec<(String, String)>) -> (String, String) {
    // Painted before from the same maps the same way: taken as it was.
    let id = format!("{}|{material}|{folder}|{prefix}|{key}", src.name);
    let found = src.layers.lock().unwrap().get(&id);
    let l = found.unwrap_or_else(|| {
        let l = Arc::new(paint_layer(src, material, folder, prefix, draw, shared));
        src.layers.lock().unwrap().put(id, l.clone());
        l
    });
    made.extend(l.made.iter().cloned());
    materials.extend(l.materials.iter().cloned());
    (l.texture.clone(), l.material.clone())
}

/// Where a layer lies on maps that are there already: its normal and specular maps are then not
/// painted again but taken from there, in their full detail. At `[x, y]` of the layer (0 to 1)
/// lies `at + x * across + y * down` of them.
pub(super) struct Shared {
    /// The colour texture whose maps they are, painted before; or else the road style's own.
    of: Option<String>,
    at: P,
    across: P,
    down: P,
}

impl Shared {
    /// `text`, a material, with all its stages laid so.
    fn lay(&self, text: &str) -> String {
        let text = [("aside", self.across), ("up", self.down), ("pos", self.at.map(|v| v.rem_euclid(1.0)))].iter().fold(text.to_string(), |text, (key, v)| {
            let key = format!("{key}[]");
            let mut parts = text.split(key.as_str());
            let mut out = parts.next().unwrap_or_default().to_string();
            for rest in parts {
                let end = rest.find(';').unwrap_or(0);
                out += &format!("{key} = {{{:.6}, {:.6}, 0}}{}", v[0], v[1], &rest[end..]);
            }
            out
        });
        text
    }
}

fn paint_layer(src: &Source, material: &str, folder: &str, prefix: &str, draw: &(dyn Fn(&Tex, Map) -> Image + Sync), shared: Option<&Shared>) -> Layered {
    if let (Some(shared), Some(text)) = (shared, &src.material) {
        let colour = draw(&src.colour, Map::Colour);
        let stem = format!("{folder}\\{prefix}_{:016x}", fnv(&colour.rgba));
        let mut text = shared.lay(text);
        if let Some(stem) = shared.of.as_ref().and_then(|t| t.strip_suffix("_ca.paa")) {
            for (stage, suffix) in [(&src.normal, "_nohq"), (&src.specular, "_sm")] {
                if let Some((old, _)) = stage {
                    text = replace_any_case(&text, old, &format!("{stem}{suffix}.paa"));
                }
            }
        }
        let (texture, name) = (format!("{stem}_ca.paa"), format!("{stem}.rvmat"));
        return Layered { texture: texture.clone(), material: name.clone(), made: vec![(texture, Arc::new(colour))], materials: vec![(name, text)] };
    }
    // The maps at once, each on all cores.
    let ((colour, normal), specular) = rayon::join(|| rayon::join(|| draw(&src.colour, Map::Colour), || src.normal.as_ref().map(|(_, t)| draw(t, Map::Normal))), || src.specular.as_ref().map(|(_, t)| draw(t, Map::Specular)));
    let stem = format!("{folder}\\{prefix}_{:016x}", fnv(&colour.rgba));
    let texture = format!("{stem}_ca.paa");
    let mut made = vec![(texture.clone(), Arc::new(colour))];
    let Some(mut text) = src.material.clone() else { return Layered { texture, material: material.to_string(), made, materials: Vec::new() } };
    for (stage, image, suffix) in [(&src.normal, normal, "_nohq"), (&src.specular, specular, "_sm")] {
        if let (Some((old, _)), Some(image)) = (stage, image) {
            let name = format!("{stem}{suffix}.paa");
            text = replace_any_case(&text, old, &name);
            made.push((name, Arc::new(image)));
        }
    }
    let name = format!("{stem}.rvmat");
    Layered { texture, material: name.clone(), made, materials: vec![(name, text)] }
}

/// An image of one colour, `rgba`.
pub(super) fn flat(rgba: [u8; 4]) -> Image {
    Image { width: 8, height: 8, rgba: rgba.repeat(64) }
}

/// Metres of road the plain paint is spread over before it repeats, across and along.
pub(super) const PAINT: P = [1.0, 4.0];

/// Paint worn as the game's own crossings are: its colour at a place and how much of it is left
/// there. It wears off in patches, down to the grains of the asphalt; `noise(scale, octaves)` is
/// noise at that place, of `scale` waves a metre.
pub(super) fn worn(noise: impl Fn(f32, u32) -> f32) -> ([f32; 3], f32) {
    let patches = noise(1.4, 3);
    let ragged = noise(7.0, 3);
    let grain = noise(60.0, 2);
    let left = 0.24 + 1.5 * patches + 0.8 * ragged + 0.9 * grain;
    let shade = 1.0 + 0.1 * ragged + 0.08 * grain;
    ([116.0 * shade, 114.0 * shade, 107.0 * shade], smoothstep(0.0, 0.35, left as f64) as f32 * 0.92)
}

/// The plain paint of lines and crossings, `PAINT` metres of it, the same at its opposite edges.
pub(super) fn paint_image() -> Arc<Image> {
    static MADE: std::sync::OnceLock<Arc<Image>> = std::sync::OnceLock::new();
    MADE.get_or_init(|| {
        let (w, h) = (256u32, 1024u32);
        let noise = Perlin::new(7);
        let image = paint(w, h, |px, py| {
            let (x, y) = ((px as f32 + 0.5) / w as f32, (py as f32 + 0.5) / h as f32);
            let (lx, ly) = (PAINT[0] as f32, PAINT[1] as f32);
            let (rgb, left) = worn(|scale, octaves| {
                // The noise and itself a tile further, each fading into the other.
                let mut sum = 0.0;
                let mut whole = 0.0;
                for (wu, u) in [(1.0 - x, x), (x, x - 1.0)] {
                    for (wv, v) in [(1.0 - y, y), (y, y - 1.0)] {
                        sum += wu * wv * noise.fbm(u * lx * scale, v * ly * scale, octaves, 0.5, 2.0);
                        whole += wu * wu * wv * wv;
                    }
                }
                sum / f32::sqrt(whole)
            });
            [rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, (left * 255.0) as u8]
        });
        Arc::new(image)
    })
    .clone()
}

/// The end of a road fading out: its texture from v `from[0]` to `to[0]` at u 0 and from
/// `from[1]` to `to[1]` at u 1 (an end cut at a slant), see-through towards `to` with noise.
/// Its shoulders go first, over the first `shoulders` of the way, where a road coming in
/// whole would otherwise lay its edge over the paving beside it.
fn end_image(t: &Tex, map: Map, from: [f64; 2], to: [f64; 2], shoulders: f64, seed: u64) -> Image {
    let span = (to[0] - from[0]).abs().max((to[1] - from[1]).abs());
    let rows = (span * t.h as f64).ceil() as u32;
    let h = rows.next_power_of_two().clamp(16, LONGEST);
    let w = t.w as u32;
    let ny = samples(rows as f64 / h as f64, 1.0);
    let noise = Perlin::new(seed);
    paint(w, h, |x, y| {
        let k = (y as f64 + 0.5) / h as f64;
        let x = x as usize;
        let u = (x as f64 + 0.5) / w as f64;
        let (v0, v1) = (from[0] + (from[1] - from[0]) * u, to[0] + (to[1] - to[0]) * u);
        let px = average(1, ny, |_, dy| t.pixel(x, v0 + (v1 - v0) * (k + dy / h as f64)));
        let wobble = noise.fbm(x as f32 / 40.0, y as f32 * rows as f32 / h as f32 / 40.0, 3, 0.5, 2.0) as f64;
        let inner = smoothstep(0.0, PLAIN.0 + 0.04, u.min(1.0 - u));
        let edge = 1.0 - smoothstep(0.0, shoulders.max(1e-3), k + wobble * 0.05);
        let keep = if map == Map::Colour { (1.0 - smoothstep(0.2, 1.0, k + wobble * 0.3)) * (inner + (1.0 - inner) * edge) } else { 1.0 };
        [px[0] as u8, px[1] as u8, px[2] as u8, (px[3] as f64 * keep) as u8]
    })
}

/// The band of a road texture with no markings and no wheel tracks (u), for paving that bends
/// round a corner: the band beside the centre line has darker tracks, which bent round the arc
/// would look like a second edge.
const EVEN: (f64, f64) = (0.36, 0.46);

/// Bands laid beside each other before the paving repeats.
const BANDS: f64 = 8.0;

/// Plain paving from a road texture `width` metres wide: its even band laid side by side from
/// different places along the road, at the road's own scale, brought to the colour of the road's
/// whole asphalt.
struct Even<'a> {
    t: &'a Tex,
    width: f64,
    /// The colour of the whole asphalt (for normals, level).
    road: [f64; 3],
    /// For each row of the texture: what brings the band to the colour of the whole asphalt.
    /// Row by row, so dark patches that cross the band do not become stripes.
    gain: Vec<[f64; 3]>,
    /// For each column of the band: what evens out its wheel tracks and edges, which would
    /// become stripes along it.
    column: Vec<[f64; 3]>,
}

impl<'a> Even<'a> {
    fn new(t: &'a Tex, map: Map, width: f64) -> Self {
        let mut road = t.mean(PLAIN.0, 1.0 - PLAIN.0);
        if map == Map::Normal {
            // Level on the whole: a tilt would become a step in the light.
            (road[0], road[1]) = (128.0, 128.0);
        }
        let gain = (0..t.h)
            .map(|y| {
                let band = t.row_mean(y, EVEN.0, EVEN.1);
                std::array::from_fn(|k| (road[k] / band[k].max(1.0)).clamp(0.5, 2.0))
            })
            .collect();
        let band = t.mean(EVEN.0, EVEN.1);
        let (x0, x1) = ((EVEN.0 * t.w as f64) as usize, ((EVEN.1 * t.w as f64) as usize).max((EVEN.0 * t.w as f64) as usize + 1));
        let column = (x0..x1)
            .map(|x| {
                let m = t.mean(x as f64 / t.w as f64, (x + 1) as f64 / t.w as f64);
                std::array::from_fn(|k| (band[k] / m[k].max(1.0)).clamp(0.5, 2.0))
            })
            .collect();
        Even { t, width, road, gain, column }
    }
    /// Metres across before the paving repeats.
    fn period(&self) -> f64 {
        BANDS * (EVEN.1 - EVEN.0) * self.width
    }
    /// The colour `at` metres across, at v: two rows of bands laid side by side, each from
    /// another place along the road and half a band on from the other, each fading out where its
    /// bands meet. So no line shows there, and no pattern repeats next to itself.
    fn pixel(&self, at: f64, v: f64) -> [f32; 4] {
        let w = EVEN.1 - EVEN.0;
        let x0 = (EVEN.0 * self.t.w as f64) as usize;
        let h = self.t.h;
        let bands = at / (self.width * w);
        let (mut sum, mut alpha, mut squares) = ([0.0; 3], 0.0, 0.0);
        for copy in 0..2 {
            let q = bands + copy as f64 * 0.5;
            let (band, t) = (q.floor(), q - q.floor());
            let part = (std::f64::consts::PI * t).sin().powi(2);
            if part < 1e-4 {
                continue;
            }
            // By whole rows of the texture: between two rows it would be smeared.
            let v = v + ((band.rem_euclid(BANDS) * 2.0 + copy as f64) * 0.618034 * h as f64).round() / h as f64;
            let x = (((EVEN.0 + w * t) * self.t.w as f64) as usize).min(self.t.w - 1);
            let px = self.t.pixel(x, v);
            let col = self.column[x.saturating_sub(x0).min(self.column.len() - 1)];
            let y = v.rem_euclid(1.0) * h as f64 - 0.5;
            let f = y - y.floor();
            let (a, b) = (&self.gain[(y.floor() as isize).rem_euclid(h as isize) as usize], &self.gain[(y.floor() as isize + 1).rem_euclid(h as isize) as usize]);
            for k in 0..3 {
                sum[k] += part * (px[k] as f64 * col[k] * (a[k] + (b[k] - a[k]) * f) - self.road[k]);
            }
            alpha += part * px[3] as f64;
            squares += part * part;
        }
        // As rough as either: mixing two would smooth them.
        let rough = f64::sqrt(squares).max(1e-6);
        let [r, g, b] = std::array::from_fn(|k| (self.road[k] + sum[k] / rough).clamp(0.0, 255.0) as f32);
        [r, g, b, alpha as f32]
    }
    /// One repeat of the paving across (x) and down (y), to lay with texture coordinates that
    /// repeat.
    fn image(&self) -> Image {
        let texel = self.width / self.t.w as f64;
        let w = ((self.period() / texel).ceil() as u32).next_power_of_two().clamp(8, 2048);
        let h = self.t.h as u32;
        paint(w, h, |x, y| self.pixel(self.period() * (x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64).map(|c| c as u8))
    }
}

/// The paved corner of a junction fading into the roads beside it: plain paving (`Even`) from a
/// road texture `width` metres wide, laid by distance in from the corner's edge (x, `span`
/// metres) and along it (y, `length` metres, the texture repeating every `period`). `rows`
/// says, along the edge, how far in it is solid and where it has faded out: (metres along,
/// solid to, end), in order; between them it fades with noise. At both ends of the edge, where
/// it leaves the roads' own edges, it comes in over a metre or so, so no line shows across
/// them. It also comes in over its first `under` metres from the edge, below the edge band,
/// whose ragged asphalt may not cover it there.
fn corner_image(t: &Tex, map: Map, width: f64, span: f64, length: f64, period: f64, rows: &[(f64, f64, f64)], under: f64, seed: u64) -> Image {
    let even = Even::new(t, map, width);
    let texel = width / t.w as f64;
    let w = ((span / texel).ceil() as u32).next_power_of_two().clamp(16, 2048);
    let h = ((length / period * t.h as f64).ceil() as u32).next_power_of_two().clamp(16, LONGEST);
    let (dx, dy) = (span / w as f64, length / h as f64);
    let (nx, ny) = (samples(dx, texel), samples(dy, period / t.h as f64));
    let noise = Perlin::new(seed);
    paint(w, h, |x, y| {
        let along = length * (y as f64 + 0.5) / h as f64;
        let i = rows.partition_point(|r| r.0 < along).clamp(1, rows.len().max(2) - 1);
        let (a, b) = (rows[i - 1], rows[i.min(rows.len() - 1)]);
        let f = if b.0 > a.0 { ((along - a.0) / (b.0 - a.0)).clamp(0.0, 1.0) } else { 0.0 };
        let (solid, end) = (a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f);
        {
            let at = span * (x as f64 + 0.5) / w as f64;
            let px = average(nx, ny, |ex, ey| even.pixel(at + ex * dx, (along + ey * dy) / period));
            let wobble = noise.fbm(at as f32 * 0.8, along as f32 * 0.8, 3, 0.5, 2.0) as f64;
            let fade = end - solid;
            let ends = (length / 3.0).min(1.5);
            let keep = if map != Map::Colour {
                1.0
            } else if fade < 0.05 {
                if at <= solid { 1.0 } else { 0.0 }
            } else {
                1.0 - smoothstep(0.0, 1.0, (at - solid + wobble * 0.4 * fade.min(1.0)) / fade)
            } * if map == Map::Colour { smoothstep(0.0, 1.0, (along.min(length - along) + wobble * 0.3) / ends) * smoothstep(0.0, under, at + wobble * under * 0.3) } else { 1.0 };
            [px[0] as u8, px[1] as u8, px[2] as u8, (px[3] as f64 * keep) as u8]
        }
    })
}

/// The edge band of a road texture, u from `outer` (beside its edge) to `inner`, from v `from`
/// to `to` down (y): see-through towards its outer side across (x from outer to inner), and
/// whole over the first `whole` of its length down, where the road's own edge is still beside
/// it. Where a side road comes in, the road going on across loses its edge there, so no line
/// of its edge (cracks, worn edge) runs across the side road's mouth.
fn band_image(t: &Tex, map: Map, (outer, inner): (f64, f64), from: f64, to: f64, whole: f64, seed: u64) -> Image {
    let w = (((inner - outer).abs() * t.w as f64).ceil() as u32).next_power_of_two().clamp(8, 512);
    let rows = ((to - from).abs() * t.h as f64).ceil().max(1.0);
    let h = (rows as u32).next_power_of_two().clamp(16, LONGEST);
    let ny = samples(rows / h as f64, 1.0);
    let noise = Perlin::new(seed);
    paint(w, h, |x, y| {
        let k = (y as f64 + 0.5) / h as f64;
        let f = (x as f64 + 0.5) / w as f64;
        let col = ((outer + (inner - outer) * f) * t.w as f64).clamp(0.0, t.w as f64 - 1.0) as usize;
        let px = average(1, ny, |_, dy| t.pixel(col, from + (to - from) * (k + dy / h as f64)));
        let wobble = noise.fbm(f as f32 * 3.0, (k * rows / 60.0) as f32, 3, 0.5, 2.0) as f64;
        let keep = if map == Map::Colour { smoothstep(0.05, 0.9, f + wobble * 0.12).max(1.0 - smoothstep(0.0, whole.max(1e-3), k)) } else { 1.0 };
        [px[0] as u8, px[1] as u8, px[2] as u8, (px[3] as f64 * keep) as u8]
    })
}

/// The most rows a texture painted for one place has: at the detail of the game's road textures
/// (1024 in about 10 m) enough for 40 m of road. With fewer, long edges look smeared.
const LONGEST: u32 = 4096;

/// Metres over which the edge of a corner fades out where it meets a road that comes in whole.
const EDGE_FADE: f64 = 2.0;

/// The outer edge of a corner, `length` metres along: the shoulder of a road texture across
/// (x, u from its outer edge, 0 or 1 as `outer` says, `PLAIN.0` in), its v going on from `v0`
/// by `rate` a metre down (y), as the road's own edge it goes on from; see-through with noise
/// over its first and/or last `EDGE_FADE` metres (`fade`), where it gives way to the edge of
/// the road at that end or to a road that brings its own shoulder. With `fade.2` it is the
/// edge given way to: seen only over the last metres, just as much as the other fades there
/// (made with the same `seed`), so their see-through shoulders do not show twice. Across it
/// reaches `reach` in (u), fading into the paving beside it between `PLAIN.0` and `EDGE`.
fn edge_image(t: &Tex, map: Map, outer: f64, reach: f64, length: f64, (v0, rate): (f64, f64), fade: (bool, bool, bool), seed: u64) -> Image {
    let w = ((reach * t.w as f64).ceil() as u32).next_power_of_two().clamp(8, 256);
    let rows = (length * rate.abs() * t.h as f64).ceil().max(1.0);
    let h = (rows as u32).next_power_of_two().clamp(16, LONGEST);
    let ny = samples(rows / h as f64, 1.0);
    let noise = Perlin::new(seed);
    paint(w, h, |x, y| {
        let along = length * (y as f64 + 0.5) / h as f64;
        {
            let f = reach * (x as f64 + 0.5) / w as f64;
            let u = if outer > 0.5 { 1.0 - f } else { f };
            let px = average(1, ny, |_, dy| t.pixel(((u * t.w as f64) as usize).min(t.w - 1), v0 + rate * (along + dy * length / h as f64)));
            let wobble = noise.fbm(x as f32 / w as f32 * 2.0, along as f32 * 0.8, 3, 0.5, 2.0) as f64 * 0.5;
            let mut keep = if map == Map::Colour { 1.0 - smoothstep(PLAIN.0 + 0.01, EDGE - 0.004, f + wobble * 0.01) } else { 1.0 };
            if fade.0 && map == Map::Colour {
                keep *= smoothstep(0.0, 1.0, (along + wobble) / EDGE_FADE);
            }
            if fade.1 && map == Map::Colour {
                keep *= smoothstep(0.0, 1.0, (length - along + wobble) / EDGE_FADE);
            }
            if fade.2 && map == Map::Colour {
                keep *= 1.0 - smoothstep(0.0, 1.0, (length - along + wobble) / EDGE_FADE);
            }
            [px[0] as u8, px[1] as u8, px[2] as u8, (px[3] as f64 * keep) as u8]
        }
    })
}

/// Where that edge lies on its road's own maps.
fn edge_shared(outer: f64, reach: f64, length: f64, (v0, rate): (f64, f64)) -> Shared {
    Shared { of: None, at: [outer, v0], across: [if outer > 0.5 { -reach } else { reach }, 0.0], down: [0.0, rate * length] }
}

/// The lines where road `a` enters: polygons (anticlockwise) with their texture coordinates.
/// A line lies along the edge the road enters (`mark_at`, `mark_along`), `offset` metres back
/// from it, turned by `angle`, across the incoming lane (or `length` metres, moved by `shift`):
/// the driver comes in heading `-out` and keeps right, which is the left of `out`. The lane
/// runs from the road's middle line to the edge of the paving where the line lies: across the
/// road, and in the junction (`outline`, anticlockwise, the stretches after the points `cuts`
/// being cuts across roads) on over the rounded corners beside the road (each its point and
/// arc), as far as the edge band of the junction. It is `thick` times as thick as usual.
/// Blocks and triangles keep their size and stand in a row centred on the line, as many whole
/// ones as fit; nothing goes onto the edge band of the road or the junction.
pub fn marking_polygons(a: &JunctionArm, outline: &[P], cuts: &[usize], corners: &[(P, Vec<P>)]) -> Vec<(Vec<P>, Vec<[f32; 2]>)> {
    let thick = match a.marking {
        Marking::None => return Vec::new(),
        Marking::GiveWayTriangles => 0.6,
        _ => 0.5,
    } * (a.mark_place.thick as f64).clamp(0.1, 10.0);
    let half = a.width * 0.5;
    let side = left(a.out);
    // Kept off the edge band: the road's shoulder and edge line, or the corner's.
    let margin = a.width * EDGE * 0.75;
    let reach = half - margin;
    let lane_start = 0.15;
    let along0 = a.mark_along;
    let normal0 = if dot(left(along0), a.out) >= 0.0 { left(along0) } else { mul(left(along0), -1.0) };
    let mid = (lane_start + reach) * 0.5;
    let on_mid = add(a.center, mul(side, mid));
    let facing = dot(a.out, normal0).max(0.3);
    let t = (a.mark_place.offset as f64 - dot(sub(on_mid, a.mark_at), normal0)) / facing;
    let (sin, cos) = (a.mark_place.angle as f64).to_radians().sin_cos();
    let along = [along0[0] * cos - along0[1] * sin, along0[0] * sin + along0[1] * cos];
    let normal = if dot(left(along), a.out) >= 0.0 { left(along) } else { mul(left(along), -1.0) };
    let slant = (reach - lane_start) * 0.5 * dot(along, a.out).abs() / dot(normal, a.out).abs().max(0.3);
    let t = t.min(-0.2 - thick - slant);
    let pivot = add(on_mid, mul(a.out, t));
    // How far a point is across the road from its middle line, to the coming driver's right.
    let across_of = |p: P| dot(sub(p, a.center), side);
    let slide = dot(along, side);
    if slide.abs() < 0.2 {
        return Vec::new();
    }
    let on = |x: f64, back: f64| add(add(pivot, mul(along, x)), mul(normal, back));
    // Along the line `back` metres from it towards the driver: where it is `across` the road.
    let x_at = |across: f64, back: f64| (across - across_of(on(0.0, back))) / slide;
    let inside = |poly: &[P], p: P| {
        let n = poly.len();
        let mut inside = false;
        for k in 0..n {
            let (u, v) = (poly[k], poly[(k + 1) % n]);
            if (u[1] > p[1]) != (v[1] > p[1]) && p[0] < u[0] + (v[0] - u[0]) * (p[1] - u[1]) / (v[1] - u[1]) {
                inside = !inside;
            }
        }
        inside
    };
    // In the junction: on the road (its shoulders are paved over there) or on a corner beside
    // it, away from the corners' edges.
    let in_junction = |p: P| {
        inside(outline, p)
            && (across_of(p).abs() <= half || corners.iter().any(|(point, arc)| inside(&std::iter::once(*point).chain(arc.iter().copied()).collect::<Vec<_>>(), p)))
            && (0..outline.len()).filter(|k| !cuts.contains(k)).map(|k| [outline[k], outline[(k + 1) % outline.len()]]).chain(corners.iter().flat_map(|(_, arc)| arc.windows(2).map(|w| [w[0], w[1]]))).all(|w| {
                let uv = sub(w[1], w[0]);
                let f = (dot(sub(p, w[0]), uv) / dot(uv, uv).max(1e-12)).clamp(0.0, 1.0);
                len(sub(p, add(w[0], mul(uv, f)))) >= margin
            })
    };
    // How far the paving goes along the line from the middle line, `dir` 1 or -1: across the
    // road as far as its edge band, and on through the junction as far as it is paved.
    let paved_to = |back: f64, dir: f64| -> f64 {
        let road = x_at(reach * dir * slide.signum(), back);
        let mut x = x_at(0.0, back);
        if !in_junction(on(x, back)) {
            return road;
        }
        let step = 0.05;
        while (x - x_at(0.0, back)).abs() < 60.0 && in_junction(on(x + dir * step, back)) {
            x += dir * step;
        }
        let mut gap = step;
        for _ in 0..6 {
            gap *= 0.5;
            if in_junction(on(x + dir * gap, back)) {
                x += dir * gap;
            }
        }
        if dir > 0.0 { x.max(road) } else { x.min(road) }
    };
    // Each long side of the line, from end to end.
    let row = |back: f64| -> Option<(f64, f64)> {
        let (lo, hi) = (paved_to(back, -1.0), paved_to(back, 1.0));
        let start = x_at(lane_start, back);
        let end = if slide > 0.0 { hi } else { lo };
        let (a0, b0) = (start.min(end), start.max(end));
        let shift = a.mark_place.shift as f64 * slide.signum();
        let (a1, b1) = if a.mark_place.length > 0.0 {
            let c = (a0 + b0) * 0.5 + shift;
            let h = a.mark_place.length as f64 * 0.5;
            (c - h, c + h)
        } else {
            (a0 + shift, b0 + shift)
        };
        let (a1, b1) = (a1.max(lo), b1.min(hi));
        (b1 - a1 >= 0.1).then_some((a1, b1))
    };
    let (Some(near), Some(far)) = (row(0.0), row(thick)) else { return Vec::new() };
    // The paint lies along the line at its own scale, from another place in every junction.
    let with = |poly: Vec<P>| {
        let uv = poly.iter().map(|p| [(dot(sub(*p, pivot), normal) / PAINT[0] + pivot[0].fract()) as f32, (dot(sub(*p, pivot), along) / PAINT[1] + pivot[1].fract()) as f32]).collect();
        (poly, uv)
    };
    match a.marking {
        Marking::None => Vec::new(),
        Marking::Stop => {
            // Its outer end is square, as it is painted: beside a slanting edge it would run out
            // into a spike.
            let (mut near, mut far) = (near, far);
            let long = (near.1 - near.0).max(far.1 - far.0);
            if slide > 0.0 {
                (near.1, far.1) = (near.1.min(far.1), near.1.min(far.1));
            } else {
                (near.0, far.0) = (near.0.max(far.0), near.0.max(far.0));
            }
            // As long as asked, both sides alike.
            if a.mark_place.length > 0.0 {
                if slide > 0.0 {
                    (near.0, far.0) = (near.1 - long, far.1 - long);
                } else {
                    (near.1, far.1) = (near.0 + long, far.0 + long);
                }
            }
            if near.1 <= near.0 || far.1 <= far.0 {
                return Vec::new();
            }
            vec![with(vec![on(near.0, 0.0), on(near.1, 0.0), on(far.1, thick), on(far.0, thick)])]
        }
        Marking::GiveWayBlocks | Marking::GiveWayTriangles => {
            let (size, period) = if a.marking == Marking::GiveWayBlocks { (0.5, 1.0) } else { (0.5, 0.75) };
            let (x0, x1) = (near.0.max(far.0), near.1.min(far.1));
            let count = ((x1 - x0 - size) / period).floor() + 1.0;
            if count < 1.0 {
                return Vec::new();
            }
            let first = (x0 + x1) * 0.5 - (count - 1.0) * period * 0.5;
            (0..count as usize)
                .map(|k| {
                    let m = first + k as f64 * period;
                    if a.marking == Marking::GiveWayBlocks {
                        with(vec![on(m - size * 0.5, 0.0), on(m + size * 0.5, 0.0), on(m + size * 0.5, thick), on(m - size * 0.5, thick)])
                    } else {
                        // Bases nearer the junction, points towards the driver.
                        with(vec![on(m - size * 0.5, 0.0), on(m + size * 0.5, 0.0), on(m, thick)])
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
    let paved = |a: &JunctionArm| paved(&a.family);
    // A side road of another kind than the road going on across (gravel meeting asphalt, or
    // another asphalt): it comes in whole over that road's corners and fades out on them.
    let comes_over = |k: usize| !in_pair(k) && j.through.is_some() && style(&j.arms[k]).texture != style(main).texture;
    let outline: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let mut groups: Vec<Group> = Vec::new();
    let mut made: Vec<(String, Arc<Image>)> = Vec::new();
    let mut materials: Vec<(String, String)> = Vec::new();

    // A road's cross-section `d_left`, `d_right` metres out from the middle (by its own line's
    // left and right edge), with `inset` of its width taken off each side: inside a junction the
    // outer edge is drawn along the outline instead of the road's shoulders. Before the middle
    // (less than 0) a side road coming in whole goes on straight; the others stop there.
    let row_in = |k: usize, inset: f64, d_left: f64, d_right: f64, v_left: f32, v_right: f32| -> Row {
        let a = &j.arms[k];
        let e = &lay.edges[a.index];
        let length = e.length();
        let at_dist = |d: f64| if a.starts { d } else { length - d };
        let (ul, ur) = e.u_pair();
        let heading = e.heading(at_dist(0.0));
        let back = |d: f64| if comes_over(k) { mul(if a.starts { heading } else { mul(heading, -1.0) }, d.min(0.0)) } else { [0.0, 0.0] };
        let (left_edge, across_l) = e.section_ext(at_dist(d_left));
        let (left_edge, across_l) = (add(left_edge, back(d_left)), add(across_l, back(d_left)));
        let (across_r, right_edge) = e.section_ext(at_dist(d_right));
        let (across_r, right_edge) = (add(across_r, back(d_right)), add(right_edge, back(d_right)));
        let lerp = |p: P, q: P, t: f64| add(p, mul(sub(q, p), t));
        let lerpf = |a: f32, b: f32, t: f64| a + (b - a) * t as f32;
        (lerp(left_edge, across_l, inset), lerp(right_edge, across_r, inset), lerpf(ul, ur, inset), lerpf(ur, ul, inset), v_left, v_right)
    };
    // The road whose texture a corner takes: the side road's, as it widens into the junction;
    // but by a side road of another kind, the road going on across (that side road comes in
    // over it).
    let corner_road = |c: &super::Corner| {
        let (ia, ib) = c.arms;
        match (in_pair(ia), in_pair(ib)) {
            (true, false) if comes_over(ib) => ia,
            (false, true) if comes_over(ia) => ib,
            (true, false) => ib,
            (false, true) => ia,
            _ if j.arms[ia].width >= j.arms[ib].width => ia,
            _ => ib,
        }
    };

    // 1. Under everything, plain paving of the main road over the whole junction, kept in from
    // its outer edge (where the roads' shoulders let the ground show): the roads fade out onto
    // it, and no gap can open between them.
    if let Some(src) = textures.and_then(|t| t.paving(style(main))) {
        let ms = style(main);
        let width = ms.width as f64;
        // Under the edge band of the narrowest road too.
        let keep_in = j.arms.iter().map(|a| (PLAIN.0 - 0.01) * a.width).fold(f64::MAX, f64::min).max(0.3);
        let inner = inset_polygon(&outline, keep_in);
        if inner.len() >= 3 {
            let (name, material) = layer(&src, &ms.material, &folder, "p", &format!("{width:?}"), &|t, map| Even::new(t, map, width).image(), None, &mut made, &mut materials);
            let period = BANDS * (EVEN.1 - EVEN.0) * width;
            let mut g = Group::new(&name, &material, 0.005);
            let (along, across) = (main.out, left(main.out));
            let even_uv = |p: P| [(dot(sub(p, center), across) / period) as f32, (dot(sub(p, center), along) / ms.period as f64) as f32];
            let ids: Vec<u32> = inner.iter().map(|p| g.point(*p, even_uv(*p))).collect();
            for t in triangulate(&inner) {
                g.tri(ids[t[0] as usize], ids[t[1] as usize], ids[t[2] as usize]);
            }
            // Out to the cuts too: the game loses a narrow face of the layers above now and then
            // as it lays them on the terrain, and the grass would show there.
            for a in 0..j.arms.len() {
                let (p, q) = (outline[j.cuts[a]], outline[(j.cuts[a] + 1) % outline.len()]);
                let (way, wide) = (unit(sub(q, p)), len(sub(q, p)));
                let side = keep_in.min(wide * 0.4);
                let inwards = mul(left(way), keep_in + 0.3);
                let (p, q) = (add(p, mul(way, side)), add(p, mul(way, wide - side)));
                let ids = [p, q, add(q, inwards), add(p, inwards)].map(|p| g.point(p, even_uv(p)));
                g.tri(ids[0], ids[1], ids[2]);
                g.tri(ids[0], ids[2], ids[3]);
            }
            groups.push(g);
        }
    }

    // Where the corners beside road `k` begin, the further: from there out, the corners lie
    // under its shoulders.
    let corners_from = |k: usize| {
        j.corners
            .iter()
            .filter_map(|c| match c.arms {
                (x, _) if x == k => Some(c.arc[0]),
                (_, y) if y == k => c.arc.last().copied(),
                _ => None,
            })
            .map(|p| dot(sub(p, center), j.arms[k].out))
            .fold(0.0, f64::max)
    };

    let has_base = textures.is_some_and(|t| t.get(&style(main).texture).is_some());
    // 2. The main road straight across, along both roads' lines to the middle: from where its
    // edge band ends (as far as the edge along the outline reaches, so its edge lines never
    // show where side roads come in). Its edge band, out to there, goes on beside it as it is
    // until a corner begins; from there in, where a side road comes in, it fades into the
    // paving under the junction.
    if let Some(t) = j.through {
        let s = style(main);
        let src = textures.and_then(|tx| tx.source(s));
        let mut g = Group::new(&s.texture, &s.material, 0.01);
        let mut mouths: Vec<Group> = Vec::new();
        for k in [j.main, t] {
            let a = &j.arms[k];
            let e = &lay.edges[a.index];
            let length = e.length();
            let at = |d: f64| if a.starts { d } else { length - d };
            let v_of = |d: f64| e.v_at(at(d)) as f32;
            let cut_dist = if a.starts { e.from } else { length - e.to };
            let rows: Vec<Row> = stations(cut_dist, 0.0).into_iter().map(|d| row_in(k, EVEN.0, d, d, v_of(d), v_of(d))).collect();
            g.road_strip(&rows, &columns(a.width));
            for line_left in [true, false] {
                // The band beside the road's own left or right edge, from its edge band's start
                // to the plain middle.
                let band = |d: f64, (u0, u1): (f32, f32), (v0, v1): (f32, f32)| -> Row {
                    let (o, i) = (row_in(k, PLAIN.0, d, d, 0.0, 0.0), row_in(k, EVEN.0, d, d, 0.0, 0.0));
                    if line_left { (o.0, i.0, u0, u1, v0, v1) } else { (i.1, o.1, u1, u0, v0, v1) }
                };
                let (o, i) = (row_in(k, PLAIN.0, 0.0, 0.0, 0.0, 0.0), row_in(k, EVEN.0, 0.0, 0.0, 0.0, 0.0));
                let (u_outer, u_inner) = if line_left { (o.2, i.2) } else { (o.3, i.3) };
                // Where the corner on that side begins (the side road comes in from there in).
                let out_left = line_left == a.starts;
                let mouth = j
                    .corners
                    .iter()
                    .find_map(|c| match c.arms {
                        (x, _) if x == k && out_left => Some(c.arc[0]),
                        (_, y) if y == k && !out_left => c.arc.last().copied(),
                        _ => None,
                    })
                    .map(|p| dot(sub(p, center), a.out).clamp(0.0, cut_dist))
                    .filter(|m| *m > 0.5 && src.is_some() && has_base);
                let solid_to = mouth.unwrap_or(0.0);
                let rows: Vec<Row> = stations(cut_dist, solid_to).into_iter().map(|d| band(d, (u_outer, u_inner), (v_of(d), v_of(d)))).collect();
                g.road_strip(&rows, &columns(a.width));
                if let (Some(m), Some(src)) = (mouth, src.as_ref()) {
                    let (from, to, seed) = (e.v_at(at(m)), e.v_at(at(0.0)), j.node.wrapping_add(k as u64 * 2 + line_left as u64));
                    let whole = (1.5 / m).min(0.5);
                    let (outer, inner) = (u_outer as f64, u_inner as f64);
                    let (name, material) = layer(src, &s.material, &folder, "s", &format!("{:?}", ((outer, inner), from, to, whole, seed)), &|t, map| band_image(t, map, (outer, inner), from, to, whole, seed), Some(&Shared { of: None, at: [outer, from], across: [inner - outer, 0.0], down: [0.0, to - from] }), &mut made, &mut materials);
                    let mut fade = Group::new(&name, &material, 0.012);
                    let rows: Vec<Row> = stations(m, 0.0)
                        .into_iter()
                        .map(|d| {
                            let y = (1.0 - d / m) as f32;
                            band(d, (0.0, 1.0), (y, y))
                        })
                        .collect();
                    fade.road_strip(&rows, &[0.0, 0.5, 1.0]);
                    mouths.push(fade);
                }
            }
        }
        groups.push(g);
        groups.extend(mouths);
    }

    // Layers laid last, over the corners and edges.
    let mut late: Vec<Group> = Vec::new();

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
        let cols = columns(a.width);
        // Where the end and the start of its fading lie, for the road's left and right edge
        // (as its line runs): across the road square to it, or along the edge it enters.
        let first_side = if a.starts { 1.0 } else { -1.0 };
        let normal = if dot(left(a.mark_along), a.out) >= 0.0 { left(a.mark_along) } else { mul(left(a.mark_along), -1.0) };
        let facing = dot(a.out, normal).max(0.2);
        let side = |o: f64, sign: f64| (a.join * facing + o - sign * a.width * 0.5 * dot(left(a.out), normal)) / facing;
        // A side road of another kind comes in whole, shoulders too, over the corners, and thins
        // out onto the other road's surface, so no line shows where it ends: gravel and dirt
        // before the asphalt's edge, asphalt over it, past where the road going across begins
        // inside its edge band (which would show as a line across the side road's mouth).
        let past_band = -(PLAIN.0 * main.width + 0.6);
        let over = comes_over(k);
        let ends: [[f64; 2]; 2] = if over {
            let at = if paved(a) { past_band } else { 0.6 };
            let stop = [side(at, first_side), side(at, -first_side)];
            // Whole until the corners have begun on both sides, to lie under its shoulders.
            let whole = corners_from(k).min(cut_dist - 0.5);
            [stop.map(|d| whole.max(d + 1.5)), stop]
        } else if j.through.is_none() && has_base {
            // With no road going on straight across, every road fades out onto the paving
            // under the junction before the middle, once the corners lie under its shoulders.
            let whole = corners_from(k).min(cut_dist - 0.5).max(1.0);
            [[whole; 2], [(whole - 3.0).max(0.0); 2]]
        } else if j.through.is_none() {
            // With no road going on straight across, every road reaches over the middle, the
            // main one furthest, drawn first.
            let (stop, fade) = if k == j.main { (-(widest_other + 0.6), 1.0) } else { (-a.width * 0.25, 1.5) };
            [[stop + fade; 2], [stop; 2]]
        } else {
            // Metres out from the edge it enters (square to that edge): asphalt ends over the road
            // it enters, past that road's edge band; gravel and dirt thin out before its asphalt.
            // The road it enters has no shoulder inside the junction: asphalt fades only once
            // it lies wholly over that road's asphalt.
            let (stop, fade) = if paved(a) || !paved(main) { (past_band, 1.0) } else { (0.6, 1.8) };
            [[side(stop + fade, first_side), side(stop + fade, -first_side)], [side(stop, first_side), side(stop, -first_side)]]
        };
        // Never past the cut, where the road's own model begins.
        let ends = ends.map(|pair| pair.map(|d| d.min(cut_dist - APART)));
        let [fade_from, stop] = ends;
        let rows_between = |from: [f64; 2], to: [f64; 2]| -> Vec<(f64, f64)> {
            let n = ((from[0] - to[0]).abs().max((from[1] - to[1]).abs()) / STEP).ceil().max(1.0) as usize;
            (0..=n)
                .map(|i| {
                    let t = i as f64 / n as f64;
                    (from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t)
                })
                .collect()
        };
        let lift = if over { 0.031 } else if k == j.main { 0.015 } else { 0.02 };
        let inset = if over { 0.0 } else { PLAIN.0 };
        let row_at = |k: usize, d_left: f64, d_right: f64, v_left: f32, v_right: f32| row_in(k, inset, d_left, d_right, v_left, v_right);
        let mut g = Group::new(&s.texture, &s.material, lift);
        let solid: Vec<Row> = rows_between([cut_dist; 2], fade_from).into_iter().map(|(dl, dr)| row_at(k, dl, dr, e.v_at(at_dist(dl)) as f32, e.v_at(at_dist(dr)) as f32)).collect();
        if fade_from[0] < cut_dist - 1e-6 || fade_from[1] < cut_dist - 1e-6 {
            g.road_strip(&solid, &cols);
        }
        let mut layers = vec![g];
        let (ul, _) = e.u_pair();
        // The texture's v at its u 0 and u 1 edges, where the fading starts and where it ends.
        let v = |pair: [f64; 2]| {
            let (l, r) = (e.v_at(at_dist(pair[0])), e.v_at(at_dist(pair[1])));
            if ul == 0.0 { [l, r] } else { [r, l] }
        };
        let rows = rows_between(fade_from, stop);
        match textures.and_then(|t| t.source(s)) {
            Some(src) => {
                let (from, to, seed) = (v(fade_from), v(stop), a.edge.wrapping_add(j.node));
                // A road coming in whole drops its shoulders within a metre and a half.
                let span = (fade_from[0] - stop[0]).abs().max((fade_from[1] - stop[1]).abs()).max(0.1);
                let shoulders = if over { (1.5 / span).min(1.0) } else { f64::MAX };
                let (name, material) = layer(&src, &s.material, &folder, "e", &format!("{:?}", (from, to, shoulders, seed)), &|t, map| end_image(t, map, from, to, shoulders, seed), Some(&Shared { of: None, at: [0.0, from[0]], across: [1.0, from[1] - from[0]], down: [0.0, to[0] - from[0]] }), &mut made, &mut materials);
                let mut fade_g = Group::new(&name, &material, lift + if over { 0.002 } else { 0.005 });
                let n = rows.len().max(2) - 1;
                let strip: Vec<Row> = rows
                    .iter()
                    .enumerate()
                    .map(|(i, (dl, dr))| {
                        let t = (i as f64 / n as f64) as f32;
                        row_at(k, *dl, *dr, t, t)
                    })
                    .collect();
                fade_g.road_strip(&strip, &cols);
                layers.push(fade_g);
            }
            None => {
                // No texture to fade with: the road goes on to its stop as it is.
                let mut rest = Group::new(&s.texture, &s.material, lift);
                let strip: Vec<Row> = rows.iter().map(|(dl, dr)| row_at(k, *dl, *dr, e.v_at(at_dist(*dl)) as f32, e.v_at(at_dist(*dr)) as f32)).collect();
                rest.road_strip(&strip, &cols);
                layers.push(rest);
            }
        }
        if over { late.extend(layers) } else { groups.extend(layers) }
    }

    // 4. The rounded corners, over the roads: solid from inside their edge to the roads' edges,
    // then fading out over the roads, so no seam shows where they meet.
    const CORNER_FADE: f64 = 1.2;
    for c in &j.corners {
        let k = corner_road(c);
        let s = style(&j.arms[k]);
        let width = s.width as f64;
        let mid = c.arc[c.arc.len() / 2];
        let toward = unit(sub(c.point, mid));
        let last = c.arc.len() - 1;
        // Each arc point: its inward way, where the corner is solid to and where it ends. The
        // roads have no shoulders inside the junction: the corner stays solid until well inside
        // the asphalt of the first road it meets (and past the meeting point of both roads'
        // edges, so no gap opens there), and ends before that road's middle, off its markings.
        // A paved corner by a gravel road fades only into the gravel.
        // (A corner of gravel or dirt does not fade over asphalt: it stops at its edge.)
        let fades = |road: usize| !paved(&j.arms[road]) || paved(&j.arms[k]);
        let mut reach: Vec<(P, f64, f64, usize)> = c
            .arc
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let tangent = unit(sub(c.arc[(i + 1).min(last)], c.arc[i.saturating_sub(1)]));
                let normal = if dot(left(tangent), toward) >= 0.0 { left(tangent) } else { mul(left(tangent), -1.0) };
                // Where the ray meets each road's edge line, that road, and where it is inside
                // that road's asphalt (the more slanting it meets the edge, the later).
                let hits: Vec<(f64, usize, f64)> = [(c.ways.0, c.arms.0), (c.ways.1, c.arms.1)]
                    .iter()
                    .filter_map(|(w, arm)| {
                        let det = cross(normal, *w);
                        let inset = PLAIN.0 * j.arms[*arm].width + 0.3;
                        (det.abs() > 1e-6)
                            .then(|| cross(sub(c.point, *q), *w) / det)
                            .filter(|t| *t > -1e-6)
                            .map(|t| (t, *arm, t + inset / det.abs().max(0.25)))
                    })
                    .collect();
                let deepest = len(sub(c.point, mid)) + 1.0;
                let (first, road, _) = hits.iter().copied().fold((deepest, k, deepest), |a, b| if b.0 < a.0 { b } else { a });
                let (_, into, inside) = hits.iter().copied().fold((0.0, road, f64::MAX), |a, b| if b.2 < a.2 { b } else { a });
                let inside = inside.min(deepest + 3.0);
                let a = &j.arms[road];
                // Solid until inside a road's asphalt, then fading, ending before the road's
                // middle where it can.
                let (solid_to, fade) = if fades(road) { (inside + 0.2, CORNER_FADE) } else { (first, 0.0) };
                let end = (solid_to + fade).min(first + a.width * 0.5 - 0.4).max(solid_to);
                (normal, solid_to, end, if fades(road) { into } else { usize::MAX })
            })
            .collect();
        // Where one row ends inside one road and the next inside the other, the line between
        // their ends would cut off the point where both roads' asphalt begins: both go past it.
        let inner = |w: P, arm: usize| {
            let n = left(w);
            let n = if dot(n, sub(mid, c.point)) > 0.0 { mul(n, -1.0) } else { n };
            (n, PLAIN.0 * j.arms[arm].width + 0.3)
        };
        let ((na, ia), (nb, ib)) = (inner(c.ways.0, c.arms.0), inner(c.ways.1, c.arms.1));
        let det = cross(na, nb);
        if det.abs() > 1e-6 {
            let meet = add(c.point, [(ia * nb[1] - ib * na[1]) / det, (na[0] * ib - nb[0] * ia) / det]);
            for i in 1..reach.len() {
                if reach[i].3 == usize::MAX || reach[i - 1].3 == usize::MAX || reach[i].3 == reach[i - 1].3 {
                    continue;
                }
                for r in [i - 1, i] {
                    let past = dot(sub(meet, c.arc[r]), reach[r].0) + 0.4;
                    if past > reach[r].1 {
                        reach[r].2 += past - reach[r].1;
                        reach[r].1 = past;
                    }
                }
            }
        }
        // Rows square to the arc cross further in than its radius: the corner stops short of
        // that, fading out before (the paving under the junction lies on beyond).
        // Where it starts: under the edge band laid over it, also a narrower road's.
        let from = PAVED * [c.arms.0, c.arms.1, k].map(|k| j.arms[k].width).into_iter().fold(width, f64::min);
        let from_edge = from;
        let under = from * (PLAIN.0 / PAVED - 1.0);
        if c.radius > 0.01 {
            let deepest = 0.85 * c.radius;
            for r in reach.iter_mut() {
                if r.2 > deepest {
                    r.2 = deepest.max(from_edge + 0.3);
                    r.1 = r.1.min(r.2 - CORNER_FADE.min(r.2 - from_edge));
                }
            }
        }
        // From inside the corner's edge in: the paving is laid by distance in and along the
        // edge, and where it fades is drawn into its texture row by row.
        let mut along = vec![0.0];
        for i in 1..c.arc.len() {
            along.push(along[i - 1] + len(sub(c.arc[i], c.arc[i - 1])));
        }
        let length = along[along.len() - 1].max(0.1);
        let span = reach.iter().map(|r| r.2 - from).fold(0.5, f64::max);
        let table: Vec<(f64, f64, f64)> = reach.iter().zip(&along).map(|(r, s)| (*s, (r.1 - from).max(0.0), (r.2 - from).max(0.0))).collect();
        let (period, seed) = (s.period as f64, j.node.wrapping_add(k as u64));
        let made_here = textures.and_then(|t| t.paving(s)).map(|src| {
            // Its paving is the plain paving of that road, bent round the corner.
            let (of, _) = layer(&src, &s.material, &folder, "p", &format!("{width:?}"), &|t, map| Even::new(t, map, width).image(), None, &mut made, &mut materials);
            let shared = Shared { of: Some(of), at: [0.0; 2], across: [span / (BANDS * (EVEN.1 - EVEN.0) * width), 0.0], down: [0.0, length / period] };
            layer(&src, &s.material, &folder, "c", &format!("{:?}", (width, span, length, period, &table, under, seed)), &|t, map| corner_image(t, map, width, span, length, period, &table, under, seed), Some(&shared), &mut made, &mut materials)
        });
        let image = made_here.is_some();
        let (name, material) = made_here.unwrap_or_else(|| (s.texture.clone(), s.material.clone()));
        let mut g = Group::new(&name, &material, 0.025);
        let narrowest = reach.iter().map(|r| r.2 - from).fold(span, f64::min);
        let rows = ((narrowest / APART) as usize).clamp(1, 6);
        let mut ids: Vec<Vec<u32>> = Vec::new();
        for (i, q) in c.arc.iter().enumerate() {
            let (normal, _, to, _) = reach[i];
            let v = if image { along[i] / length } else { along[i] / s.period as f64 } as f32;
            ids.push(
                (0..=rows)
                    .map(|r| {
                        let o = from + (to - from).max(0.0) * r as f64 / rows as f64;
                        let x = if image { (o - from) / span } else { fold(PLAIN.0 + (o - from) / width) };
                        g.point(add(*q, mul(normal, o)), [x as f32, v])
                    })
                    .collect(),
            );
        }
        for i in 1..ids.len() {
            for r in 1..=rows {
                let (a, b, cc, d) = (ids[i - 1][r - 1], ids[i][r - 1], ids[i][r], ids[i - 1][r]);
                g.tri(a, b, cc);
                g.tri(a, cc, d);
            }
        }
        groups.push(g);
    }

    // 5. The outer edge of the paved area: from each road's cut along its edge, round the
    // corner, and out along the next road's edge to its cut.
    let n_arms = j.arms.len();
    let m = outline.len();
    for i in 0..n_arms {
        let next = (i + 1) % n_arms;
        let (from, to) = (j.cuts[i] + 1, j.cuts[next]);
        let mut idx = vec![from % m];
        while *idx.last().unwrap() != to && idx.len() <= m {
            idx.push((idx.last().unwrap() + 1) % m);
        }
        let pts: Vec<P> = idx.iter().map(|&k| outline[k]).collect();
        if pts.len() < 2 {
            continue;
        }
        // Stretches of it and whose edge each is: (first point, last point, road, the road's
        // left as it leaves the junction or its right), or a corner.
        enum Of {
            Road(usize, bool),
            /// From one road's edge to another's: round a corner, or where two roads meet head on.
            Between((usize, usize), usize),
        }
        let last = pts.len() - 1;
        let near = |q: P| (0..pts.len()).min_by(|x, y| len(sub(pts[*x], q)).total_cmp(&len(sub(pts[*y], q)))).unwrap_or(0);
        let stretches: Vec<(usize, usize, Of)> = match j.corners.iter().find(|c| c.arms == (i, next)) {
            Some(c) => {
                let (a0, a1) = (near(c.arc[0]), near(*c.arc.last().unwrap()));
                vec![(0, a0, Of::Road(i, true)), (a0, a1, Of::Between(c.arms, corner_road(c))), (a1, last, Of::Road(next, false))]
            }
            None if in_pair(i) && in_pair(next) => {
                let mid = near(center);
                vec![(0, mid, Of::Road(i, true)), (mid, last, Of::Road(next, false))]
            }
            None if style(&j.arms[i]).texture != style(&j.arms[next]).texture => vec![(0, last, Of::Between((i, next), i))],
            None => vec![(0, last, Of::Road(i, true))],
        };
        for (s0, s1, of) in stretches {
            // Side roads coming in whole bring their own shoulders.
            if s1 <= s0 || matches!(of, Of::Road(k, _) if comes_over(k)) {
                continue;
            }
            let mut along = vec![0.0];
            for k in s0 + 1..=s1 {
                along.push(along[along.len() - 1] + len(sub(pts[k], pts[k - 1])));
            }
            let length = along[along.len() - 1].max(0.1);
            // The edge of road `k` on its left (as it leaves the junction) or right: the u of its
            // outer edge, and its v at `p`, and how v runs a metre along the outline from there
            // (which goes round anticlockwise: in along the road's left, out along its right).
            let edge_of = |k: usize, left_side: bool, p: P| {
                let a = &j.arms[k];
                let side_vec = if left_side { left(a.out) } else { mul(left(a.out), -1.0) };
                let outer = if dot(side_vec, a.u_axis) > 0.0 { 1.0 } else { 0.0 };
                let v = a.v_cut + a.v_per_out * dot(sub(p, a.center), a.out);
                (outer, v, if left_side { -a.v_per_out } else { a.v_per_out })
            };
            // A strip from the outline in, `EDGE` of a road `width` wide: u from `outer_u` to
            // `inner_u`, v by the distance along. At the cuts it ends along them.
            let mut strip = |texture: &str, material: &str, lift: f32, width: f64, (outer_u, inner_u): (f64, f64), v: &dyn Fn(f64) -> f64| {
                let mut g = Group::new(texture, material, lift);
                let rows: Vec<Row> = (s0..=s1)
                    .map(|k| {
                        // Inwards: the outline goes round anticlockwise, the paved area on its left.
                        let tangent = unit(sub(pts[(k + 1).min(last)], pts[k.saturating_sub(1)]));
                        let inward = match k {
                            0 => unit(sub(outline[j.cuts[i]], pts[0])),
                            k if k == last => unit(sub(outline[(j.cuts[next] + 1) % m], pts[last])),
                            _ => left(tangent),
                        };
                        let v = v(along[k - s0]) as f32;
                        (pts[k], add(pts[k], mul(inward, EDGE * width)), outer_u as f32, inner_u as f32, v, v)
                    })
                    .collect();
                // The same columns in all of them, so they meet point to point.
                g.road_strip(&rows, &[0.0, 0.5, 1.0]);
                groups.push(g);
            };
            let inner_of = |outer: f64| if outer > 0.5 { 1.0 - EDGE } else { EDGE };
            match of {
                Of::Road(k, left_side) => {
                    let st = style(&j.arms[k]);
                    let (outer, v0, rate) = edge_of(k, left_side, pts[s0]);
                    // Beside its own road going on across, its edge simply goes on; elsewhere it
                    // fades into the paving beside it.
                    match textures.and_then(|t| t.source(st)).filter(|_| !in_pair(k)) {
                        Some(src) => {
                            let (seed, whole) = (j.node.wrapping_add(i as u64), (false, false, false));
                            let (tex, mat) = layer(&src, &st.material, &folder, "b", &format!("{:?}", (outer, length, (v0, rate), whole, seed)), &|t, map| edge_image(t, map, outer, EDGE, length, (v0, rate), whole, seed), Some(&edge_shared(outer, EDGE, length, (v0, rate))), &mut made, &mut materials);
                            strip(&tex, &mat, 0.03, j.arms[k].width, (0.0, 1.0), &|d| d / length);
                        }
                        None => strip(&st.texture, &st.material, 0.03, j.arms[k].width, (outer, inner_of(outer)), &|d| v0 + rate * d),
                    }
                }
                Of::Between((ia, ib), own) => {
                    // Round the corner the edge goes on from the road it begins at, and gives way
                    // over its last metres to the edge of the road it ends at, laid under it; a
                    // road coming in whole over it brings its own instead.
                    let (over_a, over_b) = (comes_over(ia), comes_over(ib));
                    let st_a = if over_a { style(&j.arms[own]) } else { style(&j.arms[ia]) };
                    let st_b = style(&j.arms[ib]);
                    let (outer_a, va, rate_a) = if over_a { (0.0, 0.0, 1.0 / st_a.period as f64) } else { edge_of(ia, true, pts[s0]) };
                    let (outer_b, vb, rate_b) = edge_of(ib, false, pts[s1]);
                    let vb0 = vb - rate_b * length;
                    let seed = j.node.wrapping_add(i as u64);
                    let src_a = textures.and_then(|t| t.source(st_a));
                    let src_b = textures.and_then(|t| t.source(st_b));
                    // Both edges on the same faces: points of one just beside the other's would be
                    // joined in the game.
                    let wide = if over_b { st_a.width } else { st_a.width.max(st_b.width) } as f64;
                    let (reach_a, reach_b) = (EDGE * wide / st_a.width as f64, EDGE * wide / st_b.width as f64);
                    match (src_a, over_b) {
                        (Some(src_a), _) => {
                            if let (false, Some(src_b)) = (over_b, src_b) {
                                let (tex, mat) = layer(&src_b, &st_b.material, &folder, "b", &format!("{:?}", (outer_b, reach_b, length, (vb0, rate_b), (over_a, false, true), seed)), &|t, map| edge_image(t, map, outer_b, reach_b, length, (vb0, rate_b), (over_a, false, true), seed), Some(&edge_shared(outer_b, reach_b, length, (vb0, rate_b))), &mut made, &mut materials);
                                strip(&tex, &mat, 0.029, wide, (0.0, 1.0), &|d| d / length);
                            }
                            let (tex, mat) = layer(&src_a, &st_a.material, &folder, "b", &format!("{:?}", (outer_a, reach_a, length, (va, rate_a), (over_a, true, false), seed)), &|t, map| edge_image(t, map, outer_a, reach_a, length, (va, rate_a), (over_a, true, false), seed), Some(&edge_shared(outer_a, reach_a, length, (va, rate_a))), &mut made, &mut materials);
                            strip(&tex, &mat, 0.03, wide, (0.0, 1.0), &|d| d / length);
                        }
                        // Without the road textures: the edge goes on from the first road.
                        (None, _) => strip(&st_a.texture, &st_a.material, 0.03, st_a.width as f64, (outer_a, inner_of(outer_a)), &|d| va + rate_a * d),
                    }
                }
            }
        }
    }

    groups.extend(late);

    // The roadway: the outline, of the main road's surface.
    let tris = triangulate(&outline);
    let cuts: Vec<(P, P)> = j.cuts.iter().map(|&k| (outline[k], outline[(k + 1) % outline.len()])).collect();
    let mut piece = assemble(groups, &outline, &tris, &cuts, &style(main).roadway, &style(main).map);
    // What no face takes was only painted for its other maps, or not at all.
    let faces = &piece.model.lods[0].faces;
    materials.retain(|(m, _)| faces.iter().any(|f| f.material == *m));
    made.retain(|(t, _)| faces.iter().any(|f| f.texture == *t) || materials.iter().any(|(_, text)| text.contains(t.as_str())));
    (piece.textures, piece.materials) = (made, materials);
    piece
}

/// The layers' lift falls to nothing at the cuts, where the roads' own models are flat on the
/// ground, so no step shows between them.
fn assemble(mut groups: Vec<Group>, outline: &[P], roadway: &[[u32; 3]], cuts: &[(P, P)], surface: &str, map: &str) -> Piece {
    settle(&mut groups, cuts);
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
        // Textures painted for one place are not tiled: kept off their very edge, or the game
        // would mix in the opposite one there and draw a thin line.
        let once = painted_kind(&g.texture).is_some_and(|k| k != "p_");
        let uv: Vec<[f32; 2]> = if once { g.uv.iter().map(|uv| uv.map(|x| x * 0.988 + 0.006)).collect() } else { g.uv.clone() };
        visual.add_triangles(&pts, &uv, &g.tris, POINT_ON_SURFACE, &g.texture, &g.material);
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
    // A little over the roads' ends too: the game lets grass grow where it finds no roadway, and
    // along a line where two only touch it finds none.
    let mut ground = outline.to_vec();
    let mut roadway = roadway.to_vec();
    for (a, b) in cuts {
        let out = mul(unit(sub(*b, *a)), 0.8);
        let out = mul(left(out), -1.0);
        let first = ground.len() as u32;
        ground.extend([*a, add(*a, out), add(*b, out), *b]);
        roadway.extend([[first, first + 1, first + 2], [first, first + 2, first + 3]]);
    }
    let pts: Vec<[f32; 3]> = ground.iter().map(|p| local(p, 0.0)).collect();
    let uv: Vec<[f32; 2]> = ground.iter().map(|p| [((p[0] - lo[0]) / 10.0) as f32, ((p[1] - lo[1]) / 10.0) as f32]).collect();
    road.add_triangles(&pts, &uv, &roadway, POINT_ON_SURFACE, surface, "");
    road.add_uv_set();
    Piece { origin: [origin[0] as f32, origin[1] as f32], height: None, underground: false, model: Model { lods: vec![visual, geometry, road] }, textures: Vec::new(), materials: Vec::new(), over_roads: false, part: super::packing::Part::Roads }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The see-through of texture `t` at `uv` (repeating), nearest texel.
    fn alpha_at(t: &Tex, uv: [f32; 2]) -> f64 {
        let x = ((uv[0] as f64).rem_euclid(1.0) * t.w as f64) as usize % t.w;
        let y = ((uv[1] as f64).rem_euclid(1.0) * t.h as f64) as usize % t.h;
        t.rgba[(y * t.w + x) * 4 + 3] as f64 / 255.0
    }

    /// Inside a junction the paving is whole: where its layers lie over one another nothing
    /// see-through is left, whatever the angle and the kinds of roads meeting. Needs the game's
    /// road textures on the work drive.
    #[test]
    fn junctions_leave_no_gaps() {
        let root = Path::new("P:\\");
        if !root.join("dz\\structures\\roads").exists() {
            return;
        }
        use super::super::{pieces, styles, RoadNet};
        let textures = Textures::new(root);
        let c = [1000.0f32, 1000.0];
        let at = |deg: f32, r: f32| [c[0] + deg.to_radians().cos() * r, c[1] + deg.to_radians().sin() * r];
        let chain = |n: &mut RoadNet, f: &str, pts: &[[f32; 2]]| {
            let mut last = None;
            for p in pts {
                let id = n.nearest_node(*p, 2.0).unwrap_or_else(|| n.add_node(*p));
                if let Some(l) = last {
                    n.connect(l, id, f);
                }
                last = Some(id);
            }
        };
        let mut cases: Vec<(&str, RoadNet)> = Vec::new();
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(90.0, 80.0), c, at(270.0, 80.0)]);
        chain(&mut n, "grav", &[c, at(180.0, 80.0)]);
        cases.push(("gravel into asphalt", n));
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(180.0, 80.0), c, at(0.0, 80.0)]);
        chain(&mut n, "asf3", &[c, at(35.0, 80.0)]);
        cases.push(("35 degrees", n));
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(150.0, 80.0), c, at(-30.0, 80.0)]);
        chain(&mut n, "grav", &[c, at(15.0, 80.0)]);
        cases.push(("gravel at 45 degrees", n));
        let mut n = RoadNet::default();
        chain(&mut n, "asf2", &[at(200.0, 70.0), c, at(40.0, 16.0), at(55.0, 60.0)]);
        chain(&mut n, "grav", &[c, at(-20.0, 70.0)]);
        cases.push(("bending road", n));
        let mut n = RoadNet::default();
        for a in [90.0, 210.0, 330.0] {
            chain(&mut n, "asf2", &[c, at(a, 80.0)]);
        }
        cases.push(("Y", n));
        let mut n = RoadNet::default();
        chain(&mut n, "asf3", &[at(250.0, 80.0), c, at(70.0, 80.0)]);
        chain(&mut n, "grav", &[at(190.0, 80.0), c, at(10.0, 80.0)]);
        cases.push(("gravel across asphalt", n));
        for (name, n) in &cases {
            let styles = styles(Some(root), n);
            let lay = super::super::layout(n, &styles);
            let all = pieces(n, &styles, Some(&textures), &Default::default(), "test");
            let piece = all.iter().find(|p| !p.textures.is_empty()).expect("a junction");
            let made: HashMap<String, Arc<Image>> = piece.textures.iter().map(|(k, i)| (k.to_ascii_lowercase(), i.clone())).collect();
            let visual = piece.model.lod(0.0).unwrap();
            // Each face on the map, its bounds, and its texture.
            let faces: Vec<([[f64; 2]; 3], [[f32; 2]; 3], [f64; 4], Arc<Tex>)> = visual
                .faces
                .iter()
                .filter_map(|f| {
                    let name = f.texture.to_ascii_lowercase();
                    let tex = match made.get(&name) {
                        Some(i) => Arc::new(Tex { w: i.width as usize, h: i.height as usize, rgba: i.rgba.clone() }),
                        None => textures.get(&name)?,
                    };
                    let p: [[f64; 2]; 3] = std::array::from_fn(|k| {
                        let q = visual.points[f.vertices[k].point as usize].0;
                        [(q[0] + piece.origin[0]) as f64, (q[2] + piece.origin[1]) as f64]
                    });
                    let uv: [[f32; 2]; 3] = std::array::from_fn(|k| f.vertices[k].uv);
                    let b = [
                        p.iter().map(|q| q[0]).fold(f64::MAX, f64::min),
                        p.iter().map(|q| q[0]).fold(f64::MIN, f64::max),
                        p.iter().map(|q| q[1]).fold(f64::MAX, f64::min),
                        p.iter().map(|q| q[1]).fold(f64::MIN, f64::max),
                    ];
                    Some((p, uv, b, tex))
                })
                .collect();
            let j = &lay.junctions[0];
            let outline: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
            let keep_in = j.arms.iter().map(|a| PAVED * a.width).fold(0.3, f64::max) + 0.3;
            let inner = inset_polygon(&outline, keep_in);
            let inside = |p: P| {
                let mut k = false;
                for i in 0..inner.len() {
                    let (a, b) = (inner[i], inner[(i + 1) % inner.len()]);
                    if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
                        k = !k;
                    }
                }
                k
            };
            let (x0, x1) = (inner.iter().map(|p| p[0]).fold(f64::MAX, f64::min), inner.iter().map(|p| p[0]).fold(f64::MIN, f64::max));
            let (y0, y1) = (inner.iter().map(|p| p[1]).fold(f64::MAX, f64::min), inner.iter().map(|p| p[1]).fold(f64::MIN, f64::max));
            let (mut checked, mut holes) = (0, Vec::new());
            let mut y = y0;
            while y <= y1 {
                let mut x = x0;
                while x <= x1 {
                    let p = [x, y];
                    if inside(p) {
                        checked += 1;
                        let mut clear = 1.0;
                        for (t, uv, b, tex) in &faces {
                            if p[0] < b[0] || p[0] > b[1] || p[1] < b[2] || p[1] > b[3] {
                                continue;
                            }
                            let area = cross(sub(t[1], t[0]), sub(t[2], t[0]));
                            if area.abs() < 1e-9 {
                                continue;
                            }
                            let l1 = cross(sub(t[2], t[1]), sub(p, t[1])) / area;
                            let l2 = cross(sub(t[0], t[2]), sub(p, t[2])) / area;
                            let l3 = 1.0 - l1 - l2;
                            if l1 < -1e-9 || l2 < -1e-9 || l3 < -1e-9 {
                                continue;
                            }
                            let uv_at = |k: usize| uv[0][k] as f64 * l1 + uv[1][k] as f64 * l2 + uv[2][k] as f64 * l3;
                            clear *= 1.0 - alpha_at(tex, [uv_at(0) as f32, uv_at(1) as f32]);
                        }
                        if clear > 0.03 {
                            holes.push(p);
                        }
                    }
                    x += 0.25;
                }
                y += 0.25;
            }
            assert!(checked > 100, "{name}: {checked}");
            assert!(holes.is_empty(), "{name}: {} of {checked} points see-through, first at {:?}", holes.len(), holes.first());
        }
    }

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

    fn marking_polygons_alone(a: &JunctionArm) -> Vec<(Vec<P>, Vec<[f32; 2]>)> {
        marking_polygons(a, &[], &[], &[])
    }

    fn area(p: &[P]) -> f64 {
        (0..p.len()).map(|k| cross(p[k], p[(k + 1) % p.len()])).sum::<f64>() * 0.5
    }

    #[test]
    fn lines_lie_on_the_incoming_lane_back_from_the_edge_entered() {
        let place = super::super::MarkPlace { offset: 0.5, ..Default::default() };
        let stop = marking_polygons_alone(&arm(Marking::Stop, place));
        assert_eq!(stop.len(), 1);
        let p = &stop[0].0;
        // West of the middle (the driver comes south and keeps right), 0.5 to 1 m north of the
        // edge at -4.
        assert!(p.iter().all(|q| q[0] <= -0.1 && q[0] >= -4.5 && q[1] >= -3.51 && q[1] <= -2.99), "{p:?}");
        assert!((area(p).abs() - 0.5 * (4.5 - 9.0 * EDGE * 0.75 - 0.15)).abs() < 1e-6);
        // Further back as asked, and never past the cut.
        let far = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { offset: 2.0, ..place }));
        assert!(far[0].0.iter().all(|q| (q[1] - -2.0).abs() < 0.51));
        let past = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { offset: 9.0, ..place }));
        assert!(past[0].0.iter().all(|q| q[1] < -0.19));
        // Turned: one end further back than the other.
        let turned = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { angle: 10.0, ..place }));
        let q = &turned[0].0;
        assert!((q[0][1] - q[1][1]).abs() > 0.3, "{q:?}");
        // Whole blocks and triangles only, in a row on the lane.
        let blocks = marking_polygons_alone(&arm(Marking::GiveWayBlocks, place));
        assert_eq!(blocks.len(), 3);
        let tri = marking_polygons_alone(&arm(Marking::GiveWayTriangles, place));
        assert!(tri.len() >= 3 && tri.iter().all(|(p, _)| p.len() == 3));
        // Points towards the driver: north of the bases.
        assert!(tri.iter().all(|(p, _)| p[2][1] > p[0][1]));
        // Longer: more blocks of the same size, not wider ones.
        let size = |b: &Vec<(Vec<P>, Vec<[f32; 2]>)>| len(sub(b[0].0[1], b[0].0[0]));
        let long = marking_polygons_alone(&arm(Marking::GiveWayBlocks, super::super::MarkPlace { length: 6.0, ..place }));
        assert!(long.len() > blocks.len() && (size(&long) - size(&blocks)).abs() < 1e-9, "{} {}", long.len(), blocks.len());
        // Thicker, and moved along the line to the driver's right (west).
        let thick = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { thick: 2.0, ..place }));
        assert!((area(&thick[0].0).abs() - 2.0 * area(p).abs()).abs() < 1e-6);
        let moved = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { shift: 0.5, length: 1.0, ..place }));
        let mid_x = |q: &[P]| q.iter().map(|v| v[0]).sum::<f64>() / q.len() as f64;
        assert!((mid_x(&moved[0].0) - (mid_x(p) - 0.5)).abs() < 0.05, "{} {}", mid_x(&moved[0].0), mid_x(p));
        // Never onto the road's edge band, however long.
        let all = marking_polygons_alone(&arm(Marking::Stop, super::super::MarkPlace { length: 40.0, ..place }));
        assert!(all[0].0.iter().all(|q| q[0].abs() <= 4.5 - 9.0 * EDGE * 0.75 + 1e-9));
    }

    /// In a junction the lane widens where a corner takes it out: the line goes on over the
    /// corner to its edge band, and a line moved along stays as long as asked.
    #[test]
    fn lines_reach_the_paving_edge_in_junctions() {
        // The junction south of the cut; the corner on the driver's right (west) runs from the
        // road's edge at the cut round to the edge entered, 4 m south.
        let outline: Vec<P> = vec![[-20.0, -10.0], [20.0, -10.0], [20.0, 0.0], [-20.0, 0.0]];
        let arc: Vec<P> = (0..=16).map(|k| {
            let t = k as f64 / 16.0 * std::f64::consts::FRAC_PI_2;
            [-8.5 + 4.0 * t.cos(), -4.0 * t.sin()]
        }).collect();
        let corners = vec![([-4.5, -4.0], arc)];
        let margin = 9.0 * EDGE * 0.75;
        let place = super::super::MarkPlace { offset: 0.5, ..Default::default() };
        let stop = marking_polygons(&arm(Marking::Stop, place), &outline, &[2], &corners);
        let p = &stop[0].0;
        let west = p.iter().map(|q| q[0]).fold(f64::MAX, f64::min);
        // Past the road's edge band, but off the corner's.
        assert!(west < -4.5 + margin - 0.5, "{p:?}");
        assert!(p.iter().all(|q| len(sub(*q, [-8.5, 0.0])) >= 4.0 + margin - 0.01), "{p:?}");
        // Without the corner, as far as the road's edge (the junction is paved there), and off
        // the edge band where the junction's edge comes near.
        let plain = marking_polygons(&arm(Marking::Stop, place), &outline, &[2], &[]);
        assert!((plain[0].0.iter().map(|q| q[0]).fold(f64::MAX, f64::min) + 4.5).abs() < 0.01);
        let narrow: Vec<P> = vec![[-5.0, -10.0], [20.0, -10.0], [20.0, 0.0], [-5.0, 0.0]];
        let near = marking_polygons(&arm(Marking::Stop, place), &narrow, &[2], &[]);
        assert!((near[0].0.iter().map(|q| q[0]).fold(f64::MAX, f64::min) + 5.0 - margin).abs() < 0.01);
        // Three metres long, moved a little to the driver's right: still three, though the
        // road's own lane is narrower.
        let moved = marking_polygons(&arm(Marking::Stop, super::super::MarkPlace { length: 3.0, shift: 0.3, ..place }), &outline, &[2], &corners);
        let q = &moved[0].0;
        assert!((len(sub(q[1], q[0])) - 3.0).abs() < 1e-6 && (len(sub(q[2], q[3])) - 3.0).abs() < 1e-6, "{q:?}");
        assert!(q.iter().map(|v| v[0]).fold(f64::MAX, f64::min) < -4.5 + margin);
    }

    /// A change to the lines of a junction paints none of its textures again: the layers
    /// painted before are taken as they were, and the models are the same but for the line.
    /// Needs the game's road textures on the work drive.
    #[test]
    fn layers_are_painted_once() {
        let root = Path::new("P:\\");
        if !root.join("dz\\structures\\roads").exists() {
            return;
        }
        use super::super::{layout, pieces, styles, RoadNet};
        let mut n = RoadNet::default();
        let c = n.add_node([500.0, 500.0]);
        for p in [[500.0, 440.0], [500.0, 560.0], [440.0, 500.0]] {
            let o = n.add_node(p);
            n.connect(c, o, "asf2");
        }
        let st = styles(Some(root), &n);
        let textures = Textures::new(root);
        let edge = layout(&n, &st).junctions[0].arms[0].edge;
        n.set_marking(edge, c, Marking::GiveWayTriangles);
        let first = pieces(&n, &st, Some(&textures), &Default::default(), "test");
        let painted = textures.layers.lock().unwrap().kept.len();
        assert!(painted > 3);
        let mut place = n.mark_place(edge, c);
        place.thick = 1.6;
        n.set_mark_place(edge, c, place);
        let second = pieces(&n, &st, Some(&textures), &Default::default(), "test");
        assert_eq!(textures.layers.lock().unwrap().kept.len(), painted);
        // The very same images, not painted again.
        let names = |p: &[Piece]| p.iter().flat_map(|p| p.textures.iter().map(|t| t.0.clone())).collect::<Vec<_>>();
        assert_eq!(names(&first), names(&second));
        let shared = first.iter().flat_map(|p| &p.textures).zip(second.iter().flat_map(|p| &p.textures)).all(|(a, b)| Arc::ptr_eq(&a.1, &b.1));
        assert!(shared);
        // A wider corner paints the corners again, and the old ones are kept for a while.
        n.node_mut(c).unwrap().corner = 9.0;
        pieces(&n, &st, Some(&textures), &Default::default(), "test");
        assert!(textures.layers.lock().unwrap().kept.len() > painted);
    }
}
