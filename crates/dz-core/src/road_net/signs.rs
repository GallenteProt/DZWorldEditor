//! Signs beside generated roads: the game's own models (`dz\structures\signs\traffic`) standing
//! where a road comes to a junction (or to any of its nodes), facing the coming driver, and
//! moving with the road. They go into the map as objects of their models, as any placed object.
//!
//! What the game's traffic signs are (from their textures): `sign_priority` give way (A-7),
//! `sign_stop_new` stop (B-20), `sign_main_new` priority road (D-1), `sign_main_end` its end
//! (D-2), `sign_crossRoadMain` crossroads with a minor road (A-6a); the ones without `_new` (or,
//! for give way, with it) are the worn versions. Their face looks along the model's -Z, its
//! pole stands at the model's middle, so a sign turned by yaw (clockwise, as Terrain Builder
//! turns objects) faces along (-sin yaw, -cos yaw).

use super::structure::{Decks, Ground, KERB};
use super::{add, cross, left, mul, sub, Layout, RoadNet, P};

/// Folder of the game's traffic signs.
const TRAFFIC: &str = "dz\\structures\\signs\\traffic";

/// Signs offered by name: the name, and the model's file in `TRAFFIC`.
pub const PRESETS: &[(&str, &str)] = &[
    ("Give way (A-7)", "sign_priority"),
    ("Give way, worn (A-7)", "sign_priority_new"),
    ("Stop (B-20)", "sign_stop_new"),
    ("Stop, worn (B-20)", "sign_stop"),
    ("Priority road (D-1)", "sign_main_new"),
    ("Priority road, worn (D-1)", "sign_main"),
    ("End of priority road (D-2)", "sign_main_end"),
    ("Crossroads with a minor road (A-6a)", "sign_crossRoadMain"),
    ("Other danger (A-30)", "sign_danger"),
    ("No entry (B-2)", "sign_noDriving_new"),
    ("One way (D-3)", "sign_oneWay"),
    ("Pedestrian crossing (D-6)", "sign_pedCrossing"),
];

/// The work drive path of a preset's model.
pub fn preset_model(file: &str) -> String {
    format!("{TRAFFIC}\\{file}.p3d")
}

/// The name of the preset a model is, if it is one.
pub fn preset_name(model: &str) -> Option<&'static str> {
    PRESETS.iter().find(|(_, f)| preset_model(f).eq_ignore_ascii_case(model.trim())).map(|(n, _)| *n)
}

/// A sign where it stands: its model, its place on the map, its height over the ground (on
/// bridges and in tunnels) and its yaw (degrees, clockwise).
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedSign {
    pub model: String,
    pub x: f32,
    pub z: f32,
    pub elevation: f32,
    pub yaw: f32,
}

/// Where the ray from `from` along `dir` first leaves the polygon `poly`, m; none if it does not.
fn exit(poly: &[P], from: P, dir: P) -> Option<f64> {
    let mut best: Option<f64> = None;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let e = sub(b, a);
        let det = cross(dir, e);
        if det.abs() < 1e-12 {
            continue;
        }
        let t = cross(sub(a, from), e) / det;
        let u = cross(sub(a, from), dir) / det;
        if t > 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&u) {
            best = Some(best.map_or(t, |b: f64| b.min(t)));
        }
    }
    best
}

/// Every sign of the network where it stands, by the layout made for it and the ground round its
/// bridges and tunnels.
pub fn placed(net: &RoadNet, lay: &Layout, ground: &Ground) -> Vec<PlacedSign> {
    let mut out = Vec::new();
    let decks = Decks::of(net, lay, ground);
    for (i, shape) in lay.edges.iter().enumerate() {
        let Some(edge) = net.edge(shape.edge) else { continue };
        let length = shape.curve.length();
        for (starts, signs) in [(true, &edge.signs_a), (false, &edge.signs_b)] {
            if signs.is_empty() {
                continue;
            }
            let node = if starts { edge.a } else { edge.b };
            // Where the road enters the junction there, if it is one: the line across it.
            let junction = lay.junctions.iter().find(|j| j.node == node);
            let arm = junction.and_then(|j| j.arms.iter().find(|a| a.index == i && a.starts == starts));
            let line = arm.map_or(0.0, |a| a.join + a.mark_place.offset.max(0.0) as f64);
            let outline: Vec<P> = junction.map_or(Vec::new(), |j| j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect());
            for sign in signs {
                let d = (line + sign.back as f64).clamp(0.0, length);
                let (p, h) = shape.curve.at(if starts { d } else { length - d });
                // The road leaves the node along `out`; its driver comes the other way and keeps
                // right, which is the left of `out`.
                let out_dir = if starts { h } else { mul(h, -1.0) };
                let side = if sign.left { mul(left(out_dir), -1.0) } else { left(out_dir) };
                let beside = exit(&outline, p, side).filter(|_| !outline.is_empty()).unwrap_or(0.0).max(shape.half);
                let s = if starts { d } else { length - d };
                // On a bridge or in a tunnel it stands on the kerb, inside the railing.
                let walk = edge.bridge.as_ref().map(|b| b.walk).or(edge.tunnel.as_ref().map(|t| t.walk)).filter(|_| s >= shape.from && s <= shape.to);
                let away = walk.map_or(beside + sign.out as f64, |w| (beside + sign.out as f64).min(shape.half + w.max(0.0) as f64 - 0.45));
                let at = add(p, mul(side, away));
                let elevation = walk.and_then(|_| decks.height(i, at)).map_or(0.0, |h| h + KERB - ground.height(at));
                let yaw = (-out_dir[0]).atan2(-out_dir[1]).to_degrees() + sign.turn as f64;
                out.push(PlacedSign { model: sign.model.clone(), x: at[0] as f32, z: at[1] as f32, elevation: elevation as f32, yaw: yaw.rem_euclid(360.0) as f32 });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::{layout, Marking, RoadSign, RoadStyle};
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn signs_stand_beside_the_road_facing_the_coming_driver() {
        // A road east to west through a node, and one going north from it.
        let mut n = RoadNet::default();
        let c = n.add_node([100.0, 100.0]);
        let e = n.add_node([160.0, 100.0]);
        let w = n.add_node([40.0, 100.0]);
        let s = n.add_node([100.0, 170.0]);
        n.connect(c, e, "asf2");
        n.connect(c, w, "asf2");
        let north = n.connect(c, s, "asf2").unwrap();
        n.set_marking(north, c, Marking::Stop);
        n.set_signs(north, c, vec![RoadSign::new(&preset_model("sign_stop_new"))]);
        let styles: HashMap<String, RoadStyle> = [("asf2".to_string(), RoadStyle::builtin("asf2"))].into();
        let lay = layout(&n, &styles);
        let signs = placed(&n, &lay, &Ground::default());
        assert_eq!(signs.len(), 1);
        let sign = &signs[0];
        // The driver comes south down the north road and keeps right: the sign is west of the
        // road, off its paving and the junction's, near the line, and faces north at him.
        assert!(sign.x < 100.0 - 4.5 && sign.x > 100.0 - 12.0, "{sign:?}");
        assert!(sign.z > 103.0 && sign.z < 118.0, "{sign:?}");
        let j = &lay.junctions[0];
        let outline: Vec<P> = j.outline.iter().map(|p| [p[0] as f64, p[1] as f64]).collect();
        let inside = |p: P| {
            let mut k = false;
            for i in 0..outline.len() {
                let (a, b) = (outline[i], outline[(i + 1) % outline.len()]);
                if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) {
                    k = !k;
                }
            }
            k
        };
        assert!(!inside([sign.x as f64, sign.z as f64]));
        let facing = [-(sign.yaw.to_radians().sin()), -(sign.yaw.to_radians().cos())];
        assert!(facing[1] > 0.99, "{facing:?}");
        // On the left, further back: east of the road, further north.
        n.set_signs(north, c, vec![RoadSign { left: true, back: 10.0, ..RoadSign::new(&preset_model("sign_stop_new")) }]);
        let moved = &placed(&n, &lay, &Ground::default())[0];
        assert!(moved.x > 104.5 && moved.z > sign.z + 8.0, "{moved:?}");
        assert_eq!(preset_name(&preset_model("sign_main_new")), Some("Priority road (D-1)"));
    }
}
