//! What the map check can put right by itself.
use crate::check::{contains, is_house};
use crate::model_info::{shown_lift, ModelDb, ModelInfo};
use crate::objects::{Obj, ObjectStore, FLAG_UNDERGROUND};
use crate::world::World;
use std::collections::{BTreeMap, HashSet};

/// Height of what an object stands on.
fn bottom(o: &Obj, info: &ModelInfo, w: &World) -> f32 {
    ObjectStore::origin_y(o, &w.height) + shown_lift(o, info, &w.height) + info.bottom() * o.scale
}

/// Lets the objects `ids` down onto the ground, with what stands in and on them. Gives each
/// object that moves as it was and as it should be.
///
/// What the tools may not change stays, as do the pieces of roads, and objects over a building or
/// the sea, which would end up inside it.
pub fn drop_to_ground(w: &World, db: &ModelDb, ids: &[u32]) -> Vec<(u32, Obj, Obj)> {
    let dropped: HashSet<u32> = ids.iter().copied().collect();
    let roads: HashSet<u32> = w.routes.iter().flat_map(|r| r.objects.iter().copied()).collect();
    let free = |id: u32, o: &Obj| w.object_interactive(o) && !roads.contains(&id);
    let mut moved: BTreeMap<u32, (Obj, f32)> = BTreeMap::new();
    for &id in ids {
        let Some(o) = w.objects.get(id).filter(|o| free(id, o)) else { continue };
        let info = db.get(w.objects.model_path(o));
        // The walls of a house and the roots of a tree reach under its origin, which is then what
        // belongs on the ground.
        let from = bottom(o, &info, w);
        let sunk = if info.contact_count > 0 { 0.0 } else { info.min[1].min(0.0) * o.scale };
        let down = from - sunk - w.height.sample(o.x, o.z);
        if !info.known || w.height.sample(o.x, o.z) < w.meta.sea_level || from <= w.height.sample(o.x, o.z) + 0.01 {
            continue;
        }
        let top = ObjectStore::origin_y(o, &w.height) + info.max[1] * o.scale;
        // Far enough for the widest halls below.
        let (hx, hz) = info.footprint();
        let reach = hx.hypot(hz) * o.scale + 60.0;
        let mut riders = Vec::new();
        let mut over_house = false;
        w.objects.for_each_in(o.x - reach, o.z - reach, o.x + reach, o.z + reach, |other, p| {
            if dropped.contains(&other) {
                return;
            }
            let path = w.objects.model_path(p);
            let i = db.get(path);
            if !i.known {
                return;
            }
            let foot = bottom(p, &i, w);
            if foot < from - 0.1 {
                over_house |= p.flags & FLAG_UNDERGROUND == 0 && is_house(path, &i) && contains(p, &i, [o.x, o.z], 0.0);
            } else if foot <= top + 0.3 && free(other, p) && contains(o, &info, [p.x, p.z], 0.1) && foot > w.height.sample(p.x, p.z) + 0.3 {
                riders.push((other, *p));
            }
        });
        if over_house {
            continue;
        }
        moved.insert(id, (*o, down));
        for (other, p) in riders {
            moved.entry(other).or_insert((p, down));
        }
    }
    moved.into_iter().map(|(id, (o, down))| (id, o, Obj { elevation: o.elevation - down, ..o })).collect()
}

/// Those of `ids` that may be deleted: not what the tools may not change, nor pieces of roads.
pub fn removable(w: &World, ids: &[u32]) -> Vec<u32> {
    let roads: HashSet<u32> = w.routes.iter().flat_map(|r| r.objects.iter().copied()).collect();
    ids.iter().copied().filter(|id| !roads.contains(id) && w.objects.get(*id).is_some_and(|o| w.object_interactive(o))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::objects::FLAG_ABSOLUTE;
    use crate::world::WorldMeta;

    /// A model `half` metres to each side and `high`, standing on its origin.
    fn model(db: &ModelDb, path: &str, half: f32, high: f32) {
        db.put(path, ModelInfo { min: [-half, 0.0, -half], max: [half, high, half], known: true, ..Default::default() });
    }
    fn put(w: &mut World, path: &str, at: [f32; 2], elevation: f32, flags: u32) -> u32 {
        let model = w.objects.intern(path);
        w.objects.insert(Obj { x: at[0], z: at[1], elevation, yaw: 0.0, pitch: 0.0, roll: 0.0, scale: 1.0, model, flags })
    }

    #[test]
    fn hanging_objects_come_down_with_what_is_in_them() {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 10.0);
        let db = ModelDb::new("missing");
        let (house, chair) = (r"dz\structures\house.p3d", r"dz\gear\chair.p3d");
        model(&db, house, 5.0, 6.0);
        // Its walls go 1 m into the ground.
        db.put(house, ModelInfo { min: [-5.0, -1.0, -5.0], ..db.get(house) });
        model(&db, chair, 0.4, 1.0);
        let h = put(&mut w, house, [50.0, 50.0], 3.0, 0);
        let inside = put(&mut w, chair, [52.0, 50.0], 3.5, 0);
        let outside = put(&mut w, chair, [60.0, 50.0], 3.5, 0);
        // At a fixed height, over the ground at 10 m.
        let fixed = put(&mut w, chair, [100.0, 100.0], 14.0, FLAG_ABSOLUTE);
        // Over a house it would end up inside it.
        put(&mut w, house, [150.0, 150.0], 0.0, 0);
        let over = put(&mut w, chair, [150.0, 150.0], 20.0, 0);
        let moved = drop_to_ground(&w, &db, &[h, fixed, over]);
        let to: Vec<(u32, f32)> = moved.iter().map(|(id, _, o)| (*id, o.elevation)).collect();
        assert_eq!(to, vec![(h, 0.0), (inside, 0.5), (fixed, 10.0)]);
        assert!(!to.iter().any(|m| m.0 == outside));
    }

    #[test]
    fn locked_layers_are_left_alone() {
        let mut w = World::new(WorldMeta::new("t", 64, 4.0), 10.0);
        let db = ModelDb::new("missing");
        model(&db, r"dz\a.p3d", 1.0, 1.0);
        let id = put(&mut w, r"dz\a.p3d", [50.0, 50.0], 3.0, 0);
        assert_eq!((drop_to_ground(&w, &db, &[id]).len(), removable(&w, &[id])), (1, vec![id]));
        w.object_layers[0].editable = false;
        assert!(drop_to_ground(&w, &db, &[id]).is_empty() && removable(&w, &[id]).is_empty());
    }
}
