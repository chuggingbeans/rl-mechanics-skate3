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

const SETTING_COUNT: usize = 3;

#[repr(transparent)]
struct SyncSettings([S3PluginSetting; SETTING_COUNT]);
// SAFETY: the pointers point to 'static C string literals and are never mutated.
unsafe impl Sync for SyncSettings {}

macro_rules! cstr_ptr {
    ($bytes:literal) => {
        concat!($bytes, "\0").as_ptr() as *const c_char
    };
}

static SETTINGS: SyncSettings = SyncSettings([
    S3PluginSetting {
        key: cstr_ptr!("car"),
        title: cstr_ptr!("Car"),
        values: cstr_ptr!("Octane\nDominus"),
        default_index: 0,
    },
    S3PluginSetting {
        key: cstr_ptr!("start_boost"),
        title: cstr_ptr!("Start Boost"),
        values: cstr_ptr!("100\n33"),
        default_index: 0,
    },
    S3PluginSetting {
        key: cstr_ptr!("camera"),
        title: cstr_ptr!("Chase Camera"),
        values: cstr_ptr!("Close\nNormal\nFar"),
        default_index: 1,
    },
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
        };
        ptr::copy_nonoverlapping(host as *const u8, &mut full as *mut S3PluginHost as *mut u8, copy_n);
        let has_draw = copy_n >= std::mem::size_of::<S3PluginHost>() && full.draw_mesh.is_some();
        let draw_report = if has_draw { "mesh draw" } else { "no draw hook (older game)" };
        let test = cstr_to_string(full.test);
        let ffi_host = FfiHost { host: full };
        let game = Game::new(&test);
        let instance = Box::new(Instance { game, host: ffi_host });
        instance.host.say(&format!(
            "rl-mechanics plugin {} ready: Skate 3 CE plugin ABI {}, 1 uu = 0.01 m, 120 Hz, {}; controls: spawn car F5/D-pad Up, ball F6/D-pad Down, enter/exit F/Y, switch car F7, boost Shift/X/RB, jump Space/A, handbrake C/B, roll Q/E or D-pad L/R{}",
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

        assert_eq!(size_of::<S3PluginHost>(), 64);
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
        assert_eq!(keys, ["car", "start_boost", "camera"]);
        let values: Vec<String> = settings.iter().map(|s| unsafe { CStr::from_ptr(s.values) }.to_string_lossy().into_owned()).collect();
        assert_eq!(values, ["Octane\nDominus", "100\n33", "Close\nNormal\nFar"]);
        assert_eq!(settings.iter().map(|s| s.default_index).collect::<Vec<_>>(), [0, 0, 1]);
    }
}
