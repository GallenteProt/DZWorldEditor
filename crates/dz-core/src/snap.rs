//! Snapping an object to its neighbours by their outlines.
//!
//! Each model has an outline seen from above: the convex hull of its mesh, or its bounding box
//! while the mesh is not loaded. While an object is moved or placed, the corners of its outline
//! are pulled onto the corners of the outlines near it, or onto their sides, so walls, fences
//! and buildings meet without a gap. Corners are preferred: a corner a little further away wins
//! over a side right under the cursor, so pieces line up end to end.

/// How much further a corner may be than a side and still win, as a share of the reach.
const SIDE_PENALTY: f32 = 0.35;

/// The convex hull of `points`, counter-clockwise, each corner once (Andrew's monotone chain).
pub fn hull(points: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let mut p: Vec<[f32; 2]> = points.iter().copied().filter(|q| q[0].is_finite() && q[1].is_finite()).collect();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4);
    if p.len() < 3 {
        return p;
    }
    let turn = |o: [f32; 2], a: [f32; 2], b: [f32; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let chain = |points: &mut dyn Iterator<Item = &[f32; 2]>| {
        let mut out: Vec<[f32; 2]> = Vec::new();
        for q in points {
            while out.len() >= 2 && turn(out[out.len() - 2], out[out.len() - 1], *q) <= 1e-7 {
                out.pop();
            }
            out.push(*q);
        }
        out.pop();
        out
    };
    let mut lower = chain(&mut p.iter());
    lower.extend(chain(&mut p.iter().rev()));
    lower
}

/// The corners of a bounding box seen from above.
pub fn box_outline(min: [f32; 3], max: [f32; 3]) -> Vec<[f32; 2]> {
    vec![[min[0], min[2]], [max[0], min[2]], [max[0], max[2]], [min[0], max[2]]]
}

/// An outline in model coordinates placed on the map: turned by `yaw` degrees (clockwise seen
/// from above, as objects turn), scaled and moved to (x, z).
pub fn placed(outline: &[[f32; 2]], x: f32, z: f32, yaw: f32, scale: f32) -> Vec<[f32; 2]> {
    let (s, c) = yaw.to_radians().sin_cos();
    outline.iter().map(|p| [x + (p[0] * c + p[1] * s) * scale, z + (-p[0] * s + p[1] * c) * scale]).collect()
}

/// The box around an outline: (min x, min z, max x, max z).
pub fn bounds(outline: &[[f32; 2]]) -> [f32; 4] {
    outline.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |b, p| [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])])
}

/// The nearest point to `p` on the segment from `a` to `b`.
fn closest(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> [f32; 2] {
    let (dx, dz) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dz * dz;
    if l2 < 1e-12 {
        return a;
    }
    let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dz) / l2).clamp(0.0, 1.0);
    [a[0] + dx * t, a[1] + dz * t]
}

/// The sides of an outline: each corner with the next, round to the first.
fn sides(o: &[[f32; 2]]) -> impl Iterator<Item = ([f32; 2], [f32; 2])> + '_ {
    let n = o.len();
    let count = if n > 2 { n } else { n.saturating_sub(1) };
    (0..count).map(move |i| (o[i], o[(i + 1) % n]))
}

/// The shift that brings the outline `moving` against the nearest of `others`, when one is
/// within `reach` metres: a corner onto a corner, or failing that a corner onto a side. A shift
/// that makes several corners meet at once wins over a slightly shorter one that makes one meet:
/// the whole end of a wall against the end of the next, not one corner across its thickness.
pub fn snap_shift(moving: &[[f32; 2]], others: &[Vec<[f32; 2]>], reach: f32) -> Option<[f32; 2]> {
    if moving.is_empty() || reach <= 0.0 {
        return None;
    }
    // (shift, penalty) of every way a corner meets a corner or a side within reach.
    let mut offers: Vec<([f32; 2], f32)> = Vec::new();
    let side = reach * SIDE_PENALTY;
    let mut offer = |d: [f32; 2], penalty: f32| {
        if d[0].hypot(d[1]) <= reach {
            offers.push((d, penalty));
        }
    };
    for other in others {
        for a in moving {
            for b in other {
                offer([b[0] - a[0], b[1] - a[1]], 0.0);
            }
            for (p, q) in sides(other) {
                let c = closest(*a, p, q);
                offer([c[0] - a[0], c[1] - a[1]], side);
            }
        }
        for b in other {
            for (p, q) in sides(moving) {
                let c = closest(*b, p, q);
                offer([b[0] - c[0], b[1] - c[1]], side);
            }
        }
    }
    // How many corners of the moved outline then lie on corners (or, counting half, on sides)
    // of the others.
    let near = (reach * 0.05).max(0.01);
    let meets = |d: [f32; 2]| -> f32 {
        let mut n = 0.0;
        for a in moving {
            let a = [a[0] + d[0], a[1] + d[1]];
            let close = |p: [f32; 2]| (p[0] - a[0]).hypot(p[1] - a[1]) <= near;
            if others.iter().any(|o| o.iter().any(|b| close(*b))) {
                n += 1.0;
            } else if others.iter().any(|o| sides(o).any(|(p, q)| close(closest(a, p, q)))) {
                n += 0.5;
            }
        }
        n
    };
    offers.into_iter().map(|(d, penalty)| (d[0].hypot(d[1]) + penalty - meets(d) * reach * 0.5, d)).min_by(|a, b| a.0.total_cmp(&b.0)).map(|b| b.1)
}

/// Snapping by faces: the object turns so one of its sides lies flat against a side of a
/// neighbour, wall against wall, and stays free to slide along it; near an end of that side it
/// lines up with the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FaceSnap {
    /// How far the object moves.
    pub shift: [f32; 2],
    /// Degrees added to the object's turn (clockwise seen from above, as objects turn).
    pub turn: f32,
    /// The side of the neighbour it lies against.
    pub face: [[f32; 2]; 2],
}

/// The most a face snap turns an object, in degrees.
const MAX_TURN: f32 = 45.0;
/// Sides shorter than this, in metres, are corners of a rounded outline, not faces.
const MIN_FACE: f32 = 0.1;

/// The face snap of the outline `moving` (counter-clockwise, as [`hull`] gives it) of an object
/// standing at `centre`, against the outlines `others`, when a side of it comes within `reach`
/// metres of a side of theirs and is turned less than 45 degrees from facing it.
pub fn face_snap(moving: &[[f32; 2]], centre: [f32; 2], others: &[Vec<[f32; 2]>], reach: f32) -> Option<FaceSnap> {
    if moving.len() < 3 || reach <= 0.0 {
        return None;
    }
    let unit = |d: [f32; 2]| { let l = d[0].hypot(d[1]); [d[0] / l, d[1] / l] };
    let dot = |a: [f32; 2], b: [f32; 2]| a[0] * b[0] + a[1] * b[1];
    let turn_about = |p: [f32; 2], a: f32| {
        let (s, c) = a.sin_cos();
        let (x, z) = (p[0] - centre[0], p[1] - centre[1]);
        [centre[0] + x * c - z * s, centre[1] + x * s + z * c]
    };
    let mut best: Option<(f32, FaceSnap)> = None;
    for (a, b) in sides(moving) {
        let dm = [b[0] - a[0], b[1] - a[1]];
        if dm[0].hypot(dm[1]) < MIN_FACE {
            continue;
        }
        // Outward of a counter-clockwise outline is to the right of each side.
        let nm = unit([dm[1], -dm[0]]);
        for other in others.iter().filter(|o| o.len() >= 3) {
            for (p, q) in sides(other) {
                let d = [q[0] - p[0], q[1] - p[1]];
                let len = d[0].hypot(d[1]);
                if len < MIN_FACE {
                    continue;
                }
                let (u, no) = (unit(d), unit([d[1], -d[0]]));
                // Turned to look straight at the neighbour's side.
                let want = [-no[0], -no[1]];
                let angle = (nm[0] * want[1] - nm[1] * want[0]).atan2(dot(nm, want));
                if angle.abs().to_degrees() > MAX_TURN {
                    continue;
                }
                let (a2, b2) = (turn_about(a, angle), turn_about(b, angle));
                // How far it stands off the side, and where it lies along it.
                let gap = dot([a2[0] - p[0], a2[1] - p[1]], no);
                if gap.abs() > reach {
                    continue;
                }
                let (ta, tb) = (dot([a2[0] - p[0], a2[1] - p[1]], u), dot([b2[0] - p[0], b2[1] - p[1]], u));
                if ta.max(tb) < -reach * 0.5 || ta.min(tb) > len + reach * 0.5 {
                    continue;
                }
                // Near an end of the side, the ends line up.
                let slide = [0.0 - ta, 0.0 - tb, len - ta, len - tb].into_iter().filter(|v| v.abs() <= reach).min_by(|x, y| x.abs().total_cmp(&y.abs())).unwrap_or(0.0);
                let shift = [-gap * no[0] + slide * u[0], -gap * no[1] + slide * u[1]];
                let score = gap.abs() + angle.abs().to_degrees() / MAX_TURN * reach * 0.5;
                if best.is_none_or(|b| score < b.0) {
                    best = Some((score, FaceSnap { shift, turn: -angle.to_degrees(), face: [p, q] }));
                }
            }
        }
    }
    best.map(|b| b.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f32, z: f32, half: f32) -> Vec<[f32; 2]> {
        vec![[x - half, z - half], [x + half, z - half], [x + half, z + half], [x - half, z + half]]
    }

    #[test]
    fn hull_keeps_the_outer_corners() {
        let mut pts = square(0.0, 0.0, 1.0);
        pts.extend([[0.0, 0.0], [0.5, 0.2], [-0.3, 0.9], [1.0, 0.0]]);
        let h = hull(&pts);
        assert_eq!(h.len(), 4, "{h:?}");
        for c in square(0.0, 0.0, 1.0) {
            assert!(h.iter().any(|p| (p[0] - c[0]).abs() < 1e-6 && (p[1] - c[1]).abs() < 1e-6), "{c:?} missing from {h:?}");
        }
        // Counter-clockwise: a positive area.
        let area: f32 = (0..h.len()).map(|i| { let (a, b) = (h[i], h[(i + 1) % h.len()]); a[0] * b[1] - b[0] * a[1] }).sum();
        assert!(area > 0.0);
        assert_eq!(hull(&[[1.0, 1.0], [2.0, 2.0]]).len(), 2);
    }

    #[test]
    fn placed_turns_clockwise_like_objects() {
        // A point ahead of the model (+z) goes to +x when the model turns 90 degrees.
        let p = placed(&[[0.0, 1.0]], 10.0, 20.0, 90.0, 2.0);
        assert!((p[0][0] - 12.0).abs() < 1e-5 && (p[0][1] - 20.0).abs() < 1e-5, "{p:?}");
    }

    #[test]
    fn a_corner_meets_a_corner() {
        // A wall 4 m long, its end 0.3 m from the end of another.
        let fixed = vec![square(0.0, 0.0, 1.0)];
        let moving = square(2.3, 0.1, 1.0);
        let d = snap_shift(&moving, &fixed, 1.0).unwrap();
        assert!((d[0] + 0.3).abs() < 1e-5 && (d[1] + 0.1).abs() < 1e-5, "{d:?}");
    }

    #[test]
    fn a_thin_wall_meets_the_whole_end_of_the_next() {
        // Walls 8 m long and 0.45 m thick, end to end; the cursor a little off sideways, so one
        // corner across the thickness is about as near as the matching one.
        let wall = |x: f32, z: f32| vec![[x - 4.0, z - 0.225], [x + 4.0, z - 0.225], [x + 4.0, z + 0.225], [x - 4.0, z + 0.225]];
        let fixed = vec![wall(0.0, 0.0)];
        let d = snap_shift(&wall(8.3, 0.22), &fixed, 0.6).unwrap();
        assert!((d[0] + 0.3).abs() < 1e-4 && (d[1] + 0.22).abs() < 1e-4, "{d:?}");
    }

    #[test]
    fn a_corner_slides_onto_a_side() {
        // Next to a long wall, halfway along it: pushed flush against its side.
        let fixed = vec![vec![[-10.0, -0.5], [10.0, -0.5], [10.0, 0.5], [-10.0, 0.5]]];
        let moving = square(0.0, 1.8, 1.0);
        let d = snap_shift(&moving, &fixed, 1.0).unwrap();
        assert!(d[0].abs() < 1e-5 && (d[1] + 0.3).abs() < 1e-5, "{d:?}");
    }

    #[test]
    fn a_turned_box_lies_flat_against_a_wall() {
        // A wall along z at x 10..11; a box 4 by 2 turned 15 degrees, its right side just off
        // the wall, as in the sketch.
        let wall = vec![[10.0, -10.0], [11.0, -10.0], [11.0, 10.0], [10.0, 10.0]];
        let local = vec![[-2.0, -1.0], [2.0, -1.0], [2.0, 1.0], [-2.0, 1.0]];
        let (x, z, yaw) = (7.7, 0.0, 15.0);
        let moving = placed(&local, x, z, yaw, 1.0);
        let f = face_snap(&moving, [x, z], &[wall.clone()], 1.0).unwrap();
        // Turned back square to the wall, its right side on the wall's face.
        let yaw2 = yaw + f.turn;
        assert!(yaw2.rem_euclid(90.0).min(90.0 - yaw2.rem_euclid(90.0)) < 1e-3, "{yaw2}");
        let after = placed(&local, x + f.shift[0], z + f.shift[1], yaw2, 1.0);
        let right = after.iter().map(|p| p[0]).fold(f32::MIN, f32::max);
        assert!((right - 10.0).abs() < 1e-3, "{after:?}");
        // The face it lies against is the wall's side towards it.
        assert_eq!(f.face, [[10.0, 10.0], [10.0, -10.0]]);
        // Far off or turned too far, nothing.
        assert!(face_snap(&placed(&local, 3.0, 0.0, 15.0, 1.0), [3.0, 0.0], &[wall.clone()], 1.0).is_none());
        assert!(face_snap(&placed(&local, 7.7, 0.0, 60.0, 1.0), [7.7, 0.0], &[wall], 0.5).is_none());
    }

    #[test]
    fn nothing_within_reach_stays_put() {
        let fixed = vec![square(0.0, 0.0, 1.0)];
        assert!(snap_shift(&square(5.0, 0.0, 1.0), &fixed, 1.0).is_none());
        assert!(snap_shift(&[], &fixed, 1.0).is_none());
    }
}
