//! Markings painted on generated roads anywhere along them, apart from the lines where roads
//! enter junctions: arrows, pedestrian crossings, solid and dashed lines (named as Polish road
//! signs name them), and pictures of one's own. A road with markings gets a model of its own:
//! flat faces a few centimetres above the road, laid on the terrain like the road, and without
//! a shadow, as the game's own road decals (`dz\structures\roads\decals`, `lodnoshadow`).
//!
//! A marking is laid out in its own frame (x across, to the right as the road runs from its
//! `a` end; y along it), turned by its angle, and bent with the road: y becomes metres along the
//! road, x metres from its middle line. Crossings and lines are stripes and dashes of a set
//! size, as many as fit, so a longer or wider one gets more of them instead of stretched ones.
//! Arrows and pictures are spread over the marking; a picture's top lies at the far end, so the
//! driver coming from the `a` end reads it upright.
//!
//! Each texture comes with flat normal and specular maps and a material made from the road's
//! own, as the lines at junctions (see `junction`).

use super::junction::{self, Image, Map, Textures};
use super::{add, cross, dot, left, len, mul, sub, EdgeShape, JunctionShape, NetEdge, Piece, RoadStyle, MODEL_FOLDER, P};
use crate::noise::Perlin;
use forest_core::mlod::{Lod, Model, LOD_GEOMETRY, POINT_ON_SURFACE};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

/// A kind of marking the editor paints: its id (kept in the project), its name, and its usual
/// width and length, m (a width of 0 is the road's paved width).
pub struct Kind {
    pub id: &'static str,
    pub name: &'static str,
    pub width: f32,
    pub length: f32,
}

pub const KINDS: &[Kind] = &[
    Kind { id: "arrow_straight", name: "Arrow: straight on", width: 1.0, length: 5.0 },
    Kind { id: "arrow_left", name: "Arrow: turn left", width: 1.6, length: 5.0 },
    Kind { id: "arrow_right", name: "Arrow: turn right", width: 1.6, length: 5.0 },
    Kind { id: "arrow_straight_left", name: "Arrow: straight on or left", width: 1.8, length: 5.0 },
    Kind { id: "arrow_straight_right", name: "Arrow: straight on or right", width: 1.8, length: 5.0 },
    Kind { id: "crossing", name: "Pedestrian crossing (P-10)", width: 0.0, length: 4.0 },
    Kind { id: "line", name: "Solid line (P-2)", width: 0.12, length: 20.0 },
    Kind { id: "dashed", name: "Dashed line (P-1)", width: 0.12, length: 24.0 },
];

/// The kind of marking `id` names; none for a picture of one's own.
pub fn kind(id: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.id == id)
}

/// Height of the markings above the road, m.
const LIFT: f32 = 0.04;
/// Stripes of a pedestrian crossing: their width and the gap between them, m (P-10).
const ZEBRA: (f64, f64) = (0.5, 0.5);
/// Dashes of a dashed line: their length and the gap after each, m (P-1).
const DASH: (f64, f64) = (4.0, 8.0);

/// The shape of an arrow at its usual size: its width and length, m, and convex polygons in
/// its frame (x across from its middle, y along from its middle, the tip at +y).
fn arrow(id: &str) -> Option<(f64, f64, Vec<Vec<P>>)> {
    // A shaft from `a` to `b`, 0.15 m wide.
    let shaft = |a: P, b: P| -> Vec<P> {
        let d = sub(b, a);
        let n = mul(left(d), 0.075 / d[0].hypot(d[1]).max(1e-9));
        vec![sub(a, n), sub(b, n), add(b, n), add(a, n)]
    };
    // A head with its base across `base`, `half` either side, pointing `long` m along `dir`.
    let head = |base: P, dir: P, half: f64, long: f64| -> Vec<P> {
        let d = mul(dir, 1.0 / dir[0].hypot(dir[1]).max(1e-9));
        let n = mul(left(d), half);
        vec![sub(base, n), add(base, mul(d, long)), add(base, n)]
    };
    // An arm turning off at `from` at 45 degrees to the side `way` (-1 left, 1 right), ending
    // in a head of its own.
    let arm = |from: P, way: f64| -> Vec<Vec<P>> {
        let dir = [0.7071 * way, 0.7071];
        let base = add(from, mul(dir, 0.7));
        vec![shaft(from, add(base, mul(dir, 0.05))), head(base, dir, 0.4, 0.9)]
    };
    // Straight on at `x`, the head at the far end.
    let straight = |x: f64| -> Vec<Vec<P>> { vec![shaft([x, -2.5], [x, 1.45]), head([x, 1.4], [0.0, 1.0], 0.45, 1.1)] };
    let shapes = match id {
        "arrow_straight" => (1.0, 5.0, straight(0.0)),
        "arrow_left" | "arrow_right" => {
            let way = if id == "arrow_left" { -1.0 } else { 1.0 };
            let x = -0.45 * way;
            let mut s = vec![shaft([x, -2.5], [x, 0.65])];
            s.extend(arm([x, 0.6], way));
            (1.6, 5.0, s)
        }
        "arrow_straight_left" | "arrow_straight_right" => {
            let way = if id == "arrow_straight_left" { -1.0 } else { 1.0 };
            let x = -0.45 * way;
            let mut s = straight(x);
            s.extend(arm([x, -0.4], way));
            (1.8, 5.0, s)
        }
        _ => return None,
    };
    Some(shapes)
}

/// The worn paint (see `junction::worn`) of the arrow `id`, `seed` picking where it is worn;
/// the far end (+y) at the top row.
fn painted(id: &str, w: f64, l: f64, polys: &[Vec<P>], seed: u64) -> Arc<Image> {
    static MADE: Mutex<BTreeMap<(String, u64), Arc<Image>>> = Mutex::new(BTreeMap::new());
    let key = (id.to_string(), seed);
    if let Some(i) = MADE.lock().unwrap().get(&key) {
        return i.clone();
    }
    let (pw, ph) = (((w / 0.006) as u32).next_power_of_two().clamp(32, 256), ((l / 0.006) as u32).next_power_of_two().clamp(32, 1024));
    let inside = |p: P| polys.iter().any(|poly| (0..poly.len()).all(|i| cross(sub(poly[(i + 1) % poly.len()], poly[i]), sub(p, poly[i])) <= 0.0) || (0..poly.len()).all(|i| cross(sub(poly[(i + 1) % poly.len()], poly[i]), sub(p, poly[i])) >= 0.0));
    let noise = Perlin::new(11 + seed);
    let image = junction::paint(pw, ph, |x, y| {
        let at = |i: f64, j: f64| [-w * 0.5 + w * (x as f64 + i) / pw as f64, l * 0.5 - l * (y as f64 + j) / ph as f64];
        let p = at(0.5, 0.5);
        let (px, py) = (p[0] as f32, p[1] as f32);
        // Its edges are chipped.
        let chip = [noise.fbm(px * 25.0, py * 25.0, 2, 0.5, 2.0) as f64 * 0.012, noise.fbm(px * 25.0 + 9.0, py * 25.0, 2, 0.5, 2.0) as f64 * 0.012];
        let hit = (0..16).filter(|k| inside(add(at(((k % 4) as f64 + 0.5) / 4.0, ((k / 4) as f64 + 0.5) / 4.0), chip))).count();
        let (rgb, left) = junction::worn(|scale, octaves| noise.fbm(px * scale, py * scale, octaves, 0.5, 2.0));
        [rgb[0] as u8, rgb[1] as u8, rgb[2] as u8, (left * 255.0 * hit as f32 / 16.0) as u8]
    });
    let image = Arc::new(image);
    MADE.lock().unwrap().insert(key, image.clone());
    image
}

/// Faces of one texture and material.
#[derive(Default)]
struct Faces {
    pts: Vec<P>,
    uv: Vec<[f32; 2]>,
    tris: Vec<[u32; 3]>,
}

impl Faces {
    /// A convex polygon with its texture coordinates, cut so no edge is over a metre long.
    fn polygon(&mut self, points: &[P], uv: &[[f32; 2]]) {
        let mut todo: Vec<[(P, [f32; 2]); 3]> = (2..points.len()).map(|i| [0, i - 1, i].map(|k| (points[k], uv[k]))).collect();
        while let Some(t) = todo.pop() {
            let long = |k: usize| len(sub(t[(k + 1) % 3].0, t[k].0));
            let k = (0..3).max_by(|a, b| long(*a).total_cmp(&long(*b))).unwrap_or(0);
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            if long(k) > 1.0 {
                let mid = (mul(add(a.0, b.0), 0.5), [(a.1[0] + b.1[0]) * 0.5, (a.1[1] + b.1[1]) * 0.5]);
                todo.extend([[a, mid, c], [mid, b, c]]);
                continue;
            }
            let area = cross(sub(b.0, a.0), sub(c.0, a.0));
            if area.abs() > 1e-9 {
                let first = self.pts.len() as u32;
                for p in if area > 0.0 { [a, b, c] } else { [a, c, b] } {
                    self.pts.push(p.0);
                    self.uv.push(p.1);
                }
                self.tris.push([first, first + 1, first + 2]);
            }
        }
    }
    /// The rectangle from `x0` to `x1` across and `y0` to `y1` along a marking's frame, placed by
    /// `place`, its texture from `u0` to `u1` and `v0` (at y0) to `v1`; cut into pieces a metre
    /// long at most, so it follows the road as it bends.
    fn rect(&mut self, place: &dyn Fn(f64, f64) -> P, (x0, x1): (f64, f64), (y0, y1): (f64, f64), (u0, u1): (f64, f64), (v0, v1): (f64, f64)) {
        let (nx, ny) = (((x1 - x0) / 1.0).ceil().max(1.0) as usize, ((y1 - y0) / 1.0).ceil().max(1.0) as usize);
        let first = self.pts.len() as u32;
        for j in 0..=ny {
            let t = j as f64 / ny as f64;
            for i in 0..=nx {
                let s = i as f64 / nx as f64;
                self.pts.push(place(x0 + (x1 - x0) * s, y0 + (y1 - y0) * t));
                self.uv.push([(u0 + (u1 - u0) * s) as f32, (v0 + (v1 - v0) * t) as f32]);
            }
        }
        let id = |i: usize, j: usize| first + (j * (nx + 1) + i) as u32;
        for j in 0..ny {
            for i in 0..nx {
                for [a, b, c] in [[id(i, j), id(i + 1, j), id(i + 1, j + 1)], [id(i, j), id(i + 1, j + 1), id(i, j + 1)]] {
                    let (pa, pb, pc) = (self.pts[a as usize], self.pts[b as usize], self.pts[c as usize]);
                    let area = cross(sub(pb, pa), sub(pc, pa));
                    if area > 1e-9 {
                        self.tris.push([a, b, c]);
                    } else if area < -1e-9 {
                        self.tris.push([a, c, b]);
                    }
                }
            }
        }
    }
}

/// The model of the markings on road `edge` (its line `shape`, its look `style`), and the
/// textures and materials made for it; none when it has none. Pictures of one's own are read
/// through `textures` (from the work drive); without them only the editor's own kinds are made.
pub fn model(edge: &NetEdge, shape: &EdgeShape, style: &RoadStyle, textures: Option<&Textures>, map_id: &str) -> Option<Piece> {
    if edge.marks.is_empty() {
        return None;
    }
    let folder = format!("{}\\{MODEL_FOLDER}", map_id.to_ascii_lowercase());
    let src = textures.and_then(|t| t.source(style));
    let length = shape.curve.length();
    let paved = shape.half * 2.0 * (1.0 - 2.0 * 0.16);
    let mut made: Vec<(String, Arc<Image>)> = Vec::new();
    let mut materials: Vec<(String, String)> = Vec::new();
    let mut name_of = |prefix: &str, colour: Arc<Image>, made: &mut Vec<(String, Arc<Image>)>| flat_paint(src.as_ref(), style, &folder, prefix, colour, made, &mut materials);
    let mut groups: Vec<((String, String), Faces)> = Vec::new();
    for m in &edge.marks {
        let kind = kind(&m.kind);
        let w = if m.width > 0.0 { m.width as f64 } else if kind.is_some() { paved } else { 1.0 };
        let l = (m.length as f64).max(0.05);
        // From the marking's frame to the map, bent with the road; straight on past its ends.
        let (sn, cs) = (m.angle as f64).to_radians().sin_cos();
        let s0 = (m.along as f64).clamp(0.0, length);
        let (_, h0) = shape.curve.at(s0);
        let r0 = mul(left(h0), -1.0);
        let place = |x: f64, y: f64| -> P {
            let v = add(mul(r0, x), mul(h0, y));
            let v = [v[0] * cs - v[1] * sn, v[0] * sn + v[1] * cs];
            let (x2, y2) = (dot(v, r0), dot(v, h0));
            let s = s0 + y2;
            let (p, h) = shape.curve.at(s.clamp(0.0, length));
            let p = add(p, mul(h, s - s.clamp(0.0, length)));
            add(p, mul(mul(left(h), -1.0), m.across as f64 + x2))
        };
        let (key, rects): ((String, String), Vec<[f64; 4]>) = match (kind, arrow(&m.kind)) {
            (Some(_), Some((w0, l0, polys))) => (name_of("a", painted(&m.kind, w0, l0, &polys, (m.along * 1.7 + m.across.abs() * 5.3) as u64 % 3), &mut made), vec![[-w * 0.5, w * 0.5, -l * 0.5, l * 0.5]]),
            (Some(k), None) => {
                let rects = match k.id {
                    "crossing" => {
                        let (stripe, gap) = ZEBRA;
                        let count = ((w - stripe) / (stripe + gap)).floor().max(0.0) + 1.0;
                        let first = -(count - 1.0) * (stripe + gap) * 0.5;
                        (0..count as usize).map(|i| first + i as f64 * (stripe + gap)).map(|x| [x - stripe * 0.5, x + stripe * 0.5, -l * 0.5, l * 0.5]).collect()
                    }
                    "dashed" => {
                        let (dash, gap) = DASH;
                        let count = ((l - dash) / (dash + gap)).floor().max(0.0) + 1.0;
                        let first = -(count - 1.0) * (dash + gap) * 0.5;
                        (0..count as usize).map(|i| first + i as f64 * (dash + gap)).map(|y| [-w * 0.5, w * 0.5, y - dash * 0.5, y + dash * 0.5]).collect()
                    }
                    _ => vec![[-w * 0.5, w * 0.5, -l * 0.5, l * 0.5]],
                };
                (name_of("m", junction::paint_image(), &mut made), rects)
            }
            (None, _) => match textures.and_then(|t| t.image(&m.kind)) {
                Some(picture) => (name_of("u", picture, &mut made), vec![[-w * 0.5, w * 0.5, -l * 0.5, l * 0.5]]),
                None => continue,
            },
        };
        let picture = rects.len() == 1 && !matches!(kind.map(|k| k.id), Some("line" | "crossing" | "dashed"));
        let k = match groups.iter().position(|g| g.0 == key) {
            Some(k) => k,
            None => {
                groups.push((key, Faces::default()));
                groups.len() - 1
            }
        };
        for (n, r) in rects.into_iter().enumerate() {
            // Pictures spread over the whole marking, the far end at the top; paint repeats, and
            // every stripe is worn elsewhere.
            let (u, v) = ((n as f64 * 0.37 + s0 * 0.31).fract(), (n as f64 * 0.619 + s0 * 0.17).fract());
            let [w, l] = junction::PAINT;
            let (us, vs) = if picture { ((0.0, 1.0), (1.0, 0.0)) } else { ((u, u + (r[1] - r[0]) / w), (v, v + (r[3] - r[2]) / l)) };
            groups[k].1.rect(&place, (r[0], r[1]), (r[2], r[3]), us, vs);
        }
    }
    laid(groups, made, materials)
}

/// The lines where the roads enter junction `j`, with the textures and materials made for them.
/// Not part of the junction's own model: the game joins the near points of a road's, and lines
/// would end in spikes.
pub fn entries(j: &JunctionShape, styles: &HashMap<String, RoadStyle>, textures: Option<&Textures>, map_id: &str) -> Option<Piece> {
    let outline: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
    let fallback = RoadStyle::builtin("asf2");
    let style = styles.get(&j.arms[j.main].family).unwrap_or(&fallback);
    let folder = format!("{}\\{MODEL_FOLDER}", map_id.to_ascii_lowercase());
    let (mut made, mut materials) = (Vec::new(), Vec::new());
    let src = textures.and_then(|t| t.source(style));
    let mut builtin_faces = Faces::default();
    let mut groups: Vec<((String, String), Faces)> = Vec::new();
    for (k, a) in j.arms.iter().enumerate() {
        let beside: Vec<(P, Vec<P>)> = j.corners.iter().filter(|c| c.arms.0 == k || c.arms.1 == k).map(|c| (c.point, c.arc.clone())).collect();
        if let Some(custom) = &a.custom_marking {
            if let Some(picture) = textures.and_then(|t| t.image(&custom.source)) {
                let aspect = picture.width as f64 / picture.height.max(1) as f64;
                if let Some((poly, uv)) = junction::custom_marking_polygon(a, &outline, &j.cuts, &beside, custom.thick as f64, custom.tile, aspect) {
                    let key = flat_paint(src.as_ref(), style, &folder, "l", picture, &mut made, &mut materials);
                    let idx = match groups.iter().position(|g| g.0 == key) {
                        Some(idx) => idx,
                        None => {
                            groups.push((key, Faces::default()));
                            groups.len() - 1
                        }
                    };
                    groups[idx].1.polygon(&poly, &uv);
                }
            }
        } else {
            for (poly, uv) in junction::marking_polygons(a, &outline, &j.cuts, &beside) {
                builtin_faces.polygon(&poly, &uv);
            }
        }
    }
    if !builtin_faces.tris.is_empty() {
        let name = flat_paint(src.as_ref(), style, &folder, "m", junction::paint_image(), &mut made, &mut materials);
        groups.insert(0, (name, builtin_faces));
    }
    laid(groups, made, materials)
}

/// An existing road decal found in game or mod files on the work drive.
#[derive(Clone, Debug, PartialEq)]
pub struct GameDecal {
    pub name: String,
    /// Texture path relative to the work drive (`dz\structures\roads\decals\data\..._ca.paa`).
    pub texture: String,
    /// Source P3D model path relative to the work drive, if discovered from a `.p3d`.
    pub model: Option<String>,
    pub width: f32,
    pub length: f32,
}

/// Scans the game's road decal folders on `root` (and any `_ca.paa` textures in their `data`
/// subfolders) so users can pick existing decals directly with previews and real sizes.
pub fn scan_game_decals(root: &std::path::Path) -> Vec<GameDecal> {
    let folders = [
        "dz\\structures\\roads\\decals",
        "dz\\structures_bliss\\roads\\decals",
        "dz\\structures_sakhal\\roads\\decals",
    ];
    let mut out: Vec<GameDecal> = Vec::new();
    let mut seen_tex: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for rel in folders {
        let dir = root.join(rel);
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<std::path::PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
        files.sort();
        for p in files {
            if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("p3d")) {
                if let Some(d) = decal_from_file(root, &p) {
                    seen_tex.insert(d.texture.to_ascii_lowercase());
                    out.push(d);
                }
            }
        }
        let data = dir.join("data");
        if let Ok(rd) = std::fs::read_dir(&data) {
            let mut files: Vec<std::path::PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
            files.sort();
            for p in files {
                let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                if !(name.ends_with("_ca.paa") || name.ends_with("_co.paa")) {
                    continue;
                }
                if let Some(d) = decal_from_file(root, &p) {
                    if seen_tex.insert(d.texture.to_ascii_lowercase()) {
                        out.push(d);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()));
    out
}

/// Builds a [`GameDecal`] entry from either a `.p3d` decal model (reading its diffuse texture and
/// footprint size) or an image/PAA texture file on the work drive `root`.
pub fn decal_from_file(root: &std::path::Path, file: &std::path::Path) -> Option<GameDecal> {
    let ext = file.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let stem = file.file_stem()?.to_string_lossy().to_string();
    let nice = stem.trim_start_matches("Decal_").trim_start_matches("decal_").replace('_', " ");
    let rel_of = |p: &std::path::Path| -> String {
        p.strip_prefix(root).unwrap_or(p).to_string_lossy().replace('/', "\\")
    };
    if ext == "p3d" {
        let bytes = std::fs::read(file).ok()?;
        let mesh = dayz_road_tool::mesh3d::parse(&bytes).ok()?;
        let tex = mesh.surfaces.iter().map(|s| s.texture.trim()).find(|t| !t.is_empty() && !t.starts_with('#'))?;
        let mut lo = [f32::MAX; 2];
        let mut hi = [f32::MIN; 2];
        for s in &mesh.surfaces {
            for p in &s.positions {
                lo[0] = lo[0].min(p[0]);
                lo[1] = lo[1].min(p[2]);
                hi[0] = hi[0].max(p[0]);
                hi[1] = hi[1].max(p[2]);
            }
        }
        let width = (hi[0] - lo[0]).clamp(0.3, 40.0);
        let length = (hi[1] - lo[1]).clamp(0.3, 60.0);
        // Normalise `.tga` reference in P3D to `.paa` when that exists on the work drive.
        let mut tex_path = tex.trim_start_matches(['\\', '/']).replace('/', "\\");
        let paa = root.join(&tex_path).with_extension("paa");
        if paa.is_file() {
            tex_path = std::path::Path::new(&tex_path).with_extension("paa").to_string_lossy().replace('/', "\\");
        }
        return Some(GameDecal { name: nice, texture: tex_path, model: Some(rel_of(file)), width: (width * 10.0).round() / 10.0, length: (length * 10.0).round() / 10.0 });
    }
    if crate::pictures::EXTENSIONS.contains(&ext.as_str()) {
        let bytes = std::fs::read(file).ok()?;
        let img = crate::pictures::decode(&file.to_string_lossy(), &bytes)?;
        let (w, h) = img.dimensions();
        let aspect = h as f32 / w.max(1) as f32;
        let width = 2.0f32;
        let length = (width * aspect).clamp(0.4, 20.0);
        return Some(GameDecal { name: nice, texture: rel_of(file), model: None, width, length: (length * 10.0).round() / 10.0 });
    }
    None
}

/// Renders a crisp 64×64 RGBA preview thumbnail of a built-in road marking (`KINDS`) on dark asphalt.
pub fn preview_builtin(id: &str) -> Image {
    const N: u32 = 64;
    let bg = [52u8, 55, 60, 255];
    let paint = [235u8, 238, 240, 255];
    if let Some((w0, l0, polys)) = arrow(id) {
        let inside = |p: P| {
            polys.iter().any(|poly| {
                (0..poly.len()).all(|i| cross(sub(poly[(i + 1) % poly.len()], poly[i]), sub(p, poly[i])) <= 0.0)
                    || (0..poly.len()).all(|i| cross(sub(poly[(i + 1) % poly.len()], poly[i]), sub(p, poly[i])) >= 0.0)
            })
        };
        let span = w0.max(l0).max(1.0);
        let pad = 6.0f64;
        let scale = (N as f64 - pad * 2.0) / span;
        let mut rgba = vec![0u8; (N * N * 4) as usize];
        for y in 0..N {
            for x in 0..N {
                let mut hits = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let px = (x as f64 + (sx as f64 + 0.5) * 0.25 - N as f64 * 0.5) / scale;
                        let py = (N as f64 * 0.5 - (y as f64 + (sy as f64 + 0.5) * 0.25)) / scale;
                        if inside([px, py]) {
                            hits += 1;
                        }
                    }
                }
                let a = hits as f32 / 16.0;
                let mut c = bg;
                for k in 0..3 {
                    c[k] = (bg[k] as f32 * (1.0 - a) + paint[k] as f32 * a) as u8;
                }
                rgba[((y * N + x) * 4) as usize..][..4].copy_from_slice(&c);
            }
        }
        return Image { width: N, height: N, rgba };
    }
    let mut rgba = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            let on = match id {
                "crossing" => (16..48).contains(&y) && x >= 6 && x < 58 && ((x - 6) % 10) < 5,
                "line" => (29..35).contains(&x) && (6..58).contains(&y),
                "dashed" => (29..35).contains(&x) && (6..58).contains(&y) && ((y - 6) % 18) < 10,
                _ => false,
            };
            rgba[((y * N + x) * 4) as usize..][..4].copy_from_slice(if on { &paint } else { &bg });
        }
    }
    Image { width: N, height: N, rgba }
}

/// Renders a crisp 64×64 RGBA preview thumbnail of a built-in junction entry line on dark asphalt.
pub fn preview_entry_line(m: super::Marking) -> Image {
    use super::Marking as M;
    const N: u32 = 64;
    let bg = [52u8, 55, 60, 255];
    let edge = [82u8, 86, 92, 255];
    let paint = [235u8, 238, 240, 255];
    let mut rgba = vec![0u8; (N * N * 4) as usize];
    for y in 0..N {
        for x in 0..N {
            // Subtle horizontal line near the top representing the main road edge.
            let mut c = if (8..11).contains(&y) { edge } else { bg };
            let on = match m {
                M::None => false,
                M::Stop => (26..36).contains(&y) && (8..56).contains(&x),
                M::GiveWayBlocks => (26..36).contains(&y) && (8..56).contains(&x) && ((x - 8) % 14) < 8,
                M::GiveWayTriangles => {
                    if (24..40).contains(&y) && (8..56).contains(&x) {
                        let local_x = ((x - 8) % 16) as f32;
                        let frac = (y - 24) as f32 / 16.0; // 0 at top base, 1 at tip pointing down
                        let half = (1.0 - frac) * 5.5;
                        (local_x - 7.5).abs() <= half
                    } else {
                        false
                    }
                }
            };
            if on {
                c = paint;
            }
            rgba[((y * N + x) * 4) as usize..][..4].copy_from_slice(&c);
        }
    }
    Image { width: N, height: N, rgba }
}

/// A texture of paint (or a picture), with flat normal and specular maps like the road's average
/// and a material made from the road's.
fn flat_paint(src: Option<&junction::Source>, style: &RoadStyle, folder: &str, prefix: &str, colour: Arc<Image>, made: &mut Vec<(String, Arc<Image>)>, materials: &mut Vec<(String, String)>) -> (String, String) {
    let Some(src) = src else {
        let name = format!("{folder}\\{prefix}_{:016x}_ca.paa", junction::fnv(&colour.rgba));
        made.push((name.clone(), colour));
        return (name, style.material.clone());
    };
    let draw = |t: &junction::Tex, map| match map {
        Map::Colour => Image { width: colour.width, height: colour.height, rgba: colour.rgba.clone() },
        Map::Normal => junction::flat([128, 128, 255, 255]),
        Map::Specular => {
            let m = t.mean(0.0, 1.0);
            junction::flat([m[0] as u8, m[1] as u8, m[2] as u8, 255])
        }
    };
    junction::layer(src, &style.material, folder, prefix, &format!("{:016x}{}x{}", junction::fnv(&colour.rgba), colour.width, colour.height), &draw, None, made, materials)
}

/// The model of markings lying on roads: their faces by texture and material.
fn laid(mut groups: Vec<((String, String), Faces)>, made: Vec<(String, Arc<Image>)>, materials: Vec<(String, String)>) -> Option<Piece> {
    groups.retain(|g| !g.1.tris.is_empty());
    if groups.is_empty() {
        return None;
    }
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in groups.iter().flat_map(|g| g.1.pts.iter()) {
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let origin = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5];
    let mut visual = Lod::new(0.0);
    for ((texture, material), f) in &groups {
        let pts: Vec<[f32; 3]> = f.pts.iter().map(|p| [(p[0] - origin[0]) as f32, LIFT, (p[1] - origin[1]) as f32]).collect();
        visual.add_triangles(&pts, &f.uv, &f.tris, POINT_ON_SURFACE, texture, material);
    }
    visual.set_property("lodnoshadow", "1");
    visual.add_uv_set();
    let mut geometry = Lod::new(LOD_GEOMETRY);
    // Lifted above the road: binarising must not move it to the middle of its faces.
    geometry.set_property("autocenter", "0");
    geometry.add_uv_set();
    Some(Piece { origin: [origin[0] as f32, origin[1] as f32], height: None, underground: false, model: Model { lods: vec![visual, geometry] }, textures: made, materials, over_roads: true, part: super::packing::Part::Roads })
}

#[cfg(test)]
mod tests {
    use super::super::{layout, RoadMark, RoadNet};
    use super::*;


    fn road(marks: Vec<RoadMark>) -> (RoadNet, super::super::Layout) {
        let mut n = RoadNet::default();
        let a = n.add_node([100.0, 100.0]);
        let b = n.add_node([160.0, 100.0]);
        let e = n.connect(a, b, "asf2").unwrap();
        n.edges.iter_mut().find(|x| x.id == e).unwrap().marks = marks;
        let styles: HashMap<String, RoadStyle> = [("asf2".to_string(), RoadStyle::builtin("asf2"))].into();
        let lay = layout(&n, &styles);
        (n, lay)
    }

    fn faces(marks: Vec<RoadMark>) -> (Piece, usize) {
        let (n, lay) = road(marks);
        let p = model(&n.edges[0], &lay.edges[0], &RoadStyle::builtin("asf2"), None, "Map").unwrap();
        let count = p.model.lod(0.0).unwrap().faces.len();
        (p, count)
    }

    fn mark(kind: &str, along: f32, width: f32, length: f32) -> RoadMark {
        RoadMark { kind: kind.into(), along, across: 0.0, angle: 0.0, width, length }
    }

    #[test]
    fn markings_lie_where_asked_and_add_stripes_instead_of_stretching() {
        // An arrow 20 m along an east-going road, 2 m to its right (south): one picture.
        let (p, _) = faces(vec![RoadMark { across: 2.0, ..mark("arrow_straight", 20.0, 1.0, 5.0) }]);
        let v = p.model.lod(0.0).unwrap();
        let at: Vec<[f32; 2]> = v.points.iter().map(|q| [q.0[0] + p.origin[0], q.0[2] + p.origin[1]]).collect();
        assert!(at.iter().all(|q| (q[0] - 120.0).abs() <= 2.51 && (q[1] - 98.0).abs() <= 0.51), "{at:?}");
        assert!(v.points.iter().all(|q| (q.0[1] - LIFT).abs() < 1e-6));
        assert!(p.textures.iter().any(|(n, _)| n.starts_with("map\\generated_roads\\a_")));
        // A crossing twice as wide has about twice the stripes, each as wide as before.
        let (_, narrow) = faces(vec![mark("crossing", 30.0, 3.0, 4.0)]);
        let (_, wide) = faces(vec![mark("crossing", 30.0, 6.0, 4.0)]);
        assert!(wide >= 2 * narrow - 8 && wide > narrow, "{narrow} {wide}");
        // A dashed line twice as long has more dashes.
        let (_, short) = faces(vec![mark("dashed", 30.0, 0.12, 12.0)]);
        let (_, long) = faces(vec![mark("dashed", 30.0, 0.12, 36.0)]);
        assert!(long > short);
        // A picture that cannot be read leaves no model.
        let (n, lay) = road(vec![mark("C:\\nowhere\\missing.png", 10.0, 2.0, 2.0)]);
        assert!(model(&n.edges[0], &lay.edges[0], &RoadStyle::builtin("asf2"), None, "Map").is_none());
    }

    #[test]
    fn markings_are_kept_by_the_project_and_split_with_their_road() {
        let (mut n, _) = road(vec![mark("arrow_left", 10.0, 1.5, 5.0), mark("C:\\pics\\logo.png", 45.0, 3.0, 3.0)]);
        let json = serde_json::to_string(&n).unwrap();
        let back: RoadNet = serde_json::from_str(&json).unwrap();
        assert_eq!(back, n);
        // A road without markings or signs writes none, as older versions knew it.
        let mut plain = n.clone();
        plain.edges[0].marks.clear();
        let json = serde_json::to_string(&plain).unwrap();
        assert!(!json.contains("marks") && !json.contains("signs"), "{json}");
        let e = n.edges[0].id;
        n.split_edge(e, [130.0, 100.0]);
        let first = n.edges.iter().find(|x| x.marks.iter().any(|m| m.kind == "arrow_left")).unwrap();
        let second = n.edges.iter().find(|x| x.marks.iter().any(|m| m.kind.ends_with("logo.png"))).unwrap();
        assert_ne!(first.id, second.id);
        assert!((second.marks[0].along - 15.0).abs() < 1e-3);
    }

    #[test]
    fn custom_entry_line_and_previews_work() {
        // Built-in marking and entry line previews produce 64×64 thumbnails with visible paint.
        for k in KINDS {
            let img = preview_builtin(k.id);
            assert_eq!((img.width, img.height), (64, 64));
            assert!(img.rgba.chunks_exact(4).any(|p| p[0] > 180), "preview {} should show paint", k.id);
        }
        for m in [super::super::Marking::Stop, super::super::Marking::GiveWayTriangles, super::super::Marking::GiveWayBlocks] {
            let img = preview_entry_line(m);
            assert_eq!((img.width, img.height), (64, 64));
            assert!(img.rgba.chunks_exact(4).any(|p| p[0] > 180));
        }

        // Custom entry line renders into the junction's entries model.
        let d = tempfile::tempdir().unwrap();
        let file = d.path().join("custom_stop.png");
        image::RgbaImage::from_pixel(16, 8, image::Rgba([255, 220, 40, 255])).save(&file).unwrap();
        let mut pics = crate::pictures::Pictures::new();
        let src = crate::pictures::import(&mut pics, &file).unwrap();

        let mut net = RoadNet::default();
        net.custom_entry_lines.push(super::super::CustomEntryLine { id: "yellow_stop".into(), name: "Yellow stop".into(), source: src, thick: 0.6, tile: false });
        let c = net.add_node([100.0, 100.0]);
        let w = net.add_node([40.0, 100.0]);
        let e = net.add_node([160.0, 100.0]);
        let s = net.add_node([100.0, 40.0]);
        net.connect(w, c, "asf2");
        net.connect(c, e, "asf2");
        let side = net.connect(s, c, "asf2").unwrap();
        net.set_custom_marking(side, c, "yellow_stop".into());

        let styles: HashMap<String, RoadStyle> = [("asf2".to_string(), RoadStyle::builtin("asf2"))].into();
        let lay = layout(&net, &styles);
        let tex = Textures::new(d.path());
        tex.set_pictures(&pics);
        let piece = entries(&lay.junctions[0], &styles, Some(&tex), "Map").expect("custom entry line piece");
        assert!(!piece.model.lod(0.0).unwrap().faces.is_empty());
        assert!(piece.textures.iter().any(|(n, _)| n.contains("\\l_")));
    }
}
