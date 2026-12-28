//! The Rocket League plugin's game logic: pure Rust, testable with a fake [`Host`].
//!
//! Two modes:
//! * **Skater** (default): the plugin does not possess the player; Skate 3 runs normally. The
//!   plugin only listens for spawn / enter keys, keeps the spawned car and ball in memory and
//!   keeps a moving ball live on the map.
//! * **Car**: the plugin possesses the player (`Output::possess`), hides the skater through the
//!   host, drives the core's car + ball at 120 Hz against the map's collision and supplies a
//!   chase camera and HUD. Leaving puts the skater on foot next to the car.

use glam::{Quat, Vec3};
use rl_mechanics::consts::*;
use rl_mechanics::{
    SoccarArena,
    collide_car_ball, step_ball_with, step_car_with, try_stick_to_wall, BallHitTracker, BallState, BoostPadKind, BoostState,
    CarControls, CarHitbox, CarState, CollisionWorld, MechanicsConfig, Units,
};

use crate::host::{ground_below, Host, WorldAdapter};

/// How close (uu) the skater must be to the car's hitbox to enter it: 2.5 m.
pub const ENTER_RANGE_UU: f32 = 250.0;
/// Arena origin in game metres (+Y up): the arena sits high above the Skate 3 map.
pub const ARENA_ORIGIN_M: [f32; 3] = [0.0, 300.0, 0.0];
/// Spawn distance: car ahead of the skater, metres.
const SPAWN_CAR_AHEAD_M: f32 = 3.6;
/// Spawn distance: ball ahead of the skater / car, metres.
const SPAWN_BALL_AHEAD_M: f32 = 2.6;
/// Pack-relative paths of the static meshes handed to the host's draw hook (see tools/blender_export_s3mesh.py).
const MODEL_BALL: &str = "mod/models/ball.s3mesh";
const MODEL_ARENA: &str = "mod/models/arena.s3mesh";
const MODEL_BOOSTPAD_BIG: &str = "mod/models/boostpad_big.s3mesh";
const MODEL_BOOSTPAD_SMALL: &str = "mod/models/boostpad_small.s3mesh";
const MODEL_BOOSTFLAME: &str = "mod/models/boostflame.s3mesh";
const MODEL_OCTANE_BODY: &str = "mod/models/octane_body.s3mesh";
const MODEL_OCTANE_WHEEL: &str = "mod/models/octane_wheel.s3mesh";
const MODEL_DOMINUS_BODY: &str = "mod/models/dominus_body.s3mesh";
const MODEL_DOMINUS_WHEEL: &str = "mod/models/dominus_wheel.s3mesh";

// Pack-relative sound paths.
const SND_ENGINE: &str = "mod/sounds/engine_loop.wav";
const SND_BOOST: &str = "mod/sounds/boost_loop.wav";
const SND_JUMP: &str = "mod/sounds/jump.wav";
const SND_LAND: &str = "mod/sounds/land.wav";
const SND_BALL_HIT: &str = "mod/sounds/ball_hit.wav";
const SND_WALL_HIT: &str = "mod/sounds/wall_hit.wav";
const SND_PAD_PICKUP: &str = "mod/sounds/pad_pickup.wav";
const SND_GOAL: &str = "mod/sounds/goal.wav";
const SND_FLIP_RESET: &str = "mod/sounds/flip_reset.wav";
const SND_SUPERSONIC: &str = "mod/sounds/supersonic.wav";

const SFX_JUMP: usize = 0;
const SFX_LAND: usize = 1;
const SFX_BALL_HIT: usize = 2;
const SFX_WALL_HIT: usize = 3;
const SFX_PAD_PICKUP: usize = 4;
const SFX_GOAL: usize = 5;
const SFX_FLIP_RESET: usize = 6;
const SFX_SUPERSONIC: usize = 7;
const SFX_COUNT: usize = 8;

// Wheel hub positions in car-local engine metres (+X forward, +Y up, +Z right), from glb_split_car.py.
const OCTANE_WHEEL_HUBS_M: [[f32; 3]; 4] = [
    [-0.236626, 0.120706, 0.239207],
    [-0.236626, 0.120706, -0.241395],
    [0.489778, 0.107209, 0.221030],
    [0.489778, 0.107209, -0.221709],
];
const DOMINUS_WHEEL_HUBS_M: [[f32; 3]; 4] = [
    [-0.330231, 0.114730, 0.276108],
    [-0.330231, 0.114730, -0.275353],
    [0.401873, 0.110224, 0.269932],
    [0.401873, 0.110224, -0.266471],
];
/// Hidden skater follow distance (uu) and period (s), like First Person Bhop.
const FOLLOW_DISTANCE_UU: f32 = 2000.0;
const FOLLOW_INTERVAL_S: f64 = 1.5;
/// Maximum simulation ticks per rendered frame (hitches drop the excess).
const MAX_TICKS_PER_FRAME: u32 = 16;
/// Fall recovery: below the last ground by this much (uu, 120 m) or this long in the air below it.
const FALL_HARD_DROP_UU: f32 = 5000.0;
const FALL_AIR_LIMIT_S: f32 = 5.0;
const FALL_SOFT_DROP_UU: f32 = 1500.0;
/// Falling this far below the last ground counts as leaving the map when a long probe finds no
/// walkable surface anywhere below (the map has edges / the world floats over a void).
const FALL_VOID_DROP_UU: f32 = 500.0;
/// Airborne at least this long before the void probe runs (seconds).
const FALL_VOID_MIN_AIR_S: f32 = 0.6;
/// How far down the void probe looks for any walkable landing (uu, 500 m).
const FALL_VOID_PROBE_DOWN_UU: f32 = 50000.0;

// XInput button bits (`S3PluginFrame::buttons`).
pub const PAD_DPAD_UP: u16 = 0x0001;
pub const PAD_DPAD_DOWN: u16 = 0x0002;
pub const PAD_DPAD_LEFT: u16 = 0x0004;
pub const PAD_DPAD_RIGHT: u16 = 0x0008;
pub const PAD_START: u16 = 0x0010;
pub const PAD_BACK: u16 = 0x0020;
pub const PAD_LS: u16 = 0x0040;
pub const PAD_RS: u16 = 0x0080;
pub const PAD_LB: u16 = 0x0100;
pub const PAD_RB: u16 = 0x0200;
pub const PAD_A: u16 = 0x1000;
pub const PAD_B: u16 = 0x2000;
pub const PAD_X: u16 = 0x4000;
pub const PAD_Y: u16 = 0x8000;

// Virtual keys (`S3PluginFrame::keys`; the mouse buttons are VK_LBUTTON..VK_XBUTTON2).
pub const VK_LBUTTON: u8 = 0x01;
pub const VK_RBUTTON: u8 = 0x02;
pub const VK_RETURN: u8 = 0x0D;
pub const VK_SHIFT: u8 = 0x10;
pub const VK_CONTROL: u8 = 0x11;
pub const VK_SPACE: u8 = 0x20;
pub const VK_LEFT: u8 = 0x25;
pub const VK_UP: u8 = 0x26;
pub const VK_RIGHT: u8 = 0x27;
pub const VK_DOWN: u8 = 0x28;
pub const VK_A: u8 = 0x41;
pub const VK_B: u8 = 0x42;
pub const VK_C: u8 = 0x43;
pub const VK_D: u8 = 0x44;
pub const VK_E: u8 = 0x45;
pub const VK_F: u8 = 0x46;
pub const VK_Q: u8 = 0x51;
pub const VK_S: u8 = 0x53;
pub const VK_W: u8 = 0x57;
pub const VK_F5: u8 = 0x74;
pub const VK_F6: u8 = 0x75;
pub const VK_F7: u8 = 0x76;
pub const VK_F8: u8 = 0x77;
pub const VK_R: u8 = 0x52;

/// Normalize tiny values and negative zero so log coordinates never print `-0.00`.
#[inline]
fn nz(v: f32) -> f32 {
    if v.abs() < 0.005 {
        0.0
    } else {
        v
    }
}

/// Which car model is in use (settings row "car": Octane / Dominus).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CarChoice {
    Octane,
    Dominus,
}

impl CarChoice {
    pub const ALL: [CarChoice; 2] = [CarChoice::Octane, CarChoice::Dominus];

    pub fn from_index(i: usize) -> Self {
        match i {
            1 => CarChoice::Dominus,
            _ => CarChoice::Octane,
        }
    }

    pub fn index(self) -> usize {
        match self {
            CarChoice::Octane => 0,
            CarChoice::Dominus => 1,
        }
    }

    pub fn next(self) -> Self {
        match self {
            CarChoice::Octane => CarChoice::Dominus,
            CarChoice::Dominus => CarChoice::Octane,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            CarChoice::Octane => "Octane",
            CarChoice::Dominus => "Dominus",
        }
    }

    pub fn hitbox(self) -> CarHitbox {
        match self {
            CarChoice::Octane => CarHitbox::OCTANE,
            CarChoice::Dominus => CarHitbox::DOMINUS,
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Settings (rows on Game Settings > Mods > Rocket League Mechanics), Rocket League defaults.
// ---------------------------------------------------------------------------------------------

/// Pad buttons a car action can be bound to; the index is the option index in that row.
pub const PAD_BUTTON_MASKS: [u16; 12] = [
    PAD_A,
    PAD_B,
    PAD_X,
    PAD_Y,
    PAD_LB,
    PAD_RB,
    PAD_LS,
    PAD_RS,
    PAD_DPAD_UP,
    PAD_DPAD_DOWN,
    PAD_DPAD_LEFT,
    PAD_DPAD_RIGHT,
];
/// Exit-car choices on the pad (index 0 = Back / View).
pub const EXIT_BUTTON_MASKS: [u16; 4] = [PAD_BACK, PAD_LS, PAD_RS, PAD_DPAD_DOWN];
/// Rocket League Controller Deadzone: 0.00..0.75 in 0.05 steps (default 0.20).
pub const DEADZONE_VALUES: [f32; 16] = [
    0.00, 0.05, 0.10, 0.15, 0.20, 0.25, 0.30, 0.35, 0.40, 0.45, 0.50, 0.55, 0.60, 0.65, 0.70, 0.75,
];
/// Rocket League Dodge Deadzone: 0.10..1.00 in 0.05 steps (default 0.80).
pub const DODGE_DEADZONE_VALUES: [f32; 19] = [
    0.10, 0.15, 0.20, 0.25, 0.30, 0.35, 0.40, 0.45, 0.50, 0.55, 0.60, 0.65, 0.70, 0.75, 0.80, 0.85, 0.90, 0.95, 1.00,
];
/// Rocket League Steering / Aerial Sensitivity: 1.00..10.00 (default 1.00).
pub const SENSITIVITY_VALUES: [f32; 20] = [
    1.0, 1.1, 1.2, 1.3, 1.4, 1.5, 1.6, 1.7, 1.8, 1.9, 2.0, 2.5, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0,
];
/// Rocket League Camera FOV: 60..110 horizontal degrees (default 90).
pub const FOV_VALUES: [f32; 8] = [60.0, 70.0, 80.0, 90.0, 95.0, 100.0, 105.0, 110.0];
/// Rocket League Camera Distance: 100..400 uu (default 270).
pub const CAMERA_DISTANCE_VALUES: [f32; 8] = [100.0, 150.0, 200.0, 250.0, 270.0, 300.0, 350.0, 400.0];
/// Rocket League Camera Height: 40..200 uu (default 100).
pub const CAMERA_HEIGHT_VALUES: [f32; 9] = [40.0, 60.0, 80.0, 90.0, 100.0, 120.0, 140.0, 160.0, 200.0];
/// Rocket League Camera Angle: -15..0 degrees (default -3; negative tilts the view down).
pub const CAMERA_ANGLE_VALUES: [f32; 11] = [-15.0, -12.0, -10.0, -8.0, -6.0, -5.0, -4.0, -3.0, -2.0, -1.0, 0.0];
/// Rocket League Camera Stiffness: 0..1 (default 0.5).
pub const CAMERA_STIFFNESS_VALUES: [f32; 11] = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.9, 1.0];
/// Rocket League Camera Swivel Speed: 1..10 (default 2.5).
pub const CAMERA_SWIVEL_SPEED_VALUES: [f32; 14] = [1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0];
/// Keyboard layouts: Rocket League defaults, or the plugin's original Classic layout.
pub const KEYBOARD_LAYOUTS: [&str; 2] = ["Rocket League", "Classic (plugin)"];

/// Plugin settings (rows on Game Settings > Mods > Rocket League Mechanics), as indices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub car: usize,
    pub start_boost: usize,
    /// Pad keybinds (RL defaults: A jump, B boost, X powerslide, Y ball cam, air roll L/R unbound).
    pub jump_btn: usize,
    pub boost_btn: usize,
    pub powerslide_btn: usize,
    pub ball_cam_btn: usize,
    pub air_roll_l_btn: usize,
    pub air_roll_r_btn: usize,
    pub exit_btn: usize,
    /// 0 = Rocket League keyboard defaults, 1 = Classic (plugin).
    pub keyboard_layout: usize,
    pub deadzone: usize,
    pub dodge_deadzone: usize,
    pub steering_sensitivity: usize,
    pub aerial_sensitivity: usize,
    /// Ball cam when entering the car: 0 = On (RL default), 1 = Off.
    pub ball_cam: usize,
    pub camera_fov: usize,
    pub camera_distance: usize,
    pub camera_height: usize,
    pub camera_angle: usize,
    pub camera_stiffness: usize,
    pub camera_swivel_speed: usize,
    /// World: 0 = Rocket League arena, 1 = Skate 3 map.
    pub world: usize,
    /// Game mode: 0 = Free Play, 1 = Match.
    pub game_mode: usize,
    /// Infinite boost in Free Play: 0 = On, 1 = Off.
    pub infinite_boost: usize,
    /// Free Play reset ball pad button index.
    pub reset_ball_btn: usize,
    /// Free Play reset car pad button index.
    pub reset_car_btn: usize,
    /// Free Play reset all pad button index.
    pub reset_all_btn: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            car: 0,           // Octane
            start_boost: 0,   // 100
            jump_btn: 0,      // A
            boost_btn: 1,     // B
            powerslide_btn: 2, // X
            ball_cam_btn: 3,  // Y
            air_roll_l_btn: 0, // Unbound
            air_roll_r_btn: 0, // Unbound
            exit_btn: 0,      // Back
            keyboard_layout: 0, // Rocket League
            deadzone: 4,      // 0.20
            dodge_deadzone: 14, // 0.80
            steering_sensitivity: 0, // 1.00
            aerial_sensitivity: 0,   // 1.00
            ball_cam: 0,      // On
            camera_fov: 3,    // 90 (horizontal)
            camera_distance: 4, // 270
            camera_height: 4, // 100
            camera_angle: 7,  // -3
            camera_stiffness: 5, // 0.5
            camera_swivel_speed: 3, // 2.5
            world: 0, // Rocket League arena
            game_mode: 0, // Free Play
            infinite_boost: 0, // On
            reset_ball_btn: 9, // D-pad Down
            reset_car_btn: 8, // D-pad Up
            reset_all_btn: 11, // D-pad Right
        }
    }
}

fn value_at(values: &[f32], index: usize) -> f32 {
    values.get(index).copied().unwrap_or(values[0])
}

impl Settings {
    fn pad_mask(index: usize) -> u16 {
        PAD_BUTTON_MASKS.get(index).copied().unwrap_or(0)
    }

    /// Air roll rows have "Unbound" first, then the pad buttons.
    fn extra_pad_mask(index: usize) -> u16 {
        if index == 0 {
            0
        } else {
            Self::pad_mask(index - 1)
        }
    }

    pub fn jump_mask(&self) -> u16 {
        Self::pad_mask(self.jump_btn)
    }

    pub fn boost_mask(&self) -> u16 {
        Self::pad_mask(self.boost_btn)
    }

    pub fn powerslide_mask(&self) -> u16 {
        Self::pad_mask(self.powerslide_btn)
    }

    pub fn ball_cam_mask(&self) -> u16 {
        Self::pad_mask(self.ball_cam_btn)
    }

    pub fn air_roll_l_mask(&self) -> u16 {
        Self::extra_pad_mask(self.air_roll_l_btn)
    }

    pub fn air_roll_r_mask(&self) -> u16 {
        Self::extra_pad_mask(self.air_roll_r_btn)
    }

    pub fn exit_mask(&self) -> u16 {
        EXIT_BUTTON_MASKS.get(self.exit_btn).copied().unwrap_or(0)
    }

    pub fn rocket_league_keyboard(&self) -> bool {
        self.keyboard_layout == 0
    }

    pub fn deadzone_value(&self) -> f32 {
        value_at(&DEADZONE_VALUES, self.deadzone)
    }

    pub fn dodge_deadzone_value(&self) -> f32 {
        value_at(&DODGE_DEADZONE_VALUES, self.dodge_deadzone)
    }

    pub fn steering_sensitivity_value(&self) -> f32 {
        value_at(&SENSITIVITY_VALUES, self.steering_sensitivity)
    }

    pub fn aerial_sensitivity_value(&self) -> f32 {
        value_at(&SENSITIVITY_VALUES, self.aerial_sensitivity)
    }

    pub fn ball_cam_on(&self) -> bool {
        self.ball_cam == 0
    }

    pub fn camera_fov_value(&self) -> f32 {
        value_at(&FOV_VALUES, self.camera_fov)
    }

    pub fn camera_distance_value(&self) -> f32 {
        value_at(&CAMERA_DISTANCE_VALUES, self.camera_distance)
    }

    pub fn camera_height_value(&self) -> f32 {
        value_at(&CAMERA_HEIGHT_VALUES, self.camera_height)
    }

    pub fn camera_angle_value(&self) -> f32 {
        value_at(&CAMERA_ANGLE_VALUES, self.camera_angle)
    }

    pub fn camera_stiffness_value(&self) -> f32 {
        value_at(&CAMERA_STIFFNESS_VALUES, self.camera_stiffness)
    }

    pub fn camera_swivel_speed_value(&self) -> f32 {
        value_at(&CAMERA_SWIVEL_SPEED_VALUES, self.camera_swivel_speed)
    }

    pub fn game_mode_free_play(&self) -> bool {
        self.game_mode == 0
    }

    pub fn infinite_boost_on(&self) -> bool {
        self.infinite_boost == 0
    }

    pub fn reset_ball_mask(&self) -> u16 {
        Self::pad_mask(self.reset_ball_btn)
    }

    pub fn reset_car_mask(&self) -> u16 {
        Self::pad_mask(self.reset_car_btn)
    }

    pub fn reset_all_mask(&self) -> u16 {
        Self::pad_mask(self.reset_all_btn)
    }
}

/// One frame as handed to the plugin (safe decode of `S3PluginFrame`).
#[derive(Debug, Clone)]
pub struct FrameInput {
    pub scene: u32,
    pub enabled: bool,
    pub allowed: bool,
    pub held: bool,
    pub hidden: bool,
    pub seconds: f64,
    pub pad_connected: bool,
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub keys: [u8; 256],
    pub player: [f32; 3],
    pub camera: [f32; 3],
    pub camera_forward: [f32; 3],
    pub aspect: f32,
}

impl Default for FrameInput {
    fn default() -> Self {
        Self {
            scene: 0,
            enabled: true,
            allowed: true,
            held: false,
            hidden: false,
            seconds: 1.0 / 60.0,
            pad_connected: false,
            buttons: 0,
            left_trigger: 0,
            right_trigger: 0,
            lx: 0,
            ly: 0,
            rx: 0,
            ry: 0,
            keys: [0; 256],
            player: [0.0; 3],
            camera: [0.0; 3],
            camera_forward: [0.0, 0.0, 1.0],
            aspect: 16.0 / 9.0,
        }
    }
}

impl FrameInput {
    pub fn key(&self, vk: u8) -> bool {
        self.keys[(vk & 0xff) as usize] != 0
    }

    pub fn set_key(&mut self, vk: u8, down: bool) {
        self.keys[(vk & 0xff) as usize] = down as u8;
    }
}

/// Where the game should put the skater (game coordinates: metres, +Y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub at: [f32; 3],
    pub forward: [f32; 3],
}

/// What the plugin wants the game to do this frame.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Output {
    pub possess: bool,
    pub eye: [f32; 3],
    pub forward: [f32; 3],
    pub fov_y_degrees: f32,
    pub focus: [f32; 3],
    pub place: Option<Placement>,
    pub hud: String,
    pub capture_mouse: bool,
    pub crosshair: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Skater,
    Car,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TestKind {
    /// Spawn, enter, throttle + boost, jump + dodge, report, exit.
    Drive,
    /// Spawn car + ball, drive into the ball, report ball speed, exit.
    Ball,
    /// Spawn car, enter, wait, exit (placement check).
    Spawn,
    /// Spawn car, enter, then drive through synthetic keyboard input (`scripted_frame`) so the
    /// real `read_controls` path is exercised: W 0.6-1.8 s, coast 1.8-3.8 s, W+D 3.8-5.0 s.
    Keys,
    /// Longer scripted drive around the map (real `read_controls` path): W 0.6-3.2 s, W+D
    /// 3.2-4.2 s, W 4.2-6.2 s, W+A 6.2-7.2 s, W 7.2-9.4 s, S (brake) 9.4-10.4 s, exit at 11.2 s.
    Tour,
}

/// Test script helper for hidden runs (`SKATE3_PLUGIN_TEST="drive|ball|spawn"`).
#[derive(Debug, Clone, Default)]
struct TestState {
    kind: Option<TestKind>,
    announced: bool,
    spawned_car: bool,
    entered: bool,
    spawned_ball: bool,
    exited: bool,
    next_report: f64,
}

/// The whole plugin state (one instance per game process).
pub struct Game {
    cfg: MechanicsConfig,
    settings: Settings,
    car_kind: CarChoice,
    mode: Mode,
    car: Option<CarState>,
    ball: Option<BallState>,
    hit_tracker: BallHitTracker,
    scene: u32,
    accumulator: f64,
    tick: u64,
    clock: f64,
    /// Camera interpolation: state before the last tick and after it.
    prev_car: (Vec3, Quat),
    cur_car: (Vec3, Quat),
    /// Last grounded car pose (fall recovery) and airtime.
    last_ground: (Vec3, Quat),
    air_time: f32,
    /// Last place the hidden skater was put, and when (streaming follow).
    last_place: Vec3,
    last_place_time: f64,
    /// Visual orientation of the ball (core frame), rolled by its angular velocity for the draw hook.
    ball_rot: Quat,
    /// Input edges.
    prev_buttons: u16,
    prev_keys: [u8; 256],
    /// Test script.
    test: TestState,
    /// Hidden test aid override: `SKATE3_PLUGIN_TEST="<kind> dominus"` forces the car model.
    test_car: Option<CarChoice>,
    /// When a hidden test string is given, the world it implies (arena/map) is locked and
    /// later `set_setting("world", ...)` calls from the host are ignored.
    world_locked_by_test: bool,
    test_controls: Option<CarControls>,
    exit_requested: bool,
    /// Ball cam (toggled with the Ball Cam bind; starts from the Ball Cam setting).
    ball_cam: bool,
    /// Camera swivel offset around the car (rad, + = right); springs back to 0 on release.
    cam_swivel: f32,
    /// Camera chase state: horizontal orbit heading (unit vector pointing from the camera toward
    /// the car / view direction), vertically smoothed anchor (core uu), and whether it has snapped
    /// behind the car since entering (otherwise the next camera frame snaps, no swing).
    cam_dir: Vec3,
    cam_anchor: Vec3,
    cam_ready: bool,
    /// Drawn orientation of the driven car: eases toward the physics orientation so a landing
    /// (which snaps the physics car upright to the ground normal) does not pop the mesh.
    visual_rot: Quat,
    visual_rot_ready: bool,
    /// Diagnostics: `SKATE3_PLUGIN_TEST="trace"` logs the car state + controls every 0.25 s in
    /// normal play too (and the test scripts trace automatically).
    trace: bool,
    next_trace: f64,
    /// Last tick's mapped controls and wall-hull contact (fraction + normal, core frame).
    last_controls: CarControls,
    last_hit: Option<(f32, Vec3)>,
    /// Arena collision world.
    arena: SoccarArena,
    /// Boost pads in arena mode: (pos core uu, kind, active, respawn_at clock seconds).
    arena_pads: Vec<(Vec3, BoostPadKind, bool, f64)>,
    /// Arena score (blue, orange).
    arena_score_blue: i32,
    arena_score_orange: i32,
    /// Pending scene reset (world switch).
    pending_scene_reset: bool,
    /// Kickoff needed flag.
    arena_kickoff_needed: bool,
    /// Goal pending reset timer.
    arena_goal_pending: bool,
    arena_goal_time: f64,
    flip_reset_flash_until: f64,
    wheel_spin: f32,
    engine_loop_id: u32,
    boost_loop_id: u32,
    last_sfx: [f64; SFX_COUNT],
}

impl Game {
    /// New plugin instance. `test` is the `SKATE3_PLUGIN_TEST` string (empty for normal play).
    pub fn new(test: &str) -> Self {
        let mut words = test.split_whitespace();
        let kind = match words.next() {
            Some("drive") => Some(TestKind::Drive),
            Some("ball") => Some(TestKind::Ball),
            Some("spawn") => Some(TestKind::Spawn),
            Some("keys") => Some(TestKind::Keys),
            Some("tour") => Some(TestKind::Tour),
            _ => None,
        };
        let trace = kind.is_some() || test.split_whitespace().any(|w| w == "trace");
        let test_car = test
            .split_whitespace()
            .find_map(|w| match w {
                "dominus" | "Dominus" => Some(CarChoice::Dominus),
                "octane" | "Octane" => Some(CarChoice::Octane),
                _ => None,
            });
        let arena_word = test.split_whitespace().any(|w| w.eq_ignore_ascii_case("arena"));
        let match_word = test.split_whitespace().any(|w| w.eq_ignore_ascii_case("match"));
        let mut settings = Settings::default();
        if test.trim().is_empty() {
            settings.world = 0;
        } else if arena_word || match_word {
            settings.world = 0;
        } else {
            settings.world = 1;
        }
        if match_word {
            settings.game_mode = 1;
        }
        let car_kind = test_car.unwrap_or_else(|| CarChoice::from_index(settings.car));
        Self {
            cfg: MechanicsConfig::default(),
            settings,
            car_kind,
            mode: Mode::Skater,
            car: None,
            ball: None,
            hit_tracker: BallHitTracker::default(),
            scene: u32::MAX,
            accumulator: 0.0,
            tick: 0,
            clock: 0.0,
            prev_car: (Vec3::ZERO, Quat::IDENTITY),
            cur_car: (Vec3::ZERO, Quat::IDENTITY),
            last_ground: (Vec3::ZERO, Quat::IDENTITY),
            air_time: 0.0,
            last_place: Vec3::ZERO,
            last_place_time: 0.0,
            ball_rot: Quat::IDENTITY,
            prev_buttons: 0,
            prev_keys: [0; 256],
            test: TestState { kind, next_report: 0.5, ..Default::default() },
            test_car,
            world_locked_by_test: !test.trim().is_empty(),
            test_controls: None,
            exit_requested: false,
            ball_cam: settings.ball_cam_on(),
            cam_swivel: 0.0,
            cam_dir: Vec3::X,
            cam_anchor: Vec3::ZERO,
            cam_ready: false,
            visual_rot: Quat::IDENTITY,
            visual_rot_ready: false,
            trace,
            next_trace: 0.25,
            last_controls: CarControls::default(),
            last_hit: None,
            arena: SoccarArena::standard(),
            arena_pads: Vec::new(),
            arena_score_blue: 0,
            arena_score_orange: 0,
            pending_scene_reset: false,
            arena_kickoff_needed: settings.world == 0,
            arena_goal_pending: false,
            arena_goal_time: 0.0,
            flip_reset_flash_until: 0.0,
            wheel_spin: 0.0,
            engine_loop_id: 0,
            boost_loop_id: 0,
            last_sfx: [-100.0; SFX_COUNT],
        }
    }

    /// The spawned car, if any (core units, +Z up).
    pub fn car(&self) -> Option<&CarState> {
        self.car.as_ref()
    }

    /// Test/debug helper: set the car state directly (core units, +Z up).
    pub fn set_car(&mut self, pos: Vec3, boost: f32) {
        let rot = Quat::IDENTITY;
        self.car = Some(CarState {
            pos,
            rot,
            is_on_ground: true,
            boost: BoostState::with_amount(boost),
            ..Default::default()
        });
        self.mode = Mode::Car;
        self.prev_car = (pos, rot);
        self.cur_car = (pos, rot);
        self.last_ground = (pos, rot);
        self.cam_ready = false;
    }

    /// The spawned ball, if any (core units, +Z up).
    pub fn ball(&self) -> Option<&BallState> {
        self.ball.as_ref()
    }

    /// Test/debug helper: set the ball state directly (core units, +Z up).
    pub fn set_ball(&mut self, pos: Vec3, vel: Vec3) {
        self.ball = Some(BallState { pos, vel, ang_vel: Vec3::ZERO });
        self.ball_rot = Quat::IDENTITY;
    }

    /// Whether the plugin currently has the player (car mode).
    pub fn in_car(&self) -> bool {
        self.mode == Mode::Car
    }

    /// The currently selected car model.
    pub fn car_choice(&self) -> CarChoice {
        self.car_kind
    }

    /// Settings change (`set_setting` from the game); see [`crate::abi`]'s `SETTINGS` rows.
    pub fn set_setting(&mut self, key: &str, index: u32) {
        let i = index as usize;
        match key {
            "car" => {
                if self.test_car.is_none() {
                    self.settings.car = i.min(CarChoice::ALL.len() - 1);
                    self.car_kind = CarChoice::from_index(self.settings.car);
                }
            }
            "start_boost" => self.settings.start_boost = i.min(1),
            "jump_btn" => self.settings.jump_btn = i.min(PAD_BUTTON_MASKS.len() - 1),
            "boost_btn" => self.settings.boost_btn = i.min(PAD_BUTTON_MASKS.len() - 1),
            "powerslide_btn" => self.settings.powerslide_btn = i.min(PAD_BUTTON_MASKS.len() - 1),
            "ball_cam_btn" => self.settings.ball_cam_btn = i.min(PAD_BUTTON_MASKS.len() - 1),
            "air_roll_l_btn" => self.settings.air_roll_l_btn = i.min(PAD_BUTTON_MASKS.len()),
            "air_roll_r_btn" => self.settings.air_roll_r_btn = i.min(PAD_BUTTON_MASKS.len()),
            "exit_btn" => self.settings.exit_btn = i.min(EXIT_BUTTON_MASKS.len() - 1),
            "keyboard_layout" => self.settings.keyboard_layout = i.min(1),
            "deadzone" => self.settings.deadzone = i.min(DEADZONE_VALUES.len() - 1),
            "dodge_deadzone" => self.settings.dodge_deadzone = i.min(DODGE_DEADZONE_VALUES.len() - 1),
            "steering_sensitivity" => self.settings.steering_sensitivity = i.min(SENSITIVITY_VALUES.len() - 1),
            "aerial_sensitivity" => self.settings.aerial_sensitivity = i.min(SENSITIVITY_VALUES.len() - 1),
            "ball_cam" => {
                self.settings.ball_cam = i.min(1);
                self.ball_cam = self.settings.ball_cam_on();
            }
            "camera_fov" => self.settings.camera_fov = i.min(FOV_VALUES.len() - 1),
            "camera_distance" => self.settings.camera_distance = i.min(CAMERA_DISTANCE_VALUES.len() - 1),
            "camera_height" => self.settings.camera_height = i.min(CAMERA_HEIGHT_VALUES.len() - 1),
            "camera_angle" => self.settings.camera_angle = i.min(CAMERA_ANGLE_VALUES.len() - 1),
            "camera_stiffness" => self.settings.camera_stiffness = i.min(CAMERA_STIFFNESS_VALUES.len() - 1),
            "camera_swivel_speed" => self.settings.camera_swivel_speed = i.min(CAMERA_SWIVEL_SPEED_VALUES.len() - 1),
            "world" => {
                if !self.world_locked_by_test {
                    self.settings.world = i.min(1);
                    self.pending_scene_reset = true;
                }
            }
            "game_mode" => self.settings.game_mode = i.min(1),
            "infinite_boost" => self.settings.infinite_boost = i.min(1),
            "reset_ball_btn" => self.settings.reset_ball_btn = i.min(PAD_BUTTON_MASKS.len() - 1),
            "reset_car_btn" => self.settings.reset_car_btn = i.min(PAD_BUTTON_MASKS.len() - 1),
            "reset_all_btn" => self.settings.reset_all_btn = i.min(PAD_BUTTON_MASKS.len() - 1),
            _ => {}
        }
    }

    /// The current settings (as indices); tests and diagnostics use this.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Boost given to the car when entering or spawning it.
    fn start_boost(&self) -> f32 {
        match self.settings.start_boost {
            0 => 100.0,
            _ => BOOST_SPAWN_AMOUNT,
        }
    }

    fn say(&self, host: &dyn Host, line: impl AsRef<str>) {
        host.log(line.as_ref());
    }

    // ---------------------------------------------------------------------------------------------
    // Frame entry point
    // ---------------------------------------------------------------------------------------------

    /// Run one game frame.
    pub fn frame(&mut self, host: &dyn Host, raw_frame: &FrameInput, out: &mut Output) {
        *out = Output::default();
        // Hidden-run `keys` / `tour` scripts: synthesise keyboard input so the real
        // `read_controls` path runs.
        let scripted;
        let frame = if raw_frame.hidden && matches!(self.test.kind, Some(TestKind::Keys) | Some(TestKind::Tour)) {
            scripted = Self::scripted_frame(raw_frame, self.test.kind.unwrap(), self.clock);
            &scripted
        } else {
            raw_frame
        };

        if self.pending_scene_reset {
            self.scene = u32::MAX;
            self.pending_scene_reset = false;
        }
        if frame.scene != self.scene {
            self.reset_scene(host, frame.scene);
        }
        if !self.test.announced && self.test.kind.is_some() {
            self.test.announced = true;
            self.say(host, format!("test script {:?} active", self.test.kind.unwrap()));
        }

        let want = frame.enabled && frame.allowed;
        if !want {
            if self.mode == Mode::Car {
                self.exit_car(host, out, true);
            }
            self.test_controls = None;
            self.update_edges(frame);
            return;
        }

        if !frame.held {
            self.clock += frame.seconds.max(0.0);
        }

        // Arena kickoff when entering arena mode.
        if self.settings.world == 0 && self.arena_kickoff_needed && want {
            self.arena_kickoff(host);
        }

        // Hidden-run test script: synthesises the session with the same functions the input uses.
        if frame.hidden && self.test.kind.is_some() {
            self.run_test(host, frame);
        }

        let was_in_car = self.mode == Mode::Car;
        if self.mode == Mode::Skater && !frame.held {
            self.handle_skater_input(host, frame);
            if self.mode == Mode::Skater && self.ball.is_some() {
                // Keep the ball live while the player is back on the skater (it keeps rolling
                // and bouncing on the map); the car stays parked.
                self.step_free_ball(host, frame.seconds);
            }
        }

        // Only run the in-car controls when the frame began in the car, so the press that enters
        // the car cannot also trigger the exit action on the same frame.
        if was_in_car && self.mode == Mode::Car && !frame.held {
            if self.exit_requested || self.exit_pressed(frame) {
                self.exit_requested = false;
                self.test.exited = true;
                self.exit_car(host, out, true);
            } else {
                if self.ball_cam_pressed(frame) {
                    self.ball_cam = !self.ball_cam;
                    self.say(host, format!("ball cam {}", if self.ball_cam { "on" } else { "off" }));
                }
                if self.reset_ball_pressed(frame) {
                    if self.settings.world == 0 {
                        if let Some(ball) = self.ball.as_mut() {
                            let r = self.cfg.ball.radius;
                            ball.pos = Vec3::new(0.0, 0.0, r);
                            ball.vel = Vec3::ZERO;
                            ball.ang_vel = Vec3::ZERO;
                        }
                        self.ball_rot = Quat::IDENTITY;
                        self.say(host, "ball reset to centre".to_string());
                    } else {
                        self.spawn_ball(host, frame);
                    }
                }
                if self.reset_car_pressed(frame) {
                    if self.settings.world == 0 {
                        self.arena_recover_car(host, "manual recover");
                    } else {
                        self.recover_car(host, "manual recover");
                    }
                }
                if self.reset_all_pressed(frame) {
                    if self.settings.world == 0 {
                        if let Some(ball) = self.ball.as_mut() {
                            let r = self.cfg.ball.radius;
                            ball.pos = Vec3::new(0.0, 0.0, r);
                            ball.vel = Vec3::ZERO;
                            ball.ang_vel = Vec3::ZERO;
                        }
                        self.ball_rot = Quat::IDENTITY;
                        self.arena_recover_car(host, "manual recover");
                    } else {
                        self.spawn_ball(host, frame);
                        self.recover_car(host, "manual recover");
                    }
                }
                // Controls are read per tick (ground steering vs air pitch/yaw) unless a hidden
                // test script supplies CarControls directly.
                let controls = self.test_controls.take();
                if self.settings.world == 0 {
                    self.step_car_mode_arena(host, frame, controls);
                } else {
                    self.step_car_mode(host, frame, controls);
                }
            }
        }

        if self.settings.world == 0 {
            if !self.settings.game_mode_free_play() {
                self.arena_goal_check(host);
                self.arena_goal_timer(host);
            }
            for pad in self.arena_pads.iter_mut() {
                if !pad.2 && self.clock >= pad.3 {
                    pad.2 = true;
                }
            }
        }
        if self.mode == Mode::Car {
            self.update_car_audio(host);
            self.update_cam_swivel(frame);
            self.fill_car_output(host, frame, out);
        }
        if self.trace && self.mode == Mode::Car && self.clock >= self.next_trace {
            self.next_trace = self.clock + 0.25;
            self.trace_line(host);
        }
        // Meshes the host draws (when the game has the appended draw hook; older games ignore them).
        self.submit_draws(host, frame);
        self.update_edges(frame);
    }

    /// Hidden `keys` / `tour` script input (synthetic keyboard: the real `read_controls` path).
    /// `keys`: W (throttle) 0.6-1.8 s, coast 1.8-3.8 s, W+D (turn) 3.8-5.0 s, D only 5.0-5.8 s
    /// (release throttle while turning), then coast.
    fn scripted_frame(base: &FrameInput, kind: TestKind, t: f64) -> FrameInput {
        let mut f = base.clone();
        f.keys = [0; 256];
        match kind {
            TestKind::Keys => {
                if (0.6..1.8).contains(&t) || (3.8..5.0).contains(&t) {
                    f.keys[VK_W as usize] = 1;
                }
                if (3.8..5.0).contains(&t) || (5.0..5.8).contains(&t) {
                    f.keys[VK_D as usize] = 1;
                }
            }
            TestKind::Tour => {
                if (0.6..3.2).contains(&t) || (3.2..6.2).contains(&t) || (6.2..9.4).contains(&t) {
                    f.keys[VK_W as usize] = 1;
                }
                if (3.2..4.2).contains(&t) {
                    f.keys[VK_D as usize] = 1;
                }
                if (6.2..7.2).contains(&t) {
                    f.keys[VK_A as usize] = 1;
                }
                if (9.4..10.4).contains(&t) {
                    f.keys[VK_S as usize] = 1;
                }
            }
            _ => {}
        }
        f
    }

    /// Diagnostics line (`SKATE3_PLUGIN_TEST="trace"`): car state + mapped controls + wall hits.
    fn trace_line(&self, host: &dyn Host) {
        let Some(car) = self.car.clone() else { return };
        let adapter = WorldAdapter::new(host);
        let mut g = adapter.to_game(car.pos);
        if self.settings.world == 0 {
            g[0] += ARENA_ORIGIN_M[0];
            g[1] += ARENA_ORIGIN_M[1];
            g[2] += ARENA_ORIGIN_M[2];
        }
        let c = self.last_controls;
        let hit = match self.last_hit {
            Some((f, n)) => format!("hit=f{:.2}/n({:.2},{:.2},{:.2})", f, n.x, n.y, n.z),
            None => "hit=-".to_string(),
        };
        self.say(
            host,
            format!(
                "trace t {:.2} pos=({:.2},{:.2},{:.2})m v=({:.0},{:.0},{:.0}) spd={:.0} ground={} tilt={:.2} thr={:.2} steer={:.2} yaw={:.2} pitch={:.2} roll={:.2} hb={} jump={} boost={} hbval={:.2} {}",
                self.clock,
                nz(g[0]),
                nz(g[1]),
                nz(g[2]),
                car.vel.x,
                car.vel.y,
                car.vel.z,
                car.vel.length(),
                car.is_on_ground as u8,
                car.up().z,
                c.throttle,
                c.steer,
                c.yaw,
                c.pitch,
                c.roll,
                c.handbrake as u8,
                c.jump as u8,
                c.boost as u8,
                car.handbrake_val,
                hit
            ),
        );
    }

    /// Rocket League-style 2D HUD drawn through the host's draw_rect/draw_text hooks.
    fn draw_hud_2d(&mut self, host: &dyn Host, _frame: &FrameInput, car: &CarState) -> bool {
        // Probe support with the first rect; old hosts return false and we skip everything.
        if !host.draw_rect(0.80, 0.92, 0.16, 0.02, 0x101418C0, 0.0) {
            return false;
        }
        let boost = car.boost.amount.clamp(0.0, 100.0);
        let fill_w = 0.16 * (boost / 100.0);
        let fill_color = if boost >= 25.0 { 0x4AA3FFFF } else { 0xFF5A3DFF };
        host.draw_rect(0.80, 0.92, fill_w, 0.02, fill_color, 0.0);
        host.draw_text(&format!("{:.0}%", boost), 0.96, 0.875, 0.04, 0xFFFFFFFF, 2);
        host.draw_text("BOOST", 0.96, 0.918, 0.016, 0xFFFFFFFF, 2);

        // Bottom-left: car name, speed, supersonic, camera mode.
        host.draw_text(self.car_kind.name(), 0.03, 0.865, 0.018, 0xFFFFFFFF, 0);
        host.draw_text(&format!("{:.0} uu/s", car.vel.length()), 0.03, 0.895, 0.028, 0xFFFFFFFF, 0);
        if car.is_supersonic {
            host.draw_text("SUPERSONIC", 0.03, 0.930, 0.020, 0xFFAA3DFF, 0);
        }
        let cam_label = if self.ball_cam { "BALL CAM" } else { "CAR CAM" };
        host.draw_text(cam_label, 0.03, 0.955, 0.016, 0xAAAAAAFF, 0);

        // Top-centre scoreboard / free play.
        host.draw_rect(0.36, 0.02, 0.28, 0.055, 0x101418C0, 0.0);
        if self.settings.game_mode_free_play() {
            host.draw_text("FREE PLAY", 0.50, 0.032, 0.030, 0xFFFFFFFF, 1);
        } else {
            host.draw_text("BLUE", 0.38, 0.030, 0.022, 0x4AA3FFFF, 0);
            host.draw_text(&format!("{} - {}", self.arena_score_blue, self.arena_score_orange), 0.50, 0.028, 0.040, 0xFFFFFFFF, 1);
            host.draw_text("ORANGE", 0.62, 0.030, 0.022, 0xFF8A3DFF, 2);
            if self.arena_goal_pending {
                let banner = if self.arena_score_blue > self.arena_score_orange { "BLUE SCORED" } else { "ORANGE SCORED" };
                let color = if self.arena_score_blue > self.arena_score_orange { 0x4AA3FFFF } else { 0xFF8A3DFF };
                host.draw_text(banner, 0.50, 0.085, 0.045, color, 1);
            }
        }

        // Free Play hints (bottom-centre).
        if self.settings.game_mode_free_play() {
            let pad_names = [
                "Cross (A)", "Circle (B)", "Square (X)", "Triangle (Y)", "L1 (LB)", "R1 (RB)",
                "L3 (LS)", "R3 (RS)", "D-pad Up", "D-pad Down", "D-pad Left", "D-pad Right",
            ];
            let name = |idx: usize| pad_names.get(idx).copied().unwrap_or("?");
            let hint = format!(
                "Reset Ball: {}   Reset Car: {}   Reset All: {}   (keys: F6 / F8 / R)",
                name(self.settings.reset_ball_btn),
                name(self.settings.reset_car_btn),
                name(self.settings.reset_all_btn),
            );
            host.draw_text(&hint, 0.50, 0.965, 0.016, 0xCCCCCCFF, 1);
        }

        // Flip reset flash.
        if self.flip_reset_flash_until > self.clock {
            host.draw_text("FLIP RESET", 0.96, 0.840, 0.024, 0xFFCC3DFF, 2);
        }
        true
    }

    /// Queue this frame's meshes with the host's draw hook: the parked/driven car and the ball, in
    /// any mode, in the game frame (metres, +Y up; car pose from `Units`; ball rolled by its spin).
    fn submit_draws(&mut self, host: &dyn Host, frame: &FrameInput) {
        let units = Units::STOCK;

        // Arena (arena mode only).
        if self.settings.world == 0 {
            // arena mesh at origin
            host.draw_mesh(MODEL_ARENA, ARENA_ORIGIN_M, [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0]);
            // boost pads: active only
            for pad in &self.arena_pads {
                if !pad.2 {
                    continue;
                }
                let mesh = match pad.1 {
                    BoostPadKind::Big => MODEL_BOOSTPAD_BIG,
                    BoostPadKind::Small => MODEL_BOOSTPAD_SMALL,
                };
                // pad core pos (uu, +Z up) -> engine metres, +Y up; core xy -> engine x/z, z -> engine y
                let mut pos = units.pos_to_engine_yup(pad.0);
                pos[0] += ARENA_ORIGIN_M[0];
                pos[1] = ARENA_ORIGIN_M[1] + 0.03;
                pos[2] += ARENA_ORIGIN_M[2];
                // small pulse for big pads
                let scale = [1.0f32, 1.0f32, 1.0f32];
                host.draw_mesh(mesh, pos, [0.0, 0.0, 0.0, 1.0], scale);
            }
        }

        if let Some(car) = &self.car {
            let (pos_core, rot_core) = if self.mode == Mode::Car {
                let dt = self.cfg.tick_dt() as f64;
                let alpha = (self.accumulator / dt).clamp(0.0, 1.0) as f32;
                (self.prev_car.0.lerp(self.cur_car.0, alpha), self.prev_car.1.slerp(self.cur_car.1, alpha))
            } else {
                (car.pos, car.rot)
            };
            let draw_rot = if self.mode == Mode::Car {
                if !self.visual_rot_ready {
                    self.visual_rot = rot_core;
                    self.visual_rot_ready = true;
                } else {
                    let dt = frame.seconds.clamp(0.0, 0.1) as f32;
                    let blend = 1.0 - (-Self::DRAW_ROT_RATE * dt).exp();
                    self.visual_rot = self.visual_rot.slerp(rot_core, blend).normalize();
                }
                self.visual_rot
            } else {
                rot_core
            };
            let mut pos = units.pos_to_engine_yup(pos_core);
            if self.settings.world == 0 {
                pos[0] += ARENA_ORIGIN_M[0];
                pos[1] += ARENA_ORIGIN_M[1];
                pos[2] += ARENA_ORIGIN_M[2];
            }
            let q = units.rot_to_engine_yup(draw_rot);

            let (body_mesh, wheel_mesh, hubs_engine) = match self.car_kind {
                CarChoice::Octane => (MODEL_OCTANE_BODY, MODEL_OCTANE_WHEEL, OCTANE_WHEEL_HUBS_M),
                CarChoice::Dominus => (MODEL_DOMINUS_BODY, MODEL_DOMINUS_WHEEL, DOMINUS_WHEEL_HUBS_M),
            };

            // Body
            host.draw_mesh(body_mesh, pos, [q.x, q.y, q.z, q.w], [1.0, 1.0, 1.0]);

            // Wheels
            let steer = if self.mode == Mode::Car {
                self.last_controls.steer * 0.45
            } else {
                0.0
            };
            let speed = car.vel.length();
            let steer = steer / (1.0 + (speed * 0.001));
            let spin = self.wheel_spin;
            let car_rot_engine = q;
            for (i, hub) in hubs_engine.iter().enumerate() {
                let is_front = hub[0] > 0.0;
                let steer_i = if is_front { steer } else { 0.0 };
                let spin_i = spin * if i >= 2 { 1.0 } else { 1.0 };
                // hub offset in engine metres (car-local) -> world
                let hub_vec = glam::Vec3::from_array(*hub);
                let rotated = car_rot_engine * hub_vec;
                let wpos = [pos[0] + rotated.x, pos[1] + rotated.y, pos[2] + rotated.z];
                // wheel rotation: car rot * steer (Y) * spin (Z)
                let local_rot = glam::Quat::from_rotation_y(steer_i) * glam::Quat::from_rotation_z(spin_i);
                let wrot = (car_rot_engine * local_rot).normalize();
                host.draw_mesh(wheel_mesh, wpos, [wrot.x, wrot.y, wrot.z, wrot.w], [1.0, 1.0, 1.0]);
            }

            // Boost flame while boosting
            if car.boost.is_boosting {
                let flame_positions = [(-0.62f32, 0.18f32, -0.12f32), (-0.62f32, 0.18f32, 0.12f32)];
                for (x, y, z) in flame_positions {
                    let local = glam::Vec3::new(x, y, z);
                    let rotated = car_rot_engine * local;
                    let fpos = [pos[0] + rotated.x, pos[1] + rotated.y, pos[2] + rotated.z];
                    // flicker scale
                    let t = self.clock as f32;
                    let sx = 0.6 + 0.65 * (0.5 + 0.5 * (t * 7.0).sin());
                    let sy = 0.8 + 0.35 * (0.5 + 0.5 * (t * 9.0).sin());
                    host.draw_mesh(MODEL_BOOSTFLAME, fpos, [q.x, q.y, q.z, q.w], [sx, sy, sy]);
                }
            }
        }
        if let Some(ball) = &self.ball {
            let mut pos = units.pos_to_engine_yup(ball.pos);
            if self.settings.world == 0 {
                pos[0] += ARENA_ORIGIN_M[0];
                pos[1] += ARENA_ORIGIN_M[1];
                pos[2] += ARENA_ORIGIN_M[2];
            }
            let q = units.rot_to_engine_yup(self.ball_rot);
            host.draw_mesh(MODEL_BALL, pos, [q.x, q.y, q.z, q.w], [1.0, 1.0, 1.0]);
        }
    }

    /// Advance the ball's visual orientation by its angular velocity (`ang_vel` rad/s, core frame).
    fn spin_ball_visual(&mut self, dt: f32) {
        if let Some(ball) = &self.ball {
            let w = ball.ang_vel;
            let speed = w.length();
            if speed > 1e-4 {
                let dq = Quat::from_axis_angle(w / speed, speed * dt);
                self.ball_rot = (dq * self.ball_rot).normalize();
            }
        }
    }

    fn update_edges(&mut self, frame: &FrameInput) {
        self.prev_buttons = frame.buttons;
        self.prev_keys = frame.keys;
    }

    fn reset_scene(&mut self, host: &dyn Host, scene: u32) {
        if self.engine_loop_id != 0 {
            host.sound_stop(self.engine_loop_id);
            self.engine_loop_id = 0;
        }
        if self.boost_loop_id != 0 {
            host.sound_stop(self.boost_loop_id);
            self.boost_loop_id = 0;
        }
        let had_car = self.car.is_some() || self.ball.is_some();
        self.scene = scene;
        self.mode = Mode::Skater;
        self.car = None;
        self.ball = None;
        self.hit_tracker = BallHitTracker::default();
        self.accumulator = 0.0;
        self.tick = 0;
        self.air_time = 0.0;
        self.test = TestState { kind: self.test.kind, next_report: self.clock + 0.5, ..Default::default() };
        self.test_controls = None;
        self.exit_requested = false;
        self.ball_cam = self.settings.ball_cam_on();
        self.cam_swivel = 0.0;
        self.cam_ready = false;
        self.visual_rot_ready = false;
        self.next_trace = self.clock + 0.25;
        self.last_hit = None;
        self.last_controls = CarControls::default();
        self.arena_kickoff_needed = self.settings.world == 0;
        self.arena_goal_pending = false;
        self.flip_reset_flash_until = 0.0;
        self.wheel_spin = 0.0;
        if self.settings.world == 0 {
            self.arena_score_blue = 0;
            self.arena_score_orange = 0;
        }
        if had_car || scene != u32::MAX {
            self.say(host, format!("scene {scene}: car and ball cleared"));
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Input helpers
    // ---------------------------------------------------------------------------------------------

    fn btn_pressed(&self, frame: &FrameInput, mask: u16) -> bool {
        (frame.buttons & mask) != 0 && (self.prev_buttons & mask) == 0
    }

    fn key_pressed(&self, frame: &FrameInput, vk: u8) -> bool {
        frame.key(vk) && self.prev_keys[(vk & 0xff) as usize] == 0
    }

    fn enter_pressed(&self, frame: &FrameInput) -> bool {
        self.btn_pressed(frame, PAD_Y) || self.key_pressed(frame, VK_F) || self.key_pressed(frame, VK_RETURN)
    }

    /// Exit the car: the Exit Car pad bind (Back / View by default) or F / Enter on the keyboard.
    fn exit_pressed(&self, frame: &FrameInput) -> bool {
        self.btn_pressed(frame, self.settings.exit_mask())
            || self.key_pressed(frame, VK_F)
            || self.key_pressed(frame, VK_RETURN)
    }

    /// Toggle ball cam: the Ball Cam pad bind (Y by default) or Space (RL keyboard) / B (Classic).
    fn ball_cam_pressed(&self, frame: &FrameInput) -> bool {
        let key = if self.settings.rocket_league_keyboard() { VK_SPACE } else { VK_B };
        self.btn_pressed(frame, self.settings.ball_cam_mask()) || self.key_pressed(frame, key)
    }

    fn reset_ball_pressed(&self, frame: &FrameInput) -> bool {
        self.btn_pressed(frame, self.settings.reset_ball_mask()) || self.key_pressed(frame, VK_F6)
    }

    fn reset_car_pressed(&self, frame: &FrameInput) -> bool {
        self.btn_pressed(frame, self.settings.reset_car_mask()) || self.key_pressed(frame, VK_F8)
    }

    fn reset_all_pressed(&self, frame: &FrameInput) -> bool {
        self.btn_pressed(frame, self.settings.reset_all_mask()) || self.key_pressed(frame, VK_R)
    }


    fn stick(v: i16, dead: f32) -> f32 {
        let x = (v as f32 / 32767.0).clamp(-1.0, 1.0);
        let m = x.abs();
        if m <= dead {
            0.0
        } else {
            ((m - dead) / (1.0 - dead)).copysign(x)
        }
    }

    /// Map pad + keyboard to the core's [`CarControls`] for one tick while driving.
    ///
    /// Pad (Rocket League defaults, rebindable on the mod page): left stick steers on the ground
    /// and yaws/pitches in the air (stick up = nose down), RT/LT throttle/reverse, A jump, B boost,
    /// X powerslide and free air roll, Y ball cam, right stick camera swivel, optional air roll
    /// left/right buttons. Keyboard: `keyboard_layout` Rocket League defaults (W/S/A/D, LMB boost,
    /// RMB jump, LShift powerslide, Q/E air roll, Space ball cam) or the plugin's Classic layout.
    fn read_controls(&self, frame: &FrameInput, grounded: bool) -> CarControls {
        let pad = frame.pad_connected;
        let buttons = if pad { frame.buttons } else { 0 };
        let dz = self.settings.deadzone_value();
        let stick_x = if pad { Self::stick(frame.lx, dz) } else { 0.0 };
        let stick_y = if pad { Self::stick(frame.ly, dz) } else { 0.0 };
        let rl_keys = self.settings.rocket_league_keyboard();

        // Throttle / reverse: triggers, or W/S (in the air W/S also pitch, like Rocket League).
        let mut throttle = frame.right_trigger as f32 / 255.0 - frame.left_trigger as f32 / 255.0;
        if frame.key(VK_W) {
            throttle += 1.0;
        }
        if frame.key(VK_S) {
            throttle -= 1.0;
        }

        let mut c = CarControls {
            throttle: throttle.clamp(-1.0, 1.0),
            ..Default::default()
        };

        // A/D steer; A/D are also left/right yaw in the RL keyboard layout.
        let key_steer = if frame.key(VK_A) {
            -1.0
        } else if frame.key(VK_D) {
            1.0
        } else {
            0.0
        };
        let raw_x = if key_steer != 0.0 { key_steer } else { stick_x };

        if grounded {
            // Ground: left stick X steers; Steering Sensitivity multiplies the stick input
            // (1.0 = stock, 2.0 = a half tilt steers like full tilt).
            c.steer = if key_steer != 0.0 {
                key_steer
            } else if pad {
                (stick_x * self.settings.steering_sensitivity_value()).clamp(-1.0, 1.0)
            } else {
                0.0
            };
        } else {
            // Air: left stick X yaws and pitches (stick up = nose down). `steer` carries the same X
            // so powerslide + steer gives Rocket League's default free air roll.
            c.steer = raw_x;
            c.yaw = if rl_keys {
                raw_x
            } else if pad {
                stick_x
            } else {
                0.0
            };
            c.pitch = if pad { -stick_y } else { 0.0 };
            if rl_keys {
                if frame.key(VK_W) {
                    c.pitch -= 1.0;
                }
                if frame.key(VK_S) {
                    c.pitch += 1.0;
                }
            } else {
                // Classic (plugin) keyboard: arrows pitch up/down and yaw right/left.
                if frame.key(VK_UP) {
                    c.pitch += 1.0;
                }
                if frame.key(VK_DOWN) {
                    c.pitch -= 1.0;
                }
                if frame.key(VK_RIGHT) {
                    c.yaw += 1.0;
                }
                if frame.key(VK_LEFT) {
                    c.yaw -= 1.0;
                }
            }
            c.yaw = c.yaw.clamp(-1.0, 1.0);
            c.pitch = c.pitch.clamp(-1.0, 1.0);
        }

        // Jump / boost / powerslide: pad binds (A / B / X by default) or the keyboard layout.
        c.jump = (if rl_keys { frame.key(VK_RBUTTON) } else { frame.key(VK_SPACE) })
            || (buttons & self.settings.jump_mask()) != 0;
        c.boost = (if rl_keys { frame.key(VK_LBUTTON) } else { frame.key(VK_SHIFT) })
            || (buttons & self.settings.boost_mask()) != 0;
        c.handbrake = (if rl_keys { frame.key(VK_SHIFT) } else { frame.key(VK_C) || frame.key(VK_CONTROL) })
            || (buttons & self.settings.powerslide_mask()) != 0;

        // Dedicated air roll: Q (left) / E (right) and the pad's Air Roll Left/Right binds.
        // Core/RocketSim sign: +roll rolls right (the car's up tilts toward its right side).
        let mut roll = 0.0f32;
        if frame.key(VK_Q) {
            roll -= 1.0;
        }
        if frame.key(VK_E) {
            roll += 1.0;
        }
        if (buttons & self.settings.air_roll_l_mask()) != 0 {
            roll -= 1.0;
        }
        if (buttons & self.settings.air_roll_r_mask()) != 0 {
            roll += 1.0;
        }
        c.roll = roll.clamp(-1.0, 1.0);
        c
    }

    /// Right-stick camera swivel: turns the view around the car at Swivel Speed * 60 deg/s and
    /// springs back behind the car when the stick is released.
    fn update_cam_swivel(&mut self, frame: &FrameInput) {
        if frame.held {
            return;
        }
        let dt = frame.seconds.clamp(0.0, 0.1) as f32;
        let rx = if frame.pad_connected { Self::stick(frame.rx, self.settings.deadzone_value()) } else { 0.0 };
        if rx != 0.0 {
            let rate = (self.settings.camera_swivel_speed_value() * 60.0).to_radians();
            self.cam_swivel += rx * rate * dt;
            if self.cam_swivel > std::f32::consts::PI {
                self.cam_swivel -= std::f32::consts::TAU;
            } else if self.cam_swivel < -std::f32::consts::PI {
                self.cam_swivel += std::f32::consts::TAU;
            }
        } else {
            self.cam_swivel *= (-6.0 * dt).exp();
            if self.cam_swivel.abs() < 1e-4 {
                self.cam_swivel = 0.0;
            }
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Skater mode actions
    // ---------------------------------------------------------------------------------------------

    fn handle_skater_input(&mut self, host: &dyn Host, frame: &FrameInput) {
        if self.btn_pressed(frame, PAD_DPAD_UP) || self.key_pressed(frame, VK_F5) {
            self.spawn_car(host, frame);
        }
        if self.btn_pressed(frame, PAD_DPAD_DOWN) || self.key_pressed(frame, VK_F6) {
            self.spawn_ball(host, frame);
        }
        if self.btn_pressed(frame, PAD_DPAD_LEFT) || self.btn_pressed(frame, PAD_DPAD_RIGHT) || self.key_pressed(frame, VK_F7) {
            self.car_kind = self.car_kind.next();
            self.say(host, format!("car model: {}", self.car_kind.name()));
        }
        if self.enter_pressed(frame) && self.car.is_some() {
            if self.player_near_car(frame) {
                self.enter_car(host);
            } else {
                let dist = self.player_car_distance(frame);
                self.say(host, format!("walk closer to the {} to enter ({:.2} m away)", self.car_kind.name(), dist * 0.01));
            }
        }
    }

    fn player_pos_core(&self, frame: &FrameInput) -> Vec3 {
        Units::STOCK.pos_from_engine_yup(frame.player)
    }

    fn player_car_distance(&self, frame: &FrameInput) -> f32 {
        match &self.car {
            Some(car) => {
                let hitbox = self.car_kind.hitbox();
                hitbox.signed_distance(car.pos, car.rot, self.player_pos_core(frame)).max(0.0)
            }
            None => f32::INFINITY,
        }
    }

    fn player_near_car(&self, frame: &FrameInput) -> bool {
        self.car.is_some() && self.player_car_distance(frame) <= ENTER_RANGE_UU
    }

    fn horizontal_dir(v: [f32; 3], fallback: [f32; 3]) -> Vec3 {
        let d = Vec3::new(v[0], 0.0, v[2]);
        if d.length_squared() > 1e-6 {
            d.normalize()
        } else {
            Vec3::new(fallback[0], 0.0, fallback[2]).normalize()
        }
    }

    /// Spawn (or move) the car on walkable ground ahead of the skater.
    fn spawn_car(&mut self, host: &dyn Host, frame: &FrameInput) -> bool {
        let units = Units::STOCK;
        let player = Vec3::from_array(frame.player);
        let fwd = Self::horizontal_dir(frame.camera_forward, [0.0, 0.0, 1.0]);
        let spot = player + fwd * SPAWN_CAR_AHEAD_M;
        let (pos_game, grounded) = match ground_below(host, spot.x, spot.y, spot.z, 2.5, 3.5, 0.12) {
            Some((point, _normal)) => (point, true),
            None => (Vec3::new(spot.x, player.y + 0.5, spot.z), false),
        };
        let pos = units.pos_from_engine_yup(pos_game.to_array());
        let forward_core = units.dir_from_engine_yup(fwd.to_array());
        let yaw = forward_core.y.atan2(forward_core.x);
        let rot = Quat::from_rotation_z(yaw);
        let boost = BoostState::with_amount(self.start_boost());
        self.car = Some(CarState { pos, rot, is_on_ground: grounded, boost, ..Default::default() });
        self.hit_tracker = BallHitTracker::default();
        self.say(
            host,
            format!(
                "spawned {} at ({:.2}, {:.2}, {:.2}) m, yaw {:.0} deg{}",
                self.car_kind.name(),
                nz(pos_game.x),
                nz(pos_game.y),
                nz(pos_game.z),
                yaw.to_degrees(),
                if grounded { "" } else { " (in the air)" }
            ),
        );
        true
    }

    /// Spawn or reset the ball on the ground ahead of the skater (or car).
    fn spawn_ball(&mut self, host: &dyn Host, frame: &FrameInput) -> bool {
        let units = Units::STOCK;
        let radius_m = units.meters(self.cfg.ball.radius);
        let adapter = WorldAdapter::new(host);
        let anchor = if self.mode == Mode::Car {
            match &self.car {
                Some(car) => {
                    let mut f = car.rot * Vec3::X;
                    f.z = 0.0;
                    let f = if f.length_squared() > 1e-4 { f.normalize() } else { Vec3::X };
                    Vec3::from_array(adapter.to_game(car.pos + f * (SPAWN_BALL_AHEAD_M * 100.0)))
                }
                None => Vec3::from_array(frame.player) + Self::horizontal_dir(frame.camera_forward, [0.0, 0.0, 1.0]) * SPAWN_BALL_AHEAD_M,
            }
        } else {
            Vec3::from_array(frame.player) + Self::horizontal_dir(frame.camera_forward, [0.0, 0.0, 1.0]) * SPAWN_BALL_AHEAD_M
        };
        let center = match ground_below(host, anchor.x, anchor.y, anchor.z, 3.0, 4.0, radius_m.max(0.2)) {
            Some((point, normal)) => point + normal * radius_m,
            None => anchor + Vec3::Y * (radius_m + 0.4),
        };
        let pos = units.pos_from_engine_yup(center.to_array());
        self.ball = Some(BallState { pos, vel: Vec3::ZERO, ang_vel: Vec3::ZERO });
        self.ball_rot = Quat::IDENTITY;
        self.say(host, format!("spawned ball at ({:.2}, {:.2}, {:.2}) m", nz(center.x), nz(center.y), nz(center.z)));
        true
    }

    /// Enter the car: instant, no animation. The car stays where it is.
    fn enter_car(&mut self, host: &dyn Host) -> bool {
        let Some(car) = self.car.as_ref() else { return false };
        let fresh = CarState {
            pos: car.pos,
            rot: car.rot,
            is_on_ground: true,
            boost: BoostState::with_amount(self.start_boost()),
            ..Default::default()
        };
        let pos = fresh.pos;
        let rot = fresh.rot;
        self.car = Some(fresh);
        self.mode = Mode::Car;
        self.accumulator = 0.0;
        self.air_time = 0.0;
        self.hit_tracker = BallHitTracker::default();
        self.prev_car = (pos, rot);
        self.cur_car = (pos, rot);
        self.last_ground = (pos, rot);
        self.last_place = pos;
        self.last_place_time = self.clock;
        self.test_controls = None;
        self.ball_cam = self.settings.ball_cam_on();
        self.cam_swivel = 0.0;
        self.cam_ready = false;
        self.visual_rot_ready = false;
        if self.engine_loop_id != 0 {
            host.sound_stop(self.engine_loop_id);
            self.engine_loop_id = 0;
        }
        let h = host.sound_start(SND_ENGINE, 0.25, 0.85, true);
        self.engine_loop_id = h;
        if h != 0 {
            host.log(&format!("audio: engine loop on (handle {})", h));
        }
        let g = Units::STOCK.pos_to_engine_yup(pos);
        self.say(
            host,
            format!(
                "entered the {} at ({:.2}, {:.2}, {:.2}) m (hitbox {:.2} x {:.2} x {:.2} uu)",
                self.car_kind.name(),
                nz(g[0]),
                nz(g[1]),
                nz(g[2]),
                self.car_kind.hitbox().length,
                self.car_kind.hitbox().width,
                self.car_kind.hitbox().height
            ),
        );
        true
    }

    /// Leave the car: put the skater on foot next to it (if `place`), park the car, hand back.
    fn exit_car(&mut self, host: &dyn Host, out: &mut Output, place: bool) {
        if self.mode != Mode::Car {
            return;
        }
        if let Some(car) = &self.car {
            let (at, forward) = if self.settings.world == 0 {
                let cg = Units::STOCK.pos_to_engine_yup(car.pos);
                let at = [
                    cg[0] + ARENA_ORIGIN_M[0],
                    ARENA_ORIGIN_M[1] + 0.01,
                    cg[2] + ARENA_ORIGIN_M[2],
                ];
                let forward = [0.0, 0.0, 1.0];
                (at, forward)
            } else {
                self.exit_spot(host, car.pos, car.rot)
            };
            if place {
                out.place = Some(Placement { at, forward });
            }
            let g = Units::STOCK.pos_to_engine_yup(car.pos);
            self.say(
                host,
                format!(
                    "left the {} at ({:.2}, {:.2}, {:.2}) m (speed {:.0} uu/s)",
                    self.car_kind.name(),
                    nz(g[0]),
                    nz(g[1]),
                    nz(g[2]),
                    car.vel.length()
                ),
            );
        }
        if self.engine_loop_id != 0 {
            host.sound_stop(self.engine_loop_id);
            self.engine_loop_id = 0;
        }
        if self.boost_loop_id != 0 {
            host.sound_stop(self.boost_loop_id);
            self.boost_loop_id = 0;
        }
        self.mode = Mode::Skater;
        self.accumulator = 0.0;
        self.test_controls = None;
        self.cam_swivel = 0.0;
        // Park the car where it was left (no unattended rolling / frozen airborne drift).
        if let Some(car) = self.car.as_mut() {
            car.vel = Vec3::ZERO;
            car.ang_vel = Vec3::ZERO;
            car.is_supersonic = false;
            car.supersonic_time = 0.0;
            car.handbrake_val = 0.0;
        }
    }

    fn play_sfx(&mut self, host: &dyn Host, idx: usize, name: &str, volume: f32, pitch: f32, min_interval: f64) {
        if self.clock - self.last_sfx[idx] < min_interval {
            return;
        }
        let _ = host.sound_start(name, volume, pitch, false);
        self.last_sfx[idx] = self.clock;
    }

    fn update_car_audio(&mut self, host: &dyn Host) {
        let Some(car) = self.car.as_ref() else { return };
        let max_speed = self.cfg.car_max_speed;
        let speed_frac = if max_speed > 0.0 {
            (car.vel.length() / max_speed).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let boosting = car.boost.is_boosting;
        let throttle_abs = self.last_controls.throttle.abs();
        if self.engine_loop_id != 0 {
            let pitch = (0.80 + 0.95 * speed_frac + if boosting { 0.10 } else { 0.0 }).clamp(0.5, 2.5);
            let volume = (0.22 + 0.28 * speed_frac + if throttle_abs > 0.1 { 0.10 } else { 0.0 } + if boosting { 0.10 } else { 0.0 }).clamp(0.0, 1.0);
            host.sound_update(self.engine_loop_id, volume, pitch);
        }
        // Boost loop.
        if boosting {
            if self.boost_loop_id == 0 {
                let h = host.sound_start(SND_BOOST, 0.55, 0.95, true);
                self.boost_loop_id = h;
            }
            if self.boost_loop_id != 0 {
                let pitch = 0.95 + 0.25 * speed_frac;
                host.sound_update(self.boost_loop_id, 0.55, pitch);
            }
        } else if self.boost_loop_id != 0 {
            host.sound_stop(self.boost_loop_id);
            self.boost_loop_id = 0;
        }
    }

    /// Advance only the ball (skater mode): fixed 120 Hz ticks against the host world.
    fn step_free_ball(&mut self, host: &dyn Host, seconds: f64) {
        let dt = self.cfg.tick_dt();
        self.accumulator += seconds.clamp(0.0, 0.5);
        let Some(mut ball) = self.ball.take() else { return };
        let mut ticks = 0;
        while self.accumulator >= dt as f64 && ticks < MAX_TICKS_PER_FRAME {
            self.accumulator -= dt as f64;
            ticks += 1;
            self.tick += 1;
            let tick_cfg = self.tick_config();
            if self.settings.world == 0 {
                step_ball_with(&mut ball, &tick_cfg, &self.arena, dt);
            } else {
                let adapter = WorldAdapter::new(host);
                step_ball_with(&mut ball, &tick_cfg, &adapter, dt);
            }
            self.spin_ball_visual(dt);
        }
        self.ball = Some(ball);
        if self.accumulator >= dt as f64 {
            self.accumulator %= dt as f64;
        }
    }

    /// Place the skater beside the car (left, right, behind), falling back to the car's spot.
    fn exit_spot(&self, host: &dyn Host, car_pos: Vec3, car_rot: Quat) -> ([f32; 3], [f32; 3]) {
        let hitbox = self.car_kind.hitbox();
        let adapter = WorldAdapter::new(host);
        let mut fwd_core = car_rot * Vec3::X;
        fwd_core.z = 0.0;
        let fwd_core = if fwd_core.length_squared() > 1e-4 { fwd_core.normalize() } else { Vec3::X };
        let mut forward = adapter.dir_to_game(fwd_core);
        let fl = (forward[0] * forward[0] + forward[2] * forward[2]).sqrt();
        if fl > 1e-4 {
            forward = [forward[0] / fl, 0.0, forward[2] / fl];
        } else {
            forward = [0.0, 0.0, 1.0];
        }
        let car_g = adapter.to_game(car_pos);
        let side = hitbox.width * 0.5 + 160.0;
        let back = hitbox.length * 0.5 + 170.0;
        let candidates = [
            Vec3::new(0.0, side, 0.0),
            Vec3::new(0.0, -side, 0.0),
            Vec3::new(-back, 0.0, 0.0),
            Vec3::new(0.0, side * 1.6, 0.0),
            Vec3::new(0.0, -side * 1.6, 0.0),
        ];
        for drop in [8.0f32, 40.0] {
            for &off in &candidates {
                let p = adapter.to_game(car_pos + car_rot * off);
                // Sweep a body-radius sphere down from 2 m above the car origin; the first hit must
                // be walkable ground (a wall or ceiling in the way rejects the spot). The second
                // pass reaches further down when the car is high above a drop.
                if let Some((point, _normal)) = ground_below(host, p[0], car_g[1], p[2], 2.0, drop, 0.28) {
                    return ([point.x, point.y + 0.01, point.z], forward);
                }
            }
        }
        // Airborne far above anything walkable: put the skater where the car last stood on ground.
        if self.last_ground.0 != Vec3::ZERO {
            let g = Units::STOCK.pos_to_engine_yup(self.last_ground.0);
            return ([g[0], g[1] + 0.01, g[2]], forward);
        }
        (car_g, forward)
    }

    /// Reset the car upright on the ground below it (keeps boost, yaw and model).
    fn recover_car(&mut self, host: &dyn Host, why: &str) {
        let Some(car) = self.car.as_ref() else { return };
        let yaw = Self::flat_yaw(car.rot);
        let g = Units::STOCK.pos_to_engine_yup(car.pos);
        let boost = car.boost.amount;
        if let Some((point, _normal)) = ground_below(host, g[0], g[1], g[2], 3.0, 8.0, 0.12) {
            let pos = Units::STOCK.pos_from_engine_yup([point.x, point.y, point.z]);
            let rot = Quat::from_rotation_z(yaw);
            self.car = Some(CarState { pos, rot, is_on_ground: true, boost: BoostState::with_amount(boost), ..Default::default() });
            self.accumulator = 0.0;
            self.air_time = 0.0;
            self.cur_car = (pos, rot);
            self.prev_car = (pos, rot);
            self.last_ground = (pos, rot);
            self.cam_ready = false;
            self.visual_rot_ready = false;
            self.say(
                host,
                format!(
                    "recovered the {} above ({:.2}, {:.2}, {:.2}) m ({})",
                    self.car_kind.name(),
                    nz(point.x),
                    nz(point.y),
                    nz(point.z),
                    why
                ),
            );
        } else if why != "manual recover" {
            // No ground below: restore the last grounded pose.
            let (pos, rot) = self.last_ground;
            let rot = Quat::from_rotation_z(Self::flat_yaw(rot));
            self.car = Some(CarState { pos, rot, is_on_ground: true, boost: BoostState::with_amount(boost), ..Default::default() });
            self.accumulator = 0.0;
            self.air_time = 0.0;
            self.cur_car = (pos, rot);
            self.prev_car = (pos, rot);
            self.cam_ready = false;
            self.visual_rot_ready = false;
            let g = Units::STOCK.pos_to_engine_yup(pos);
            self.say(
                host,
                format!(
                    "recovered the {} to last ground ({:.2}, {:.2}, {:.2}) m ({})",
                    self.car_kind.name(),
                    nz(g[0]),
                    nz(g[1]),
                    nz(g[2]),
                    why
                ),
            );
        }
    }

    fn flat_yaw(rot: Quat) -> f32 {
        let f = rot * Vec3::X;
        if f.x.hypot(f.y) > 0.2 {
            f.y.atan2(f.x)
        } else {
            let r = rot * Vec3::Y;
            (-r.x).atan2(r.y)
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Car mode simulation
    // ---------------------------------------------------------------------------------------------

    /// Arena kickoff: ball at centre, car at blue kickoff spot, pads respawned.
    fn arena_kickoff(&mut self, host: &dyn Host) {
        self.arena_pads = self
            .arena
            .pads()
            .into_iter()
            .map(|(p, k)| (p, k, true, 0.0_f64))
            .collect();
        let ball_r = self.cfg.ball.radius;
        self.ball = Some(BallState {
            pos: Vec3::new(0.0, 0.0, ball_r),
            vel: Vec3::ZERO,
            ang_vel: Vec3::ZERO,
        });
        self.ball_rot = Quat::IDENTITY;
        let pos = Vec3::new(-2048.0, 0.0, 0.0);
        let rot = Quat::IDENTITY;
        let car = CarState {
            pos,
            rot,
            is_on_ground: true,
            boost: BoostState::with_amount(self.start_boost()),
            ..Default::default()
        };
        self.car = Some(car);
        self.mode = Mode::Car;
        self.accumulator = 0.0;
        self.air_time = 0.0;
        self.hit_tracker = BallHitTracker::default();
        self.prev_car = (pos, rot);
        self.cur_car = (pos, rot);
        self.last_ground = (pos, rot);
        self.last_place = pos;
        self.last_place_time = self.clock;
        self.test_controls = None;
        self.exit_requested = false;
        self.ball_cam = self.settings.ball_cam_on();
        self.cam_swivel = 0.0;
        self.cam_ready = false;
        self.visual_rot_ready = false;
        self.last_hit = None;
        self.last_controls = CarControls::default();
        self.arena_kickoff_needed = false;
        self.wheel_spin = 0.0;
        if self.engine_loop_id != 0 {
            host.sound_stop(self.engine_loop_id);
            self.engine_loop_id = 0;
        }
        let h = host.sound_start(SND_ENGINE, 0.25, 0.85, true);
        self.engine_loop_id = h;
        if h != 0 {
            host.log(&format!("audio: engine loop on (handle {})", h));
        }
        host.log("arena kickoff");
    }

    /// Goal reset: reset ball + car + pads, keep score and current mode.
    fn arena_goal_reset(&mut self, host: &dyn Host) {
        self.arena_pads = self
            .arena
            .pads()
            .into_iter()
            .map(|(p, k)| (p, k, true, 0.0_f64))
            .collect();
        let ball_r = self.cfg.ball.radius;
        self.ball = Some(BallState {
            pos: Vec3::new(0.0, 0.0, ball_r),
            vel: Vec3::ZERO,
            ang_vel: Vec3::ZERO,
        });
        self.ball_rot = Quat::IDENTITY;
        let pos = Vec3::new(-2048.0, 0.0, 0.0);
        let rot = Quat::IDENTITY;
        self.car = Some(CarState {
            pos,
            rot,
            is_on_ground: true,
            boost: BoostState::with_amount(self.start_boost()),
            ..Default::default()
        });
        self.accumulator = 0.0;
        self.air_time = 0.0;
        self.hit_tracker = BallHitTracker::default();
        self.prev_car = (pos, rot);
        self.cur_car = (pos, rot);
        self.last_ground = (pos, rot);
        self.last_place = pos;
        self.last_place_time = self.clock;
        self.test_controls = None;
        self.exit_requested = false;
        self.ball_cam = self.settings.ball_cam_on();
        self.cam_swivel = 0.0;
        if self.mode == Mode::Car {
            self.cam_ready = false;
            self.visual_rot_ready = false;
        }
        self.last_hit = None;
        self.last_controls = CarControls::default();
        self.arena_goal_pending = false;
        self.wheel_spin = 0.0;
        host.log("arena kickoff");
    }

    fn arena_recover_car(&mut self, host: &dyn Host, why: &str) {
        let Some(car) = self.car.as_ref() else { return };
        let boost = car.boost.amount;
        let pos = Vec3::new(-2048.0, 0.0, 0.0);
        let rot = Quat::IDENTITY;
        self.car = Some(CarState {
            pos,
            rot,
            is_on_ground: true,
            boost: BoostState::with_amount(boost),
            ..Default::default()
        });
        self.accumulator = 0.0;
        self.air_time = 0.0;
        self.cur_car = (pos, rot);
        self.prev_car = (pos, rot);
        self.last_ground = (pos, rot);
        self.cam_ready = false;
        self.visual_rot_ready = false;
        self.wheel_spin = 0.0;
        host.log(&format!("arena recover ({})", why));
    }

    fn step_car_mode_arena(&mut self, host: &dyn Host, frame: &FrameInput, controls: Option<CarControls>) {
        let dt = self.cfg.tick_dt();
        let seconds = frame.seconds.clamp(0.0, 0.5);
        self.accumulator += seconds;
        let hitbox = self.car_kind.hitbox();
        let mut ticks = 0;
        while self.accumulator >= dt as f64 && ticks < MAX_TICKS_PER_FRAME {
            self.accumulator -= dt as f64;
            ticks += 1;
            self.tick += 1;
            let c = match controls {
                Some(c) => c,
                None => {
                    let grounded = self.car.as_ref().map_or(true, |c| c.is_on_ground);
                    self.read_controls(frame, grounded)
                }
            };
            self.last_controls = c;
            self.simulate_tick_arena(host, &c, dt, &hitbox);
        }
        if let Some(car) = self.car.as_ref() {
            let fwd = car.vel.dot(car.rot * glam::Vec3::X);
            self.wheel_spin += (fwd / 0.16) * seconds as f32;
        }
        if self.settings.game_mode_free_play() && self.settings.infinite_boost_on() {
            if let Some(car) = self.car.as_mut() {
                car.boost.amount = BOOST_MAX;
            }
        }
        if self.accumulator >= dt as f64 {
            self.accumulator %= dt as f64;
        }
    }

    fn simulate_tick_arena(&mut self, host: &dyn Host, controls: &CarControls, dt: f32, hitbox: &CarHitbox) {
        let Some(mut car) = self.car.take() else { return };
        let start_pos = car.pos;
        let start_rot = car.rot;
        let was_supersonic = car.is_supersonic;
        let tick_cfg = self.tick_config();

        let mut tick_controls = *controls;
        if !car.is_on_ground && tick_controls.handbrake && tick_controls.roll == 0.0 && tick_controls.steer != 0.0 {
            tick_controls.roll = tick_controls.steer;
            tick_controls.yaw = 0.0;
        }

        let was_grounded = car.is_on_ground;
        step_car_with(&mut car, &tick_controls, &tick_cfg, &self.arena, dt);

        let vel_before_hull = car.vel;
        self.last_hit = self.resolve_car_hull(&self.arena, &mut car, start_pos, start_rot, hitbox, was_grounded, &tick_cfg);

        // One-shot SFX.
        if was_grounded && controls.jump && !car.is_on_ground {
            self.play_sfx(host, SFX_JUMP, SND_JUMP, 0.5, 1.0, 0.12);
        }
        if !was_grounded && car.is_on_ground {
            self.play_sfx(host, SFX_LAND, SND_LAND, 0.45, 1.0, 0.15);
        }
        if let Some((_, normal)) = self.last_hit {
            let into = -vel_before_hull.dot(normal);
            if into > 350.0 {
                self.play_sfx(host, SFX_WALL_HIT, SND_WALL_HIT, 0.5, 1.0, 0.12);
            }
        }

        if let Some(mut ball) = self.ball.take() {
            step_ball_with(&mut ball, &tick_cfg, &self.arena, dt);
            let tick = self.tick;
            let hit = collide_car_ball(&mut car, &mut ball, hitbox, &tick_cfg, &mut self.hit_tracker, tick);
            if let Some(h) = hit {
                if h.flip_reset {
                    host.log("flip reset");
                    self.flip_reset_flash_until = self.clock + 0.6;
                    self.play_sfx(host, SFX_FLIP_RESET, SND_FLIP_RESET, 0.5, 1.0, 0.15);
                }
                if let Some(extra) = h.extra_hit_vel {
                    if extra.length() > 50.0 {
                        host.log(&format!("ball hit by {}: extra impulse", self.car_kind.name()));
                    }
                }
                let extra_speed = h.extra_hit_vel.map(|v| v.length()).unwrap_or(0.0);
                let vol = (0.45 + 0.5 * (extra_speed / 1500.0).min(1.0)).clamp(0.0, 1.0);
                self.play_sfx(host, SFX_BALL_HIT, SND_BALL_HIT, vol, 1.0, 0.10);
            }
            self.ball = Some(ball);
            self.spin_ball_visual(dt);
        }

        self.update_arena_boost_pads(&mut car, host);

        if !was_supersonic && car.is_supersonic {
            self.play_sfx(host, SFX_SUPERSONIC, SND_SUPERSONIC, 0.7, 1.0, 0.5);
        }

        if car.is_on_ground {
            self.last_ground = (car.pos, car.rot);
            self.air_time = 0.0;
        } else {
            self.air_time += dt;
            let below_hard = car.pos.z < self.last_ground.0.z - FALL_HARD_DROP_UU;
            let below_soft_too_long = self.air_time > FALL_AIR_LIMIT_S && car.pos.z < self.last_ground.0.z - FALL_SOFT_DROP_UU;
            if below_hard || below_soft_too_long {
                self.car = Some(car);
                self.arena_recover_car(host, if below_hard { "fell out of the world" } else { "long fall" });
                if let Some(c) = self.car.as_ref() {
                    self.prev_car = (c.pos, c.rot);
                    self.cur_car = (c.pos, c.rot);
                }
                return;
            }
        }

        self.prev_car = self.cur_car;
        self.cur_car = (car.pos, car.rot);
        self.car = Some(car);
    }

    fn update_arena_boost_pads(&mut self, car: &mut CarState, host: &dyn Host) {
        // respawn timers
        for pad in self.arena_pads.iter_mut() {
            if !pad.2 && self.clock >= pad.3 {
                pad.2 = true;
            }
        }
        let car_xy = Vec3::new(car.pos.x, car.pos.y, 0.0);
        let mut picked: Option<BoostPadKind> = None;
        for pad in self.arena_pads.iter_mut() {
            if !pad.2 {
                continue;
            }
            let radius = match pad.1 {
                BoostPadKind::Big => 160.0,
                BoostPadKind::Small => 100.0,
            };
            let d = car_xy - pad.0;
            if d.x * d.x + d.y * d.y <= radius * radius {
                if car.boost.amount < BOOST_MAX {
                    let add = match pad.1 {
                        BoostPadKind::Big => BOOST_AMOUNT_BIG,
                        BoostPadKind::Small => BOOST_AMOUNT_SMALL,
                    };
                    car.boost.amount = (car.boost.amount + add).min(BOOST_MAX);
                    pad.2 = false;
                    let delay = match pad.1 {
                        BoostPadKind::Big => 10.0,
                        BoostPadKind::Small => 4.0,
                    };
                    picked = Some(pad.1);
                    pad.3 = self.clock + delay;
                }
            }
        }
        if let Some(kind) = picked {
            let pitch = match kind {
                BoostPadKind::Big => 1.0,
                BoostPadKind::Small => 1.15,
            };
            self.play_sfx(host, SFX_PAD_PICKUP, SND_PAD_PICKUP, 0.6, pitch, 0.10);
        }
    }

    fn arena_goal_check(&mut self, host: &dyn Host) {
        if self.arena_goal_pending {
            return;
        }
        let Some(ball) = self.ball.as_ref() else { return };
        // debug
        // host.log(&format!("ball pos {:?}", ball.pos));
        let hl = SoccarArena::FIELD_HALF_LENGTH;
        let ghw = SoccarArena::GOAL_HALF_WIDTH;
        let gh = SoccarArena::GOAL_HEIGHT;
        if ball.pos.x.abs() > hl && ball.pos.y.abs() < ghw && ball.pos.z < gh {
            // scoring side: ball into +X goal scores for blue? Task: ball into +X goal scores for car/blue? 
            if ball.pos.x > 0.0 {
                self.arena_score_blue += 1;
            } else {
                self.arena_score_orange += 1;
            }
            host.log(&format!(
                "goal: blue {} - {} orange",
                self.arena_score_blue, self.arena_score_orange
            ));
            if !self.settings.game_mode_free_play() {
                self.play_sfx(host, SFX_GOAL, SND_GOAL, 0.8, 1.0, 0.5);
            }
            self.arena_goal_pending = true;
            self.arena_goal_time = self.clock + 1.2;
        }
    }

    fn arena_goal_timer(&mut self, host: &dyn Host) {
        if !self.arena_goal_pending {
            return;
        }
        if self.clock < self.arena_goal_time {
            return;
        }
        // kickoff reset (keep score, keep current mode)
        self.arena_goal_reset(host);
    }

    fn step_car_mode(&mut self, host: &dyn Host, frame: &FrameInput, controls: Option<CarControls>) {
        let dt = self.cfg.tick_dt();
        let seconds = frame.seconds.clamp(0.0, 0.5);
        self.accumulator += seconds;
        let adapter = WorldAdapter::new(host);
        let hitbox = self.car_kind.hitbox();
        let mut ticks = 0;
        while self.accumulator >= dt as f64 && ticks < MAX_TICKS_PER_FRAME {
            self.accumulator -= dt as f64;
            ticks += 1;
            self.tick += 1;
            let c = match controls {
                Some(c) => c,
                None => {
                    let grounded = self.car.as_ref().map_or(true, |c| c.is_on_ground);
                    self.read_controls(frame, grounded)
                }
            };
            self.last_controls = c;
            self.simulate_tick(&adapter, &c, dt, &hitbox);
        }
        if self.settings.game_mode_free_play() && self.settings.infinite_boost_on() {
            if let Some(car) = self.car.as_mut() {
                car.boost.amount = BOOST_MAX;
            }
        }
        if self.accumulator >= dt as f64 {
            self.accumulator %= dt as f64; // far behind (hitch): drop the excess
        }
    }

    /// Core config for one tick with the mod's Rocket League feel settings applied: Dodge
    /// Deadzone (`cfg.air.dodge_deadzone`) and Aerial Sensitivity (scales the air-control torque).
    fn tick_config(&self) -> MechanicsConfig {
        let mut cfg = self.cfg.clone();
        cfg.air.dodge_deadzone = self.settings.dodge_deadzone_value();
        let aerial = self.settings.aerial_sensitivity_value();
        for axis in cfg.air.air_control_torque.iter_mut() {
            *axis *= aerial;
        }
        cfg
    }

    fn simulate_tick(&mut self, adapter: &WorldAdapter, controls: &CarControls, dt: f32, hitbox: &CarHitbox) {
        let Some(mut car) = self.car.take() else { return };
        let start_pos = car.pos;
        let start_rot = car.rot;
        let was_supersonic = car.is_supersonic;
        let tick_cfg = self.tick_config();

        // Rocket League's default free air roll: powerslide + steer while airborne rolls the car
        // right for stick right, replacing yaw for that stick (roll +steer; no yaw twist with it).
        let mut tick_controls = *controls;
        if !car.is_on_ground && tick_controls.handbrake && tick_controls.roll == 0.0 && tick_controls.steer != 0.0 {
            tick_controls.roll = tick_controls.steer;
            tick_controls.yaw = 0.0;
        }

        // --- car ---
        let was_grounded = car.is_on_ground;
        step_car_with(&mut car, &tick_controls, &tick_cfg, adapter, dt);

        // --- car vs world walls / obstacles (sliding hitbox sweep) ---
        let vel_before_hull = car.vel;
        self.last_hit = self.resolve_car_hull(adapter, &mut car, start_pos, start_rot, hitbox, was_grounded, &tick_cfg);

        // One-shot SFX.
        if was_grounded && controls.jump && !car.is_on_ground {
            self.play_sfx(adapter.host, SFX_JUMP, SND_JUMP, 0.5, 1.0, 0.12);
        }
        if !was_grounded && car.is_on_ground {
            self.play_sfx(adapter.host, SFX_LAND, SND_LAND, 0.45, 1.0, 0.15);
        }
        if let Some((_, normal)) = self.last_hit {
            let into = -vel_before_hull.dot(normal);
            if into > 350.0 {
                self.play_sfx(adapter.host, SFX_WALL_HIT, SND_WALL_HIT, 0.5, 1.0, 0.12);
            }
        }

        // --- ball ---
        if let Some(mut ball) = self.ball.take() {
            step_ball_with(&mut ball, &tick_cfg, adapter, dt);
            // --- ball vs car hitbox (with RocketSim's extra hit impulse) ---
            let tick = self.tick;
            let hit = collide_car_ball(&mut car, &mut ball, hitbox, &tick_cfg, &mut self.hit_tracker, tick);
            if let Some(h) = hit {
                if h.flip_reset {
                    adapter.host.log("flip reset");
                    self.flip_reset_flash_until = self.clock + 0.6;
                    self.play_sfx(adapter.host, SFX_FLIP_RESET, SND_FLIP_RESET, 0.5, 1.0, 0.15);
                }
                if let Some(extra) = h.extra_hit_vel {
                    if extra.length() > 50.0 {
                        let bg = adapter.to_game(ball.pos);
                        self.say(
                            adapter.host,
                            format!(
                                "ball hit by {}: extra impulse ({:.0}, {:.0}, {:.0}) uu/s, ball speed {:.0} uu/s at ({:.2}, {:.2}, {:.2}) m",
                                self.car_kind.name(),
                                nz(extra.x),
                                nz(extra.y),
                                nz(extra.z),
                                ball.vel.length(),
                                nz(bg[0]),
                                nz(bg[1]),
                                nz(bg[2])
                            ),
                        );
                    }
                }
                let extra_speed = h.extra_hit_vel.map(|v| v.length()).unwrap_or(0.0);
                let vol = (0.45 + 0.5 * (extra_speed / 1500.0).min(1.0)).clamp(0.0, 1.0);
                self.play_sfx(adapter.host, SFX_BALL_HIT, SND_BALL_HIT, vol, 1.0, 0.10);
            }
            self.ball = Some(ball);
            self.spin_ball_visual(dt);
        }

        // --- ground bookkeeping, fall recovery ---
        if !was_supersonic && car.is_supersonic {
            self.play_sfx(adapter.host, SFX_SUPERSONIC, SND_SUPERSONIC, 0.7, 1.0, 0.5);
        }
        if car.is_on_ground {
            self.last_ground = (car.pos, car.rot);
            self.air_time = 0.0;
        } else {
            self.air_time += dt;
            let below_hard = car.pos.z < self.last_ground.0.z - FALL_HARD_DROP_UU;
            let below_soft_too_long = self.air_time > FALL_AIR_LIMIT_S && car.pos.z < self.last_ground.0.z - FALL_SOFT_DROP_UU;
            // Drove / fell off the map edge: well below the last ground and there is no walkable
            // surface anywhere below (only void), so recover instead of falling for seconds.
            let into_the_void = !below_hard
                && !below_soft_too_long
                && self.air_time > FALL_VOID_MIN_AIR_S
                && car.pos.z < self.last_ground.0.z - FALL_VOID_DROP_UU
                && !adapter
                    .raycast(car.pos, Vec3::NEG_Z, FALL_VOID_PROBE_DOWN_UU)
                    .is_some_and(|hit| hit.normal.z >= 0.5);
            if below_hard || below_soft_too_long || into_the_void {
                self.car = Some(car);
                self.recover_car(
                    adapter.host,
                    if below_hard || into_the_void { "fell out of the world" } else { "long fall" },
                );
                if let Some(c) = self.car.as_ref() {
                    self.prev_car = (c.pos, c.rot);
                    self.cur_car = (c.pos, c.rot);
                }
                return;
            }
        }

        self.prev_car = self.cur_car;
        self.cur_car = (car.pos, car.rot);
        self.car = Some(car);
    }

    /// How far above the car origin the body-collision probes start while driving (uu). Kerbs,
    /// stairs and low lips below this height are left to the core ground probe (which reaches
    /// `30 uu` up and snaps the car onto them) instead of blocking it like a wall; anything taller
    /// blocks. 26 uu = 26 cm: real kerbs/stairs are ~15-18 cm.
    const HULL_STEP_CLEARANCE_UU: f32 = 26.0;
    /// How far the body sweep stays off a wall it is sliding along (uu).
    const HULL_SKIN_UU: f32 = 0.05;

    /// Sweep the hitbox corners along the car's displacement and slide along whatever walls /
    /// props / ceilings are in the way.
    ///
    /// While driving, the probes are lifted to [`Self::HULL_STEP_CLEARANCE_UU`] so low steps are
    /// climbed by the core ground probe instead of stopping the car; in the air the true hitbox
    /// corners are swept. On contact the car advances to the surface and the rest of the
    /// displacement is projected onto it (up to 3 slides), so hitting a wall at an angle slides
    /// along it instead of stopping dead, and the velocity component into the surface is removed.
    /// Floors / drivable slopes are skipped: the core ground model owns those. Returns the first
    /// contact (fraction along the displacement, normal, core frame).
    fn resolve_car_hull<W: CollisionWorld>(
        &self,
        world: &W,
        car: &mut CarState,
        prev_pos: Vec3,
        prev_rot: Quat,
        hitbox: &CarHitbox,
        grounded: bool,
        cfg: &MechanicsConfig,
    ) -> Option<(f32, Vec3)> {
        let delta = car.pos - prev_pos;
        let total = delta.length();
        if total < 1e-4 {
            return None;
        }
        let mut probes = [Vec3::ZERO; 8];
        for (out, mut local) in probes.iter_mut().zip(hitbox.local_corners()) {
            local.z = if grounded {
                local.z.max(Self::HULL_STEP_CLEARANCE_UU)
            } else {
                local.z.max(2.0)
            };
            *out = prev_rot * local;
        }

        let mut pos = prev_pos;
        let mut remaining = delta;
        let mut travelled = 0.0f32;
        let mut first: Option<(f32, Vec3)> = None;
        for _ in 0..3 {
            let rem = remaining.length();
            if rem < 1e-4 {
                break;
            }
            let dir = remaining / rem;
            let mut best: Option<(f32, Vec3)> = None;
            for p in &probes {
                let Some(hit) = world.raycast(pos + *p, dir, rem + Self::HULL_SKIN_UU) else { continue };
                // Floors, ramps and drivable slopes belong to the core ground model (which climbs
                // whatever is within its probe reach). While driving, downward-facing normals are
                // ignored too: at the bottom of a slope the lifted corner probes can poke into
                // the flat ground / terrain seams ahead and come back with a "ceiling" normal,
                // which used to clamp the car and kill its speed at every slope-to-flat
                // transition. Ceilings still block the airborne hitbox.
                if hit.normal.z >= 0.5 || (grounded && hit.normal.z < -0.5) {
                    continue;
                }
                let f = (hit.distance / rem).clamp(0.0, 1.0);
                // A probe that starts touching a surface only counts when moving into it.
                if f <= 0.0 && remaining.dot(hit.normal) >= 0.0 {
                    continue;
                }
                if best.map_or(true, |(bf, _)| f < bf) {
                    best = Some((f, hit.normal));
                }
            }
            let Some((f, n)) = best else {
                pos += remaining;
                break;
            };
            if first.is_none() {
                first = Some(((travelled + rem * f) / total, n));
            }
            let n = n.normalize_or_zero();
            pos += dir * (rem * f);
            travelled += rem * f;
            // Step off the surface so the next sweep starts free, then slide the rest along it.
            pos += n * Self::HULL_SKIN_UU;
            let rest = dir * (rem * (1.0 - f));
            remaining = rest - n * rest.dot(n);
        }
        car.pos = pos;
        if let Some((_, n)) = first {
            let n = n.normalize_or_zero();
            // try_stick_to_wall on grounded wall hits.
            let mut stuck = false;
            if grounded {
                stuck = try_stick_to_wall(car, n, cfg);
            }
            if !stuck {
                let vn = car.vel.dot(n);
                if vn < 0.0 {
                    car.vel -= n * vn;
                }
                // Wall scrape turn...
                let up = car.up().normalize_or_zero();
                let up = if up == Vec3::ZERO { Vec3::Z } else { up };
                if n.dot(up).abs() < 0.5 {
                    let fwd = car.rot * Vec3::X;
                    let f_par = fwd - n * fwd.dot(n);
                    if f_par.length() > 0.25 {
                        let ang = fwd.cross(f_par).dot(up).atan2(fwd.dot(f_par));
                        if ang.abs() > 1e-4 {
                            let d = ang.clamp(-Self::HULL_SCRAPE_TURN_RAD, Self::HULL_SCRAPE_TURN_RAD);
                            car.rot = (Quat::from_axis_angle(up, d) * car.rot).normalize();
                        }
                    }
                }
            }
        }
        first
    }

    /// Most the heading may turn toward a wall it is scraping along in one tick (rad, 0.10 rad at
    /// 120 Hz = 12 rad/s: a 45° hit lines up with the wall in about 0.07 s).
    const HULL_SCRAPE_TURN_RAD: f32 = 0.10;

    /// Camera heading follow rate at Stiffness 0.0 and 1.0 (1/s): 0 = loose, slow swing behind
    /// the car; 1 = locked to it. Default stiffness 0.5 gives ~10/s (about a 0.1 s catch-up).
    const CAMERA_FOLLOW_RATE_MIN: f32 = 1.5;
    const CAMERA_FOLLOW_RATE_MAX: f32 = 40.0;
    /// Vertical camera anchor smoothing rate (1/s): eases the view through landings and steps.
    const CAM_VERTICAL_RATE: f32 = 22.0;
    /// A vertical jump larger than this (core uu, 3 m: recovery / teleport) snaps the camera anchor
    /// instead of gliding, so the view does not swoop across the map.
    const CAM_TELEPORT_SNAP_UU: f32 = 300.0;
    /// Drawn car orientation follow rate (1/s): a landing snaps the physics orientation upright
    /// in one tick; the mesh eases into it over ~0.1 s.
    const DRAW_ROT_RATE: f32 = 18.0;

    /// Chase camera + HUD + skater-streaming follow for the current frame.
    fn fill_car_output(&mut self, host: &dyn Host, frame: &FrameInput, out: &mut Output) {
        let Some(car) = self.car.clone() else { return };
        let units = Units::STOCK;
        let dt = self.cfg.tick_dt() as f64;
        let alpha = (self.accumulator / dt).clamp(0.0, 1.0) as f32;
        let pos = self.prev_car.0.lerp(self.cur_car.0, alpha);
        let rot = self.prev_car.1.slerp(self.cur_car.1, alpha);
        let frame_dt = frame.seconds.clamp(0.0, 0.1) as f32;

        // --- Rocket League camera: car cam or ball cam, with the Camera settings applied ---
        // Car heading = forward projected on the horizontal plane. When the car points (nearly)
        // straight up/down the projection is too short to use, so the camera keeps its current
        // heading until the car tilts away again (no snap / flip through vertical).
        let fwd3 = rot * Vec3::X;
        let flat = Vec3::new(fwd3.x, fwd3.y, 0.0);
        let car_heading = if flat.length_squared() > 0.04 { Some(flat.normalize()) } else { None };

        // Orbit target: ball cam (toggled on and a ball exists) puts the camera opposite the ball
        // and looks at it; car cam trails the car's heading. `target_dir` is the horizontal
        // direction the view should point (camera → car / ball).
        let ball_target = if self.ball_cam { self.ball.as_ref().map(|b| b.pos) } else { None };
        let target_dir = match ball_target {
            Some(ball_pos) => {
                let to_ball = Vec3::new(ball_pos.x - pos.x, ball_pos.y - pos.y, 0.0);
                if to_ball.length_squared() > 1.0 { Some(to_ball.normalize()) } else { car_heading }
            }
            None => car_heading,
        };

        // Stiffness: how quickly the camera heading swings behind its target — 0.0 swings loosely
        // and slowly, 1.0 is locked to the car. Exponential approach on the heading angle.
        let stiffness = self.settings.camera_stiffness_value().clamp(0.0, 1.0);
        let follow_rate = Self::CAMERA_FOLLOW_RATE_MIN
            + (Self::CAMERA_FOLLOW_RATE_MAX - Self::CAMERA_FOLLOW_RATE_MIN) * stiffness * stiffness;
        let mut cam_dir = self.cam_dir;
        let mut anchor = self.cam_anchor;
        if !self.cam_ready {
            // Entering the car / recovering / scene reset: snap behind the target, no swing.
            cam_dir = target_dir.or(car_heading).unwrap_or(Vec3::X);
            anchor = pos;
            self.cam_ready = true;
        } else {
            if let Some(target) = target_dir {
                let angle = (cam_dir.x * target.y - cam_dir.y * target.x).atan2(cam_dir.dot(target));
                if angle.abs() > 1e-5 {
                    let step = angle * (1.0 - (-follow_rate * frame_dt).exp());
                    let (s, c) = step.sin_cos();
                    cam_dir = Vec3::new(cam_dir.x * c - cam_dir.y * s, cam_dir.x * s + cam_dir.y * c, 0.0);
                }
                cam_dir = if cam_dir.length_squared() > 1e-6 { cam_dir.normalize() } else { target };
            }
            // Horizontal follow is direct (no lag at speed); vertically the anchor eases toward
            // the car so landings, drops and kerb step-ups glide instead of snapping the view.
            anchor.x = pos.x;
            anchor.y = pos.y;
            let dz = pos.z - anchor.z;
            if dz.abs() > Self::CAM_TELEPORT_SNAP_UU {
                anchor.z = pos.z;
            } else {
                anchor.z += dz * (1.0 - (-Self::CAM_VERTICAL_RATE * frame_dt).exp());
            }
        }
        self.cam_dir = cam_dir;
        self.cam_anchor = anchor;
        let horiz = car_heading.unwrap_or(cam_dir);

        // Right-stick swivel turns the camera around the car (+ = look right).
        let mut dir = cam_dir;
        if self.cam_swivel != 0.0 {
            dir = Quat::from_rotation_z(self.cam_swivel) * dir;
        }
        let distance = self.settings.camera_distance_value();
        let height = self.settings.camera_height_value();
        let eye_core = anchor + Vec3::Z * height - dir * distance;
        let fwd_core = match ball_target {
            Some(ball_pos) => (ball_pos - eye_core).normalize_or_zero(),
            None => {
                // Camera Angle: negative values tilt the view down (-3 = 3 degrees below level).
                let down = (-self.settings.camera_angle_value()).max(0.0).to_radians();
                dir * down.cos() - Vec3::Z * down.sin()
            }
        };
        let fwd_core = if fwd_core.length_squared() > 1e-6 { fwd_core.normalize() } else { dir };
        // Rocket League FOV is horizontal; the host takes the vertical FOV for the view's aspect.
        let aspect = if frame.aspect.is_finite() && frame.aspect > 0.1 { frame.aspect } else { 16.0 / 9.0 };
        let hfov_half = self.settings.camera_fov_value().to_radians() * 0.5;
        let vfov = 2.0 * (hfov_half.tan() / aspect).atan();

        let mut eye_g = units.pos_to_engine_yup(eye_core);
        let fwd_g = units.dir_to_engine_yup(fwd_core);
        if self.settings.world == 0 {
            eye_g[0] += ARENA_ORIGIN_M[0];
            eye_g[1] += ARENA_ORIGIN_M[1];
            eye_g[2] += ARENA_ORIGIN_M[2];
        }

        out.possess = true;
        out.eye = eye_g;
        out.forward = fwd_g;
        out.fov_y_degrees = vfov.to_degrees();
        let mut focus_g = units.pos_to_engine_yup(pos);
        if self.settings.world == 0 {
            focus_g[0] += ARENA_ORIGIN_M[0];
            focus_g[1] += ARENA_ORIGIN_M[1];
            focus_g[2] += ARENA_ORIGIN_M[2];
        }
        out.focus = focus_g;
        out.capture_mouse = false;
        out.crosshair = false;

        // HUD line (<= 63 bytes after the C copy).
        let speed = car.vel.length();
        let name = self.car_kind.name();
        let boost = car.boost.amount.round() as i32;
        let mut hud = if self.settings.world == 0 {
            let mut h = if self.settings.game_mode_free_play() {
                format!("FREE PLAY  Boost {}%  {:.0} uu/s", boost, speed)
            } else {
                format!(
                    "BLU {} - {} ORG  Boost {}%  {:.0} uu/s",
                    self.arena_score_blue, self.arena_score_orange, boost, speed
                )
            };
            if car.is_supersonic {
                h.push_str("  SUP");
            }
            h
        } else {
            let mut h = format!("{}  {:.0} uu/s ({:.1} m/s)  Boost {}%", name, speed, units.meters_per_second(speed), boost);
            if car.is_supersonic {
                h.push_str("  SUPERSONIC");
            }
            h
        };
        if hud.len() > 63 {
            let mut cut = 63;
            while !hud.is_char_boundary(cut) {
                cut -= 1;
            }
            hud.truncate(cut);
        }
        out.hud = hud;

        // RL-style 2D HUD (degrades to the string above on hosts without draw_rect).
        if self.draw_hud_2d(host, frame, &car) {
            out.hud.clear();
        }

        // Hidden skater follows on the ground so the world streams around the car (like bhop).
        if out.place.is_none() && !frame.held && car.is_on_ground {
            let d = car.pos - self.last_place;
            let dist2 = d.x * d.x + d.y * d.y;
            if dist2 > FOLLOW_DISTANCE_UU * FOLLOW_DISTANCE_UU && self.clock - self.last_place_time >= FOLLOW_INTERVAL_S {
                let mut at = units.pos_to_engine_yup(car.pos);
                if self.settings.world == 0 {
                    at[0] += ARENA_ORIGIN_M[0];
                    at[1] += ARENA_ORIGIN_M[1];
                    at[2] += ARENA_ORIGIN_M[2];
                }
                let mut f = units.dir_to_engine_yup(horiz);
                let fl = (f[0] * f[0] + f[2] * f[2]).sqrt();
                if fl > 1e-4 {
                    f = [f[0] / fl, 0.0, f[2] / fl];
                } else {
                    f = [0.0, 0.0, 1.0];
                }
                out.place = Some(Placement { at, forward: f });
                self.last_place = car.pos;
                self.last_place_time = self.clock;
            }
        }
    }

    // ---------------------------------------------------------------------------------------------
    // Hidden-run test script
    // ---------------------------------------------------------------------------------------------

    fn run_test(&mut self, host: &dyn Host, frame: &FrameInput) {
        let Some(kind) = self.test.kind else { return };
        let t = self.clock;
        if !self.test.spawned_car && t >= 0.2 {
            self.spawn_car(host, frame);
            self.test.spawned_car = true;
        }
        if self.mode == Mode::Skater && self.car.is_some() && self.test.spawned_car && !self.test.entered && t >= 0.5 {
            self.test.entered = self.enter_car(host);
        }
        if self.mode == Mode::Car {
            match kind {
                TestKind::Drive => {
                    let jump = (1.5..1.66).contains(&t) || (2.2..2.32).contains(&t);
                    let mut c = CarControls { throttle: 1.0, boost: true, jump, ..Default::default() };
                    if (2.2..2.32).contains(&t) {
                        c.pitch = -1.0; // second jump with direction = forward dodge
                    }
                    self.test_controls = Some(c);
                    if t >= 6.0 && !self.test.exited {
                        self.exit_requested = true;
                    }
                }
                TestKind::Ball => {
                    if !self.test.spawned_ball && t >= 0.8 {
                        self.spawn_ball(host, frame);
                        self.test.spawned_ball = true;
                    }
                    let c = if (0.9..3.2).contains(&t) {
                        CarControls { throttle: 1.0, boost: true, ..Default::default() }
                    } else {
                        CarControls::default()
                    };
                    self.test_controls = Some(c);
                    if t >= 4.2 && !self.test.exited {
                        self.exit_requested = true;
                    }
                }
                TestKind::Spawn => {
                    self.test_controls = Some(CarControls::default());
                    if t >= 1.2 && !self.test.exited {
                        self.exit_requested = true;
                    }
                }
                TestKind::Keys => {
                    // No CarControls override: `scripted_frame` feeds the real `read_controls`.
                    self.test_controls = None;
                    if t >= 6.5 && !self.test.exited {
                        self.exit_requested = true;
                    }
                }
                TestKind::Tour => {
                    self.test_controls = None;
                    if t >= 11.2 && !self.test.exited {
                        self.exit_requested = true;
                    }
                }
            }
        }
        if t >= self.test.next_report {
            self.test.next_report = t + 0.5;
            self.report(host);
        }
    }

    fn report(&self, host: &dyn Host) {
        let adapter = WorldAdapter::new(host);
        let mut line = format!("t {:.2} mode={}", self.clock, if self.mode == Mode::Car { "car" } else { "skater" });
        if let Some(car) = &self.car {
            let g = adapter.to_game(car.pos);
            line.push_str(&format!(
                " car={} pos=({:.2},{:.2},{:.2})m speed={:.0} uu/s ({:.2} m/s) boost={:.0} ground={} vel=({:.0},{:.0},{:.0})",
                self.car_kind.name(),
                nz(g[0]),
                nz(g[1]),
                nz(g[2]),
                car.vel.length(),
                car.vel.length() * 0.01,
                car.boost.amount,
                car.is_on_ground as u8,
                car.vel.x,
                car.vel.y,
                car.vel.z
            ));
        } else {
            line.push_str(" car=-");
        }
        if let Some(ball) = &self.ball {
            let g = adapter.to_game(ball.pos);
            line.push_str(&format!(
                " ball=({:.2},{:.2},{:.2})m bvel=({:.0},{:.0},{:.0}) uu/s",
                nz(g[0]),
                nz(g[1]),
                nz(g[2]),
                ball.vel.x,
                ball.vel.y,
                ball.vel.z
            ));
        }
        line.push_str(&format!(" tick={} acc={:.4}", self.tick, self.accumulator));
        self.say(host, line);
    }
}
