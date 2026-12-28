//! # rl_mechanics_skate3
//!
//! Skate 3 Community Edition plugin adapter for [`rl_mechanics`]. Built as
//! `rl_mechanics_skate3.dll` and shipped as `mod/plugin.dll` inside a plugin `.sce` pack
//! (`RocketLeague.sce`).
//!
//! The engine-agnostic framework lives in its own repository:
//! <https://github.com/chuggingbeans/rl-mechanics>.
//!
//! * [`abi`] — the C ABI v1 table (`S3PluginApi`, `s3_plugin_api`) and the exported callbacks.
//! * [`host`] — [`Host`] (the game's `sweep`/`log`) and [`host::WorldAdapter`] implementing the
//!   core's `CollisionWorld` in the game's metres / +Y-up frame.
//! * [`game`] — the plugin's state machine (skater vs car mode, spawning, entering/exiting,
//!   120 Hz ticks, hitbox hull collision, ball hits, chase camera, HUD, hidden test script).

pub mod abi;
pub mod game;
pub mod host;

pub use abi::{
    s3_plugin_api, S3PluginApi, S3PluginFrame, S3PluginHit, S3PluginHost, S3PluginOutput, S3PluginSetting, PLUGIN_VERSION,
    S3PLUGIN_ABI_VERSION, S3PLUGIN_ENTRY,
};
pub use game::{CarChoice, FrameInput, Game, Output, Placement, Settings, ARENA_ORIGIN_M};
pub use host::{Host, SweepHit, WorldAdapter};
