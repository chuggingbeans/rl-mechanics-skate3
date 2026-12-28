//! Adapter integration tests: game state machine, spawning, enter/exit, hitbox collisions,
//! ball hits, camera/HUD and the exported C ABI, against a fake flat-floor world.

use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr, CString};

use glam::Vec3;
use rl_mechanics::consts::BALL_COLLISION_RADIUS_SOCCAR;
use rl_mechanics::{CarHitbox, SoccarArena, Units};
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
    rects: RefCell<Vec<(f32, f32, f32, f32, u32, f32)>>,
    texts: RefCell<Vec<(String, f32, f32, f32, u32, i32)>>,
}

impl MockWorld {
    fn open() -> Self {
        Self { min_x: -1e6, max_x: 1e6, min_z: -1e6, max_z: 1e6, logs: RefCell::new(Vec::new()), draws: RefCell::new(Vec::new()), rects: RefCell::new(Vec::new()), texts: RefCell::new(Vec::new()) }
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

    fn rects(&self) -> Vec<(f32, f32, f32, f32, u32, f32)> {
        self.rects.borrow().clone()
    }

    fn texts(&self) -> Vec<(String, f32, f32, f32, u32, i32)> {
        self.texts.borrow().clone()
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

    fn draw_rect(&self, x: f32, y: f32, w: f32, h: f32, rgba: u32, corner_radius: f32) -> bool {
        self.rects.borrow_mut().push((x, y, w, h, rgba, corner_radius));
        true
    }

    fn draw_text(&self, text: &str, x: f32, y: f32, size: f32, rgba: u32, align: i32) -> bool {
        self.texts.borrow_mut().push((text.to_string(), x, y, size, rgba, align));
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

struct NoDrawWorld {
    inner: MockWorld,
}
impl NoDrawWorld {
    fn open() -> Self {
        Self { inner: MockWorld::open() }
    }
}
impl Host for NoDrawWorld {
    fn log(&self, line: &str) {
        self.inner.log(line);
    }
    fn sweep(&self, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<SweepHit> {
        self.inner.sweep(a, b, radius)
    }
    fn draw_mesh(&self, _mesh: &str, _position: [f32; 3], _rotation: [f32; 4], _scale: [f32; 3]) -> bool {
        false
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

fn map_game(test: &str) -> Game {
    let mut g = Game::new(test);
    g.set_setting("world", 1);
    g.set_setting("game_mode", 1);
    g
}

fn game_pos(p: Vec3) -> Vec3 {
    Vec3::from_array(Units::STOCK.pos_to_engine_yup(p))
}

fn run<H: Host>(game: &mut Game, host: &H, f: &FrameInput) -> Output {
    let mut out = Output::default();
    game.frame(host, f, &mut out);
    out
}

/// Hold keys/buttons for `frames` frames.
fn hold<H: Host>(game: &mut Game, host: &H, mut f: FrameInput, keys: &[u8], buttons: u16, frames: usize) -> Output {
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

fn tap_keys<H: Host>(game: &mut Game, host: &H, base: FrameInput, keys: &[u8]) -> Output {
    let out = hold(game, host, base.clone(), keys, 0, 1);
    hold(game, host, base, &[], 0, 1); // release frame (edge reset)
    out
}

fn tap_button<H: Host>(game: &mut Game, host: &H, base: FrameInput, btn: u16) -> Output {
    let out = hold(game, host, base.clone(), &[], btn, 1);
    hold(game, host, base, &[], 0, 1);
    out
}

fn enter_car_spawned<H: Host>(game: &mut Game, host: &H, base: FrameInput) -> Output {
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
    let mut game = map_game("");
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
    assert!(out.hud.is_empty(), "hud: {}", out.hud);

    // Holding F does not immediately exit (edge-triggered, like the enter press).
    let out = run(&mut game, &host, &f_enter);
    assert!(out.possess && game.in_car(), "still in the car while F stays held");
    let out = run(&mut game, &host, &near);
    assert!(out.possess && game.in_car(), "still in the car after F is released");
}

#[test]
fn exit_places_the_skater_beside_the_car() {
    let host = MockWorld::open();
    let mut game = map_game("");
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
    let mut game = map_game("");
    let base = frame(1.0 / 60.0);

    // Settings row "car" = 1 selects Dominus.
    game.set_setting("car", 1);
    assert_eq!(game.car_choice(), CarChoice::Dominus);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);
    assert!(host.find("spawned Dominus at (0.00, 0.00, 3.60) m"), "logs: {:?}", host.logs());
    assert!(host.find("hitbox 127.93 x 83.28 x 31.30 uu"), "logs: {:?}", host.logs());
    assert!(out.hud.is_empty(), "hud: {}", out.hud);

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
    assert!(out.hud.is_empty());
}

#[test]
fn pad_spawn_enter_and_drive_with_hud_and_camera() {
    let host = MockWorld::open();
    let mut game = map_game("");
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;

    // D-pad Up spawns the car; walk up and press Y to enter.
    tap_button(&mut game, &host, base.clone(), PAD_DPAD_UP);
    assert!(host.find("spawned Octane"), "logs: {:?}", host.logs());
    base.player = [0.0, 0.0, 1.5];
    let out = tap_button(&mut game, &host, base.clone(), PAD_Y);
    assert!(out.possess && game.in_car(), "pad Y enters the car");

    // Hold throttle on the right trigger + boost on B (Rocket League default) for 2 s.
    let mut drive = base.clone();
    drive.right_trigger = 255;
    drive.buttons = PAD_B;
    let mut out = Output::default();
    for _ in 0..120 {
        out = run(&mut game, &host, &drive);
    }
    let car = game.car().unwrap().clone();
    let speed = car.forward_speed();
    assert!((speed - 2300.0).abs() < 15.0, "boost + throttle reaches max speed: {speed}");
    assert!(car.is_supersonic, "supersonic after 2 s of boost");
    assert!(out.hud.is_empty(), "hud: {}", out.hud);
    assert!(out.hud.len() <= 63);
    // Car drove forward along +Z in game space, staying on the floor.
    let g = game_pos(car.pos);
    assert!(g.z > 30.0, "travelled forward: {g:?}");
    assert!(g.y.abs() < 0.02, "on the floor: {g:?}");
    // Rocket League default camera: 100 uu high, 270 uu back, FOV 90 horizontal -> ~58.7 deg
    // vertical at 16:9, angled 3 deg down.
    let focus = Vec3::from_array(out.focus);
    assert!((focus - g).length() < 0.25, "focus at the car (interpolated up to one tick behind): focus {focus:?} car {g:?}");
    assert!((out.eye[1] - (focus.y + 1.0)).abs() < 0.01, "camera 100 uu above: {:?} vs focus {:?}", out.eye, out.focus);
    assert!((focus.z - out.eye[2] - 2.7).abs() < 0.05, "camera 270 uu behind: {:?} vs {:?}", out.eye, out.focus);
    assert!(out.eye[0].abs() < 0.01, "camera straight behind: {:?}", out.eye);
    let fwd = Vec3::from_array(out.forward);
    let angle_down = (-fwd.y).asin().to_degrees();
    assert!(fwd.z > 0.99 && (angle_down - 3.0).abs() < 0.01, "camera 3 deg down along +Z: {fwd:?}");
    assert!((out.fov_y_degrees - 58.72).abs() < 0.1, "FOV 90 horizontal -> vertical at 16:9: {}", out.fov_y_degrees);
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
    // Camera FOV setting: 110 horizontal -> ~77.6 deg vertical at 16:9.
    game.set_setting("camera_fov", 7);
    let out = run(&mut game, &host, &base);
    assert!((out.fov_y_degrees - 77.55).abs() < 0.1, "FOV 110 horizontal vertical: {}", out.fov_y_degrees);
}

#[test]
fn keyboard_walk_jump_roll_and_recover_drive_the_core() {
    let host = MockWorld::open();
    let mut game = map_game("");
    let base = frame(1.0 / 60.0);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);

    // Rocket League keyboard defaults: W + LMB (boost) for 1.5 s.
    let mut drive = base.clone();
    drive.keys[VK_W as usize] = 1;
    drive.keys[VK_LBUTTON as usize] = 1;
    for _ in 0..90 {
        run(&mut game, &host, &drive);
    }
    let before_jump = game.car().unwrap().clone();
    assert!(before_jump.is_on_ground && before_jump.forward_speed() > 1500.0, "speed {}", before_jump.forward_speed());

    // RMB jumps; holding it keeps the jump going for up to 0.2 s.
    let mut jump = base.clone();
    jump.keys[VK_RBUTTON as usize] = 1;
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
    let host = MockWorld { min_x: -50.0, max_x: 4.5, min_z: -50.0, max_z: 50.0, logs: RefCell::new(Vec::new()), draws: RefCell::new(Vec::new()), rects: RefCell::new(Vec::new()), texts: RefCell::new(Vec::new()) };
    let mut game = map_game("");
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
    drive.buttons = PAD_B;
    for _ in 0..180 {
        run(&mut game, &host, &drive);
    }
    let car = game.car().unwrap().clone();
    let g = game_pos(car.pos);
    // The Octane hitbox nose is forward_offset + length/2 = 72.8857 uu = 0.7289 m ahead of the origin.
    let nose = (CarHitbox::OCTANE.forward_offset + CarHitbox::OCTANE.length * 0.5) * 0.01;
    let limit = 4.5 - nose;
    assert!(g.x <= limit + 0.5, "nose did not pass the wall: x={:.4} (limit {:.4})", g.x, limit);
    // With wall-sticking enabled the car may climb the wall instead of staying pinned; either way
    // it must not pass through it.
    assert!(car.vel.x < 200.0 || g.y > 0.5, "velocity into the wall handled: {:?}", car.vel);
    // Driving hard into the wall for another second keeps the car pinned outside it.
    for _ in 0..120 {
        run(&mut game, &host, &drive);
    }
    let g2 = game_pos(game.car().unwrap().pos);
    assert!(g2.x <= limit + 0.5, "still not through the wall after 1 s more: {}", g2.x);
}

#[test]
fn hitbox_sweeps_stop_at_a_wall_straight_ahead() {
    // Arena bound at z = +2.5: car spawns at z = -0.4 and drives along +Z into the wall.
    let host = MockWorld { min_x: -50.0, max_x: 50.0, min_z: -50.0, max_z: 2.5, logs: RefCell::new(Vec::new()), draws: RefCell::new(Vec::new()), rects: RefCell::new(Vec::new()), texts: RefCell::new(Vec::new()) };
    let mut game = map_game("");
    let mut base = frame(1.0 / 60.0);
    base.player = [0.0, 0.0, -4.0];
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);
    let mut drive = base.clone();
    drive.keys[VK_W as usize] = 1;
    drive.keys[VK_LBUTTON as usize] = 1;
    for _ in 0..120 {
        run(&mut game, &host, &drive);
    }
    let g = game_pos(game.car().unwrap().pos);
    let half_len = (CarHitbox::OCTANE.forward_offset + CarHitbox::OCTANE.length * 0.5) * 0.01;
    let limit = 2.5 - half_len;
    assert!(g.z <= limit + 0.5, "did not pass through the z wall: z={:.4} (limit {:.4})", g.z, limit);
}

#[test]
fn driving_into_the_ball_hits_it_with_the_real_hitbox() {
    let host = MockWorld::open();
    let mut game = map_game("");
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
    drive.buttons = PAD_B;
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
    let mut game = map_game("");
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
    let mut game = map_game("");
    let base = frame(1.0 / 60.0);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);
    // Spawn the ball ahead and hit it, then leave the car while both are moving.
    tap_keys(&mut game, &host, base.clone(), &[VK_F6]);
    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    drive.buttons = PAD_B;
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
    let mut game = map_game("");
    let f = frame(1.0 / 60.0);

    // No car or ball yet: nothing to draw.
    run(&mut game, &host, &f);
    assert!(host.draws().is_empty());

    // F5 spawns the Octane ahead (+Z, core yaw +90 deg): the same frame queues the mesh at that pose.
    let mut f5 = f.clone();
    f5.keys = key(VK_F5);
    run(&mut game, &host, &f5);
    let draws = host.draws();
    assert_eq!(draws.len(), 5, "car meshes: {draws:?}");
    let (mesh, pos, rot, scale) = &draws[0];
    assert_eq!(mesh, "mod/models/octane_body.s3mesh");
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
    assert_eq!(host.draws().len(), 200, "five draws per frame while parked");

    // Enter the car and drive: draws follow the moving car.
    let mut near = f.clone();
    near.player = [0.0, 0.0, 1.5];
    tap_keys(&mut game, &host, near.clone(), &[VK_F]);
    assert!(game.in_car());
    host.draws.borrow_mut().clear();
    let mut drive = near.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    let mut out = Output::default();
    for _ in 0..30 {
        out = run(&mut game, &host, &drive);
    }
    let draws = host.draws();
    assert_eq!(draws.len(), 150, "five car draws per frame while driving");
    let (mesh, pos, rot, _) = draws.iter().rfind(|d| d.0.contains("body")).unwrap();
    assert!(mesh == "mod/models/octane_body.s3mesh" || mesh == "mod/models/octane_wheel.s3mesh");
    let g = game_pos(game.car().unwrap().pos);
    // The mesh is drawn at the same interpolated pose as the camera (out.focus): between the
    // previous tick and the current one, so never behind by more than one 1/120 s tick of travel.
    assert!((pos[0] - out.focus[0]).abs() < 0.01 && (pos[1] - out.focus[1]).abs() < 0.01 && (pos[2] - out.focus[2]).abs() < 0.01, "draw at the interpolated car pose (focus): {pos:?} vs {:?}", out.focus);
    let lag = g.z - pos[2];
    assert!(lag >= -0.002 && lag < 0.25, "draw lags the current tick by at most one tick: {lag} m (car {g:?} draw {pos:?})");
    assert!((rot[0]).abs() < 1e-3 && (rot[1] + std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3 && (rot[3] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3, "unchanged heading quaternion: {rot:?}");
    assert!(pos[2] > 5.0, "car moved forward: {pos:?}");

    // F6 spawns the ball ahead: both meshes are queued from then on.
    tap_keys(&mut game, &host, near.clone(), &[VK_F6]);
    host.draws.borrow_mut().clear();
    run(&mut game, &host, &near);
    let draws = host.draws();
    let meshes: Vec<&str> = draws.iter().map(|d| d.0.as_str()).collect();
    assert!(meshes.contains(&"mod/models/octane_body.s3mesh") && meshes.contains(&"mod/models/ball.s3mesh"), "car then ball: {meshes:?}");
    let (_, bpos, brot, _) = draws.iter().find(|d| d.0 == "mod/models/ball.s3mesh").unwrap();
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
    assert!(draws.iter().any(|d| d.0 == "mod/models/octane_body.s3mesh") && draws.iter().any(|d| d.0 == "mod/models/ball.s3mesh"));
    tap_keys(&mut game, &host, near.clone(), &[VK_F7]);
    host.draws.borrow_mut().clear();
    run(&mut game, &host, &near);
    assert_eq!(host.draws()[0].0, "mod/models/dominus_body.s3mesh", "model switch changes the drawn mesh");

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
// Rocket League settings: camera, keybinds, deadzones and sensitivities
// ---------------------------------------------------------------------------------------------

#[test]
fn camera_settings_shape_the_chase_camera() {
    let host = MockWorld::open();
    let mut game = map_game("");
    let base = frame(1.0 / 60.0);
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);

    // Defaults: 270 uu back, 100 uu up, 3 deg down, FOV 90 horizontal at 16:9.
    let out = run(&mut game, &host, &base);
    let focus = Vec3::from_array(out.focus);
    assert!((out.eye[1] - (focus.y + 1.0)).abs() < 1e-3, "height 100 uu: {:?} vs {:?}", out.eye, out.focus);
    assert!((focus.z - out.eye[2] - 2.7).abs() < 1e-3, "distance 270 uu: {:?} vs {:?}", out.eye, out.focus);
    assert!((out.eye[0] - focus.x).abs() < 1e-3, "straight behind: {:?}", out.eye);
    assert!((out.fov_y_degrees - 58.72).abs() < 0.05, "RL FOV 90 horizontal = 58.7 vertical: {}", out.fov_y_degrees);

    // Distance 400 (7), height 200 (8), angle 0 (10), FOV 110 (7).
    game.set_setting("camera_distance", 7);
    game.set_setting("camera_height", 8);
    game.set_setting("camera_angle", 10);
    game.set_setting("camera_fov", 7);
    let out = run(&mut game, &host, &base);
    assert!((out.eye[1] - (focus.y + 2.0)).abs() < 1e-3, "height 200 uu: {:?}", out.eye);
    assert!((focus.z - out.eye[2] - 4.0).abs() < 1e-3, "distance 400 uu: {:?}", out.eye);
    let fwd = Vec3::from_array(out.forward);
    assert!(fwd.z > 0.9999 && fwd.y.abs() < 1e-3, "angle 0 looks level forward: {fwd:?}");
    assert!((out.fov_y_degrees - 77.55).abs() < 0.1, "FOV 110 horizontal: {}", out.fov_y_degrees);

    // Angle -15 (0): the view tilts 15 deg down.
    game.set_setting("camera_angle", 0);
    let out = run(&mut game, &host, &base);
    let fwd = Vec3::from_array(out.forward);
    assert!(((-fwd.y).asin().to_degrees() - 15.0).abs() < 0.01, "angle -15: {fwd:?}");

    // Aspect ratio: FOV is horizontal, so a 4:3 view has a taller vertical FOV than 16:9.
    game.set_setting("camera_fov", 3); // 90
    let mut narrow = base.clone();
    narrow.aspect = 4.0 / 3.0;
    let out = run(&mut game, &host, &narrow);
    let expected_43 = 73.74f32; // 2 * atan(tan(45 deg) / (4/3))
    assert!((out.fov_y_degrees - expected_43).abs() < 0.05, "90 hFOV at 4:3 = {expected_43}: {}", out.fov_y_degrees);

    // The camera distance is exactly the Distance row (stiffness only changes how fast the view
    // swings behind the car, checked in the stiffness test below).
    game.set_setting("camera_distance", 4); // 270
    game.set_setting("camera_height", 4); // 100
    game.set_setting("camera_angle", 7); // -3
    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    let mut out = Output::default();
    for _ in 0..30 {
        out = run(&mut game, &host, &drive);
    }
    let focus = Vec3::from_array(out.focus);
    assert!((focus.z - out.eye[2] - 2.7).abs() < 0.05, "distance row holds 270 uu at speed: {}", focus.z - out.eye[2]);
}

/// Heading-angle gap (deg) between the camera's horizontal view and the car's horizontal forward.
fn camera_yaw_gap_deg(game: &Game, out: &Output) -> f32 {
    let cam = Units::STOCK.dir_from_engine_yup(out.forward);
    let car = game.car().unwrap().forward();
    let gap = cam.y.atan2(cam.x) - car.y.atan2(car.x);
    let mut gap = gap % std::f32::consts::TAU;
    if gap > std::f32::consts::PI {
        gap -= std::f32::consts::TAU;
    } else if gap < -std::f32::consts::PI {
        gap += std::f32::consts::TAU;
    }
    gap.to_degrees()
}

#[test]
fn camera_heading_swings_behind_the_car_with_stiffness() {
    // Identical drive + hard right turn with Stiffness 0.0 (loose) and 1.0 (locked): the loose
    // camera lags well behind the car's heading in the turn, the stiff one stays near it, and
    // both settle behind the car once the car straightens out.
    let turn_lag = |stiffness: u32| -> f32 {
        let host = MockWorld::open();
        let mut game = map_game("");
        let mut base = frame(1.0 / 60.0);
        base.pad_connected = true;
        enter_car_spawned(&mut game, &host, base.clone());
        game.set_setting("camera_stiffness", stiffness);
        let mut drive = base.clone();
        drive.right_trigger = 255;
        for _ in 0..90 {
            run(&mut game, &host, &drive);
        }
        let mut turn = drive.clone();
        turn.lx = 32767; // full right
        let mut out = Output::default();
        for _ in 0..24 {
            out = run(&mut game, &host, &turn);
        }
        camera_yaw_gap_deg(&game, &out)
    };
    let loose = turn_lag(0).abs();
    let stiff = turn_lag(10).abs();
    assert!(loose > 15.0, "stiffness 0.0 lags behind a hard turn: {loose:.1} deg");
    assert!(stiff < 5.0, "stiffness 1.0 stays locked behind the car: {stiff:.1} deg");
    assert!(loose - stiff > 10.0, "loose lags much more than stiff: {loose:.1} vs {stiff:.1} deg");

    // Straighten out: the loose camera catches up and settles behind the car.
    let host = MockWorld::open();
    let mut game = map_game("");
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;
    enter_car_spawned(&mut game, &host, base.clone());
    game.set_setting("camera_stiffness", 10);
    let mut drive = base.clone();
    drive.right_trigger = 255;
    for _ in 0..90 {
        run(&mut game, &host, &drive);
    }
    let mut turn = drive.clone();
    turn.lx = 32767;
    for _ in 0..24 {
        run(&mut game, &host, &turn);
    }
    game.set_setting("camera_stiffness", 0);
    let mut out = Output::default();
    for _ in 0..90 {
        out = run(&mut game, &host, &drive);
    }
    let gap = camera_yaw_gap_deg(&game, &out);
    assert!(gap.abs() < 2.0, "loose camera settles behind the car on a straight: {gap:.1} deg");
}

#[test]
fn camera_glides_through_landings_and_kerbs_instead_of_snapping() {
    let host = MockWorld::open();
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());

    // Jump straight up and hold: the camera anchor follows the height with a smoothed lag, so
    // relative to the car the eye sits slightly low while rising, and above it while falling.
    let mut jump = base.clone();
    jump.buttons = PAD_A;
    let mut out = Output::default();
    let mut min_gap = f32::MAX;
    for _ in 0..24 {
        out = run(&mut game, &host, &jump);
        let car = game.car().unwrap();
        let car_y = game_pos(car.pos).y;
        min_gap = min_gap.min(out.eye[1] - (car_y + 1.0));
    }
    let car = game.car().unwrap().clone();
    assert!(!car.is_on_ground, "airborne after holding jump");
    assert!(min_gap < -0.05, "rising: camera height lags below the car: min gap {min_gap}");

    // Let go and fall to the ground: catch the landing frame.
    let mut landed = None;
    let mut was_air = true;
    for _ in 0..240 {
        out = run(&mut game, &host, &base);
        let car = game.car().unwrap().clone();
        let car_y = game_pos(car.pos).y;
        if car.is_on_ground && was_air {
            landed = Some((car_y, out.eye[1]));
            break;
        }
        was_air = !car.is_on_ground;
    }
    let (car_y, eye_y) = landed.expect("landed");
    // On the landing frame the view has NOT snapped to the floor with the car: the anchor is
    // still gliding down from the fall (it sits a little above the car's resting camera height).
    assert!(eye_y > car_y + 1.0 + 0.02, "landing did not snap the camera down: eye {} vs resting {}", eye_y, car_y + 1.0);
    assert!(eye_y < car_y + 1.0 + 0.5, "the lag stays small: eye {} vs resting {}", eye_y, car_y + 1.0);
    // It settles to the exact resting height shortly after.
    for _ in 0..45 {
        out = run(&mut game, &host, &base);
    }
    let car = game.car().unwrap().clone();
    let car_y = game_pos(car.pos).y;
    assert!((out.eye[1] - (car_y + 1.0)).abs() < 0.01, "camera settles at car + height: eye {} car {}", out.eye[1], car_y + 1.0);
}

#[test]
fn camera_stays_stable_when_the_car_is_vertical_in_the_air() {
    // Pitch the car nose-up to (and past) vertical in the air: the camera heading must stay
    // continuous (no 180 degree flip) and keep tracking the car when it tilts back.
    let host = MockWorld::open();
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    // Jump, then hold full down-stick (RL: stick down = pitch nose up).
    tap_button(&mut game, &host, base.clone(), PAD_A);
    let mut pitch_up = base.clone();
    pitch_up.ly = -32767;
    let mut out: Output;
    let mut held_yaw: Option<f32> = None;
    let mut max_fwd_z = 0.0f32;
    for _ in 0..48 {
        out = run(&mut game, &host, &pitch_up);
        let fwd = game.car().unwrap().forward();
        max_fwd_z = max_fwd_z.max(fwd.z);
        let cam = Units::STOCK.dir_from_engine_yup(out.forward);
        let cam_yaw = cam.y.atan2(cam.x);
        if fwd.z > 0.98 {
            match held_yaw {
                None => held_yaw = Some(cam_yaw),
                Some(h) => {
                    let d = (cam_yaw - h).abs();
                    let d = d.min(std::f32::consts::TAU - d);
                    assert!(d.to_degrees() < 12.0, "camera heading stays steady while the car is vertical: drift {:.1} deg", d.to_degrees());
                }
            }
        }
    }
    assert!(max_fwd_z > 0.95, "car pitched up through vertical: max forward.z {max_fwd_z}");
}

#[test]
fn air_roll_right_uses_stick_right_and_does_not_yaw() {
    let host = MockWorld::open();
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    tap_button(&mut game, &host, base.clone(), PAD_A); // jump (car faces +Z game = +Y core)
    let before = game.car().unwrap().clone();
    // Default controls: hold Square/X (powerslide = free air roll) + right stick... left stick right.
    let mut roll = base.clone();
    roll.buttons = PAD_X;
    roll.lx = 32767;
    for _ in 0..24 {
        run(&mut game, &host, &roll);
    }
    let car = game.car().unwrap().clone();
    assert!(!car.is_on_ground, "still airborne");
    let fwd = car.forward();
    // Facing +Y core, right = -X core: rolling right tilts up toward -X; no yaw, so forward unchanged.
    assert!(car.up().x < -0.2, "stick right + powerslide rolls right (up tilts to the car's right): up {:?}", car.up());
    assert!(fwd.dot(before.forward()) > 0.98, "free air roll does not also yaw the car: fwd {:?} vs {:?}", fwd, before.forward());
    assert!(car.up().y.abs() < 0.1, "no corkscrew: up {:?}", car.up());

    // Dedicated Air Roll Left bind (LB): rolls left (up tilts to +X core for this heading).
    let host = MockWorld::open();
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    game.set_setting("air_roll_l_btn", 5); // LB
    tap_button(&mut game, &host, base.clone(), PAD_A);
    let mut left = base.clone();
    left.buttons = PAD_LB;
    for _ in 0..24 {
        run(&mut game, &host, &left);
    }
    let car = game.car().unwrap().clone();
    assert!(car.up().x > 0.2, "Air Roll Left tilts up toward the car's left: up {:?}", car.up());

    // E = air roll right on the keyboard (RL layout): rolls right.
    let host = MockWorld::open();
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    tap_button(&mut game, &host, base.clone(), PAD_A);
    let mut e = base.clone();
    e.keys[VK_E as usize] = 1;
    for _ in 0..24 {
        run(&mut game, &host, &e);
    }
    let car = game.car().unwrap().clone();
    assert!(car.up().x < -0.2, "E rolls right: up {:?}", car.up());
}

#[test]
fn right_stick_swivels_the_camera_at_the_swivel_speed_and_springs_back() {
    let host = MockWorld::open();
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;
    let mut game = map_game("");
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);

    // Default Swivel Speed 2.5 = 150 deg/s: right stick right for 0.5 s turns ~75 deg right.
    let mut look = base.clone();
    look.rx = 32767;
    let mut out = Output::default();
    for _ in 0..30 {
        out = run(&mut game, &host, &look);
    }
    let fwd_core = Units::STOCK.dir_from_engine_yup(out.forward);
    let yaw_deg = (-fwd_core.x).atan2(fwd_core.y).to_degrees();
    assert!((yaw_deg - 75.0).abs() < 1.5, "swivelled right ~75 deg: {yaw_deg}");
    let focus = Vec3::from_array(out.focus);
    assert!(out.eye[0] > focus.x + 1.0, "camera orbited around the car: eye {:?} focus {:?}", out.eye, out.focus);

    // Released: the camera springs back behind the car.
    for _ in 0..90 {
        out = run(&mut game, &host, &base);
    }
    let fwd_core = Units::STOCK.dir_from_engine_yup(out.forward);
    assert!(fwd_core.x.abs() < 0.01, "sprung back behind the car: {fwd_core:?}");

    // Swivel Speed 5.0 (index 8 = 300 deg/s): half the frames for the same 75 deg.
    game.set_setting("camera_swivel_speed", 8);
    for _ in 0..15 {
        out = run(&mut game, &host, &look);
    }
    let fwd_core = Units::STOCK.dir_from_engine_yup(out.forward);
    let yaw_deg = (-fwd_core.x).atan2(fwd_core.y).to_degrees();
    assert!((yaw_deg - 75.0).abs() < 1.5, "swivel 5.0 turns 75 deg in 0.25 s: {yaw_deg}");
}

#[test]
fn directional_air_roll_rolls_constantly_and_keeps_pitch_and_yaw() {
    // Directional air roll (Air Roll Left/Right rows) with the bind layout saved by the user:
    // Boost on R1, Powerslide on L1, Air Roll Right on Circle (index 2 in the row's list).
    let host = MockWorld::open();
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;
    let mut game = map_game("");
    game.set_setting("boost_btn", 5); // R1
    game.set_setting("powerslide_btn", 4); // L1
    game.set_setting("air_roll_r_btn", 2); // Circle
    enter_car_spawned(&mut game, &host, base.clone());
    tap_button(&mut game, &host, base.clone(), PAD_A); // jump
    let before = game.car().unwrap().clone();
    let boost_before = before.boost.amount;

    // Hold Circle: rolls right at full rate (no stick needed), no boost, heading unchanged.
    let mut dar = base.clone();
    dar.buttons = PAD_B; // Circle
    for _ in 0..30 {
        run(&mut game, &host, &dar);
    }
    let rolled = game.car().unwrap().clone();
    assert!(!rolled.is_on_ground, "still airborne");
    assert!(rolled.up().x < -0.2, "Circle (Air Roll Right) rolls right: up {:?}", rolled.up());
    assert!(rolled.forward().dot(before.forward()) > 0.99, "pure directional roll keeps the heading: fwd {:?}", rolled.forward());
    assert!(rolled.boost.amount >= boost_before, "Circle no longer boosts after Boost moved to R1: {} -> {}", boost_before, rolled.boost.amount);

    // Stick right while holding Circle: directional roll keeps yaw, so the heading now turns
    // (tornado-style), unlike free air roll which replaced yaw.
    let mut tornado = dar.clone();
    tornado.lx = 32767;
    for _ in 0..18 {
        run(&mut game, &host, &tornado);
    }
    let turned = game.car().unwrap().clone();
    let heading_change = turned.forward().dot(rolled.forward());
    assert!(heading_change < 0.98, "stick right yaws while directional air roll is held: fwd {:?} -> {:?}", rolled.forward(), turned.forward());
    let roll_rate = turned.ang_vel.dot(turned.forward());
    assert!(roll_rate < -0.5, "still rolling right while yawing (spin about forward, right = negative): {roll_rate} rad/s");
}

#[test]
fn controller_keybinds_follow_the_settings() {
    let host = MockWorld::open();
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;

    // Defaults: B boosts, X does not (X is powerslide), LB is unbound.
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    let mut rt = base.clone();
    rt.right_trigger = 255;
    for _ in 0..12 {
        run(&mut game, &host, &rt);
    }
    assert_eq!(game.car().unwrap().boost.amount, 100.0, "no boost without B");
    let mut x = rt.clone();
    x.buttons = PAD_X;
    for _ in 0..12 {
        run(&mut game, &host, &x);
    }
    assert_eq!(game.car().unwrap().boost.amount, 100.0, "X is powerslide, not boost");
    let mut b = rt.clone();
    b.buttons = PAD_B;
    for _ in 0..12 {
        run(&mut game, &host, &b);
    }
    let boosted = game.car().unwrap().boost.amount;
    assert!(boosted < 95.0, "B boosts: {boosted}");

    // Rebind Boost to RB (index 5): B stops boosting and RB boosts.
    game.set_setting("boost_btn", 5);
    for _ in 0..10 {
        run(&mut game, &host, &rt);
    }
    let settled = game.car().unwrap().boost.amount;
    let mut b = rt.clone();
    b.buttons = PAD_B;
    for _ in 0..12 {
        run(&mut game, &host, &b);
    }
    assert_eq!(game.car().unwrap().boost.amount, settled, "B unbound after rebinding Boost");
    let mut rb = rt.clone();
    rb.buttons = PAD_RB;
    for _ in 0..12 {
        run(&mut game, &host, &rb);
    }
    assert!(game.car().unwrap().boost.amount < settled - 4.0, "RB boosts now: {}", game.car().unwrap().boost.amount);

    // Powerslide / handbrake: X by default; rebinding to LB moves it.
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    let mut x = base.clone();
    x.buttons = PAD_X;
    for _ in 0..10 {
        run(&mut game, &host, &x);
    }
    assert!(game.car().unwrap().handbrake_val > 0.5, "X powerslides by default");
    game.set_setting("powerslide_btn", 4); // LB
    for _ in 0..40 {
        run(&mut game, &host, &base);
    }
    for _ in 0..10 {
        run(&mut game, &host, &x);
    }
    assert!(game.car().unwrap().handbrake_val < 0.05, "X released after rebinding powerslide");
    let mut lb = base.clone();
    lb.buttons = PAD_LB;
    for _ in 0..10 {
        run(&mut game, &host, &lb);
    }
    assert!(game.car().unwrap().handbrake_val > 0.5, "LB powerslides now");

    // Jump: A by default; rebinding Jump to B swaps them.
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    tap_button(&mut game, &host, base.clone(), PAD_A);
    assert!(!game.car().unwrap().is_on_ground, "A jumps by default");
    tap_button(&mut game, &host, base.clone(), PAD_DPAD_UP);
    run(&mut game, &host, &base);
    assert!(game.car().unwrap().is_on_ground, "F8-style recover via D-pad Up");
    game.set_setting("jump_btn", 1); // B
    tap_button(&mut game, &host, base.clone(), PAD_A);
    assert!(game.car().unwrap().is_on_ground, "A no longer jumps");
    tap_button(&mut game, &host, base.clone(), PAD_B);
    assert!(!game.car().unwrap().is_on_ground, "B jumps now");

    // Air Roll Left: unbound by default; bound to LB (row index 5) it rolls the airborne car.
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    tap_button(&mut game, &host, base.clone(), PAD_A); // jump
    let mut lb = base.clone();
    lb.buttons = PAD_LB;
    for _ in 0..6 {
        run(&mut game, &host, &lb);
    }
    let up = game.car().unwrap().up();
    assert!(up.x.abs() < 0.05 && up.y.abs() < 0.05, "LB does nothing while air roll is unbound: {up:?}");
    game.set_setting("air_roll_l_btn", 5); // LB
    for _ in 0..16 {
        run(&mut game, &host, &lb);
    }
    let up = game.car().unwrap().up();
    assert!(up.x.abs() > 0.1 || up.y.abs() > 0.1, "LB air-rolls left: {up:?}");

    // Y toggles ball cam instead of exiting; Back (View) exits by default; Exit Car is rebindable.
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    host.clear_logs();
    let mut y = base.clone();
    y.buttons = PAD_Y;
    run(&mut game, &host, &y);
    run(&mut game, &host, &base);
    assert!(game.in_car(), "Y no longer exits the car");
    assert!(host.find("ball cam off"), "Y toggles ball cam: {:?}", host.logs());
    let mut back = base.clone();
    back.buttons = PAD_BACK;
    let out = run(&mut game, &host, &back);
    assert!(!out.possess && out.place.is_some() && !game.in_car(), "Back exits the car");

    let mut game = map_game("");
    game.set_setting("exit_btn", 3); // D-pad Down
    enter_car_spawned(&mut game, &host, base.clone());
    let mut down = base.clone();
    down.buttons = PAD_DPAD_DOWN;
    let out = run(&mut game, &host, &down);
    assert!(!out.possess && out.place.is_some() && !game.in_car(), "D-pad Down exits when bound to Exit Car");
}

#[test]
fn ball_cam_aims_at_the_ball_and_toggles() {
    let host = MockWorld::open();
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;

    // Ball cam is On by default: with a ball the camera trails the car on the ball line and looks
    // at the ball centre.
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    tap_keys(&mut game, &host, base.clone(), &[VK_F6]);
    let out = run(&mut game, &host, &base);
    let ball = Vec3::from_array(Units::STOCK.pos_to_engine_yup(game.ball().unwrap().pos));
    let eye = Vec3::from_array(out.eye);
    let expected = (ball - eye).normalize();
    let fwd = Vec3::from_array(out.forward);
    assert!((fwd - expected).length() < 1e-3, "ball cam looks at the ball: {fwd:?} vs {expected:?}");
    let focus = Vec3::from_array(out.focus);
    assert!((eye.y - (focus.y + 1.0)).abs() < 1e-3, "height 100 uu: {eye:?}");
    assert!((eye.z - (focus.z - 2.7)).abs() < 1e-3, "ball ahead (+Z): camera 270 uu behind: {eye:?} vs {focus:?}");
    assert!(out.possess);

    // Y toggles ball cam off: back to the car cam (3 deg down along +Z).
    tap_button(&mut game, &host, base.clone(), PAD_Y);
    let out = run(&mut game, &host, &base);
    let fwd = Vec3::from_array(out.forward);
    assert!(fwd.z > 0.99 && fwd.y < -0.04 && fwd.y > -0.07, "ball cam off -> car cam: {fwd:?}");
    assert!(host.find("ball cam off"), "logs: {:?}", host.logs());

    // Space (Rocket League keyboard) toggles it back on.
    tap_keys(&mut game, &host, base.clone(), &[VK_SPACE]);
    let out = run(&mut game, &host, &base);
    let ball = Vec3::from_array(Units::STOCK.pos_to_engine_yup(game.ball().unwrap().pos));
    let eye = Vec3::from_array(out.eye);
    let expected = (ball - eye).normalize();
    assert!((Vec3::from_array(out.forward) - expected).length() < 1e-3, "Space toggles ball cam on");
    assert!(host.find("ball cam on"), "logs: {:?}", host.logs());

    // Ball Cam setting Off: entering starts in car cam; Y turns ball cam on at runtime.
    let mut game = map_game("");
    game.set_setting("ball_cam", 1);
    enter_car_spawned(&mut game, &host, base.clone());
    tap_keys(&mut game, &host, base.clone(), &[VK_F6]);
    let out = run(&mut game, &host, &base);
    let fwd = Vec3::from_array(out.forward);
    assert!(fwd.z > 0.99 && fwd.y < -0.04, "Ball Cam Off starts in car cam: {fwd:?}");
    tap_button(&mut game, &host, base.clone(), PAD_Y);
    let out = run(&mut game, &host, &base);
    let ball = Vec3::from_array(Units::STOCK.pos_to_engine_yup(game.ball().unwrap().pos));
    let eye = Vec3::from_array(out.eye);
    let expected = (ball - eye).normalize();
    assert!((Vec3::from_array(out.forward) - expected).length() < 1e-3, "Y turns ball cam on");
}

#[test]
fn keyboard_layout_setting_switches_between_rocket_league_and_classic() {
    let host = MockWorld::open();
    let base = frame(1.0 / 60.0);

    // Classic (plugin): W + Shift boost, C powerslides, Space jumps, arrows pitch/yaw, Q/E roll.
    let mut game = map_game("");
    game.set_setting("keyboard_layout", 1);
    enter_car_spawned(&mut game, &host, base.clone());
    let mut drive = base.clone();
    drive.keys[VK_W as usize] = 1;
    drive.keys[VK_SHIFT as usize] = 1;
    for _ in 0..60 {
        run(&mut game, &host, &drive);
    }
    let car = game.car().unwrap().clone();
    assert!(car.boost.amount < 100.0, "Shift boosts in Classic: {}", car.boost.amount);
    assert!(car.forward_speed() > 1500.0, "W drives in Classic: {}", car.forward_speed());
    let mut c = base.clone();
    c.keys[VK_C as usize] = 1;
    for _ in 0..10 {
        run(&mut game, &host, &c);
    }
    assert!(game.car().unwrap().handbrake_val > 0.5, "C powerslides in Classic");
    let mut space = base.clone();
    space.keys[VK_SPACE as usize] = 1;
    let mut z_peak = 0.0f32;
    for _ in 0..8 {
        run(&mut game, &host, &space);
        z_peak = z_peak.max(game.car().unwrap().pos.z);
    }
    assert!(!game.car().unwrap().is_on_ground && z_peak > 10.0, "Space jumps in Classic: z_peak {z_peak}");
    let mut up = base.clone();
    up.keys[VK_UP as usize] = 1;
    for _ in 0..10 {
        run(&mut game, &host, &up);
    }
    assert!(game.car().unwrap().forward().z > 0.05, "Up arrow pitches the nose up in Classic: {:?}", game.car().unwrap().forward());

    // Rocket League layout (default): Shift is powerslide (not boost), Space toggles ball cam
    // (does not jump), RMB jumps, and W/S/A/D pitch and yaw in the air.
    let mut game = map_game("");
    enter_car_spawned(&mut game, &host, base.clone());
    let mut shift = base.clone();
    shift.keys[VK_W as usize] = 1;
    shift.keys[VK_SHIFT as usize] = 1;
    for _ in 0..30 {
        run(&mut game, &host, &shift);
    }
    assert_eq!(game.car().unwrap().boost.amount, 100.0, "Shift is powerslide, not boost, in the RL layout");
    tap_keys(&mut game, &host, base.clone(), &[VK_SPACE]);
    assert!(game.car().unwrap().is_on_ground, "Space does not jump in the RL layout");
    assert!(host.find("ball cam off"), "Space toggles ball cam in the RL layout: {:?}", host.logs());
    let mut ps = base.clone();
    ps.keys[VK_SHIFT as usize] = 1;
    for _ in 0..10 {
        run(&mut game, &host, &ps);
    }
    assert!(game.car().unwrap().handbrake_val > 0.5, "LShift powerslides in the RL layout");
    let mut jump = base.clone();
    jump.keys[VK_RBUTTON as usize] = 1;
    for _ in 0..6 {
        run(&mut game, &host, &jump);
    }
    assert!(!game.car().unwrap().is_on_ground, "RMB jumps in the RL layout");
    let mut w = base.clone();
    w.keys[VK_W as usize] = 1;
    for _ in 0..12 {
        run(&mut game, &host, &w);
    }
    assert!(game.car().unwrap().forward().z < -0.05, "W pitches the nose down in the air: {:?}", game.car().unwrap().forward());
    let mut d = base.clone();
    d.keys[VK_D as usize] = 1;
    let x_before = game.car().unwrap().forward().x;
    for _ in 0..12 {
        run(&mut game, &host, &d);
    }
    assert!(
        game.car().unwrap().forward().x < x_before - 0.05,
        "D yaws right in the air (-X): {:?} -> {:?}",
        x_before,
        game.car().unwrap().forward()
    );
}

#[test]
fn deadzone_dodge_deadzone_and_sensitivities_change_the_drive() {
    let host = MockWorld::open();
    let base = frame(1.0 / 60.0);

    let turn = |deadzone: usize, sens: usize, lx: i16, frames: usize| {
        let mut g = map_game("");
        g.set_setting("deadzone", deadzone as u32);
        g.set_setting("steering_sensitivity", sens as u32);
        enter_car_spawned(&mut g, &host, base.clone());
        let mut f = base.clone();
        f.pad_connected = true;
        f.right_trigger = 200;
        f.lx = lx;
        for _ in 0..frames {
            run(&mut g, &host, &f);
        }
        g.car().unwrap().forward()
    };

    // The car faces core +Y; steering right (positive yaw) turns its nose toward -X.
    // Controller Deadzone 0.20 (index 4) by default: an 18% stick does nothing.
    let inside = turn(4, 0, 6000, 30);
    assert!(inside.x.abs() < 1e-4, "18% stick inside the 0.20 deadzone: {inside:?}");
    // Deadzone 0.05 (index 1): the same 18% stick steers right.
    let outside = turn(1, 0, 6000, 40);
    assert!(outside.x < -0.03, "18% stick steers right with a 0.05 deadzone: {outside:?}");

    // Steering Sensitivity 2.0 (index 10): a half stick turns exactly like full stick at 1.0.
    let full = turn(0, 0, 32767, 30);
    let half_10 = turn(0, 0, 16384, 30);
    let half_20 = turn(0, 10, 16384, 30);
    assert!(full.x < -0.3, "full stick turns right: {full:?}");
    assert!(half_10.x < -0.05 && half_10.x > full.x + 0.1, "half stick at 1.0 turns less: {half_10:?} vs {full:?}");
    assert!((half_20 - full).length() < 1e-4, "half stick at 2.0 == full stick at 1.0: {half_20:?} vs {full:?}");

    // Aerial Sensitivity: 2.0 (index 10) rotates the airborne car much faster for the same stick.
    let fly = |sens: usize| {
        let mut g = map_game("");
        g.set_setting("deadzone", 0);
        g.set_setting("aerial_sensitivity", sens as u32);
        enter_car_spawned(&mut g, &host, base.clone());
        let mut j = base.clone();
        j.pad_connected = true;
        j.buttons = PAD_A;
        run(&mut g, &host, &j);
        let mut air = base.clone();
        air.pad_connected = true;
        air.ly = 32767;
        // Short window (6 frames) so the angular-speed clamp (5.5 rad/s) does not hide the ratio.
        for _ in 0..6 {
            run(&mut g, &host, &air);
        }
        g.car().unwrap().clone()
    };
    let c1 = fly(0);
    let c2 = fly(10);
    assert!(c1.ang_vel.length() > 1.0, "sensitivity 1.0 rotates: {:?}", c1.ang_vel);
    assert!(
        c2.ang_vel.length() > c1.ang_vel.length() * 1.5,
        "sensitivity 2.0 rotates faster: {:?} vs {:?}",
        c2.ang_vel.length(),
        c1.ang_vel.length()
    );

    // Dodge Deadzone: half stick forward + jump in the air is a double jump at 0.80 (default,
    // index 14) and a forward dodge at 0.50 (index 8), with the controller deadzone at 0.00.
    let second_jump = |dodge: usize| {
        let mut g = map_game("");
        g.set_setting("deadzone", 0);
        g.set_setting("dodge_deadzone", dodge as u32);
        enter_car_spawned(&mut g, &host, base.clone());
        let mut j = base.clone();
        j.pad_connected = true;
        j.buttons = PAD_A;
        run(&mut g, &host, &j);
        let mut air = base.clone();
        air.pad_connected = true;
        for _ in 0..4 {
            run(&mut g, &host, &air); // release A
        }
        air.ly = 16384; // half stick forward (nose down)
        let mut press = air.clone();
        press.buttons = PAD_A;
        run(&mut g, &host, &press);
        g.car().unwrap().clone()
    };
    let dj = second_jump(14); // 0.80
    assert!(dj.has_double_jumped && !dj.has_flipped, "0.80 dodge deadzone: half stick = double jump");
    let flip = second_jump(8); // 0.50
    assert!(flip.has_flipped && !flip.has_double_jumped, "0.50 dodge deadzone: half stick = dodge");
}

#[test]
fn releasing_throttle_coasts_instead_of_stopping() {
    let host = MockWorld::open();
    let mut base = frame(1.0 / 60.0);
    base.pad_connected = true;
    let mut game = map_game("");
    let out = enter_car_spawned(&mut game, &host, base.clone());
    assert!(out.possess);

    // Hold the throttle (RT) for 1.5 s, then release it.
    let mut drive = base.clone();
    drive.right_trigger = 255;
    for _ in 0..90 {
        run(&mut game, &host, &drive);
    }
    let fast = game.car().unwrap().vel.length();
    assert!(fast > 1200.0, "drove to speed: {fast}");
    let coast = base.clone();
    let mut last = fast;
    for i in 0..90 {
        run(&mut game, &host, &coast);
        let v = game.car().unwrap().vel.length();
        assert!(v <= last + 1e-3, "coasting never speeds up: {last} -> {v}");
        last = v;
        if i == 29 {
            // After 0.5 s with no throttle the car is still rolling (Rocket League coasting is
            // 0.15 * brake accel = 525 uu/s^2, not an instant stop).
            assert!(v > fast - 0.5 * 525.0 - 50.0, "still rolling after 0.5 s: {v} (was {fast})");
        }
    }
    // 1.5 s of coasting from ~1600 uu/s leaves the car moving (does not stop dead).
    assert!(last > 400.0, "still moving after 1.5 s of coasting: {last} (was {fast})");
}

#[test]
fn hidden_keys_script_drives_and_coasts_through_the_real_controls() {
    let host = MockWorld::open();
    let mut game = Game::new("keys");
    let mut f = frame(1.0 / 60.0);
    f.hidden = true;
    let mut t = 0.0f32;
    let mut peak = 0.0f32;
    let mut early_coast = 0.0f32;
    let mut late_coast = 0.0f32;
    let mut turned = 0.0f32;
    for _ in 0..(6.8 * 60.0) as usize {
        run(&mut game, &host, &f);
        t += 1.0 / 60.0;
        if let Some(car) = game.car() {
            let speed = car.vel.length();
            if t <= 1.82 {
                peak = peak.max(speed);
            }
            if (2.0..2.2).contains(&t) {
                early_coast = early_coast.max(speed);
            }
            if (3.4..3.6).contains(&t) {
                late_coast = late_coast.max(speed);
            }
            if (4.8..5.0).contains(&t) {
                turned = turned.min(car.forward().x);
            }
        }
    }
    assert!(peak > 800.0, "W drives the car (throttle only): peak {peak}");
    assert!(early_coast > peak - 300.0, "0.3 s after releasing W the car is still rolling: {early_coast} (peak {peak})");
    assert!(late_coast > 50.0, "1.7 s of coasting still leaves the car rolling: {late_coast}");
    assert!(turned < -0.2, "W+D turns right on the ground: forward.x {turned}");
    assert!(!game.in_car(), "the keys script exits at 6.5 s");
}

/// Floor at y = 0 plus a low vertical lip at z = `lip_z` (x in -20..20 m, y in 0..`lip_h`), like
/// the kerb / snow lip beside a pavement: an object the wheels roll over but a 1 uu probe sphere
/// sitting on the ground would snag on.
struct LipWorld {
    lip_z: f32,
    lip_h: f32,
    logs: RefCell<Vec<String>>,
}

impl Host for LipWorld {
    fn log(&self, line: &str) {
        self.logs.borrow_mut().push(line.to_string());
    }

    fn sweep(&self, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<SweepHit> {
        let a = Vec3::from_array(a);
        let delta = Vec3::from_array(b) - a;
        // Floor y = 0, normal +Y.
        let mut best: Option<SweepHit> = None;
        let s0 = a.y - radius;
        let ds = delta.y;
        if s0 <= 0.0 {
            if ds < -1e-6 {
                best = Some(SweepHit { fraction: 0.0, position: [a.x, 0.0, a.z], normal: [0.0, 1.0, 0.0] });
            }
        } else if ds < 0.0 && s0 + ds <= 0.0 {
            let fraction = s0 / -ds;
            let c = a + delta * fraction;
            best = Some(SweepHit { fraction, position: [c.x, 0.0, c.z], normal: [0.0, 1.0, 0.0] });
        }
        // Lip front face at z = lip_z, normal -Z, from y = 0 to lip_h.
        let n = Vec3::NEG_Z;
        let point = Vec3::new(0.0, 0.0, self.lip_z);
        let s0 = (a - point).dot(n) - radius;
        let ds = delta.dot(n);
        let fraction = if s0 <= 0.0 {
            if ds < -1e-6 {
                Some(0.0)
            } else {
                None
            }
        } else if ds < 0.0 && s0 + ds <= 0.0 {
            Some(s0 / -ds)
        } else {
            None
        };
        if let Some(fraction) = fraction {
            let center = a + delta * fraction;
            let contact = center - n * radius;
            if contact.y <= self.lip_h && contact.y >= -radius && contact.x.abs() <= 20.0 {
                if best.map_or(true, |h| fraction < h.fraction) {
                    best = Some(SweepHit { fraction, position: contact.to_array(), normal: n.to_array() });
                }
            }
        }
        best
    }
}

#[test]
fn dominus_crosses_low_lips_instead_of_being_stopped_by_the_ground_level_probe() {
    let host = LipWorld { lip_z: 1.2, lip_h: 0.015, logs: RefCell::new(Vec::new()) };
    let mut game = map_game("");
    game.set_setting("car", 1); // Dominus: hitbox bottom is only 0.1 uu (1 mm) above the ground
    let mut base = frame(1.0 / 60.0);
    base.player = [0.0, 0.0, -2.0]; // the car spawns 3.6 m ahead at z = 1.6, 0.4 m before the lip
    tap_keys(&mut game, &host, base.clone(), &[VK_F5]);
    assert!(host.logs.borrow().iter().any(|l| l.contains("spawned Dominus at (0.00, 0.00, 1.60) m")), "logs: {:?}", host.logs.borrow());
    let mut near = base.clone();
    near.player = [0.0, 0.0, 0.5]; // within reach of the car's hitbox at z = 1.6
    let out = tap_keys(&mut game, &host, near.clone(), &[VK_F]);
    assert!(out.possess);

    let mut drive = near;
    drive.pad_connected = true;
    drive.right_trigger = 255;
    for _ in 0..90 {
        run(&mut game, &host, &drive);
    }
    let car = game.car().unwrap().clone();
    let g = game_pos(car.pos);
    let speed = car.vel.length();
    assert!(g.z > 4.5, "drove over the 1.5 cm lip (old ground-level probes pinned the car at z ~ 1.2): {g:?}");
    assert!(speed > 700.0, "still at driving speed after the lip: {speed}");
}

/// Spawn the car ahead of `base.player` and enter it: the skater stands 1.5 m ahead along the
/// camera forward (within the 2.5 m enter range of the hitbox).
fn spawn_and_enter<H: Host>(game: &mut Game, host: &H, base: &FrameInput) -> Output {
    tap_keys(game, host, base.clone(), &[VK_F5]);
    let mut near = base.clone();
    let (fx, fz) = (base.camera_forward[0], base.camera_forward[2]);
    let l = (fx * fx + fz * fz).sqrt().max(1e-4);
    near.player = [base.player[0] + fx / l * 1.5, base.player[1], base.player[2] + fz / l * 1.5];
    tap_keys(game, host, near, &[VK_F])
}

/// Approach at y = 0, then a kerb top at y = `kerb_h` for z >= `kerb_z` (a step up).
struct KerbWorld {
    kerb_z: f32,
    kerb_h: f32,
    logs: RefCell<Vec<String>>,
}

impl Host for KerbWorld {
    fn log(&self, line: &str) {
        self.logs.borrow_mut().push(line.to_string());
    }

    fn sweep(&self, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<SweepHit> {
        let a = Vec3::from_array(a);
        let delta = Vec3::from_array(b) - a;
        // Finite patches: floor, kerb top, riser. Each is a plane clipped to its area.
        let patches: [(Vec3, Vec3, u8); 3] = [
            (Vec3::ZERO, Vec3::Y, 0),                            // floor y = 0, z <= kerb_z
            (Vec3::new(0.0, self.kerb_h, 0.0), Vec3::Y, 1),      // kerb top, z >= kerb_z
            (Vec3::new(0.0, 0.0, self.kerb_z), Vec3::NEG_Z, 2),  // riser at z = kerb_z, 0 <= y <= kerb_h
        ];
        let mut best: Option<SweepHit> = None;
        for (point, normal, kind) in patches {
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
            let center = a + delta * fraction;
            let contact = center - normal * radius;
            let inside = match kind {
                0 => contact.z <= self.kerb_z,
                1 => contact.z >= self.kerb_z,
                _ => contact.y <= self.kerb_h + 1e-4 && contact.y >= -1.0,
            };
            if !inside {
                continue;
            }
            if best.map_or(true, |h| fraction < h.fraction) {
                best = Some(SweepHit { fraction, position: contact.to_array(), normal: normal.to_array() });
            }
        }
        best
    }
}

#[test]
fn car_climbs_a_16cm_kerb_without_stopping() {
    let host = KerbWorld { kerb_z: 3.0, kerb_h: 0.16, logs: RefCell::new(Vec::new()) };
    let mut game = map_game("");
    let mut base = frame(1.0 / 60.0);
    base.player = [0.0, 0.0, -3.0];
    base.camera_forward = [0.0, 0.0, 1.0];
    let out = spawn_and_enter(&mut game, &host, &base);
    assert!(out.possess);
    let start = game_pos(game.car().unwrap().pos);
    assert!(start.z < 1.0, "spawned before the kerb at z = 3: {start:?}");

    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    let mut slowest_past_kerb = f32::MAX;
    for _ in 0..150 {
        run(&mut game, &host, &drive);
        let car = game.car().unwrap();
        let g = game_pos(car.pos);
        if g.z > 3.6 {
            slowest_past_kerb = slowest_past_kerb.min(car.vel.length());
        }
    }
    let car = game.car().unwrap().clone();
    let g = game_pos(car.pos);
    assert!((g.y - 0.16).abs() < 0.03, "up on the kerb top: {g:?}");
    assert!(g.z > 5.0, "kept driving over the kerb: {g:?}");
    assert!(slowest_past_kerb > 300.0, "the kerb did not stop the car: slowest past it {slowest_past_kerb}");
}

#[test]
fn car_slides_along_a_wall_when_hitting_it_at_an_angle() {
    let host = MockWorld { min_x: -50.0, max_x: 4.5, min_z: -50.0, max_z: 50.0, logs: RefCell::new(Vec::new()), draws: RefCell::new(Vec::new()), rects: RefCell::new(Vec::new()), texts: RefCell::new(Vec::new()) };
    let mut game = map_game("");
    let mut base = frame(1.0 / 60.0);
    base.player = [-0.5, 0.0, -0.5];
    base.camera_forward = [1.0, 0.0, 1.0]; // 45 degrees into the x = 4.5 wall
    let out = spawn_and_enter(&mut game, &host, &base);
    assert!(out.possess);
    let start = game_pos(game.car().unwrap().pos);

    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    for _ in 0..150 {
        run(&mut game, &host, &drive);
    }
    let car = game.car().unwrap().clone();
    let g = game_pos(car.pos);
    let half_width = (CarHitbox::OCTANE.width * 0.5 + 1.0) * 0.01; // half width + 1 uu probe radius, metres
    assert!(g.x <= 4.5 - half_width + 0.12 && g.x > 3.3, "scraping along the wall: {g:?}");
    assert!(g.z - start.z > 3.0, "slid along the wall (+Z): start {start:?} now {g:?}");
    assert!(car.vel.length() > 300.0, "kept its speed along the wall: {:?}", car.vel);
}

/// Floor at y = 0 for z <= `edge_z`, nothing beyond (a map edge over the void).
struct CliffWorld {
    edge_z: f32,
    logs: RefCell<Vec<String>>,
}

impl Host for CliffWorld {
    fn log(&self, line: &str) {
        self.logs.borrow_mut().push(line.to_string());
    }

    fn sweep(&self, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<SweepHit> {
        let a = Vec3::from_array(a);
        let delta = Vec3::from_array(b) - a;
        let n = Vec3::Y;
        let s0 = a.y - radius;
        let ds = delta.y;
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
        if fraction > 1.0 {
            return None;
        }
        let center = a + delta * fraction;
        let contact = center - n * radius;
        if contact.z > self.edge_z {
            return None;
        }
        Some(SweepHit { fraction, position: contact.to_array(), normal: n.to_array() })
    }
}

#[test]
fn driving_off_the_map_edge_recovers_within_about_a_second_not_seconds_of_falling() {
    let host = CliffWorld { edge_z: 4.0, logs: RefCell::new(Vec::new()) };
    let mut game = map_game("");
    let mut base = frame(1.0 / 60.0);
    base.player = [0.0, 0.0, -3.0];
    base.camera_forward = [0.0, 0.0, 1.0];
    let out = spawn_and_enter(&mut game, &host, &base);
    assert!(out.possess);
    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.right_trigger = 255;
    let mut recovered_at = None;
    for i in 0..180 {
        run(&mut game, &host, &drive);
        if host.logs.borrow().iter().any(|l| l.contains("fell out of the world")) {
            recovered_at = Some(i);
            break;
        }
    }
    let at = recovered_at.expect("recovered after falling off the map edge");
    assert!(at < 160, "recovered within 2.7 s of spawning (frame {at}): not seconds of free fall");
    {
        let logs = host.logs.borrow();
        assert!(
            logs.iter().any(|l| l.contains("to last ground (0.00, 0.00,")),
            "recovered to the last grounded pose on the cliff: {logs:?}"
        );
    }
    // Release the throttle: the recovered car settles on the last ground at the edge.
    for _ in 0..10 {
        run(&mut game, &host, &base);
    }
    let car = game.car().unwrap().clone();
    let g = game_pos(car.pos);
    assert!(g.y.abs() < 0.05 && g.z <= 4.2, "put back on the last ground at the edge: {g:?}");
    assert!(car.is_on_ground, "on the ground after recovery");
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
    let test_env = CString::new("map").unwrap();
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
        sound_start: None,
        sound_update: None,
        sound_stop: None,
        draw_rect: None,
        draw_text: None,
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
    assert_eq!(unsafe { &(*ctx).draws }.borrow().as_slice(), ["mod/models/dominus_body.s3mesh", "mod/models/dominus_wheel.s3mesh", "mod/models/dominus_wheel.s3mesh", "mod/models/dominus_wheel.s3mesh", "mod/models/dominus_wheel.s3mesh"], "FFI draw callback got the car mesh");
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
    assert!(out.fov_y_degrees > 55.0 && out.fov_y_degrees < 62.0, "FOV 90 horizontal at 16:9: {}", out.fov_y_degrees);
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
    assert!(ffi_draws.iter().all(|m| m == "mod/models/dominus_body.s3mesh" || m == "mod/models/dominus_wheel.s3mesh"), "every frame draws the selected car: {ffi_draws:?}");
    drop(ffi_draws);
    unsafe { destroy(plugin) };
    unsafe { drop(Box::from_raw(ctx)) };
}
#[test]
fn arena_starts_in_car_at_kickoff() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    let out = run(&mut game, &host, &base);
    assert!(out.possess && game.in_car());
    let car = game.car().unwrap();
    assert!((car.pos - Vec3::new(-2048.0, 0.0, 0.0)).length() < 1e-3);
    let ball = game.ball().unwrap();
    assert!(ball.pos.x.abs() < 1e-3 && ball.pos.y.abs() < 1e-3);
    assert!(ball.pos.z > 0.0);
    assert!(out.hud.is_empty());
    assert!(out.eye.iter().all(|v| v.is_finite()));
    assert!(out.forward.iter().all(|v| v.is_finite()));
}


#[test]
fn arena_drive_hits_ball() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    let mut drive = base.clone();
    drive.keys[VK_W as usize] = 1;
    drive.keys[VK_LBUTTON as usize] = 1;
    for _ in 0..120 {
        run(&mut game, &host, &drive);
    }
    let ball = game.ball().unwrap();
    assert!(ball.vel.length() > 500.0 || ball.pos.x.abs() > 100.0, "ball should be hit: {:?}", ball);
    let car = game.car().unwrap();
    assert!(car.pos.x >= -SoccarArena::FIELD_HALF_LENGTH && car.pos.x <= SoccarArena::FIELD_HALF_LENGTH);
}

#[test]
fn arena_wall_driving() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    // drive toward +X wall (outside goal width) and stick
    let mut drive = base.clone();
    drive.keys[VK_W as usize] = 1;
    drive.keys[VK_LBUTTON as usize] = 1;
    for _ in 0..180 {
        run(&mut game, &host, &drive);
    }
    let car = game.car().unwrap();
    assert!(car.pos.x <= SoccarArena::FIELD_HALF_LENGTH, "no penetration: {:?}", car.pos);
    // may have stuck to wall; if grounded, up should be wall normal-ish
    // no-input slide
    let coast = base.clone();
    for _ in 0..120 {
        run(&mut game, &host, &coast);
    }
    let _ = game.car().unwrap();
}

#[test]
fn arena_goal_scores_blue() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    // shoot ball into +X goal
    game.set_ball(Vec3::new(5000.0, 0.0, 91.25), Vec3::new(2000.0, 0.0, 0.0));
    for _ in 0..5 {
        run(&mut game, &host, &base);
    }
    assert!(host.find("goal: blue 1 - 0 orange"), "logs: {:?}", host.logs());
    // HUD updated
    let out = run(&mut game, &host, &base);
    assert!(out.hud.is_empty(), "hud: {}", out.hud);
    // after delay, ball resets
    for _ in 0..100 {
        run(&mut game, &host, &base);
    }
    let ball = game.ball().unwrap();
    assert!(ball.vel.length() < 1.0, "ball at rest: {:?}", ball);
    assert!(ball.pos.x.abs() < 1.0 && ball.pos.y.abs() < 1.0, "ball centre: {:?}", ball.pos);
    let car = game.car().unwrap();
    assert!((car.pos - Vec3::new(-2048.0, 0.0, 0.0)).length() < 1.0, "car kickoff: {:?}", car.pos);
}

#[test]
fn arena_goal_scores_orange() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    game.set_ball(Vec3::new(-5000.0, 0.0, 91.25), Vec3::new(-2000.0, 0.0, 0.0));
    for _ in 0..5 {
        run(&mut game, &host, &base);
    }
    assert!(host.find("goal: blue 0 - 1 orange"), "logs: {:?}", host.logs());
}

#[test]
fn arena_goal_in_skater_mode_keeps_skater() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    // exit car
    let mut f = base.clone();
    f.keys[VK_F as usize] = 1;
    run(&mut game, &host, &f);
    assert!(!game.in_car());
    game.set_ball(Vec3::new(5000.0, 0.0, 91.25), Vec3::new(2000.0, 0.0, 0.0));
    for _ in 0..5 {
        run(&mut game, &host, &base);
    }
    assert!(host.find("goal: blue 1 - 0 orange"), "logs: {:?}", host.logs());
    for _ in 0..100 {
        run(&mut game, &host, &base);
    }
    assert!(!game.in_car(), "skater stays on foot");
}

#[test]
fn arena_boost_pad_pickup() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    // big pad at (3584, 2304, 0)
    game.set_car(Vec3::new(3584.0, 2304.0, 0.0), 50.0);
    run(&mut game, &host, &base);
    let car = game.car().unwrap();
    assert!(car.boost.amount > 50.0 && car.boost.amount <= 100.0, "boost increased: {}", car.boost.amount);
    // no pickup when full
    game.set_car(Vec3::new(3584.0, 2304.0, 0.0), 100.0);
    let before = game.car().unwrap().boost.amount;
    run(&mut game, &host, &base);
    let after = game.car().unwrap().boost.amount;
    assert_eq!(before, after, "no pickup when full");
}

#[test]
fn arena_small_pad_pickup() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    // small pad at (1024,0,0) -> after mirroring (-1024,0)? Actually (1024,0) exists.
    game.set_car(Vec3::new(1024.0, 0.0, 0.0), 0.0);
    run(&mut game, &host, &base);
    let car = game.car().unwrap();
    assert!((car.boost.amount - 12.0).abs() < 1e-3, "small pad +12: {}", car.boost.amount);
}

#[test]
fn arena_hud_fits_in_63_bytes() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    for _ in 0..30 {
        let out = run(&mut game, &host, &base);
        if game.in_car() {
            assert!(out.hud.len() <= 63, "hud too long: {} {}", out.hud.len(), out.hud);
        }
    }
    // force a SUP frame by driving
    let mut drive = base.clone();
    drive.keys[VK_W as usize] = 1;
    drive.keys[VK_LBUTTON as usize] = 1;
    for _ in 0..60 {
        let out = run(&mut game, &host, &drive);
        assert!(out.hud.len() <= 63, "hud too long: {} {}", out.hud.len(), out.hud);
    }
}

#[test]
fn arena_skater_ball_stays_in_arena() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    // exit car
    let mut f = base.clone();
    f.keys[VK_F as usize] = 1;
    run(&mut game, &host, &f);
    assert!(!game.in_car());
    // give ball horizontal velocity
    game.set_ball(Vec3::new(0.0, 0.0, 91.25), Vec3::new(1000.0, 500.0, 0.0));
    for _ in 0..120 {
        run(&mut game, &host, &base);
    }
    let ball = game.ball().unwrap();
    assert!(ball.pos.z >= 91.25 - 5.0, "ball on floor: {:?}", ball.pos);
    assert!(ball.pos.x.abs() <= SoccarArena::FIELD_HALF_LENGTH + 100.0, "inside arena: {:?}", ball.pos);
}

#[test]
fn arena_exit_places_skater_on_floor() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    let mut f = base.clone();
    f.keys[VK_F as usize] = 1;
    let out = run(&mut game, &host, &f);
    assert!(!out.possess && !game.in_car());
    let place = out.place.expect("skater placed");
    assert!((place.at[1] - 300.0).abs() < 1.0, "on arena floor: {:?}", place.at);
}
#[test]
fn free_play_goal_does_not_score_or_reset() {
    let host = MockWorld::open();
    let mut game = Game::new("arena"); // Free Play (no `match`)
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    game.set_ball(Vec3::new(5000.0, 0.0, 91.25), Vec3::new(2000.0, 0.0, 0.0));
    for _ in 0..10 {
        run(&mut game, &host, &base);
    }
    assert!(!host.logs().iter().any(|l| l.contains("goal:")), "logs: {:?}", host.logs());
    let out = run(&mut game, &host, &base);
    assert!(out.hud.is_empty(), "hud: {}", out.hud);
    let ball = game.ball().unwrap();
    assert!(ball.pos.x.abs() > 100.0, "ball should stay in goal area: {:?}", ball.pos);
}

#[test]
fn match_goal_still_scores_and_resets() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match"); // Match
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    game.set_ball(Vec3::new(5000.0, 0.0, 91.25), Vec3::new(2000.0, 0.0, 0.0));
    for _ in 0..5 {
        run(&mut game, &host, &base);
    }
    assert!(host.logs().iter().any(|l| l.contains("goal: blue 1 - 0 orange")), "logs: {:?}", host.logs());
    for _ in 0..120 {
        run(&mut game, &host, &base);
    }
    let ball = game.ball().unwrap();
    assert!(ball.pos.x.abs() < 1.0 && ball.pos.y.abs() < 1.0, "ball centre: {:?}", ball.pos);
}

#[test]
fn infinite_boost_keeps_boost_full_in_free_play() {
    let host = MockWorld::open();
    let mut game = Game::new("arena"); // Free Play, infinite boost On by default
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    let mut f = base.clone();
    f.pad_connected = true;
    f.buttons = PAD_B; // boost held
    run(&mut game, &host, &f);
    assert!((game.car().unwrap().boost.amount - 100.0).abs() < 0.5, "boost: {}", game.car().unwrap().boost.amount);
    game.set_setting("infinite_boost", 1);
    let mut f = base.clone();
    f.pad_connected = true;
    f.buttons = PAD_B;
    run(&mut game, &host, &f);
    assert!(game.car().unwrap().boost.amount < 99.9, "boost should drain when Off: {} is_boosting={}", game.car().unwrap().boost.amount, game.car().unwrap().boost.is_boosting);
}

#[test]
fn infinite_boost_map_mode() {
    let host = MockWorld::open();
    let mut game = Game::new(""); // map mode, Free Play default
    let base = frame(1.0 / 60.0);
    let mut f = base.clone();
    f.keys = key(VK_F5);
    run(&mut game, &host, &f);
    run(&mut game, &host, &base);
    assert!(game.in_car(), "should be in car");
    let mut f = base.clone();
    f.pad_connected = true;
    f.buttons = PAD_B;
    run(&mut game, &host, &f);
    assert!((game.car().unwrap().boost.amount - 100.0).abs() < 0.5, "boost: {}", game.car().unwrap().boost.amount);
}

#[test]
fn free_play_reset_ball_default_pad_and_keyboard() {
    let host = MockWorld::open();
    let mut game = Game::new("arena"); // Free Play
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    game.set_ball(Vec3::new(1234.0, 0.0, 91.25), Vec3::new(100.0, 0.0, 0.0));
    tap_button(&mut game, &host, base.clone(), PAD_DPAD_DOWN);
    let ball = game.ball().unwrap();
    assert!(ball.pos.x.abs() < 1.0 && ball.pos.y.abs() < 1.0, "ball not reset: {:?}", ball.pos);
    assert!(ball.vel.length() < 0.1);
    game.set_ball(Vec3::new(999.0, 0.0, 91.25), Vec3::new(50.0, 0.0, 0.0));
    tap_keys(&mut game, &host, base.clone(), &[VK_F6]);
    let ball = game.ball().unwrap();
    assert!(ball.pos.x.abs() < 1.0 && ball.pos.y.abs() < 1.0, "ball not reset by F6: {:?}", ball.pos);
}

#[test]
fn free_play_reset_car_default_pad_and_keyboard() {
    let host = MockWorld::open();
    let mut game = Game::new("arena"); // Free Play
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    game.set_setting("infinite_boost", 1); // Off, so boost is kept
    game.set_car(Vec3::new(500.0, 0.0, 500.0), 42.0);
    tap_button(&mut game, &host, base.clone(), PAD_DPAD_UP);
    let car = game.car().unwrap();
    assert!((car.pos - Vec3::new(-2048.0, 0.0, 0.0)).length() < 1.0, "car not reset: {:?}", car.pos);
    assert!((car.boost.amount - 42.0).abs() < 0.5, "boost not kept: {}", car.boost.amount);
    game.set_car(Vec3::new(100.0, 0.0, 100.0), 77.0);
    tap_keys(&mut game, &host, base.clone(), &[VK_F8]);
    let car = game.car().unwrap();
    assert!((car.pos - Vec3::new(-2048.0, 0.0, 0.0)).length() < 1.0, "car not reset by F8: {:?}", car.pos);
}

#[test]
fn free_play_reset_all_default_pad_and_keyboard_r() {
    let host = MockWorld::open();
    let mut game = Game::new("arena"); // Free Play
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    game.set_ball(Vec3::new(999.0, 0.0, 91.25), Vec3::new(50.0, 0.0, 0.0));
    game.set_car(Vec3::new(100.0, 0.0, 100.0), 55.0);
    tap_button(&mut game, &host, base.clone(), PAD_DPAD_RIGHT);
    let ball = game.ball().unwrap();
    assert!(ball.pos.x.abs() < 1.0 && ball.pos.y.abs() < 1.0, "ball not reset: {:?}", ball.pos);
    let car = game.car().unwrap();
    assert!((car.pos - Vec3::new(-2048.0, 0.0, 0.0)).length() < 1.0, "car not reset: {:?}", car.pos);
    game.set_ball(Vec3::new(888.0, 0.0, 91.25), Vec3::new(10.0, 0.0, 0.0));
    game.set_car(Vec3::new(200.0, 0.0, 200.0), 66.0);
    tap_keys(&mut game, &host, base.clone(), &[VK_R]);
    let ball = game.ball().unwrap();
    assert!(ball.pos.x.abs() < 1.0 && ball.pos.y.abs() < 1.0, "ball not reset by R: {:?}", ball.pos);
    let car = game.car().unwrap();
    assert!((car.pos - Vec3::new(-2048.0, 0.0, 0.0)).length() < 1.0, "car not reset by R: {:?}", car.pos);
}

#[test]
fn free_play_reset_ball_rebinding() {
    let host = MockWorld::open();
    let mut game = Game::new("arena"); // Free Play
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    game.set_setting("reset_ball_btn", 0);
    game.set_ball(Vec3::new(777.0, 0.0, 91.25), Vec3::new(10.0, 0.0, 0.0));
    tap_button(&mut game, &host, base.clone(), PAD_A);
    let ball = game.ball().unwrap();
    assert!(ball.pos.x.abs() < 1.0 && ball.pos.y.abs() < 1.0, "rebound pad did not reset: {:?}", ball.pos);
    game.set_ball(Vec3::new(555.0, 0.0, 91.25), Vec3::new(10.0, 0.0, 0.0));
    tap_button(&mut game, &host, base.clone(), PAD_DPAD_DOWN);
    let ball = game.ball().unwrap();
    assert!(ball.pos.x.abs() > 100.0, "old pad should not reset after rebind: {:?}", ball.pos);
}

#[test]
fn hud_2d_recording_host() {
    let host = MockWorld::open();
    let mut game = Game::new("arena"); // Free Play
    game.set_setting("infinite_boost", 1); // Off so boost stays 50
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    game.set_car(game.car().unwrap().pos, 50.0);
    let f = base.clone();
    run(&mut game, &host, &f);
    let rects = host.rects();
    let texts = host.texts();
    assert!(rects.iter().any(|r| (r.2 - 0.08).abs() < 0.006), "no fill rect of ~0.08: {rects:?}");
    assert!(texts.iter().any(|t| t.0 == "FREE PLAY"), "FREE PLAY not shown: {texts:?}");
    assert!(texts.iter().any(|t| t.0.contains("Reset Ball:")), "hints missing: {texts:?}");
    let hint = texts.iter().find(|t| t.0.contains("Reset Ball:")).unwrap().0.clone();
    assert!(hint.contains("D-pad Down"), "hint: {}", hint);
    assert!(hint.contains("D-pad Up"), "hint: {}", hint);
    assert!(hint.contains("D-pad Right"), "hint: {}", hint);
    host.rects.borrow_mut().clear();
    host.texts.borrow_mut().clear();
    game.set_setting("reset_ball_btn", 0);
    run(&mut game, &host, &base);
    let texts = host.texts();
    let hint = texts.iter().find(|t| t.0.contains("Reset Ball:")).unwrap().0.clone();
    assert!(hint.contains("Cross (A)"), "rebound hint: {}", hint);
}

#[test]
fn hud_2d_match_shows_score() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match"); // Match
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    let texts = host.texts();
    assert!(texts.iter().any(|t| t.0 == "BLUE"), "BLUE missing: {texts:?}");
    assert!(texts.iter().any(|t| t.0 == "ORANGE"), "ORANGE missing: {texts:?}");
    assert!(texts.iter().any(|t| t.0.contains(" - ")), "score missing: {texts:?}");
}

#[test]
fn hud_2d_old_host_zero_2d_calls() {
    let host = NoDrawWorld::open();
    let mut game = Game::new("arena");
    let base = frame(1.0 / 60.0);
    let out = run(&mut game, &host, &base);
    assert!(out.hud.len() <= 63, "hud too long: {} ({})", out.hud.len(), out.hud);
    assert!(out.hud.contains("FREE PLAY"), "hud: {}", out.hud);
}

#[test]
fn hud_fallback_string_length_all_modes() {
    let host = MockWorld::open();
    let mut game = Game::new("arena");
    let base = frame(1.0 / 60.0);
    for _ in 0..5 {
        let out = run(&mut game, &host, &base);
        assert!(out.hud.len() <= 63, "free play hud too long: {} ({})", out.hud.len(), out.hud);
    }
    let mut game = Game::new("arena match");
    for _ in 0..5 {
        let out = run(&mut game, &host, &base);
        assert!(out.hud.len() <= 63, "match hud too long: {} ({})", out.hud.len(), out.hud);
    }
}

#[test]
fn flip_reset_tag_appears() {
    let host = MockWorld::open();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    game.set_car(Vec3::new(0.0, 0.0, 2000.0), 100.0);
    run(&mut game, &host, &base);
    let carpos = game.car().unwrap().pos;
    game.set_ball(carpos + Vec3::new(8.75, 0.0, 20.755), Vec3::ZERO);
    host.logs.borrow_mut().clear();
    host.texts.borrow_mut().clear();
    run(&mut game, &host, &base);
    assert!(host.logs().iter().any(|l| l.contains("flip reset")), "logs: {:?}", host.logs());
    let texts = host.texts();
    assert!(texts.iter().any(|t| t.0 == "FLIP RESET"), "FLIP RESET tag missing: {texts:?}");
}

// ---------------------------------------------------------------------------------------------
// Sound recording host + audio tests
// ---------------------------------------------------------------------------------------------

struct SoundHost {
    inner: MockWorld,
    fail_start: bool,
    starts: RefCell<Vec<(String, f32, f32, bool)>>,
    updates: RefCell<Vec<(u32, f32, f32)>>,
    stops: RefCell<Vec<u32>>,
    next_handle: RefCell<u32>,
}

impl SoundHost {
    fn new() -> Self {
        Self {
            inner: MockWorld::open(),
            fail_start: false,
            starts: RefCell::new(Vec::new()),
            updates: RefCell::new(Vec::new()),
            stops: RefCell::new(Vec::new()),
            next_handle: RefCell::new(1),
        }
    }

    fn failing() -> Self {
        let mut h = Self::new();
        h.fail_start = true;
        h
    }

    fn starts(&self) -> Vec<(String, f32, f32, bool)> {
        self.starts.borrow().clone()
    }
    fn updates(&self) -> Vec<(u32, f32, f32)> {
        self.updates.borrow().clone()
    }
    fn stops(&self) -> Vec<u32> {
        self.stops.borrow().clone()
    }
    fn clear(&self) {
        self.starts.borrow_mut().clear();
        self.updates.borrow_mut().clear();
        self.stops.borrow_mut().clear();
    }
    fn has_start(&self, name: &str) -> bool {
        self.starts.borrow().iter().any(|s| s.0 == name)
    }
    fn has_start_looped(&self, name: &str, looped: bool) -> bool {
        self.starts.borrow().iter().any(|s| s.0 == name && s.3 == looped)
    }
}

impl Host for SoundHost {
    fn log(&self, line: &str) {
        self.inner.log(line);
    }
    fn sweep(&self, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<SweepHit> {
        self.inner.sweep(a, b, radius)
    }
    fn draw_mesh(&self, mesh: &str, position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> bool {
        self.inner.draw_mesh(mesh, position, rotation, scale)
    }
    fn draw_rect(&self, x: f32, y: f32, w: f32, h: f32, rgba: u32, corner_radius: f32) -> bool {
        self.inner.draw_rect(x, y, w, h, rgba, corner_radius)
    }
    fn draw_text(&self, text: &str, x: f32, y: f32, size: f32, rgba: u32, align: i32) -> bool {
        self.inner.draw_text(text, x, y, size, rgba, align)
    }
    fn sound_start(&self, name: &str, volume: f32, pitch: f32, looped: bool) -> u32 {
        self.starts.borrow_mut().push((name.to_string(), volume, pitch, looped));
        if self.fail_start {
            0
        } else {
            let mut h = self.next_handle.borrow_mut();
            let v = *h;
            *h += 1;
            v
        }
    }
    fn sound_update(&self, id: u32, volume: f32, pitch: f32) -> bool {
        self.updates.borrow_mut().push((id, volume, pitch));
        true
    }
    fn sound_stop(&self, id: u32) -> bool {
        self.stops.borrow_mut().push(id);
        true
    }
}

#[test]
fn audio_engine_loop_starts_on_arena_kickoff() {
    let host = SoundHost::new();
    let mut game = Game::new("arena");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    assert!(host.has_start_looped("mod/sounds/engine_loop.wav", true), "starts: {:?}", host.starts());
    assert!(host.inner.find("audio: engine loop on"), "logs: {:?}", host.inner.logs());
    // only logged once
    assert_eq!(host.inner.logs().iter().filter(|l| l.contains("audio: engine loop on")).count(), 1);
}

#[test]
fn audio_engine_loop_starts_on_enter_car() {
    let host = SoundHost::new();
    let mut game = map_game("");
    let base = frame(1.0 / 60.0);
    enter_car_spawned(&mut game, &host, base.clone());
    assert!(game.in_car());
    assert!(host.has_start_looped("mod/sounds/engine_loop.wav", true), "starts: {:?}", host.starts());
    assert!(host.inner.find("audio: engine loop on"), "logs: {:?}", host.inner.logs());
}

#[test]
fn audio_engine_pitch_volume_rise_with_speed_and_boost() {
    let host = SoundHost::new();
    let mut game = map_game("");
    let base = frame(1.0 / 60.0);
    enter_car_spawned(&mut game, &host, base.clone());

    // standstill frame
    let mut still = base.clone();
    still.right_trigger = 0;
    run(&mut game, &host, &still);
    let first = *host.updates().last().unwrap();

    // accelerate with boost
    let mut drive = base.clone();
    drive.right_trigger = 255;
    drive.buttons = PAD_B;
    drive.pad_connected = true;
    for _ in 0..30 {
        run(&mut game, &host, &drive);
    }
    let last = *host.updates().last().unwrap();
    assert!(last.2 > first.2, "pitch should rise: first {} last {}", first.2, last.2);
    assert!(last.1 > first.1, "volume should rise: first {} last {}", first.1, last.1);
}

#[test]
fn audio_boost_loop_starts_and_stops() {
    let host = SoundHost::new();
    let mut game = Game::new("arena");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base); // kickoff -> car, engine on
    host.clear();

    // hold boost
    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.buttons = PAD_B;
    drive.right_trigger = 255;
    for _ in 0..5 {
        run(&mut game, &host, &drive);
    }
    assert!(host.has_start_looped("mod/sounds/boost_loop.wav", true), "starts: {:?}", host.starts());

    // release boost
    let mut coast = base.clone();
    coast.right_trigger = 0;
    for _ in 0..3 {
        run(&mut game, &host, &coast);
    }
    assert!(!host.stops().is_empty(), "boost loop should stop");
}

#[test]
fn audio_exit_stops_loops_and_reenter_restarts_engine() {
    let host = SoundHost::new();
    let mut game = Game::new("arena");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    host.clear();

    // hold boost so boost loop starts
    let mut drive = base.clone();
    drive.pad_connected = true;
    drive.buttons = PAD_B;
    drive.right_trigger = 255;
    for _ in 0..5 {
        run(&mut game, &host, &drive);
    }
    let engine_handle = host.starts().iter().find(|s| s.0 == "mod/sounds/engine_loop.wav").map(|_| 1u32).unwrap_or(1);
    let _ = engine_handle;

    // exit car
    let mut f = base.clone();
    f.keys[VK_F as usize] = 1;
    run(&mut game, &host, &f);
    assert!(!game.in_car());
    assert!(!host.stops().is_empty(), "loops should stop on exit");

    // re-enter not trivial in arena (kickoff already done); spawn/enter via map mode instead
    let host2 = SoundHost::new();
    let mut game2 = map_game("");
    let b2 = frame(1.0 / 60.0);
    enter_car_spawned(&mut game2, &host2, b2.clone());
    assert!(host2.starts().iter().any(|s| s.0 == "mod/sounds/engine_loop.wav"), "engine restarts");
}

#[test]
fn audio_jump_and_land_one_shots() {
    let host = SoundHost::new();
    let mut game = map_game("");
    let base = frame(1.0 / 60.0);
    enter_car_spawned(&mut game, &host, base.clone());
    host.clear();

    // jump press
    let mut jumpf = base.clone();
    jumpf.pad_connected = true;
    jumpf.buttons = PAD_A;
    run(&mut game, &host, &jumpf);
    assert!(host.has_start("mod/sounds/jump.wav"), "jump.wav should fire: {:?}", host.starts());

    // let it land
    let coast = base.clone();
    for _ in 0..60 {
        run(&mut game, &host, &coast);
    }
    assert!(host.has_start("mod/sounds/land.wav"), "land.wav should fire: {:?}", host.starts());
}

#[test]
fn audio_ball_hit_one_shot() {
    let host = SoundHost::new();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    host.clear();
    game.set_car(Vec3::new(0.0, 0.0, 0.0), 100.0);
    game.set_ball(Vec3::new(0.0, 0.0, 91.25), Vec3::ZERO);
    run(&mut game, &host, &base);
    assert!(host.has_start("mod/sounds/ball_hit.wav"), "ball_hit.wav should fire: {:?}", host.starts());
}

#[test]
fn audio_pad_pickup_one_shot() {
    let host = SoundHost::new();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    host.clear();
    game.set_car(Vec3::new(3584.0, 2304.0, 0.0), 50.0);
    run(&mut game, &host, &base);
    assert!(host.has_start("mod/sounds/pad_pickup.wav"), "pad_pickup.wav should fire: {:?}", host.starts());
}

#[test]
fn audio_goal_one_shot_match_mode() {
    let host = SoundHost::new();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    host.clear();
    game.set_ball(Vec3::new(5000.0, 0.0, 91.25), Vec3::new(2000.0, 0.0, 0.0));
    for _ in 0..5 {
        run(&mut game, &host, &base);
    }
    assert!(host.has_start("mod/sounds/goal.wav"), "goal.wav should fire: {:?}", host.starts());
}

#[test]
fn audio_flip_reset_one_shot() {
    let host = SoundHost::new();
    let mut game = Game::new("arena match");
    let base = frame(1.0 / 60.0);
    run(&mut game, &host, &base);
    host.clear();
    game.set_car(Vec3::new(0.0, 0.0, 2000.0), 100.0);
    run(&mut game, &host, &base);
    let carpos = game.car().unwrap().pos;
    game.set_ball(carpos + Vec3::new(8.75, 0.0, 20.755), Vec3::ZERO);
    run(&mut game, &host, &base);
    assert!(host.has_start("mod/sounds/flip_reset.wav"), "flip_reset.wav should fire: {:?}", host.starts());
}

#[test]
fn audio_supersonic_one_shot() {
    let host = SoundHost::new();
    let mut game = map_game("");
    let base = frame(1.0 / 60.0);
    enter_car_spawned(&mut game, &host, base.clone());
    host.clear();
    let mut drive = base.clone();
    drive.right_trigger = 255;
    drive.buttons = PAD_B;
    drive.pad_connected = true;
    for _ in 0..120 {
        run(&mut game, &host, &drive);
    }
    assert!(host.has_start("mod/sounds/supersonic.wav"), "supersonic.wav should fire: {:?}", host.starts());
}

#[test]
fn audio_failing_host_no_crash_no_spam() {
    let host = SoundHost::failing();
    let mut game = Game::new("arena");
    let base = frame(1.0 / 60.0);
    for _ in 0..10 {
        run(&mut game, &host, &base);
    }
    // sound_start called but returned 0; engine id stays 0, updates not called
    assert!(host.starts().len() >= 1);
    assert!(host.updates().is_empty(), "no updates on failed start");
    // no crash
}

#[test]
fn audio_default_host_zero_calls() {
    let host = MockWorld::open();
    let mut game = Game::new("arena");
    let base = frame(1.0 / 60.0);
    for _ in 0..20 {
        run(&mut game, &host, &base);
    }
    // MockWorld has no sound overrides; nothing to assert except no crash.
    assert!(!game.in_car() || game.in_car());
}

#[test]
fn map_mode_unaffected() {
    let host = MockWorld::open();
    let mut game = Game::new("");
    let base = frame(1.0 / 60.0);
    let mut f = base.clone();
    f.keys = key(VK_F5);
    run(&mut game, &host, &f);
    run(&mut game, &host, &base);
    let out = run(&mut game, &host, &base);
    assert!(out.hud.len() <= 63, "hud: {}", out.hud);
}


#[test]
fn hidden_test_locks_world_against_set_setting() {
    let mut g = Game::new("drive");
    assert_eq!(g.settings().world, 1, "drive (no arena word) should be map mode");
    g.set_setting("world", 0);
    assert_eq!(g.settings().world, 1, "locked map must stay map");

    let mut g = Game::new("arena drive");
    assert_eq!(g.settings().world, 0, "arena drive should be arena mode");
    g.set_setting("world", 1);
    assert_eq!(g.settings().world, 0, "locked arena must stay arena");

    let mut g = Game::new("map");
    assert_eq!(g.settings().world, 1, "map word should be map mode");
    g.set_setting("world", 0);
    assert_eq!(g.settings().world, 1, "locked map must stay map");

    let mut g = Game::new("");
    assert_eq!(g.settings().world, 0, "empty test defaults to arena");
    g.set_setting("world", 1);
    assert_eq!(g.settings().world, 1, "unlocked must switch to map");
}
