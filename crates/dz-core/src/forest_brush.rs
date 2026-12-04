//! The forest brush of the Forest tab. It plants the trees of a forest preset where the user
//! paints, with the options of the forest generator ([`ForestGen`]) that make sense for a brush:
//! the size of the trees, clearings, the steepest slope, the margin from the edges of the map, more
//! presets planted under the trees, the places kept free of trees, and the edge of the painted
//! zone (a wandering line, a band with its own density, patches and presets, rings behind it, and
//! the forest growing to full density behind them).
//!
//! The edge is worked out for everything painted since the forest was chosen (the editor keeps
//! those strokes together), so strokes join without seams; where a stroke meets trees that were
//! standing before there is no edge, the forest goes on into them.
use crate::assets::AssetIndex;
use crate::library::ForestGen;
use crate::noise::Perlin;
use forest_core::preset::{band_at, Band};

/// The trees of a forest preset, to plant one at a time. Each tree is chosen by the weights of
/// the preset and gets a size in the range of its species, as the forest generator gives it.
#[derive(Clone, Debug, Default)]
pub struct ForestBrush {
    /// (model path, weight, smallest size, largest size)
    plants: Vec<(String, f32, f32, f32)>,
    total: f32,
    /// Trees the preset puts in a hectare.
    pub density_per_ha: f32,
    /// Models of the preset not found on the work drive.
    pub missing: Vec<String>,
}

impl ForestBrush {
    pub fn new(preset: &forest_core::user_presets::UserPreset, assets: &AssetIndex) -> Self {
        let vanilla = forest_core::species::vanilla_library();
        let mut b = ForestBrush { density_per_ha: preset.density_per_ha, ..Default::default() };
        for (model, weight) in preset.weights.iter().filter(|w| w.1 > 0.0) {
            let Some(path) = assets.resolve(model) else {
                b.missing.push(model.clone());
                continue;
            };
            let (lo, hi) = vanilla.iter().find(|s| s.model.eq_ignore_ascii_case(model)).map(|s| (s.scale_min, s.scale_max)).unwrap_or((0.9, 1.1));
            b.plants.push((path.to_string(), *weight, lo.min(hi), hi.max(lo)));
            b.total += weight;
        }
        b
    }

    pub fn is_empty(&self) -> bool {
        self.plants.is_empty()
    }

    /// The model paths the brush plants.
    pub fn models(&self) -> impl Iterator<Item = &str> {
        self.plants.iter().map(|p| p.0.as_str())
    }

    /// A tree chosen by weight, and its size, from `seed`.
    pub fn pick(&self, seed: u32) -> Option<(&str, f32)> {
        let mut left = (seed >> 8) as f32 / (u32::MAX >> 8) as f32 * self.total;
        let mut chosen = self.plants.first()?;
        for p in &self.plants {
            chosen = p;
            left -= p.1;
            if left <= 0.0 {
                break;
            }
        }
        // The size from other bits than the choice, so the two do not go together.
        let k = (seed.wrapping_mul(0x9E37_79B9) >> 22) as f32 / 1023.0;
        Some((chosen.0.as_str(), chosen.2 + (chosen.3 - chosen.2) * k))
    }

    /// A tree chosen by weight from `seed`, with a size in (lo, hi), or its species' size when
    /// that is 1 to 1, as the forest generator does.
    pub fn pick_sized(&self, seed: u32, lo: f32, hi: f32) -> Option<(&str, f32)> {
        let (model, species) = self.pick(seed)?;
        Some((model, scale(lo, hi, species, seed)))
    }
}

/// The size of a tree whose species gave it `species`: a size between `lo` and `hi` unless
/// those are 1 to 1, as the forest generator does.
pub fn scale(lo: f32, hi: f32, species: f32, seed: u32) -> f32 {
    if (lo - 1.0).abs() < 1e-6 && (hi - 1.0).abs() < 1e-6 {
        return species;
    }
    let k = (seed.wrapping_mul(0x2545_F491).rotate_left(7) >> 22) as f32 / 1023.0;
    lo + (hi.max(lo) - lo) * k
}

/// Whether `p` lies in a clearing of the given strength and size, as the generator makes them.
pub fn in_clearing(strength: f64, scale_m: f64, seed: u64, p: [f32; 2]) -> bool {
    forest_core::scatter::in_clearing(f64::from(p[0]), f64::from(p[1]), strength, scale_m, seed)
}

/// A number from 0 to 1 of a place on the map, the same each time, for thinning trees.
pub fn chance(p: [f32; 2]) -> f32 {
    let h = (p[0].to_bits().wrapping_mul(0x9E37_79B9) ^ p[1].to_bits().rotate_left(16)).wrapping_mul(0x85EB_CA6B);
    (h >> 8) as f32 / (u32::MAX >> 8) as f32
}

/// Whether `p` lies within `pad` metres of the edges of a map `size` metres across: the forest
/// generator's edge padding keeps trees out of there.
pub fn near_map_edge(pad: f64, size: f32, p: [f32; 2]) -> bool {
    let pad = pad.max(0.0) as f32;
    p[0] < pad || p[1] < pad || p[0] > size - pad || p[1] > size - pad
}

/// What becomes of a tree once the edge of what was painted is shaped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeFate {
    /// Inside the forest: it stays as it is.
    Inside,
    /// In the edge band: it stays, from an edge preset when there is one.
    Edge,
    /// In one of the rings behind the band: it stays, from the preset of the ring.
    Ring(usize),
    /// Outside the line of the forest, or thinned out: it goes.
    Gone,
}

/// How far the line of the forest wanders in from the outline at `p`, in metres.
fn wander(g: &ForestGen, p: [f32; 2], noise: &Perlin) -> f32 {
    let e = &g.project.edges;
    if !e.enabled || e.jagged_m <= 0.0 {
        return 0.0;
    }
    let wave = (e.band_width_m as f32 * 3.0).max(20.0);
    e.jagged_m as f32 * (noise.fbm(p[0] / wave, p[1] / wave, 3, 0.5, 2.0) * 0.5 + 0.5).clamp(0.0, 1.0)
}

/// What becomes of a tree of the forest at `p`, `depth` metres inside the outline of what was
/// painted. The brush plants `density_per_ha` trees, against which the densities of the edge and of
/// the rings are taken.
pub fn edge_fate(g: &ForestGen, density_per_ha: f32, p: [f32; 2], depth: f32, noise: &Perlin) -> EdgeFate {
    let e = &g.project.edges;
    let d = depth - wander(g, p, noise);
    if d < 0.0 {
        return EdgeFate::Gone;
    }
    if !e.enabled {
        return EdgeFate::Inside;
    }
    let chance = chance(p);
    let width = e.band_width_m.max(0.0) as f32;
    let widths: Vec<f64> = g.rings.iter().map(|r| f64::from(r.width_m)).collect();
    // Which band a tree falls in is drawn apart from whether it is thinned out.
    let band = match widths.len() {
        0 if d < width => Band::Edge,
        0 => Band::Forest,
        _ => band_at(f64::from(width), e.blend_inside_m, &widths, f64::from(d), f64::from(self::chance([p[1], p[0]]))),
    };
    if let Band::Ring(k) = band {
        let share = g.rings[k].density_per_ha / density_per_ha.max(1e-3);
        return if chance < share { EdgeFate::Ring(k) } else { EdgeFate::Gone };
    }
    if band == Band::Edge {
        // The band grows in patches, when it has them.
        if e.patch_size_m > 0.0 {
            let s = e.patch_size_m as f32;
            let n = noise.fbm(p[0] / s + 71.3, p[1] / s - 19.7, 3, 0.5, 2.0) * 0.5 + 0.5;
            if n > e.patch_cover as f32 {
                return EdgeFate::Gone;
            }
        }
        let share = (e.density_per_ha / density_per_ha.max(1e-3)).clamp(0.0, 1.0);
        return if chance < share { EdgeFate::Edge } else { EdgeFate::Gone };
    }
    let blend = e.blend_inside_m.max(0.0) as f32;
    let inner = d - width;
    if widths.is_empty() && blend > 0.0 && inner < blend && chance > inner / blend {
        return EdgeFate::Gone;
    }
    EdgeFate::Inside
}

/// What the edge and the rings of `g` need on top of a forest of `density_per_ha`: the same edge
/// with only the plants that are missing, and how many of those to plant in a hectare. Their fate
/// is that of [`edge_fate`], but none stays inside the forest. None when nothing is denser than
/// the forest.
pub fn edge_extra(g: &ForestGen, density_per_ha: f32) -> Option<(ForestGen, f32)> {
    // 0 plants as many trees as fit.
    if !g.project.edges.enabled || density_per_ha <= 0.0 {
        return None;
    }
    let mut more = g.clone();
    let mut most = 0f32;
    for d in std::iter::once(&mut more.project.edges.density_per_ha).chain(more.rings.iter_mut().map(|r| &mut r.density_per_ha)) {
        *d = (*d - density_per_ha).max(0.0);
        most = most.max(*d);
    }
    (most > 0.0).then_some((more, most))
}

/// How far apart plants may stand to make `per_ha` of them fit, and at most `spacing`.
pub fn fitting_spacing(spacing: f32, per_ha: f32) -> f32 {
    spacing.min((4000.0 / per_ha.max(1.0)).sqrt())
}

/// Whether a plant of a further preset (undergrowth) at `p` stays: not beyond the line of the
/// forest.
pub fn layer_stays(g: &ForestGen, p: [f32; 2], depth: f32, noise: &Perlin) -> bool {
    depth - wander(g, p, noise) >= 0.0
}

/// One of the edge presets, by share, from `seed`; None keeps the forest's own trees.
pub fn edge_preset(g: &ForestGen, seed: u32) -> Option<&str> {
    let total: f32 = g.edge_presets.iter().filter(|e| !e.0.is_empty()).map(|e| e.1.max(0.0)).sum();
    if total <= 0.0 {
        return None;
    }
    let mut left = (seed >> 8) as f32 / (u32::MAX >> 8) as f32 * total;
    let mut chosen = None;
    for (name, share) in g.edge_presets.iter().filter(|e| !e.0.is_empty()) {
        chosen = Some(name.as_str());
        left -= share.max(0.0);
        if left <= 0.0 {
            break;
        }
    }
    chosen
}

/// How deep `p` lies inside the zone painted by the dabs `(centre, radius)`: how far it is from
/// the outline of the circle it lies deepest in. Negative outside them all.
pub fn zone_depth(dabs: &[([f32; 2], f32)], p: [f32; 2]) -> f32 {
    dabs.iter().map(|(c, r)| r - (c[0] - p[0]).hypot(c[1] - p[1])).fold(f32::MIN, f32::max)
}

/// How deep points lie inside the zone painted by dabs `(centre, radius)`: the distance to its
/// outline, worked out on a grid over the whole zone. Where strokes lie side by side, a point
/// between them is near the rim of each circle but deep inside the zone, and this says so;
/// [`zone_depth`] alone would make a band of edge there.
pub struct ZoneDepth {
    x0: f32,
    z0: f32,
    cell: f32,
    w: usize,
    h: usize,
    /// Distance in metres from each cell's middle to the outline; 0 outside.
    dist: Vec<f32>,
    dabs: Vec<([f32; 2], f32)>,
}

impl ZoneDepth {
    /// The depths over the whole zone.
    pub fn new(dabs: &[([f32; 2], f32)]) -> Self {
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for (c, r) in dabs {
            lo = [lo[0].min(c[0] - r), lo[1].min(c[1] - r)];
            hi = [hi[0].max(c[0] + r), hi[1].max(c[1] + r)];
        }
        Self::around(dabs, [lo[0], lo[1], hi[0], hi[1]], 0.0)
    }

    /// The depths in the box `area` (min x, min z, max x, max z), right up to `reach` metres: a
    /// spot deeper than that is only known to be at least that deep. The grid is half a metre
    /// whatever the size of the zone, so painting more of it somewhere else never moves the
    /// depths here.
    pub fn around(dabs: &[([f32; 2], f32)], area: [f32; 4], reach: f32) -> Self {
        // The outline that matters is at most `reach` from the area; a cell of margin beyond.
        let m = reach.max(0.0) + 1.0;
        let (lo, hi) = ([area[0] - m, area[1] - m], [area[2] + m, area[3] + m]);
        let dabs: Vec<([f32; 2], f32)> = dabs.iter().copied().filter(|(c, r)| c[0] + r >= lo[0] && c[0] - r <= hi[0] && c[1] + r >= lo[1] && c[1] - r <= hi[1]).collect();
        if dabs.is_empty() || hi[0] <= lo[0] || hi[1] <= lo[1] {
            return Self { x0: 0.0, z0: 0.0, cell: 1.0, w: 0, h: 0, dist: Vec::new(), dabs };
        }
        // Half a metre, coarser only for a very large area: at most about 4 million cells.
        let span = ((hi[0] - lo[0]) * (hi[1] - lo[1])).max(1.0);
        let cell = (span / 4.0e6).sqrt().max(0.5);
        let (x0, z0) = (lo[0], lo[1]);
        let (w, h) = (((hi[0] - x0) / cell) as usize + 2, ((hi[1] - z0) / cell) as usize + 2);
        let mut inside = vec![false; w * h];
        for (c, r) in &dabs {
            let (i0, i1) = (((c[0] - r - x0) / cell).floor().max(0.0) as usize, (((c[0] + r - x0) / cell).ceil() as usize).min(w - 1));
            let (j0, j1) = (((c[1] - r - z0) / cell).floor().max(0.0) as usize, (((c[1] + r - z0) / cell).ceil() as usize).min(h - 1));
            for j in j0..=j1 {
                let pz = z0 + (j as f32 + 0.5) * cell;
                for i in i0..=i1 {
                    let px = x0 + (i as f32 + 0.5) * cell;
                    if (px - c[0]).powi(2) + (pz - c[1]).powi(2) <= r * r {
                        inside[j * w + i] = true;
                    }
                }
            }
        }
        // Squared distance to the nearest cell outside, by rows then by columns (Felzenszwalb).
        // Cells past the edge of the grid count as neither: deeper than `reach` is all one.
        const FAR: f64 = 1e18;
        let mut sq: Vec<f64> = inside.iter().map(|i| if *i { FAR } else { 0.0 }).collect();
        let n = w.max(h);
        let (mut f, mut d, mut v, mut z) = (vec![0.0; n], vec![0.0; n], vec![0usize; n], vec![0.0; n + 1]);
        for j in 0..h {
            f[..w].copy_from_slice(&sq[j * w..(j + 1) * w]);
            edt_1d(&f[..w], &mut d[..w], &mut v, &mut z);
            sq[j * w..(j + 1) * w].copy_from_slice(&d[..w]);
        }
        for i in 0..w {
            for j in 0..h {
                f[j] = sq[j * w + i];
            }
            edt_1d(&f[..h], &mut d[..h], &mut v, &mut z);
            for j in 0..h {
                sq[j * w + i] = d[j];
            }
        }
        // From the middle of a cell inside to the outline, halfway to the cell outside.
        let dist = sq.iter().map(|s| if *s > 0.0 { ((s.sqrt() - 0.5) * cell as f64).max(0.0) as f32 } else { 0.0 }).collect();
        Self { x0, z0, cell, w, h, dist, dabs }
    }

    /// How far `p` lies inside the zone, in metres; negative outside it.
    pub fn at(&self, p: [f32; 2]) -> f32 {
        // The circles alone never say deeper than it is, and are exact near a single rim.
        let near = zone_depth(&self.dabs, p);
        if near < 0.0 || self.w == 0 {
            return near;
        }
        let (i, j) = (((p[0] - self.x0) / self.cell) as usize, ((p[1] - self.z0) / self.cell) as usize);
        let grid = if i < self.w && j < self.h { self.dist[j * self.w + i] } else { 0.0 };
        near.max(grid)
    }
}

/// One pass of the squared distance transform over a line of cells (Felzenszwalb and
/// Huttenlocher): `d[q]` becomes the least `(q - p)² + f[p]`.
fn edt_1d(f: &[f64], d: &mut [f64], v: &mut [usize], z: &mut [f64]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f64::NEG_INFINITY;
    z[1] = f64::INFINITY;
    for q in 1..n {
        let qf = q as f64;
        // Where the parabola of q passes the last one kept; z[0] is minus infinity, so k stops at 0.
        let cross = |k: usize| { let p = v[k] as f64; ((f[q] + qf * qf) - (f[v[k]] + p * p)) / (2.0 * qf - 2.0 * p) };
        let mut s = cross(k);
        while s <= z[k] {
            k -= 1;
            s = cross(k);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f64::INFINITY;
    }
    k = 0;
    for (q, out) in d.iter_mut().enumerate().take(n) {
        while z[k + 1] < q as f64 {
            k += 1;
        }
        let p = v[k] as f64;
        *out = (q as f64 - p).powi(2) + f[v[k]];
    }
}

/// The distance from `p` to the nearest of the lines.
pub fn distance_to_lines(lines: &[Vec<[f32; 2]>], p: [f32; 2]) -> f32 {
    let mut best = f32::MAX;
    for line in lines {
        for s in line.windows(2) {
            let (a, b) = (s[0], s[1]);
            let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
            let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / (dx * dx + dz * dz).max(1e-6)).clamp(0.0, 1.0);
            best = best.min((a[0] + dx * t - p[0]).hypot(a[1] + dz * t - p[1]));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use forest_core::user_presets::UserPreset;

    #[test]
    fn picks_by_weight_in_the_species_sizes() {
        let assets = crate::assets::from_paths(vec!["dz\\plants\\tree\\t_betulapendula_2f.p3d".into(), "dz\\plants\\tree\\t_piceaabies_3f.p3d".into()]);
        let preset = UserPreset { group: String::new(), name: "Mix".into(), density_per_ha: 300.0, weights: vec![("t_BetulaPendula_2f".into(), 3.0), ("t_PiceaAbies_3f".into(), 1.0), ("t_Missing".into(), 2.0)] };
        let b = ForestBrush::new(&preset, &assets);
        assert_eq!(b.missing, vec!["t_Missing".to_string()]);
        assert_eq!(b.density_per_ha, 300.0);
        assert_eq!(b.models().count(), 2);
        let vanilla = forest_core::species::vanilla_library();
        let range = |m: &str| vanilla.iter().find(|s| s.model.eq_ignore_ascii_case(m)).map(|s| (s.scale_min, s.scale_max)).unwrap();
        let mut birches = 0;
        for i in 0..4000u32 {
            let (model, scale) = b.pick(i.wrapping_mul(2654435761)).unwrap();
            let stem = model.rsplit('\\').next().unwrap().trim_end_matches(".p3d");
            let (lo, hi) = range(stem);
            assert!(scale >= lo - 1e-5 && scale <= hi + 1e-5, "{stem} {scale}");
            birches += usize::from(stem == "t_betulapendula_2f");
        }
        // Three birches to one spruce.
        assert!((2700..3300).contains(&birches), "{birches}");
        assert!(ForestBrush::new(&UserPreset { weights: Vec::new(), ..preset }, &assets).pick(1).is_none());
        // Sizes: 1 to 1 keeps the species' size, a range sets it.
        assert_eq!(scale(1.0, 1.0, 1.07, 9), 1.07);
        assert!((0..500u32).all(|s| (1.5..=2.0).contains(&scale(1.5, 2.0, 1.0, s.wrapping_mul(2654435761)))));
    }

    fn edged() -> ForestGen {
        let mut g = ForestGen::default();
        let e = &mut g.project.edges;
        (e.enabled, e.band_width_m, e.density_per_ha, e.jagged_m, e.blend_inside_m, e.patch_size_m) = (true, 10.0, 100.0, 0.0, 10.0, 0.0);
        g
    }

    #[test]
    fn the_edge_thins_and_ends_inside_the_zone() {
        let noise = Perlin::new(1);
        let g = edged();
        // The brush plants 200 a hectare and the band 100: about half of the band stays.
        let fates: Vec<EdgeFate> = (0..2000).map(|i| edge_fate(&g, 200.0, [i as f32 * 0.37, i as f32 * 0.11], 5.0, &noise)).collect();
        let kept = fates.iter().filter(|f| **f == EdgeFate::Edge).count();
        assert!((800..1200).contains(&kept), "{kept}");
        assert!(fates.iter().all(|f| *f != EdgeFate::Inside));
        assert_eq!(edge_fate(&g, 200.0, [0.0, 0.0], -1.0, &noise), EdgeFate::Gone);
        assert_eq!(edge_fate(&g, 200.0, [3.0, 4.0], 25.0, &noise), EdgeFate::Inside);
        // Halfway into the blend, about half the trees stay.
        let half = (0..2000).filter(|i| edge_fate(&g, 200.0, [*i as f32 * 0.37, 9.0], 15.0, &noise) == EdgeFate::Inside).count();
        assert!((800..1200).contains(&half), "{half}");
        // Without an edge every tree inside stays; the padding is from the edges of the map.
        let mut plain = ForestGen::default();
        plain.project.edges.enabled = false;
        assert_eq!(edge_fate(&plain, 200.0, [0.0, 0.0], 0.5, &noise), EdgeFate::Inside);
        assert!(near_map_edge(16.0, 1000.0, [10.0, 500.0]) && near_map_edge(16.0, 1000.0, [500.0, 990.0]) && !near_map_edge(16.0, 1000.0, [500.0, 500.0]));
        // A wandering line only ever moves the forest in from the outline.
        let mut jagged = edged();
        (jagged.project.edges.jagged_m, jagged.project.edges.blend_inside_m, jagged.project.edges.density_per_ha) = (6.0, 0.0, 400.0);
        for i in 0..200 {
            let p = [i as f32 * 3.7, i as f32 * 1.3];
            assert_eq!(edge_fate(&jagged, 200.0, p, -0.01, &noise), EdgeFate::Gone);
            assert_eq!(edge_fate(&jagged, 200.0, p, 16.01, &noise), EdgeFate::Inside);
        }
        assert!((zone_depth(&[([0.0, 0.0], 20.0), ([10.0, 0.0], 20.0)], [10.0, 0.0]) - 20.0).abs() < 1e-5);
        assert!(zone_depth(&[([0.0, 0.0], 20.0)], [30.0, 0.0]) < 0.0);
    }

    #[test]
    fn rings_lie_behind_the_edge() {
        let mut g = edged();
        g.project.edges.blend_inside_m = 0.0;
        g.rings = vec![crate::library::ForestRing { preset: "Birches".into(), width_m: 20.0, density_per_ha: 100.0 }];
        let noise = Perlin::new(1);
        let fates = |depth: f32| (0..2000).map(|i| edge_fate(&g, 200.0, [i as f32 * 0.37, i as f32 * 0.11], depth, &noise)).collect::<Vec<_>>();
        assert!(fates(5.0).iter().all(|f| matches!(f, EdgeFate::Edge | EdgeFate::Gone)));
        // Half as many plants as the brush puts down: about half of them stay.
        let ring = fates(20.0);
        assert!(ring.iter().all(|f| matches!(f, EdgeFate::Ring(0) | EdgeFate::Gone)));
        let kept = ring.iter().filter(|f| **f == EdgeFate::Ring(0)).count();
        assert!((800..1200).contains(&kept), "{kept}");
        assert!(fates(31.0).iter().all(|f| *f == EdgeFate::Inside));
    }

    #[test]
    fn a_dense_ring_gets_the_plants_the_forest_lacks() {
        let mut g = edged();
        g.project.edges.blend_inside_m = 0.0;
        g.rings = vec![crate::library::ForestRing { preset: "Birches".into(), width_m: 20.0, density_per_ha: 500.0 }];
        assert!(edge_extra(&g, 500.0).is_none() && edge_extra(&g, 0.0).is_none());
        // The band has 100 a hectare, fewer than the forest: nothing is added there.
        let (more, per_ha) = edge_extra(&g, 200.0).unwrap();
        assert_eq!(per_ha, 300.0);
        let noise = Perlin::new(1);
        for i in 0..200 {
            let p = [i as f32 * 0.37, i as f32 * 0.11];
            assert_eq!(edge_fate(&more, per_ha, p, 5.0, &noise), EdgeFate::Gone);
            assert_eq!(edge_fate(&more, per_ha, p, 20.0, &noise), EdgeFate::Ring(0));
            assert_eq!(edge_fate(&more, per_ha, p, 31.0, &noise), EdgeFate::Inside);
        }
    }

    #[test]
    fn strokes_side_by_side_are_deep_between_them() {
        // Two strokes 30 m apart with a brush of 20 m: between them the circles' rims are 5 m
        // off, but the zone they make together reaches 35 m further each way.
        let mut dabs = Vec::new();
        for k in 0..30 {
            dabs.push(([k as f32 * 5.0, 0.0], 20.0));
            dabs.push(([k as f32 * 5.0, 30.0], 20.0));
        }
        let zd = ZoneDepth::new(&dabs);
        let mid = [70.0, 15.0];
        // Worked out only around a spot, the depths there are the same, up to the reach.
        let local = ZoneDepth::around(&dabs, [65.0, 10.0, 75.0, 20.0], 40.0);
        assert!((local.at(mid) - zd.at(mid)).abs() < 0.6, "{} {}", local.at(mid), zd.at(mid));
        let more: Vec<([f32; 2], f32)> = dabs.iter().copied().chain((0..40).map(|k| ([400.0 + k as f32 * 5.0, 300.0], 20.0))).collect();
        assert!((ZoneDepth::around(&more, [65.0, 10.0, 75.0, 20.0], 40.0).at(mid) - local.at(mid)).abs() < 1e-4);
        assert!((zone_depth(&dabs, mid) - 5.0).abs() < 0.1);
        // Across the strokes the outline is 35 m away (at z = -20 and 50).
        assert!(zd.at(mid) > 30.0, "{}", zd.at(mid));
        // Near a rim it says what the circle says, and outside is outside.
        assert!((zd.at([70.0, -18.0]) - 2.0).abs() < 1.0, "{}", zd.at([70.0, -18.0]));
        assert!(zd.at([70.0, -25.0]) < 0.0);
        // A single circle: its own depth.
        let one = ZoneDepth::new(&[([0.0, 0.0], 10.0)]);
        for p in [[0.0, 0.0], [3.0, 4.0], [7.0, 0.0]] {
            assert!((one.at(p) - zone_depth(&[([0.0, 0.0], 10.0)], p)).abs() < 1.0, "{p:?} {}", one.at(p));
        }
        let mut d = vec![0.0; 5];
        let (mut v, mut z) = (vec![0; 5], vec![0.0; 6]);
        edt_1d(&[1e18, 0.0, 1e18, 1e18, 1e18], &mut d, &mut v, &mut z);
        assert_eq!(d, vec![1.0, 0.0, 1.0, 4.0, 9.0]);
    }

    #[test]
    fn edge_presets_by_share_and_lines_by_distance() {
        let mut g = ForestGen::default();
        assert_eq!(edge_preset(&g, 7), None);
        g.edge_presets = vec![("Bushes".into(), 1.0), ("Birches".into(), 3.0)];
        let birches = (0..4000u32).filter(|i| edge_preset(&g, i.wrapping_mul(2654435761)) == Some("Birches")).count();
        assert!((2700..3300).contains(&birches), "{birches}");
        assert!((distance_to_lines(&[vec![[0.0, 0.0], [10.0, 0.0]]], [5.0, 3.0]) - 3.0).abs() < 1e-5);
        assert!(in_clearing(0.95, 50.0, 1, [0.0, 0.0]) || !in_clearing(0.0, 50.0, 1, [0.0, 0.0]));
        let open = (0..400).filter(|i| in_clearing(0.5, 40.0, 7, [(*i % 20) as f32 * 13.0, (*i / 20) as f32 * 13.0])).count();
        assert!((80..320).contains(&open), "{open}");
    }
}
