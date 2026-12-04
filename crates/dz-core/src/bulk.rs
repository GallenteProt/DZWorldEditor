//! Changes to many objects at once: each by a random amount, or all to the same value.
use crate::objects::{Obj, FLAG_ABSOLUTE};
use crate::terrain::Heightmap;
use rand::Rng;

/// How far each object may differ from how it was.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Randomize {
    /// Turned by up to this many degrees either way.
    pub turn: f32,
    /// Its size times a number between these two.
    pub size: [f32; 2],
    /// Moved along the ground by up to this many metres.
    pub shift: f32,
    /// Raised or lowered by up to this many metres.
    pub raise: f32,
}

impl Default for Randomize {
    fn default() -> Self {
        Self { turn: 180.0, size: [1.0, 1.0], shift: 0.0, raise: 0.0 }
    }
}

impl Randomize {
    /// `side` is the size of the map: an object on it is not moved off it.
    pub fn apply(&self, o: &Obj, height: &Heightmap, side: f32, rng: &mut impl Rng) -> Obj {
        let mut n = *o;
        if self.turn > 0.0 {
            n.yaw = (o.yaw + rng.gen_range(-self.turn..=self.turn)).rem_euclid(360.0);
        }
        let [a, b] = self.size;
        n.scale = (o.scale * rng.gen_range(a.min(b)..=a.max(b))).max(0.01);
        if self.shift > 0.0 {
            // Even over the circle, not denser in its middle.
            let (angle, r) = (rng.gen_range(0.0..std::f32::consts::TAU), self.shift * rng.gen::<f32>().sqrt());
            let keep = |v: f32, d: f32| if (0.0..=side).contains(&v) { (v + d).clamp(0.0, side) } else { v + d };
            (n.x, n.z) = (keep(o.x, angle.sin() * r), keep(o.z, angle.cos() * r));
            // At a fixed height it still stands as high over the ground.
            if o.flags & FLAG_ABSOLUTE != 0 {
                n.elevation += height.sample(n.x, n.z) - height.sample(o.x, o.z);
            }
        }
        if self.raise > 0.0 {
            n.elevation += rng.gen_range(-self.raise..=self.raise);
        }
        n
    }
}

/// Values all objects get; what is `None` stays as each has it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SetAll {
    pub yaw: Option<f32>,
    pub scale: Option<f32>,
    /// Metres of the origin over the ground.
    pub over_ground: Option<f32>,
}

impl SetAll {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    pub fn apply(&self, o: &Obj, height: &Heightmap) -> Obj {
        let mut n = *o;
        n.yaw = self.yaw.unwrap_or(o.yaw);
        n.scale = self.scale.unwrap_or(o.scale);
        if let Some(h) = self.over_ground {
            n.elevation = if o.flags & FLAG_ABSOLUTE != 0 { height.sample(o.x, o.z) + h } else { h };
        }
        n
    }
}

/// A random part of `ids`, `share` (0 to 1) of them.
pub fn random_part(ids: &[u32], share: f32, rng: &mut impl Rng) -> Vec<u32> {
    let n = (ids.len() as f64 * share.clamp(0.0, 1.0) as f64).round() as usize;
    rand::seq::index::sample(rng, ids.len(), n).into_iter().map(|i| ids[i]).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::SeedableRng;

    fn object() -> Obj {
        Obj { x: 100.0, z: 2.0, elevation: 0.0, yaw: 350.0, pitch: 0.0, roll: 0.0, scale: 2.0, model: 0, flags: 0 }
    }

    #[test]
    fn random_changes_stay_in_their_ranges() {
        let (h, mut rng) = (Heightmap::new(64, 64, 4.0, 10.0), rand::rngs::StdRng::seed_from_u64(1));
        let r = Randomize { turn: 20.0, size: [0.5, 1.0], shift: 5.0, raise: 1.0 };
        let o = object();
        for _ in 0..500 {
            let n = r.apply(&o, &h, 256.0, &mut rng);
            let turned = (n.yaw - o.yaw + 180.0).rem_euclid(360.0) - 180.0;
            assert!(turned.abs() <= 20.01 && (0.0..360.0).contains(&n.yaw));
            assert!((1.0..=2.0).contains(&n.scale) && n.elevation.abs() <= 1.0);
            assert!((n.x - o.x).hypot(n.z - o.z) <= 5.01 && n.z >= 0.0);
        }
        let none = Randomize { turn: 0.0, ..Default::default() };
        assert_eq!(none.apply(&o, &h, 256.0, &mut rng), o);
    }

    #[test]
    fn objects_at_a_fixed_height_are_set_over_the_ground() {
        let h = Heightmap::new(64, 64, 4.0, 10.0);
        let set = SetAll { over_ground: Some(1.5), scale: Some(1.0), yaw: None };
        let n = set.apply(&object(), &h);
        assert_eq!((n.elevation, n.scale, n.yaw), (1.5, 1.0, 350.0));
        assert_eq!(set.apply(&Obj { flags: FLAG_ABSOLUTE, ..object() }, &h).elevation, 11.5);
    }

    #[test]
    fn a_part_has_each_object_once() {
        let ids: Vec<u32> = (10..110).collect();
        let mut part = random_part(&ids, 0.3, &mut rand::rngs::StdRng::seed_from_u64(2));
        part.sort();
        part.dedup();
        assert_eq!(part.len(), 30);
        assert!(part.iter().all(|id| ids.contains(id)));
        assert!(random_part(&[], 0.5, &mut rand::thread_rng()).is_empty());
    }
}
