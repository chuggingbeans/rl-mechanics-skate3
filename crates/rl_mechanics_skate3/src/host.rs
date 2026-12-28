//! Bridge between the engine-agnostic core (`rl_mechanics`) and the host game.
//!
//! The Skate 3 CE plugin host gives us one world query (`host->sweep`: a sphere swept through the
//! map's collision, in game coordinates: metres, +Y up) and a log line. [`Host`] is the safe Rust
//! view of that (and what tests implement with a fake world); [`WorldAdapter`] turns it into the
//! core's [`CollisionWorld`] (uu, +Z up) and does the unit/frame conversion with [`Units`].

use glam::Vec3;
use rl_mechanics::{CollisionWorld, RayHit, SphereHit, Units};

/// Result of a host sphere sweep, in game coordinates (metres, +Y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SweepHit {
    /// 0..=1 along the swept segment.
    pub fraction: f32,
    /// Contact point on the surface (metres, +Y up).
    pub position: [f32; 3],
    /// Unit normal pointing out of the surface toward the sphere (metres, +Y up).
    pub normal: [f32; 3],
}

/// The services the game offers the plugin (implemented over `S3PluginHost` in the DLL, or by a
/// fake in tests).
pub trait Host {
    /// One line for the game log (`PLUGIN <id>: <line>`).
    fn log(&self, line: &str);
    /// Sweep a sphere of `radius` metres from `a` to `b` through the world collision; returns the
    /// first contact the sphere moves into, or `None` when the way is free.
    fn sweep(&self, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<SweepHit>;
    /// Queue a static mesh of the pack (`mesh` relative to the pack folder) for the next presented
    /// frame, at a world pose (game coordinates: metres, +Y up; `rotation` is a quaternion
    /// (x, y, z, w) taking model space to world space; `scale` per axis, metres). Returns `false`
    /// when the host cannot draw (a game without the appended ABI field). Default: no drawing.
    fn draw_mesh(&self, mesh: &str, position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> bool {
        let _ = (mesh, position, rotation, scale);
        false
    }

    fn draw_rect(&self, x: f32, y: f32, w: f32, h: f32, rgba: u32, corner_radius: f32) -> bool {
        let _ = (x, y, w, h, rgba, corner_radius);
        false
    }

    fn draw_text(&self, text: &str, x: f32, y: f32, size: f32, rgba: u32, align: i32) -> bool {
        let _ = (text, x, y, size, rgba, align);
        false
    }

    // Sound hooks: wired in a later phase. Default no-ops.
    fn sound_start(&self, _id: u32, _name: &str, _volume: f32, _pitch: f32, _looped: bool) -> bool { false }
    fn sound_update(&self, _id: u32, _volume: f32, _pitch: f32) -> bool { false }
    fn sound_stop(&self, _id: u32) -> bool { false }
}

/// Radius (uu) of the tiny sphere used to answer core raycasts with the host's sphere sweep.
/// The game host has no ray query, only `sweep(a, b, radius)`; a 1 uu (1 cm) sphere gives the
/// ray's surface position to within that radius (`RayHit::distance` compensates for it).
pub const RAY_SPHERE_RADIUS_UU: f32 = 1.0;

/// Smallest radius ever sent to the host, metres (the game guard rejects non-positive radii).
const MIN_RADIUS_M: f32 = 1e-4;

/// A sweep resolved in core coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoreSweep {
    pub fraction: f32,
    /// Contact point on the surface, core uu / +Z up.
    pub point: Vec3,
    /// Outward unit normal, core frame.
    pub normal: Vec3,
}

/// Converts between the core frame (uu, +Z up, +X forward, +Y lateral) and the host game frame
/// (metres, +Y up) and implements [`CollisionWorld`] on top of [`Host::sweep`].
#[derive(Clone, Copy)]
pub struct WorldAdapter<'a> {
    pub host: &'a dyn Host,
    pub units: Units,
}

impl<'a> WorldAdapter<'a> {
    /// Adapter with stock Rocket League scale (1 uu = 0.01 m).
    pub fn new(host: &'a dyn Host) -> Self {
        Self { host, units: Units::STOCK }
    }

    /// Core position (uu, +Z up) -> game position (metres, +Y up).
    #[inline]
    pub fn to_game(&self, p: Vec3) -> [f32; 3] {
        self.units.pos_to_engine_yup(p)
    }

    /// Game position (metres, +Y up) -> core position (uu, +Z up).
    #[inline]
    pub fn from_game(&self, p: [f32; 3]) -> Vec3 {
        self.units.pos_from_engine_yup(p)
    }

    /// Core direction -> game direction.
    #[inline]
    pub fn dir_to_game(&self, d: Vec3) -> [f32; 3] {
        self.units.dir_to_engine_yup(d)
    }

    /// Game direction -> core direction.
    #[inline]
    pub fn dir_from_game(&self, d: [f32; 3]) -> Vec3 {
        self.units.dir_from_engine_yup(d)
    }

    /// Sweep sphere in core coordinates (uu): returns fraction + surface point + core normal.
    pub fn sweep_core(&self, from: Vec3, to: Vec3, radius: f32) -> Option<CoreSweep> {
        let a = self.to_game(from);
        let b = self.to_game(to);
        let r = self.units.meters(radius).max(MIN_RADIUS_M);
        let hit = self.host.sweep(a, b, r)?;
        if !hit.fraction.is_finite() || !hit.position.iter().all(|v| v.is_finite()) || !hit.normal.iter().all(|v| v.is_finite()) {
            return None;
        }
        let normal = self.dir_from_game(hit.normal);
        let len = normal.length();
        if len < 0.25 {
            return None; // degenerate normal: ignore rather than bounce the wrong way
        }
        Some(CoreSweep {
            fraction: hit.fraction.clamp(0.0, 1.0),
            point: self.from_game(hit.position),
            normal: normal / len,
        })
    }
}

impl CollisionWorld for WorldAdapter<'_> {
    fn raycast(&self, origin: Vec3, direction: Vec3, max_distance: f32) -> Option<RayHit> {
        let dir = direction.normalize_or_zero();
        if dir == Vec3::ZERO || !(max_distance > 0.0) || !max_distance.is_finite() {
            return None;
        }
        let hit = self.sweep_core(origin, origin + dir * max_distance, RAY_SPHERE_RADIUS_UU)?;
        // The host sweep reports when the sphere centre touches the surface (one ray radius
        // short of the surface along the ray). `fraction == 0` means the sweep started already
        // touching/overlapping: the surface is right at the origin.
        let distance = if hit.fraction <= 0.0 {
            0.0
        } else {
            (hit.fraction * max_distance + RAY_SPHERE_RADIUS_UU).min(max_distance)
        };
        Some(RayHit { distance, point: origin + dir * distance, normal: hit.normal })
    }

    fn sweep_sphere(&self, from: Vec3, to: Vec3, radius: f32) -> Option<SphereHit> {
        let delta = to - from;
        if delta.length_squared() < 1e-10 {
            return None; // the host ignores zero-length sweeps
        }
        let hit = self.sweep_core(from, to, radius)?;
        let center = from + delta * hit.fraction;
        Some(SphereHit { fraction: hit.fraction, center, point: hit.point, normal: hit.normal })
    }
}

/// Vertical ground probe in game coordinates (metres, +Y up): sweeps a sphere of `radius`
/// metres from `up` metres above `(x, y, z)` down to `down` metres below it.
///
/// Returns the surface point and its normal when the first thing hit is walkable ground
/// (`normal.y >= 0.5`).
pub fn ground_below(host: &dyn Host, x: f32, y: f32, z: f32, up: f32, down: f32, radius: f32) -> Option<(Vec3, Vec3)> {
    let hit = host.sweep([x, y + up, z], [x, y - down, z], radius)?;
    if !hit.normal[1].is_finite() || hit.normal[1] < 0.5 {
        return None;
    }
    let n = Vec3::from_array(hit.normal).normalize_or_zero();
    Some((Vec3::from_array(hit.position), n))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Floor {
        y: f32,
    }

    impl Host for Floor {
        fn log(&self, _line: &str) {}
        fn sweep(&self, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<SweepHit> {
            // Plane y = self.y, free space above (normal +Y).
            let s0 = a[1] - self.y - radius;
            let ds = b[1] - a[1];
            let fraction = if s0 <= 0.0 {
                if ds < -1e-6 {
                    0.0
                } else {
                    return None;
                }
            } else if ds < 0.0 && s0 + ds <= 0.0 {
                s0 / -ds
            } else {
                return None;
            };
            let c = [a[0] + (b[0] - a[0]) * fraction, a[1] + ds * fraction, a[2] + (b[2] - a[2]) * fraction];
            Some(SweepHit { fraction, position: [c[0], self.y, c[2]], normal: [0.0, 1.0, 0.0] })
        }
    }

    #[test]
    fn raycast_compensates_for_the_probe_sphere_radius() {
        let host = Floor { y: 0.0 };
        let world = WorldAdapter::new(&host);
        // Probe 2 uu above the floor (0.02 m), looking 6 uu down.
        let hit = world.raycast(Vec3::new(0.0, 0.0, 2.0), Vec3::NEG_Z, 6.0).expect("floor hit");
        assert!((hit.distance - 2.0).abs() < 1e-3, "distance {} uu", hit.distance);
        assert!(hit.point.z.abs() < 1e-3, "point {:?}", hit.point);
        assert_eq!(hit.normal, Vec3::Z);

        // Already touching: distance 0, not one radius past the origin.
        let hit = world.raycast(Vec3::new(0.0, 0.0, 1.0), Vec3::NEG_Z, 6.0).expect("touching hit");
        assert!(hit.distance < 1e-4, "touching distance {}", hit.distance);

        // Out of range.
        assert!(world.raycast(Vec3::new(0.0, 0.0, 8.0), Vec3::NEG_Z, 6.0).is_none());

        // Ground helper: sphere resting at y = radius (metres).
        let (point, normal) = ground_below(&host, 1.0, 0.0, -2.0, 2.0, 4.0, 0.12).expect("ground");
        assert!((point.y - 0.0).abs() < 1e-4 && point.x == 1.0 && point.z == -2.0);
        assert_eq!(normal, Vec3::Y);
    }

    #[test]
    fn sweep_sphere_reports_core_space_contact() {
        let host = Floor { y: 0.0 }; // game floor at y = 0 == core z = 0
        let world = WorldAdapter::new(&host);
        let r = 91.25;
        // Ball centre 300 uu above the floor falling to the floor.
        let from = Vec3::new(10.0, 20.0, r + 300.0);
        let to = Vec3::new(10.0, 20.0, r - 5.0);
        let hit = world.sweep_sphere(from, to, r).expect("ball sweep");
        assert!(hit.fraction > 0.0 && hit.fraction < 1.0, "fraction {}", hit.fraction);
        assert!((hit.center.z - r).abs() < 1e-2, "center {:?}", hit.center);
        assert!(hit.point.z.abs() < 1e-2 && hit.point.x == 10.0 && hit.point.y == 20.0, "point {:?}", hit.point);
        assert_eq!(hit.normal, Vec3::Z);

        // Resting contact (starting at radius, moving down a hair): fraction 0, normal up.
        let from = Vec3::new(0.0, 0.0, r);
        let to = Vec3::new(0.0, 0.0, r - 0.05);
        let hit = world.sweep_sphere(from, to, r).expect("resting contact");
        assert_eq!(hit.fraction, 0.0);
        assert_eq!(hit.normal, Vec3::Z);
        assert!((hit.point.z).abs() < 1e-2);

        // Moving up/along the floor: free.
        assert!(world.sweep_sphere(Vec3::new(0.0, 0.0, r), Vec3::new(0.0, 50.0, r), r).is_none());
    }
}
