//! Adapter integration tests: game state machine, spawning, enter/exit, hitbox collisions,
//! ball hits, camera/HUD and the exported C ABI, against a fake flat-floor world.

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};

use glam::Vec3;
use rl_mechanics::consts::BALL_COLLISION_RADIUS_SOCCAR;
use rl_mechanics::{CarHitbox, Units};
use rl_mechanics_skate3::game::*;
use rl_mechanics_skate3::host::{Host, SweepHit};
use rl_mechanics_skate3::*;

// ---------------------------------------------------------------------------------------------
// Fake world: floor y = 0 plus optional axis-aligned walls (game coords: metres, +Y up)
// ---------------------------------------------------------------------------------------------

struct MockWorld {
    /// Free space bounds: x in [min_x, max_x], z in [min_z, max_z]; floor at y = 0.
    min_x: f32,
    max_x: f32,
    min_z: f32,
    max_z: f32,
    logs: RefCell<Vec<String>>,
    draws: RefCell<Vec<(String, [f32; 3], [f32; 4], [f32; 3])>>,
}

impl MockWorld {
    fn open() -> Self {
        Self { min_x: -1e6, max_x: 1e6, min_z: -1e6, max_z: 1e6, logs: RefCell::new(Vec::new()), draws: RefCell::new(Vec::new()) }
    }

    fn logs(&self) -> Vec<String> {
        self.logs.borrow().clone()
    }

    fn clear_logs(&self) {
        self.logs.borrow_mut().clear();
    }

    fn find(&self, needle: &str) -> bool {
        self.logs.borrow().iter().any(|l| l.contains(needle))
    }

    fn draws(&self) -> Vec<(String, [f32; 3], [f32; 4], [f32; 3])> {
        self.draws.borrow().clone()
    }
}

impl Host for MockWorld {
    fn log(&self, line: &str) {
        self.logs.borrow_mut().push(line.to_string());
    }

    fn draw_mesh(&self, mesh: &str, position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> bool {
        self.draws.borrow_mut().push((mesh.to_string(), position, rotation, scale));
        true
    }

    fn sweep(&self, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<SweepHit> {
        // Free space: y >= 0 and inside the x/z box. Each plane's normal points into free space.
        let planes: [(Vec3, Vec3); 5] = [
            (Vec3::ZERO, Vec3::Y),
            (Vec3::new(self.min_x, 0.0, 0.0), Vec3::X),
            (Vec3::new(self.max_x, 0.0, 0.0), Vec3::NEG_X),
            (Vec3::new(0.0, 0.0, self.min_z), Vec3::Z),
            (Vec3::new(0.0, 0.0, self.max_z), Vec3::NEG_Z),
        ];
        let a = Vec3::from_array(a);
        let delta = Vec3::from_array(b) - a;
        let mut best: Option<SweepHit> = None;
        for (point, normal) in planes {
            let s0 = (a - point).dot(normal) - radius;
            let ds = delta.dot(normal);
            let fraction = if s0 <= 0.0 {
                if ds < -1e-6 {
                    0.0
                } else {
                    continue;
                }
            } else if ds < 0.0 && s0 + ds <= 0.0 {
                s0 / -ds
            } else {
                continue;
            };
            if fraction > 1.0 {
                continue;
            }
            if best.map_or(true, |h| fraction < h.fraction) {
                let center = a + delta * fraction;
                let pos = center - normal * radius;
                best = Some(SweepHit { fraction, position: pos.to_array(), normal: normal.to_array() });
            }
        }
        best
    }
}

fn key(vk: u8) -> [u8; 256] {
    let mut keys = [0u8; 256];
    keys[vk as usize] = 1;
    keys
}

/// A frame with sensible non-hidden free-skater defaults.
fn frame(t: f32) -> FrameInput {
    FrameInput {
        scene: 1,
        enabled: true,
        allowed: true,
        held: false,
        hidden: false,
        seconds: t as f64,
        player: [0.0, 0.0, 0.0],
        camera: [0.0, 1.5, -3.0],
        camera_forward: [0.0, 0.0, 1.0],
        ..Default::default()
    }
}

fn game_pos(p: Vec3) -> Vec3 {
    Vec3::from_array(Units::STOCK.pos_to_engine_yup(p))
}

fn run(game: &mut Game, host: &MockWorld, f: &FrameInput) -> Output {
    let mut out = Output::default();
    game.frame(host, f, &mut out);
    out
}

/// Hold keys/buttons for `frames` frames.
fn hold(game: &mut Game, host: &MockWorld, mut f: FrameInput, keys: &[u8], buttons: u16, frames: usize) -> Output {
    f.keys = [0; 256];
    for &k in keys {
        f.keys[k as usize] = 1;
    }
    f.buttons = buttons;
    let mut out = Output::default();
    for _ in 0..frames {
        out = run(game, host, &f);
    }
    out
}

fn tap_keys(game: &mut Game, host: &MockWorld, base: FrameInput, keys: &[u8]) -> Output {
    let out = hold(game, host, base.clone(), keys, 0, 1);
    hold(game, host, base, &[], 0, 1); // release frame (edge reset)
    out
}

fn tap_button(game: &mut Game, host: &MockWorld, base: FrameInput, btn: u16) -> Output {
    let out = hold(game, host, base.clone(), &[], btn, 1);
    hold(game, host, base, &[], 0, 1);
    out
}

fn enter_car_spawned(game: &mut Game, host: &MockWorld, base: FrameInput) -> Output {
    // Spawn the car ahead of the skater, walk up to it and press F to enter. The returned
    // output is the enter frame itself (then one release frame runs).
    tap_keys(game, host, base.clone(), &[VK_F5]);
    let mut near = base;
    // Car spawns 3.6 m ahead (+Z); the Octane box nose sits ~3.15 m ahead of the skater, so
    // standing 1.5 m forward puts the skater within the 2.5 m enter range.
    near.player = [0.0, 0.0, 1.5];
    tap_keys(game, host, near, &[VK_F])
}

// ---------------------------------------------------------------------------------------------
// Skater mode: default, spawn, enter/exit
// ---------------------------------------------------------------------------------------------

#[test]
fn skater_stays_default_until_entering() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let f = frame(1.0 / 60.0);

    // Plain frames: nothing possessed, no placement, no camera, no HUD.
    for _ in 0..10 {
        let out = run(&mut game, &host, &f);
        assert!(!out.possess && out.place.is_none() && out.hud.is_empty());
        assert_eq!(out.eye, [0.0; 3]);
    }
    assert!(!game.in_car() && game.car().is_none() && game.ball().is_none());
    assert!(host.logs().iter().any(|l| l.contains("scene 1")));
    host.clear_logs();

    // Pressing enter with no car does nothing.
    let out = tap_keys(&mut game, &host, f.clone(), &[VK_F]);
    assert!(!out.possess && !game.in_car());
    assert!(host.logs().is_empty());

    // F5 spawns the Octane 3.6 m ahead (+Z) on the ground.
    let mut f_spawn = f.clone();
    f_spawn.keys = key(VK_F5);
    let out = run(&mut game, &host, &f_spawn);
    assert!(!out.possess, "spawning does not possess the player");
    assert!(host.find("spawned Octane at (0.00, 0.00, 3.60) m"), "logs: {:?}", host.logs());
    let car = game.car().expect("car exists").clone();
    let g = game_pos(car.pos);
    assert!((g.x - 0.0).abs() < 0.02 && (g.y - 0.0).abs() < 0.02 && (g.z - 3.6).abs() < 0.02, "car spawn position {g:?}");
    assert!(car.is_on_ground && car.vel.length() == 0.0 && car.boost.amount == 100.0);
    // Facing +Z in game space: core yaw +90 deg -> forward core +Y.
    assert!((car.forward() - Vec3::Y).length() < 1e-3, "car facing {:?}", car.forward());

    // Skater far away (3.5 m behind): F refuses and explains.
    host.clear_logs();
    let out = tap_keys(&mut game, &host, f.clone(), &[VK_F]);
    assert!(!out.possess);
    assert!(host.find("walk closer to the Octane to enter"), "logs: {:?}", host.logs());

    // Walking closer: now F enters instantly (possess on the same frame).
    let mut near = f.clone();
    near.player = [0.0, 0.0, 1.5];
    host.clear_logs();
    let mut f_enter = near.clone();
    f_enter.keys = key(VK_F);
    let out = run(&mut game, &host, &f_enter);
    assert!(out.possess, "enter is instant");
    assert!(game.in_car());
    assert!(host.find("entered the Octane at (0.00, 0.00, 3.60) m"), "logs: {:?}", host.logs());
    assert!(host.find("hitbox 118.01 x 84.20 x 36.16 uu"), "logs: {:?}", host.logs());
    assert!(out.hud.starts_with("Octane"), "hud: {}", out.hud);

    // Holding F does not immediately exit (edge-triggered, like the enter press).
    let out = run(&mut game, &host, &f_enter);
    assert!(out.possess && game.in_car(), "still in the car while F stays held");
    let out = run(&mut game, &host, &near);
    assert!(out.possess && game.in_car(), "still in the car after F is released");
}

#[test]
fn exit_places_the_skater_beside_the_car() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let base = frame(1.0 / 60.0);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess, "entered car");

    // Stand still for a frame, then press F to leave.
    run(&mut game, &host, &frame(1.0 / 60.0));
    let mut f_exit = frame(1.0 / 60.0);
    f_exit.player = [0.0, 0.0, 1.5];
    f_exit.keys = key(VK_F);
    let out = run(&mut game, &host, &f_exit);
    assert!(!out.possess, "player is given back");
    assert!(!game.in_car());
    let place = out.place.expect("skater is placed next to the car");
    // Car is at game (0, 0, 3.6); beside it = one half width + 1.6 m to the side, on the floor.
    assert!((place.at[1] - 0.01).abs() < 0.05, "feet on the ground: {:?}", place.at);
    assert!((place.at[2] - 3.6).abs() < 0.1, "same z as the car: {:?}", place.at);
    let side = place.at[0].abs();
    assert!((side - (84.1994 * 0.5 + 160.0) * 0.01).abs() < 0.06, "one car half-width + 1.6 m beside: {:?}", place.at);
    assert!(place.forward[0].abs() < 1e-3 && (place.forward[2] - 1.0).abs() < 1e-3, "facing car forward (+Z): {:?}", place.forward);
    assert!(host.find("left the Octane"), "logs: {:?}", host.logs());

    // The car stays in the world; release frame, then walk back and re-enter.
    assert!(game.car().is_some());
    let mut near = base.clone();
    near.player = place.at;
    run(&mut game, &host, &near); // release frame (F was held while exiting)
    let out = tap_keys(&mut game, &host, near, &[VK_F]);
    assert!(out.possess && game.in_car(), "re-enter from the exit spot");
}

#[test]
fn car_model_setting_and_switch_change_the_hitbox() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let base = frame(1.0 / 60.0);

    // Settings row "car" = 1 selects Dominus.
    game.set_setting("car", 1);
    assert_eq!(game.car_choice(), CarChoice::Dominus);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);
    assert!(host.find("spawned Dominus at (0.00, 0.00, 3.60) m"), "logs: {:?}", host.logs());
    assert!(host.find("hitbox 127.93 x 83.28 x 31.30 uu"), "logs: {:?}", host.logs());
    assert!(out.hud.starts_with("Dominus"), "hud: {}", out.hud);

    // Leave, then F7 cycles the model back to Octane.
    let mut f_exit = base.clone();
    f_exit.player = [0.0, 0.0, 1.5];
    let out = tap_keys(&mut game, &host, f_exit.clone(), &[VK_F]);
    assert!(!out.possess && !game.in_car());
    tap_keys(&mut game, &host, f_exit.clone(), &[VK_F7]);
    assert_eq!(game.car_choice(), CarChoice::Octane);
    assert!(host.find("car model: Octane"));

    // Start boost setting "33" gives the standard spawn amount.
    game.set_setting("start_boost", 1);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess, "entered after respawn");
    let boost = game.car().unwrap().boost.amount;
    assert!((boost - 100.0 / 3.0).abs() < 1e-3, "spawn boost 33.33: {boost}");
    assert!(out.hud.starts_with("Octane"));
}

#[test]
fn pad_spawn_enter_and_drive_with_hud_and_camera() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;

    // D-pad Up spawns the car; walk up and press Y to enter.
    tap_button(&mut game, &host, base.clone(), PAD_DPAD_UP);
    assert!(host.find("spawned Octane"), "logs: {:?}", host.logs());
    base.player = [0.0, 0.0, 1.5];
    let out = tap_button(&mut game, &host, base.clone(), PAD_Y);
    assert!(out.possess && game.in_car(), "pad Y enters the car");

    // Hold throttle on the right trigger + boost on X for 2 s.
    let mut drive = base.clone();
    drive.right_trigger = 255;
    drive.buttons = PAD_X;
    let mut out = Output::default();
    for _ in 0..120 {
        out = run(&mut game, &host, &drive);
    }
    let car = game.car().unwrap().clone();
    let speed = car.forward_speed();
    assert!((speed - 2300.0).abs() < 15.0, "boost + throttle reaches max speed: {speed}");
    assert!(car.is_supersonic, "supersonic after 2 s of boost");
    assert!(out.hud.contains("SUPERSONIC") && out.hud.contains("Boost"), "hud: {}", out.hud);
    assert!(out.hud.len() <= 63);
    // Car drove forward along +Z in game space, staying on the floor.
    let g = game_pos(car.pos);
    assert!(g.z > 30.0, "travelled forward: {g:?}");
    assert!(g.y.abs() < 0.02, "on the floor: {g:?}");
    // Camera sits behind and above the car looking at it; focus streams around the car.
    let focus = Vec3::from_array(out.focus);
    assert!((focus - g).length() < 0.25, "focus at the car (interpolated up to one tick behind): focus {focus:?} car {g:?}");
    assert!(out.eye[1] > focus.y + 1.0, "camera above: {:?} vs focus {:?}", out.eye, out.focus);
    assert!(out.eye[2] < focus.z - 2.0, "camera behind (car drives +Z): {:?} vs {:?}", out.eye, out.focus);
    let fwd = Vec3::from_array(out.forward);
    assert!(fwd.z > 0.9 && fwd.y < -0.1, "camera looks forward/down: {fwd:?}");
    assert!((out.fov_y_degrees - 80.0).abs() < 1.0);
    assert!(!out.capture_mouse && !out.crosshair);

    // Left stick X positive steers right (+Y in core): hold for 0.5 s.
    let mut turn = base.clone();
    turn.right_trigger = 200;
    turn.lx = 30000;
    for _ in 0..30 {
        out = run(&mut game, &host, &turn);
    }
    let car_after = game.car().unwrap().clone();
    assert!(car_after.forward().y > 0.2, "steered toward +Y: {:?}", car_after.forward());
    assert!(out.possess);
    // HUD reflects the chosen camera profile setting (Far = 76 deg vertical).
    game.set_setting("camera", 2);
    let out = run(&mut game, &host, &base);
    assert!((out.fov_y_degrees - 76.0).abs() < 0.5, "far camera FOV: {}", out.fov_y_degrees);
}

#[test]
fn keyboard_walk_jump_roll_and_recover_drive_the_core() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let base = frame(1.0 / 60.0);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);

    // Keyboard: W + Shift for 1.5 s.
    let mut drive = base.clone();
    drive.keys[VK_W as usize] = 1;
    drive.keys[VK_SHIFT as usize] = 1;
    for _ in 0..90 {
        run(&mut game, &host, &drive);
    }
    let before_jump = game.car().unwrap().clone();
    assert!(before_jump.is_on_ground && before_jump.forward_speed() > 1500.0, "speed {}", before_jump.forward_speed());

    // Space jumps; holding it keeps the jump going for up to 0.2 s.
    let mut jump = base.clone();
    jump.keys[VK_SPACE as usize] = 1;
    let mut z_peak = 0.0f32;
    for _ in 0..12 {
        run(&mut game, &host, &jump);
        z_peak = z_peak.max(game.car().unwrap().pos.z);
    }
    assert!(!game.car().unwrap().is_on_ground && z_peak > 20.0, "jumped: peak z {z_peak}");

    // Air roll right (E; F is enter/exit): the up vector rotates sideways.
    let mut roll = base.clone();
    roll.keys[VK_E as usize] = 1;
    for _ in 0..30 {
        run(&mut game, &host, &roll);
        assert!(game.in_car(), "E rolls instead of exiting the car");
    }
    let up = game.car().unwrap().up();
    assert!(up.y.abs() > 0.2 || up.x.abs() > 0.2, "rolled in the air: up {up:?}");

    // F8 / D-pad Up recovers the car upright on the ground.
    let mut neutral = base.clone();
    neutral.seconds = 0.1;
    tap_button(&mut game, &host, neutral.clone(), PAD_DPAD_UP);
    run(&mut game, &host, &neutral);
    let car = game.car().unwrap().clone();
    assert!(car.is_on_ground, "recover puts the car on the ground");
    assert!((car.up() - Vec3::Z).length() < 1e-3, "upright after recover: {:?}", car.up());
}

// ---------------------------------------------------------------------------------------------
// World collisions and ball hits
// ---------------------------------------------------------------------------------------------

#[test]
fn hitbox_sweeps_stop_the_car_at_walls_and_map_bounds() {
    let host = MockWorld { min_x: -50.0, max_x: 4.5, min_z: -50.0, max_z: 50.0, logs: RefCell::new(Vec::new()), draws: RefCell::new(Vec::new()) };
    let mut game = Game::new("");
    let mut base = frame(1.0 / 60.0);
    // Spawn facing +X so the car drives straight at the wall at x = 4.5 m.
    base.camera_forward = [1.0, 0.0, 0.0];
    base.player = [-1.0, 0.0, 0.0];
    base.pad_connected = true;
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);
    let start = game.car().unwrap().clone();
    assert!((game_pos(start.pos).x - 2.6).abs() < 0.02, "spawned at x=2.6: {:?}", game_pos(start.pos));

    let mut drive = base.clone();
    drive.right_trigger = 255;
    drive.buttons = PAD_X;
    for _ in 0..180 {
        run(&mut game, &host, &drive);
    }
    let car = game.car().unwrap().clone();
    let g = game_pos(car.pos);
    // The Octane hitbox nose is forward_offset + length/2 = 72.8857 uu = 0.7289 m ahead of the origin.
    let nose = (CarHitbox::OCTANE.forward_offset + CarHitbox::OCTANE.length * 0.5) * 0.01;
    let limit = 4.5 - nose;
    let expected_x = limit - 0.01; // minus the 1 uu ray probe radius
    assert!(g.x <= limit + 0.005, "nose did not pass the wall: x={:.4} (limit {:.4})", g.x, limit);
    assert!((g.x - expected_x).abs() < 0.08, "stopped at the wall: x={:.4}, expected ~{:.4}", g.x, expected_x);
    assert!(g.y.abs() < 0.05, "still on the floor: {g:?}");
    assert!(car.vel.x < 50.0, "normal velocity into the wall cancelled: {:?}", car.vel);
    // Driving hard into the wall for another second keeps the car pinned outside it.
    for _ in 0..120 {
        run(&mut game, &host, &drive);
    }
    let g2 = game_pos(game.car().unwrap().pos);
    assert!(g2.x <= limit + 0.005, "still blocked after 1 s more: {}", g2.x);
    assert!((g2.x - g.x).abs() < 0.05, "pinned against the wall: {} vs {}", g2.x, g.x);
}

#[test]
fn hitbox_sweeps_stop_at_a_wall_straight_ahead() {
    // Arena bound at z = +2.5: car spawns at z = -0.4 and drives along +Z into the wall.
    let host = MockWorld { min_x: -50.0, max_x: 50.0, min_z: -50.0, max_z: 2.5, logs: RefCell::new(Vec::new()), draws: RefCell::new(Vec::new()) };
    let mut game = Game::new("");
    let mut base = frame(1.0 / 60.0);
    base.player = [0.0, 0.0, -4.0];
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);
    let mut drive = base.clone();
    drive.keys[VK_W as usize] = 1;
    drive.keys[VK_SHIFT as usize] = 1;
    for _ in 0..120 {
        run(&mut game, &host, &drive);
    }
    let g = game_pos(game.car().unwrap().pos);
    let half_len = (CarHitbox::OCTANE.forward_offset + CarHitbox::OCTANE.length * 0.5) * 0.01;
    let limit = 2.5 - half_len;
    assert!(g.z <= limit + 0.005, "blocked by the z wall: z={:.4} (limit {:.4})", g.z, limit);
    assert!(g.z > limit - 0.2, "close to the wall: z={:.4}", g.z);
}

#[test]
fn driving_into_the_ball_hits_it_with_the_real_hitbox() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let base = frame(1.0 / 60.0);
    // Spawn and enter a Dominus (longer, lower box) to prove per-car hitbox use.
    game.set_setting("car", 1);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);
    assert!(host.logs().iter().any(|l| l.contains("hitbox 127.93 x 83.28 x 31.30 uu")), "logs: {:?}", host.logs());

    // F6 spawns the ball 2.6 m ahead of the car.
    tap_keys(&mut game, &host, base.clone(), &[VK_F6]);
    let ball = game.ball().expect("ball spawned").clone();
    let bg = game_pos(ball.pos);
    assert!((bg.z - 6.2).abs() < 0.08 && (bg.y - BALL_COLLISION_RADIUS_SOCCAR * 0.01).abs() < 0.02, "ball ahead on the floor: {bg:?}");
    // Idle frames: the ball stays resting.
    for _ in 0..10 {
        run(&mut game, &host, &base);
    }
    let idle = game.ball().unwrap().clone();
    assert!(idle.vel.length() < 1.0 && (game_pos(idle.pos) - bg).length() < 0.02, "ball rests: {:?} {:?}", idle.pos, idle.vel);

    // Drive into it with boost; stop at the first hit frame.
    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    drive.buttons = PAD_X;
    let mut hit: Option<(rl_mechanics::CarState, rl_mechanics::BallState)> = None;
    for _ in 0..120 {
        run(&mut game, &host, &drive);
        if host.find("ball hit by Dominus") {
            hit = Some((game.car().unwrap().clone(), game.ball().unwrap().clone()));
            break;
        }
    }
    let (car, ball) = hit.unwrap_or_else(|| panic!("no car-ball hit; logs: {:?}", host.logs()));
    let cg = game_pos(car.pos);
    let bg = game_pos(ball.pos);
    // Core frame: game +Z is core +Y. The hitbox nose (forward_offset + length/2 = 72.96 uu for
    // the Dominus) touched the 91.25 uu ball: the car's real box did the hitting.
    assert!(bg.z > cg.z + 1.0, "ball pushed out ahead of the car: ball {bg:?} car {cg:?}");
    assert!(bg.z - cg.z < 1.0 + 0.7296 + 0.7 + 0.15, "ball centre stays within hitbox reach + radius: {:.3} m", bg.z - cg.z);
    // The ball leaves faster than the car (mass ratio 30:180 + extra hit impulse) and pops up
    // off the box's top-front edge.
    assert!(ball.vel.y > 600.0, "ball thrown forward: {:?}", ball.vel);
    let ball_speed = ball.vel.length();
    let car_speed = car.vel.length();
    assert!(ball_speed > car_speed + 150.0, "extra impulse makes the ball leave faster than the car: ball {ball_speed} car {car_speed}");
    assert!(ball.vel.y > car.vel.y, "ball moves forward faster than the car: {:?} vs {:?}", ball.vel, car.vel);
    assert!(ball.vel.z > 100.0, "ball popped up by the hitbox edge: {:?}", ball.vel);
    assert!(host.find("ball hit by Dominus: extra impulse (0, "), "extra impulse log: {:?}", host.logs());
    // Over the next 0.15 s the ball keeps flying forward away from the car.
    for _ in 0..9 {
        run(&mut game, &host, &drive);
    }
    let bg2 = game_pos(game.ball().unwrap().pos);
    assert!(bg2.z > bg.z + 0.9, "ball keeps flying forward: {bg:?} -> {bg2:?}");
    assert!(bg2.y > bg.y + 0.3, "ball keeps rising: {bg:?} -> {bg2:?}");
    assert!(bg2.y > BALL_COLLISION_RADIUS_SOCCAR * 0.01, "ball airborne after the pop: {bg2:?}");
}

// ---------------------------------------------------------------------------------------------
// Held frames, losing the player, scene changes, hidden test scripts
// ---------------------------------------------------------------------------------------------

#[test]
fn held_frames_pause_ticks_and_losing_the_player_releases() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let base = frame(1.0 / 60.0);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);

    // Drive 0.5 s with the pad throttle trigger.
    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    for _ in 0..30 {
        run(&mut game, &host, &drive);
    }
    let speed_before = game.car().unwrap().vel.length();
    assert!(speed_before > 500.0, "car accelerated: {speed_before}");
    let pos_before = game.car().unwrap().pos;

    // Held (pause menu): no ticks, still possessing, same physics.
    let mut paused = drive.clone();
    paused.held = true;
    paused.seconds = 0.0;
    let mut last = Output::default();
    for _ in 0..20 {
        last = run(&mut game, &host, &paused);
    }
    assert!(last.possess, "still in the car while paused");
    assert_eq!(game.car().unwrap().pos, pos_before, "car frozen while held");
    assert_eq!(game.car().unwrap().vel.length(), speed_before);
    assert!(last.place.is_none(), "no skater placement while held");

    // Losing allowed (e.g. a challenge starts): release and place the skater.
    let mut not_allowed = base.clone();
    not_allowed.allowed = false;
    let out = run(&mut game, &host, &not_allowed);
    assert!(!out.possess && out.place.is_some() && !game.in_car());
    // While disabled, frames do nothing.
    let mut off = base.clone();
    off.enabled = false;
    let out = run(&mut game, &host, &off);
    assert!(!out.possess && !game.in_car());
    // Re-enabled: back to the skater with the car still parked where it was.
    let out = run(&mut game, &host, &base);
    assert!(!out.possess && !game.in_car() && game.car().is_some());

    // A new scene clears the car and ball.
    let mut new_scene = base.clone();
    new_scene.scene = 2;
    new_scene.keys = key(VK_F5);
    run(&mut game, &host, &new_scene);
    assert!(host.logs().iter().any(|l| l.contains("scene 2: car and ball cleared")), "logs: {:?}", host.logs());
    // The F5 press on the reset frame is consumed; pressing again next frame spawns.
    let mut f5 = base.clone();
    f5.scene = 2;
    f5.keys = key(VK_F5);
    run(&mut game, &host, &f5);
    assert!(game.car().is_some());
}

#[test]
fn skater_mode_parks_the_car_and_keeps_the_ball_alive() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let base = frame(1.0 / 60.0);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);
    // Spawn the ball ahead and hit it, then leave the car while both are moving.
    tap_keys(&mut game, &host, base.clone(), &[VK_F6]);
    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    drive.buttons = PAD_X;
    for _ in 0..40 {
        run(&mut game, &host, &drive);
    }
    let ball_before_exit = game.ball().unwrap().clone();
    assert!(ball_before_exit.vel.length() > 100.0, "ball moving: {:?}", ball_before_exit.vel);

    // Exit (F): the car parks (velocity zero) and the skater is placed.
    let mut f_exit = base.clone();
    f_exit.player = [0.0, 0.0, 1.5];
    let out = tap_keys(&mut game, &host, f_exit.clone(), &[VK_F]);
    assert!(!out.possess && out.place.is_some() && !game.in_car());
    let parked = game.car().unwrap().clone();
    assert!(parked.vel.length() < 1e-3 && parked.ang_vel.length() < 1e-3, "car parked: {:?} {:?}", parked.vel, parked.ang_vel);

    // Back on the skater, the ball keeps rolling/bouncing on the floor.
    run(&mut game, &host, &f_exit);
    for _ in 0..180 {
        let out = run(&mut game, &host, &f_exit);
        assert!(!out.possess);
    }
    let settled = game.ball().unwrap().clone();
    let sg = game_pos(settled.pos);
    // The ball rolls on with linear drag (no rolling friction, like RocketSim): it is on the
    // floor and moving forward, not frozen in the air where the hit left it.
    assert!((sg.y - BALL_COLLISION_RADIUS_SOCCAR * 0.01).abs() < 0.05, "ball rolling on the floor: {sg:?}");
    let hv = settled.vel.length();
    assert!(hv > 50.0 && hv < 900.0, "ball slowed by drag but still rolling: {hv}");
    assert!(settled.vel.z.abs() < 1.0, "ball not bouncing: {:?}", settled.vel);
    assert!((game_pos(settled.pos) - game_pos(ball_before_exit.pos)).length() > 0.05, "ball moved after the exit");
    // The parked car did not move while the skater idled.
    assert!(game.car().unwrap().pos == parked.pos);
}

#[test]
fn hidden_test_scripts_drive_ball_and_place() {
    let mut f = frame(1.0 / 60.0);
    f.hidden = true;

    // "drive": spawn, enter, boost, jump, dodge, exit.
    let host = MockWorld::open();
    let mut game = Game::new("drive");
    let mut saw_exit_place = false;
    let mut max_speed = 0.0f32;
    let mut saw_air = false;
    for _ in 0..(8.5 * 60.0) as usize {
        let out = run(&mut game, &host, &f);
        if out.place.is_some() {
            saw_exit_place = true;
        }
        if let Some(c) = game.car() {
            max_speed = max_speed.max(c.vel.length());
            if !c.is_on_ground {
                saw_air = true;
            }
        }
    }
    assert!(saw_exit_place && !game.in_car(), "script exited and placed the skater");
    assert!(max_speed > 2200.0, "script reached speed: {max_speed}");
    assert!(saw_air, "script jumped");
    let logs = host.logs();
    assert!(logs.iter().any(|l| l.contains("spawned Octane")), "logs: {logs:?}");
    assert!(logs.iter().any(|l| l.contains("entered the Octane")));
    assert!(logs.iter().any(|l| l.contains("left the Octane")));
    assert!(logs.iter().any(|l| l.contains("mode=car") && l.contains("ground=1")), "grounded report present");
    assert!(logs.iter().any(|l| l.contains("mode=car") && l.contains("ground=0")), "airborne report present");

    // "ball": car hits the spawned ball and logs the extra impulse.
    let host = MockWorld::open();
    let mut game = Game::new("ball");
    let mut max_ball = 0.0f32;
    for _ in 0..(6.0 * 60.0) as usize {
        run(&mut game, &host, &f);
        if let Some(b) = game.ball() {
            max_ball = max_ball.max(b.vel.length());
        }
    }
    assert!(host.find("spawned ball") && host.find("ball hit by Octane"), "ball script logs: {:?}", host.logs());
    assert!(max_ball > 850.0, "ball was hit hard: {max_ball}");
    assert!(!game.in_car(), "ball script exited");

    // "spawn": enter then leave, placing the skater once.
    let host = MockWorld::open();
    let mut game = Game::new("spawn");
    let mut places = 0;
    for _ in 0..(3.0 * 60.0) as usize {
        let out = run(&mut game, &host, &f);
        if out.place.is_some() {
            places += 1;
        }
    }
    assert!(host.find("entered the Octane") && host.find("left the Octane"), "logs: {:?}", host.logs());
    assert_eq!(places, 1, "one placement on exit");
    assert!(!game.in_car());
}

// ---------------------------------------------------------------------------------------------
// Draw hook: meshes submitted for the host to draw (car + ball, in both modes)
// ---------------------------------------------------------------------------------------------

#[test]
fn draw_hook_gets_car_and_ball_meshes_in_both_modes() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let f = frame(1.0 / 60.0);

    // No car or ball yet: nothing to draw.
    run(&mut game, &host, &f);
    assert!(host.draws().is_empty());

    // F5 spawns the Octane ahead (+Z, core yaw +90 deg): the same frame queues the mesh at that pose.
    let mut f5 = f.clone();
    f5.keys = key(VK_F5);
    run(&mut game, &host, &f5);
    let draws = host.draws();
    assert_eq!(draws.len(), 1, "one car mesh: {draws:?}");
    let (mesh, pos, rot, scale) = &draws[0];
    assert_eq!(mesh, "mod/models/octane.s3mesh");
    assert!((pos[0]).abs() < 0.02 && pos[1].abs() < 0.02 && (pos[2] - 3.6).abs() < 0.02, "car draw at game position: {pos:?}");
    let q_core = glam::Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let q_exp = Units::STOCK.rot_to_engine_yup(q_core);
    let dot = (rot[0] * q_exp.x + rot[1] * q_exp.y + rot[2] * q_exp.z + rot[3] * q_exp.w).abs();
    assert!((dot - 1.0).abs() < 1e-4, "car draw orientation follows the skater-enter/car pose: {rot:?} vs {:?}", q_exp.to_array());
    assert_eq!(*scale, [1.0, 1.0, 1.0]);

    // In skater mode the parked car keeps being drawn every frame (the host clears its list each frame).
    host.draws.borrow_mut().clear();
    for _ in 0..40 {
        run(&mut game, &host, &f);
    }
    assert_eq!(host.draws().len(), 40, "one draw per frame while parked");

    // Enter the car and drive: draws follow the moving car.
    let mut near = f.clone();
    near.player = [0.0, 0.0, 1.5];
    tap_keys(&mut game, &host, near.clone(), &[VK_F]);
    assert!(game.in_car());
    host.draws.borrow_mut().clear();
    let mut drive = near.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    for _ in 0..30 {
        run(&mut game, &host, &drive);
    }
    let draws = host.draws();
    assert_eq!(draws.len(), 30, "one car draw per frame while driving");
    let (mesh, pos, rot, _) = draws.last().unwrap();
    assert_eq!(mesh, "mod/models/octane.s3mesh");
    let g = game_pos(game.car().unwrap().pos);
    assert!((pos[0] - g.x).abs() < 0.01 && (pos[1] - g.y).abs() < 0.01 && (pos[2] - g.z).abs() < 0.01, "draw at the car: {pos:?} vs {g:?}");
    assert!((rot[0]).abs() < 1e-3 && (rot[1] + std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3 && (rot[3] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3, "unchanged heading quaternion: {rot:?}");
    assert!(pos[2] > 5.0, "car moved forward: {pos:?}");

    // F6 spawns the ball ahead: both meshes are queued from then on.
    tap_keys(&mut game, &host, near.clone(), &[VK_F6]);
    host.draws.borrow_mut().clear();
    run(&mut game, &host, &near);
    let draws = host.draws();
    let meshes: Vec<&str> = draws.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(meshes, ["mod/models/octane.s3mesh", "mod/models/ball.s3mesh"], "car then ball: {meshes:?}");
    let (_, bpos, brot, _) = &draws[1];
    let bg = game_pos(game.ball().unwrap().pos);
    assert!((bpos[0] - bg.x).abs() < 0.01 && (bpos[1] - bg.y).abs() < 0.01 && (bpos[2] - bg.z).abs() < 0.01, "ball draw at the ball: {bpos:?} vs {bg:?}");
    assert!((bpos[1] - 0.9125).abs() < 0.05, "ball resting on the floor: {bpos:?}");
    assert_eq!(*brot, [0.0, 0.0, 0.0, 1.0]);

    // Exit (F): skater mode still draws the parked car + ball; F7 switches the car mesh to Dominus.
    run(&mut game, &host, &tap_frame(&near));
    tap_keys(&mut game, &host, near.clone(), &[VK_F]);
    assert!(!game.in_car());
    host.draws.borrow_mut().clear();
    run(&mut game, &host, &near);
    let draws = host.draws();
    assert_eq!(draws.iter().map(|d| d.0.as_str()).collect::<Vec<_>>(), ["mod/models/octane.s3mesh", "mod/models/ball.s3mesh"]);
    tap_keys(&mut game, &host, near.clone(), &[VK_F7]);
    host.draws.borrow_mut().clear();
    run(&mut game, &host, &near);
    assert_eq!(host.draws()[0].0, "mod/models/dominus.s3mesh", "model switch changes the drawn mesh");

    // When the mod is switched off nothing is drawn.
    host.draws.borrow_mut().clear();
    let mut off = near.clone();
    off.enabled = false;
    run(&mut game, &host, &off);
    assert!(host.draws().is_empty(), "no draws while disabled");
}

fn tap_frame(base: &FrameInput) -> FrameInput {
    let mut f = base.clone();
    f.keys = [0; 256];
    f.buttons = 0;
    f
}

// ---------------------------------------------------------------------------------------------
// C ABI round trip through the exported table
// ---------------------------------------------------------------------------------------------

struct FfiCtx {
    world: MockWorld,
    draws: RefCell<Vec<String>>,
}

unsafe extern "C" fn ffi_draw_mesh(ctx: *mut c_void, mesh: *const c_char, position: *const f32, rotation: *const f32, scale: *const f32) -> c_int {
    let ctx = &*(ctx as *const FfiCtx);
    if mesh.is_null() || position.is_null() || rotation.is_null() || scale.is_null() {
        return 0;
    }
    let mesh = CStr::from_ptr(mesh).to_str().unwrap_or("").to_string();
    for i in 0..3 {
        if !(*position.add(i)).is_finite() || !(*scale.add(i)).is_finite() {
            return 0;
        }
    }
    ctx.draws.borrow_mut().push(mesh);
    1
}

unsafe extern "C" fn ffi_log(ctx: *mut c_void, line: *const c_char) {
    let ctx = &*(ctx as *const FfiCtx);
    let line = if line.is_null() { "" } else { CStr::from_ptr(line).to_str().unwrap_or("") };
    ctx.world.log(line);
}

unsafe extern "C" fn ffi_sweep(ctx: *mut c_void, a: *const f32, b: *const f32, radius: f32, hit: *mut S3PluginHit) -> c_int {
    let ctx = &*(ctx as *const FfiCtx);
    let a = [*a, *a.add(1), *a.add(2)];
    let b = [*b, *b.add(1), *b.add(2)];
    match ctx.world.sweep(a, b, radius) {
        Some(h) => {
            *hit = S3PluginHit { fraction: h.fraction, position: h.position, normal: h.normal };
            1
        }
        None => 0,
    }
}

#[test]
fn c_abi_create_frame_destroy_round_trip() {
    let api_ptr = s3_plugin_api(1);
    assert!(!api_ptr.is_null());
    let api = unsafe { &*api_ptr };
    assert_eq!(api.abi_version, 1);
    assert!(s3_plugin_api(0).is_null() && s3_plugin_api(2).is_null());

    let create = api.create.unwrap();
    let destroy = api.destroy.unwrap();
    let set_setting = api.set_setting.unwrap();
    let frame_fn = api.frame.unwrap();
    assert!(unsafe { create(std::ptr::null()) }.is_null());

    let ctx = Box::into_raw(Box::new(FfiCtx { world: MockWorld::open(), draws: RefCell::new(Vec::new()) }));
    let pack_dir = CString::new(".").unwrap();
    let test_env = CString::new("").unwrap();
    let host = S3PluginHost {
        abi_version: 1,
        size: std::mem::size_of::<S3PluginHost>() as u32,
        context: ctx as *mut c_void,
        log: Some(ffi_log),
        sweep: Some(ffi_sweep),
        pack_dir: pack_dir.as_ptr(),
        data_dir: std::ptr::null(),
        test: test_env.as_ptr(),
        draw_mesh: Some(ffi_draw_mesh),
    };
    let mut bad_host = host;
    bad_host.abi_version = 2;
    assert!(unsafe { create(&bad_host) }.is_null());
    let mut small_host = host;
    small_host.size = 8;
    assert!(unsafe { create(&small_host) }.is_null());

    // A host from before the draw field (size 56): the plugin still starts, it just never draws.
    {
        let old_ctx = Box::into_raw(Box::new(FfiCtx { world: MockWorld::open(), draws: RefCell::new(Vec::new()) }));
        let mut old_host = host;
        old_host.size = 56;
        old_host.context = old_ctx as *mut c_void;
        let old_plugin = unsafe { create(&old_host) };
        assert!(!old_plugin.is_null(), "a 56-byte ABI v1 host still creates the plugin");
        let mut of = S3PluginFrame::default();
        of.scene = 3;
        of.keys[VK_F5 as usize] = 1;
        let mut oout = S3PluginOutput::default();
        unsafe { frame_fn(old_plugin, &of, &mut oout) };
        assert!(unsafe { &(*old_ctx).world }.find("spawned Octane"), "old host: car spawned");
        assert!(unsafe { &(*old_ctx).draws }.borrow().is_empty(), "old host has no draw callback");
        unsafe { destroy(old_plugin) };
        unsafe { drop(Box::from_raw(old_ctx)) };
    }

    let plugin = unsafe { create(&host) };
    assert!(!plugin.is_null(), "plugin instance created");
    let world = unsafe { &(*ctx).world };
    assert!(world.find("rl-mechanics plugin"), "creation log: {:?}", world.logs());

    // Settings callback accepts keys.
    let key = CString::new("car").unwrap();
    unsafe { set_setting(plugin, key.as_ptr(), 1) };
    assert!(world.find("setting car = 1"), "logs: {:?}", world.logs());

    let mut f = S3PluginFrame::default();
    f.scene = 7;
    f.seconds = 1.0 / 60.0;
    f.player = [0.0, 0.0, 0.0];
    f.camera_forward = [0.0, 0.0, 1.0];
    let mut out = S3PluginOutput::default();
    // Frame 1: F5 spawns the car; the draw callback gets its mesh in the game frame.
    f.keys[VK_F5 as usize] = 1;
    unsafe { frame_fn(plugin, &f, &mut out) };
    assert_eq!(out.possess, 0);
    assert!(world.find("spawned Dominus"), "logs: {:?}", world.logs());
    assert_eq!(unsafe { &(*ctx).draws }.borrow().as_slice(), ["mod/models/dominus.s3mesh"], "FFI draw callback got the car mesh");
    unsafe { &(*ctx).draws }.borrow_mut().clear();
    f.keys[VK_F5 as usize] = 0;
    unsafe { frame_fn(plugin, &f, &mut out) };

    // Walk near and press F to enter.
    f.keys[VK_F as usize] = 1;
    f.player = [0.0, 0.0, 1.5];
    unsafe { frame_fn(plugin, &f, &mut out) };
    assert_eq!(out.possess, 1, "possess after entering");
    let hud = unsafe { CStr::from_ptr(out.hud.as_ptr()) }.to_str().unwrap();
    assert!(hud.starts_with("Dominus"), "hud via C ABI: {hud}");
    assert!(out.fov_y_degrees > 60.0 && out.fov_y_degrees < 100.0);
    assert!(out.eye.iter().all(|v| v.is_finite()) && out.forward.iter().all(|v| v.is_finite()));
    let fl = (out.forward[0] * out.forward[0] + out.forward[1] * out.forward[1] + out.forward[2] * out.forward[2]).sqrt();
    assert!((fl - 1.0).abs() < 1e-3, "unit forward: {fl}");
    assert!(out.hud.iter().any(|&c| c == 0), "hud NUL-terminated");
    f.keys[VK_F as usize] = 0;
    unsafe { frame_fn(plugin, &f, &mut out) };

    // Drive with the pad for a moment: HUD shows speed.
    f.pad_connected = 1;
    f.right_trigger = 255;
    for _ in 0..30 {
        unsafe { frame_fn(plugin, &f, &mut out) };
    }
    assert_eq!(out.possess, 1);
    let hud = unsafe { CStr::from_ptr(out.hud.as_ptr()) }.to_str().unwrap();
    assert!(hud.contains("uu/s") && hud.contains("Dominus"), "hud: {hud}");

    // Release (allowed = 0): place is requested.
    f.allowed = 0;
    f.pad_connected = 0;
    f.right_trigger = 0;
    unsafe { frame_fn(plugin, &f, &mut out) };
    assert_eq!(out.possess, 0);
    assert_eq!(out.place, 1, "skater placed on release");
    assert!(out.place_at.iter().all(|v| v.is_finite()));
    let pl = (out.place_forward[0] * out.place_forward[0] + out.place_forward[2] * out.place_forward[2]).sqrt();
    assert!((pl - 1.0).abs() < 1e-3, "unit horizontal place forward: {pl}");

    // Null / undersized frames are ignored safely.
    unsafe { frame_fn(plugin, std::ptr::null(), &mut out) };
    f.size = 4;
    unsafe { frame_fn(plugin, &f, &mut out) };
    assert_eq!(out.possess, 0);

    let ffi_draws = unsafe { &(*ctx).draws }.borrow();
    assert!(ffi_draws.len() >= 4, "draws keep coming every frame: {}", ffi_draws.len());
    assert!(ffi_draws.iter().all(|m| m == "mod/models/dominus.s3mesh"), "every frame draws the selected car: {ffi_draws:?}");
    drop(ffi_draws);
    unsafe { destroy(plugin) };
    unsafe { drop(Box::from_raw(ctx)) };
}
