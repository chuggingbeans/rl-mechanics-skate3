//! Skate 3 Community Edition plugin ABI v1 (`skate3/modding/plugin_abi.h`).
//!
//! The game loads `mod/plugin.dll`, calls its exported `s3_plugin_api(1)` to get the
//! [`S3PluginApi`] table, creates one instance per process and calls `frame` once per presented
//! frame. Everything here is plain C data; the actual gameplay lives in [`crate::game::Game`].
//!
//! Layout is checked against the C header by `abi_layout` tests (sizes and offsets taken from
//! MSVC compiling `plugin_abi.h`).

use std::ffi::{c_char, c_int, c_void, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;

use crate::game::{FrameInput, Game, Output, Placement};
use crate::host::{Host, SweepHit};

/// ABI version implemented by the game build this crate targets (`S3PLUGIN_ABI_VERSION`).
pub const S3PLUGIN_ABI_VERSION: u32 = 1;
/// Entry point name the game looks up (`S3PLUGIN_ENTRY`).
pub const S3PLUGIN_ENTRY: &str = "s3_plugin_api";

// ---------------------------------------------------------------------------------------------
// C-layout structs (modding/include/skate3/modding/plugin_abi.h)
// ---------------------------------------------------------------------------------------------

/// `S3PluginHit`: one hit of the game's world collision.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct S3PluginHit {
    pub fraction: f32,
    pub position: [f32; 3],
    pub normal: [f32; 3],
}

pub type S3LogFn = Option<unsafe extern "C" fn(context: *mut c_void, line: *const c_char)>;
pub type S3SweepFn =
    Option<unsafe extern "C" fn(context: *mut c_void, a: *const f32, b: *const f32, radius: f32, hit: *mut S3PluginHit) -> c_int>;
pub type S3DrawMeshFn = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        mesh: *const c_char,
        position: *const f32,
        rotation: *const f32,
        scale: *const f32,
    ) -> c_int,
>;

pub type S3SoundStartFn = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        name: *const c_char,
        volume: f32,
        pitch: f32,
        looped: c_int,
    ) -> u32,
>;
pub type S3SoundUpdateFn = Option<
    unsafe extern "C" fn(context: *mut c_void, id: u32, volume: f32, pitch: f32),
>;
pub type S3SoundStopFn = Option<unsafe extern "C" fn(context: *mut c_void, id: u32)>;
pub type S3DrawRectFn = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rgba: u32,
        corner_radius: f32,
    ) -> c_int,
>;
pub type S3DrawTextFn = Option<
    unsafe extern "C" fn(
        context: *mut c_void,
        text: *const c_char,
        x: f32,
        y: f32,
        size: f32,
        rgba: u32,
        align: c_int,
    ),
>;

/// `S3PluginHost`: what the game offers the plugin (valid while it is loaded).
///
/// `pack_dir`, `data_dir`, `test` are the ABI v1 fields; `draw_mesh` was appended after ABI v1 (a
/// game from before it passes a 56-byte host, so only read up to `size`).
#[repr(C)]
#[derive(Clone, Copy)]
pub struct S3PluginHost {
    pub abi_version: u32,
    pub size: u32,
    pub context: *mut c_void,
    pub log: S3LogFn,
    pub sweep: S3SweepFn,
    pub pack_dir: *const c_char,
    pub data_dir: *const c_char,
    pub test: *const c_char,
    pub draw_mesh: S3DrawMeshFn,
    pub sound_start: S3SoundStartFn,
    pub sound_update: S3SoundUpdateFn,
    pub sound_stop: S3SoundStopFn,
    pub draw_rect: S3DrawRectFn,
    pub draw_text: S3DrawTextFn,
}

/// `S3PluginSetting`: one row of the mod's page.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct S3PluginSetting {
    pub key: *const c_char,
    pub title: *const c_char,
    pub values: *const c_char,
    pub default_index: u32,
}

/// `S3PluginFrame`: the game's frame as the plugin sees it.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct S3PluginFrame {
    pub size: u32,
    pub scene: u32,
    pub enabled: u32,
    pub allowed: u32,
    pub held: u32,
    pub hidden: u32,
    pub seconds: f64,
    pub pad_connected: u32,
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub lx: i16,
    pub ly: i16,
    pub rx: i16,
    pub ry: i16,
    pub keys: [u8; 256],
    pub mouse_dx: f32,
    pub mouse_dy: f32,
    pub wheel: f32,
    pub player: [f32; 3],
    pub camera: [f32; 3],
    pub camera_forward: [f32; 3],
    pub aspect: f32,
}

impl Default for S3PluginFrame {
    fn default() -> Self {
        Self {
            size: std::mem::size_of::<S3PluginFrame>() as u32,
            scene: 0,
            enabled: 1,
            allowed: 1,
            held: 0,
            hidden: 0,
            seconds: 1.0 / 60.0,
            pad_connected: 0,
            buttons: 0,
            left_trigger: 0,
            right_trigger: 0,
            lx: 0,
            ly: 0,
            rx: 0,
            ry: 0,
            keys: [0; 256],
            mouse_dx: 0.0,
            mouse_dy: 0.0,
            wheel: 0.0,
            player: [0.0; 3],
            camera: [0.0; 3],
            camera_forward: [0.0, 0.0, 1.0],
            aspect: 16.0 / 9.0,
        }
    }
}

/// `S3PluginOutput`: what the plugin wants this frame.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct S3PluginOutput {
    pub possess: u32,
    pub eye: [f32; 3],
    pub forward: [f32; 3],
    pub fov_y_degrees: f32,
    pub focus: [f32; 3],
    pub place: u32,
    pub place_at: [f32; 3],
    pub place_forward: [f32; 3],
    pub capture_mouse: u32,
    pub crosshair: u32,
    pub hud: [c_char; 64],
}

impl Default for S3PluginOutput {
    fn default() -> Self {
        Self {
            possess: 0,
            eye: [0.0; 3],
            forward: [0.0; 3],
            fov_y_degrees: 0.0,
            focus: [0.0; 3],
            place: 0,
            place_at: [0.0; 3],
            place_forward: [0.0; 3],
            capture_mouse: 0,
            crosshair: 0,
            hud: [0; 64],
        }
    }
}

/// `S3PluginApi`: the plugin's table, returned by [`s3_plugin_api`].
#[repr(C)]
pub struct S3PluginApi {
    pub abi_version: u32,
    pub size: u32,
    pub version: *const c_char,
    pub setting_count: u32,
    pub settings: *const S3PluginSetting,
    pub create: Option<unsafe extern "C" fn(*const S3PluginHost) -> *mut c_void>,
    pub destroy: Option<unsafe extern "C" fn(*mut c_void)>,
    pub set_setting: Option<unsafe extern "C" fn(*mut c_void, *const c_char, u32)>,
    pub frame: Option<unsafe extern "C" fn(*mut c_void, *const S3PluginFrame, *mut S3PluginOutput)>,
}

// ---------------------------------------------------------------------------------------------
// Settings rows
// ---------------------------------------------------------------------------------------------

const SETTING_COUNT: usize = 27;

#[repr(transparent)]
struct SyncSettings([S3PluginSetting; SETTING_COUNT]);
// SAFETY: the pointers point to 'static C string literals and are never mutated.
unsafe impl Sync for SyncSettings {}

macro_rules! cstr_ptr {
    ($bytes:literal) => {
        concat!($bytes, "\0").as_ptr() as *const c_char
    };
}

macro_rules! setting {
    ($key:literal, $title:literal, $values:literal, $default:literal) => {
        S3PluginSetting {
            key: cstr_ptr!($key),
            title: cstr_ptr!($title),
            values: cstr_ptr!($values),
            default_index: $default,
        }
    };
}

/// The mod's page rows (`Game Settings > Mods > Rocket League Mechanics`). Values and defaults
/// mirror the Rocket League defaults and the option tables in [`crate::game`]. Option indices are
/// button positions (0 = Cross/A, 1 = Circle/B, 2 = Square/X, 3 = Triangle/Y, 4 = L1/LB, 5 = R1/RB,
/// 6 = L3/LS, 7 = R3/RS, 8..11 = D-pad Up/Down/Left/Right; air roll rows put Unbound at 0). The pad
/// labels show the PlayStation name first with the Xbox name in brackets: a controller reports the
/// same XInput button bits for the same physical position, so the defaults are Rocket League's
/// PlayStation and Xbox bindings alike.
static SETTINGS: SyncSettings = SyncSettings([
    setting!("car", "Car", "Octane\nDominus", 0),
    setting!("start_boost", "Start Boost", "100\n33", 0),
    setting!("jump_btn", "Jump (Pad)", "Cross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right", 0),
    setting!("boost_btn", "Boost (Pad)", "Cross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right", 1),
    setting!("powerslide_btn", "Powerslide (Pad)", "Cross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right", 2),
    setting!("ball_cam_btn", "Ball Cam (Pad)", "Cross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right", 3),
    setting!(
        "air_roll_l_btn",
        "Air Roll Left (Pad)",
        "Unbound\nCross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right",
        0
    ),
    setting!(
        "air_roll_r_btn",
        "Air Roll Right (Pad)",
        "Unbound\nCross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right",
        0
    ),
    setting!("exit_btn", "Exit Car (Pad)", "Share (Back)\nL3 (LS)\nR3 (RS)\nD-pad Down", 0),
    setting!("keyboard_layout", "Keyboard", "Rocket League\nClassic (plugin)", 0),
    setting!(
        "deadzone",
        "Controller Deadzone",
        "0.00\n0.05\n0.10\n0.15\n0.20\n0.25\n0.30\n0.35\n0.40\n0.45\n0.50\n0.55\n0.60\n0.65\n0.70\n0.75",
        4
    ),
    setting!(
        "dodge_deadzone",
        "Dodge Deadzone",
        "0.10\n0.15\n0.20\n0.25\n0.30\n0.35\n0.40\n0.45\n0.50\n0.55\n0.60\n0.65\n0.70\n0.75\n0.80\n0.85\n0.90\n0.95\n1.00",
        14
    ),
    setting!(
        "steering_sensitivity",
        "Steering Sensitivity",
        "1.0\n1.1\n1.2\n1.3\n1.4\n1.5\n1.6\n1.7\n1.8\n1.9\n2.0\n2.5\n3.0\n4.0\n5.0\n6.0\n7.0\n8.0\n9.0\n10.0",
        0
    ),
    setting!(
        "aerial_sensitivity",
        "Aerial Sensitivity",
        "1.0\n1.1\n1.2\n1.3\n1.4\n1.5\n1.6\n1.7\n1.8\n1.9\n2.0\n2.5\n3.0\n4.0\n5.0\n6.0\n7.0\n8.0\n9.0\n10.0",
        0
    ),
    setting!("ball_cam", "Ball Cam", "On\nOff", 0),
    setting!("camera_fov", "Camera FOV", "60\n70\n80\n90\n95\n100\n105\n110", 3),
    setting!("camera_distance", "Camera Distance", "100\n150\n200\n250\n270\n300\n350\n400", 4),
    setting!("camera_height", "Camera Height", "40\n60\n80\n90\n100\n120\n140\n160\n200", 4),
    setting!("camera_angle", "Camera Angle", "-15\n-12\n-10\n-8\n-6\n-5\n-4\n-3\n-2\n-1\n0", 7),
    setting!(
        "camera_stiffness",
        "Camera Stiffness",
        "0.0\n0.1\n0.2\n0.3\n0.4\n0.5\n0.6\n0.7\n0.8\n0.9\n1.0",
        5
    ),
    setting!(
        "camera_swivel_speed",
        "Swivel Speed",
        "1.0\n1.5\n2.0\n2.5\n3.0\n3.5\n4.0\n4.5\n5.0\n6.0\n7.0\n8.0\n9.0\n10.0",
        3
    ),
    setting!("world", "World", "Rocket League arena\nSkate 3 map", 0),
    setting!("game_mode", "Game Mode", "Free Play\nMatch", 0),
    setting!("infinite_boost", "Infinite Boost", "On\nOff", 0),
    setting!("reset_ball_btn", "Free Play: Reset Ball (Pad)", "Cross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right", 9),
    setting!("reset_car_btn", "Free Play: Reset Car (Pad)", "Cross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right", 8),
    setting!("reset_all_btn", "Free Play: Reset All (Pad)", "Cross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right", 11),
]);

/// Version of the plugin, as a NUL-terminated header C string and a Rust `&str`.
const VERSION_C: &str = concat!(env!("CARGO_PKG_VERSION"), "\0");
pub const PLUGIN_VERSION: &str = env!("CARGO_PKG_VERSION");

#[repr(transparent)]
struct SyncApi(S3PluginApi);
// SAFETY: all fields are immutable for the process lifetime (function pointers + static table).
unsafe impl Sync for SyncApi {}

static API: SyncApi = SyncApi(S3PluginApi {
    abi_version: S3PLUGIN_ABI_VERSION,
    size: std::mem::size_of::<S3PluginApi>() as u32,
    version: VERSION_C.as_bytes().as_ptr() as *const c_char,
    setting_count: SETTING_COUNT as u32,
    settings: SETTINGS.0.as_ptr(),
    create: Some(plugin_create),
    destroy: Some(plugin_destroy),
    set_setting: Some(plugin_set_setting),
    frame: Some(plugin_frame),
});

/// The one export of `plugin.dll`: return the ABI table when the game speaks our ABI version.
///
/// # Safety
/// Called by the game (`S3PluginGetApi`). The returned pointer is a `'static` table.
#[no_mangle]
pub extern "C" fn s3_plugin_api(host_abi_version: u32) -> *const S3PluginApi {
    if host_abi_version == S3PLUGIN_ABI_VERSION {
        &API.0
    } else {
        ptr::null()
    }
}

// ---------------------------------------------------------------------------------------------
// Instance: Game + the raw host interface
// ---------------------------------------------------------------------------------------------

struct FfiHost {
    host: S3PluginHost,
}

// SAFETY: the raw host pointers are only used on the game's thread, the same thread that calls
// frame/destroy (the plugin API is single-threaded).
unsafe impl Send for FfiHost {}

impl FfiHost {
    fn say(&self, line: &str) {
        if let Some(log) = self.host.log {
            let clean: String = line.chars().map(|c| if c == '\0' { ' ' } else { c }).collect();
            if let Ok(c) = std::ffi::CString::new(clean) {
                unsafe { log(self.host.context, c.as_ptr()) };
            }
        }
    }
}

impl Host for FfiHost {
    fn log(&self, line: &str) {
        self.say(line);
    }

    fn sweep(&self, a: [f32; 3], b: [f32; 3], radius: f32) -> Option<SweepHit> {
        let sweep = self.host.sweep?;
        let mut hit = S3PluginHit::default();
        let ok = unsafe { sweep(self.host.context, a.as_ptr(), b.as_ptr(), radius, &mut hit) };
        if ok == 0 {
            return None;
        }
        Some(SweepHit { fraction: hit.fraction, position: hit.position, normal: hit.normal })
    }

    fn draw_mesh(&self, mesh: &str, position: [f32; 3], rotation: [f32; 4], scale: [f32; 3]) -> bool {
        let Some(draw) = self.host.draw_mesh else { return false };
        let Ok(mesh) = std::ffi::CString::new(mesh) else { return false };
        unsafe { draw(self.host.context, mesh.as_ptr(), position.as_ptr(), rotation.as_ptr(), scale.as_ptr()) != 0 }
    }

    fn draw_rect(&self, x: f32, y: f32, w: f32, h: f32, rgba: u32, corner_radius: f32) -> bool {
        let Some(draw) = self.host.draw_rect else { return false };
        unsafe { draw(self.host.context, x, y, w, h, rgba, corner_radius) != 0 }
    }

    fn draw_text(&self, text: &str, x: f32, y: f32, size: f32, rgba: u32, align: i32) -> bool {
        let Some(draw) = self.host.draw_text else { return false };
        let Ok(text) = std::ffi::CString::new(text) else { return false };
        unsafe { draw(self.host.context, text.as_ptr(), x, y, size, rgba, align); true }
    }

    fn sound_start(&self, name: &str, volume: f32, pitch: f32, looped: bool) -> u32 {
        let Some(start) = self.host.sound_start else { return 0 };
        let Ok(name) = std::ffi::CString::new(name) else { return 0 };
        unsafe { start(self.host.context, name.as_ptr(), volume, pitch, if looped { 1 } else { 0 }) }
    }

    fn sound_update(&self, id: u32, volume: f32, pitch: f32) -> bool {
        let Some(update) = self.host.sound_update else { return false };
        unsafe { update(self.host.context, id, volume, pitch); true }
    }

    fn sound_stop(&self, id: u32) -> bool {
        let Some(stop) = self.host.sound_stop else { return false };
        unsafe { stop(self.host.context, id); true }
    }
}

struct Instance {
    game: Game,
    host: FfiHost,
}

fn cstr_to_string(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
}

// ---------------------------------------------------------------------------------------------
// Exported callbacks
// ---------------------------------------------------------------------------------------------

unsafe extern "C" fn plugin_create(host: *const S3PluginHost) -> *mut c_void {
    let result = catch_unwind(AssertUnwindSafe(|| {
        if host.is_null() {
            return ptr::null_mut();
        }
        // ABI v1 host is 56 bytes (up to `test`); `draw_mesh` is appended after it, so read only what
        // the game's own `size` says it provides.
        let abi_version = ptr::read_unaligned(host as *const u32);
        let host_size = ptr::read_unaligned((host as *const u8).add(4) as *const u32);
        const V1_SIZE: usize = 56;
        if abi_version != S3PLUGIN_ABI_VERSION || (host_size as usize) < V1_SIZE {
            return ptr::null_mut();
        }
        let copy_n = (host_size as usize).min(std::mem::size_of::<S3PluginHost>());
        let mut full = S3PluginHost {
            abi_version,
            size: host_size,
            context: ptr::null_mut(),
            log: None,
            sweep: None,
            pack_dir: ptr::null(),
            data_dir: ptr::null(),
            test: ptr::null(),
            draw_mesh: None,
            sound_start: None,
            sound_update: None,
            sound_stop: None,
            draw_rect: None,
            draw_text: None,
        };
        ptr::copy_nonoverlapping(host as *const u8, &mut full as *mut S3PluginHost as *mut u8, copy_n);
        let has_draw = copy_n >= std::mem::size_of::<S3PluginHost>() && full.draw_mesh.is_some();
        let draw_report = if has_draw { "mesh draw" } else { "no draw hook (older game)" };
        let test = cstr_to_string(full.test);
        let ffi_host = FfiHost { host: full };
        let game = Game::new(&test);
        let instance = Box::new(Instance { game, host: ffi_host });
        instance.host.say(&format!(
            "rl-mechanics plugin {} ready: Skate 3 CE plugin ABI {}, 1 uu = 0.01 m, 120 Hz, {}; controls: spawn car F5/D-pad Up, ball F6/D-pad Down, enter car F/Y, switch car F7, exit car F/Enter/pad Back (rebindable); Rocket League pad: A jump, B boost, X powerslide, Y ball cam, stick steer/air, triggers throttle/reverse; keyboard: W/S/A/D, LMB boost, RMB jump, LShift powerslide, Space ball cam, Q/E air roll{}",
            PLUGIN_VERSION,
            S3PLUGIN_ABI_VERSION,
            draw_report,
            if test.is_empty() { String::new() } else { format!(", test \"{test}\"") }
        ));
        Box::into_raw(instance) as *mut c_void
    }));
    result.unwrap_or(ptr::null_mut())
}

unsafe extern "C" fn plugin_destroy(plugin: *mut c_void) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !plugin.is_null() {
            drop(Box::from_raw(plugin as *mut Instance));
        }
    }));
}

unsafe extern "C" fn plugin_set_setting(plugin: *mut c_void, key: *const c_char, index: u32) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if plugin.is_null() || key.is_null() {
            return;
        }
        let instance = &mut *(plugin as *mut Instance);
        let key = CStr::from_ptr(key).to_string_lossy();
        instance.game.set_setting(&key, index);
        instance.host.say(&format!("setting {key} = {index}"));
    }));
}

unsafe extern "C" fn plugin_frame(plugin: *mut c_void, input: *const S3PluginFrame, output: *mut S3PluginOutput) {
    if plugin.is_null() || input.is_null() || output.is_null() {
        return;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        let frame = ptr::read_unaligned(input);
        if (frame.size as usize) < std::mem::size_of::<S3PluginFrame>() {
            *output = S3PluginOutput::default();
            return;
        }
        let instance = &mut *(plugin as *mut Instance);
        let input = FrameInput::from(&frame);
        let mut out = Output::default();
        instance.game.frame(&instance.host as &dyn Host, &input, &mut out);
        *output = to_c_output(&out);
    }));
    if result.is_err() {
        *output = S3PluginOutput::default();
    }
}

// ---------------------------------------------------------------------------------------------
// Conversions
// ---------------------------------------------------------------------------------------------

impl From<&S3PluginFrame> for FrameInput {
    fn from(f: &S3PluginFrame) -> Self {
        Self {
            scene: f.scene,
            enabled: f.enabled != 0,
            allowed: f.allowed != 0,
            held: f.held != 0,
            hidden: f.hidden != 0,
            seconds: f.seconds,
            pad_connected: f.pad_connected != 0,
            buttons: f.buttons,
            left_trigger: f.left_trigger,
            right_trigger: f.right_trigger,
            lx: f.lx,
            ly: f.ly,
            rx: f.rx,
            ry: f.ry,
            keys: f.keys,
            player: f.player,
            camera: f.camera,
            camera_forward: f.camera_forward,
            aspect: f.aspect,
        }
    }
}

fn to_c_output(out: &Output) -> S3PluginOutput {
    let mut c = S3PluginOutput::default();
    c.possess = out.possess as u32;
    c.eye = out.eye;
    c.forward = out.forward;
    c.fov_y_degrees = out.fov_y_degrees;
    c.focus = out.focus;
    if let Some(Placement { at, forward }) = out.place {
        c.place = 1;
        c.place_at = at;
        c.place_forward = forward;
    }
    c.capture_mouse = out.capture_mouse as u32;
    c.crosshair = out.crosshair as u32;
    let bytes = out.hud.as_bytes();
    let n = bytes.len().min(c.hud.len() - 1);
    for (i, &b) in bytes[..n].iter().enumerate() {
        c.hud[i] = b as c_char;
    }
    c.hud[n] = 0;
    c
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    /// Sizes/offsets printed by MSVC compiling `modding/include/skate3/modding/plugin_abi.h`
    /// (x64). Keep in sync with the C header.
    #[test]
    fn c_abi_layout_matches_plugin_abi_h() {
        assert_eq!(size_of::<S3PluginHit>(), 28);
        assert_eq!(offset_of!(S3PluginHit, fraction), 0);
        assert_eq!(offset_of!(S3PluginHit, position), 4);
        assert_eq!(offset_of!(S3PluginHit, normal), 16);

        assert_eq!(size_of::<S3PluginHost>(), 104);
        assert_eq!(offset_of!(S3PluginHost, abi_version), 0);
        assert_eq!(offset_of!(S3PluginHost, size), 4);
        assert_eq!(offset_of!(S3PluginHost, context), 8);
        assert_eq!(offset_of!(S3PluginHost, log), 16);
        assert_eq!(offset_of!(S3PluginHost, sweep), 24);
        assert_eq!(offset_of!(S3PluginHost, pack_dir), 32);
        assert_eq!(offset_of!(S3PluginHost, data_dir), 40);
        assert_eq!(offset_of!(S3PluginHost, test), 48);
        // Appended after ABI v1 (host from before it: 56 bytes).
        assert_eq!(offset_of!(S3PluginHost, draw_mesh), 56);
        assert_eq!(offset_of!(S3PluginHost, sound_start), 64);
        assert_eq!(offset_of!(S3PluginHost, sound_update), 72);
        assert_eq!(offset_of!(S3PluginHost, sound_stop), 80);
        assert_eq!(offset_of!(S3PluginHost, draw_rect), 88);
        assert_eq!(offset_of!(S3PluginHost, draw_text), 96);

        assert_eq!(size_of::<S3PluginSetting>(), 32);
        assert_eq!(offset_of!(S3PluginSetting, key), 0);
        assert_eq!(offset_of!(S3PluginSetting, title), 8);
        assert_eq!(offset_of!(S3PluginSetting, values), 16);
        assert_eq!(offset_of!(S3PluginSetting, default_index), 24);

        assert_eq!(size_of::<S3PluginFrame>(), 360);
        assert_eq!(offset_of!(S3PluginFrame, size), 0);
        assert_eq!(offset_of!(S3PluginFrame, scene), 4);
        assert_eq!(offset_of!(S3PluginFrame, enabled), 8);
        assert_eq!(offset_of!(S3PluginFrame, allowed), 12);
        assert_eq!(offset_of!(S3PluginFrame, held), 16);
        assert_eq!(offset_of!(S3PluginFrame, hidden), 20);
        assert_eq!(offset_of!(S3PluginFrame, seconds), 24);
        assert_eq!(offset_of!(S3PluginFrame, pad_connected), 32);
        assert_eq!(offset_of!(S3PluginFrame, buttons), 36);
        assert_eq!(offset_of!(S3PluginFrame, left_trigger), 38);
        assert_eq!(offset_of!(S3PluginFrame, right_trigger), 39);
        assert_eq!(offset_of!(S3PluginFrame, lx), 40);
        assert_eq!(offset_of!(S3PluginFrame, ly), 42);
        assert_eq!(offset_of!(S3PluginFrame, rx), 44);
        assert_eq!(offset_of!(S3PluginFrame, ry), 46);
        assert_eq!(offset_of!(S3PluginFrame, keys), 48);
        assert_eq!(offset_of!(S3PluginFrame, mouse_dx), 304);
        assert_eq!(offset_of!(S3PluginFrame, mouse_dy), 308);
        assert_eq!(offset_of!(S3PluginFrame, wheel), 312);
        assert_eq!(offset_of!(S3PluginFrame, player), 316);
        assert_eq!(offset_of!(S3PluginFrame, camera), 328);
        assert_eq!(offset_of!(S3PluginFrame, camera_forward), 340);
        assert_eq!(offset_of!(S3PluginFrame, aspect), 352);

        assert_eq!(size_of::<S3PluginOutput>(), 144);
        assert_eq!(offset_of!(S3PluginOutput, possess), 0);
        assert_eq!(offset_of!(S3PluginOutput, eye), 4);
        assert_eq!(offset_of!(S3PluginOutput, forward), 16);
        assert_eq!(offset_of!(S3PluginOutput, fov_y_degrees), 28);
        assert_eq!(offset_of!(S3PluginOutput, focus), 32);
        assert_eq!(offset_of!(S3PluginOutput, place), 44);
        assert_eq!(offset_of!(S3PluginOutput, place_at), 48);
        assert_eq!(offset_of!(S3PluginOutput, place_forward), 60);
        assert_eq!(offset_of!(S3PluginOutput, capture_mouse), 72);
        assert_eq!(offset_of!(S3PluginOutput, crosshair), 76);
        assert_eq!(offset_of!(S3PluginOutput, hud), 80);

        assert_eq!(size_of::<S3PluginApi>(), 64);
        assert_eq!(offset_of!(S3PluginApi, abi_version), 0);
        assert_eq!(offset_of!(S3PluginApi, size), 4);
        assert_eq!(offset_of!(S3PluginApi, version), 8);
        assert_eq!(offset_of!(S3PluginApi, setting_count), 16);
        assert_eq!(offset_of!(S3PluginApi, settings), 24);
        assert_eq!(offset_of!(S3PluginApi, create), 32);
        assert_eq!(offset_of!(S3PluginApi, destroy), 40);
        assert_eq!(offset_of!(S3PluginApi, set_setting), 48);
        assert_eq!(offset_of!(S3PluginApi, frame), 56);
    }

    #[test]
    fn api_table_is_well_formed() {
        assert!(s3_plugin_api(0).is_null());
        assert!(s3_plugin_api(2).is_null());
        let api = unsafe { &*s3_plugin_api(1) };
        assert_eq!(api.abi_version, 1);
        assert_eq!(api.size as usize, size_of::<S3PluginApi>());
        assert_eq!(api.setting_count as usize, SETTING_COUNT);
        assert!(api.create.is_some() && api.destroy.is_some() && api.frame.is_some());
        let version = unsafe { CStr::from_ptr(api.version) }.to_str().unwrap();
        assert_eq!(version, PLUGIN_VERSION);
        let settings = unsafe { std::slice::from_raw_parts(api.settings, api.setting_count as usize) };
        let keys: Vec<String> = settings.iter().map(|s| unsafe { CStr::from_ptr(s.key) }.to_string_lossy().into_owned()).collect();
        assert_eq!(
            keys,
            [
                "car",
                "start_boost",
                "jump_btn",
                "boost_btn",
                "powerslide_btn",
                "ball_cam_btn",
                "air_roll_l_btn",
                "air_roll_r_btn",
                "exit_btn",
                "keyboard_layout",
                "deadzone",
                "dodge_deadzone",
                "steering_sensitivity",
                "aerial_sensitivity",
                "ball_cam",
                "camera_fov",
                "camera_distance",
                "camera_height",
                "camera_angle",
                "camera_stiffness",
                "camera_swivel_speed",
                "world",
                "game_mode",
                "infinite_boost",
                "reset_ball_btn",
                "reset_car_btn",
                "reset_all_btn",
            ]
        );
        let pad = "Cross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right";
        let extra = "Unbound\nCross (A)\nCircle (B)\nSquare (X)\nTriangle (Y)\nL1 (LB)\nR1 (RB)\nL3 (LS)\nR3 (RS)\nD-pad Up\nD-pad Down\nD-pad Left\nD-pad Right";
        let sens = "1.0\n1.1\n1.2\n1.3\n1.4\n1.5\n1.6\n1.7\n1.8\n1.9\n2.0\n2.5\n3.0\n4.0\n5.0\n6.0\n7.0\n8.0\n9.0\n10.0";
        let values: Vec<String> = settings.iter().map(|s| unsafe { CStr::from_ptr(s.values) }.to_string_lossy().into_owned()).collect();
        assert_eq!(
            values,
            [
                "Octane\nDominus",
                "100\n33",
                pad,
                pad,
                pad,
                pad,
                extra,
                extra,
                "Share (Back)\nL3 (LS)\nR3 (RS)\nD-pad Down",
                "Rocket League\nClassic (plugin)",
                "0.00\n0.05\n0.10\n0.15\n0.20\n0.25\n0.30\n0.35\n0.40\n0.45\n0.50\n0.55\n0.60\n0.65\n0.70\n0.75",
                "0.10\n0.15\n0.20\n0.25\n0.30\n0.35\n0.40\n0.45\n0.50\n0.55\n0.60\n0.65\n0.70\n0.75\n0.80\n0.85\n0.90\n0.95\n1.00",
                sens,
                sens,
                "On\nOff",
                "60\n70\n80\n90\n95\n100\n105\n110",
                "100\n150\n200\n250\n270\n300\n350\n400",
                "40\n60\n80\n90\n100\n120\n140\n160\n200",
                "-15\n-12\n-10\n-8\n-6\n-5\n-4\n-3\n-2\n-1\n0",
                "0.0\n0.1\n0.2\n0.3\n0.4\n0.5\n0.6\n0.7\n0.8\n0.9\n1.0",
                "1.0\n1.5\n2.0\n2.5\n3.0\n3.5\n4.0\n4.5\n5.0\n6.0\n7.0\n8.0\n9.0\n10.0",
                "Rocket League arena\nSkate 3 map",
                "Free Play\nMatch",
                "On\nOff",
                pad,
                pad,
                pad,
            ]
        );
        let d = crate::game::Settings::default();
        assert_eq!(
            settings.iter().map(|s| s.default_index as usize).collect::<Vec<_>>(),
            vec![
                d.car,
                d.start_boost,
                d.jump_btn,
                d.boost_btn,
                d.powerslide_btn,
                d.ball_cam_btn,
                d.air_roll_l_btn,
                d.air_roll_r_btn,
                d.exit_btn,
                d.keyboard_layout,
                d.deadzone,
                d.dodge_deadzone,
                d.steering_sensitivity,
                d.aerial_sensitivity,
                d.ball_cam,
                d.camera_fov,
                d.camera_distance,
                d.camera_height,
                d.camera_angle,
                d.camera_stiffness,
                d.camera_swivel_speed,
                d.world,
                d.game_mode,
                d.infinite_boost,
                d.reset_ball_btn,
                d.reset_car_btn,
                d.reset_all_btn,
            ],
            "defaults stay in sync with Settings::default()"
        );
    }

    #[test]
    fn settings_rows_match_game_option_tables_and_rl_defaults() {
        use crate::game::*;
        let rows = &SETTINGS.0;
        let row = |key: &str| {
            rows.iter()
                .find(|s| unsafe { CStr::from_ptr(s.key) }.to_str().unwrap() == key)
                .unwrap_or_else(|| panic!("missing row {key}"))
        };
        let count = |key: &str| unsafe { CStr::from_ptr(row(key).values) }.to_str().unwrap().lines().count();
        assert_eq!(count("jump_btn"), PAD_BUTTON_MASKS.len());
        assert_eq!(count("boost_btn"), PAD_BUTTON_MASKS.len());
        assert_eq!(count("powerslide_btn"), PAD_BUTTON_MASKS.len());
        assert_eq!(count("ball_cam_btn"), PAD_BUTTON_MASKS.len());
        assert_eq!(count("air_roll_l_btn"), PAD_BUTTON_MASKS.len() + 1);
        assert_eq!(count("air_roll_r_btn"), PAD_BUTTON_MASKS.len() + 1);
        assert_eq!(count("exit_btn"), EXIT_BUTTON_MASKS.len());
        assert_eq!(count("keyboard_layout"), KEYBOARD_LAYOUTS.len());
        assert_eq!(count("deadzone"), DEADZONE_VALUES.len());
        assert_eq!(count("dodge_deadzone"), DODGE_DEADZONE_VALUES.len());
        assert_eq!(count("steering_sensitivity"), SENSITIVITY_VALUES.len());
        assert_eq!(count("aerial_sensitivity"), SENSITIVITY_VALUES.len());
        assert_eq!(count("camera_fov"), FOV_VALUES.len());
        assert_eq!(count("camera_distance"), CAMERA_DISTANCE_VALUES.len());
        assert_eq!(count("camera_height"), CAMERA_HEIGHT_VALUES.len());
        assert_eq!(count("camera_angle"), CAMERA_ANGLE_VALUES.len());
        assert_eq!(count("camera_stiffness"), CAMERA_STIFFNESS_VALUES.len());
        assert_eq!(count("camera_swivel_speed"), CAMERA_SWIVEL_SPEED_VALUES.len());

        // Rocket League defaults (March 2020 v1.74 presets and stock binds).
        let d = Settings::default();
        assert_eq!(d.jump_mask(), PAD_A);
        assert_eq!(d.boost_mask(), PAD_B);
        assert_eq!(d.powerslide_mask(), PAD_X);
        assert_eq!(d.ball_cam_mask(), PAD_Y);
        assert_eq!(d.air_roll_l_mask(), 0, "air roll left unbound by default");
        assert_eq!(d.air_roll_r_mask(), 0, "air roll right unbound by default");
        assert_eq!(d.exit_mask(), PAD_BACK);
        assert!(d.rocket_league_keyboard());
        assert_eq!(d.deadzone_value(), 0.20);
        assert_eq!(d.dodge_deadzone_value(), 0.80);
        assert_eq!(d.steering_sensitivity_value(), 1.0);
        assert_eq!(d.aerial_sensitivity_value(), 1.0);
        assert!(d.ball_cam_on());
        assert_eq!(d.camera_fov_value(), 90.0);
        assert_eq!(d.camera_distance_value(), 270.0);
        assert_eq!(d.camera_height_value(), 100.0);
        assert_eq!(d.camera_angle_value(), -3.0);
        assert_eq!(d.camera_stiffness_value(), 0.5);
        assert_eq!(d.camera_swivel_speed_value(), 2.5);
    }
}
