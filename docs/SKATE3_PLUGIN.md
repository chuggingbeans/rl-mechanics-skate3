# Skate 3 CE plugin â€” design, status & requirements

Task 6 target: a **Skate 3 Community Edition plugin mod** (`RocketLeague.sce`, plugin id
`rocket-league`) that puts a Rocket League car and ball on any Skate 3 map. The engine-agnostic
mechanics live in the separate framework repository
[chuggingbeans/rl-mechanics](https://github.com/chuggingbeans/rl-mechanics); this repository holds
only the adapter, pack and docs.

## Requirements (from the user)

* Ship as a **Skate 3 Community Edition plugin mod** (like *First Person Bhop*): x64 DLL exporting
  `s3_plugin_api`, packed in an `.sce` of type `plugin`.
* **Regular skater stays the default.** When the mod is off / the player is not in a car, Skate 3
  plays exactly as normal.
* **The car and the ball can be spawned in** at will.
* **Enter the car:** walk up to the spawned car as the skater and press a button to get in â€” an
  instant hand-off (no enter animation, no cutscene). **Exit at will** back to the normal skater
  standing next to the car.
* **Works on any map**: no map data or arena mesh shipped; ground/walls/props come from the game's
  own world collision.
* Cars use their **real Rocket League hitboxes** (Octane / Dominus).
* Route chosen for now: **A â€” plugin only**, using CE plugin ABI v1; a small ABI extension (draw
  mesh) is needed upstream so the car and ball become visible (fallback B: built-in-mod fork).

## What the CE plugin ABI v1 gives us

Source: `skate3-ce-src/modding/include/skate3/modding/plugin_abi.h`,
`research/modding/PLUGINS.md`, `plugins/bhop`.

| Capability | ABI v1 |
|---|---|
| Input: pad (XInput layout), keyboard, mouse, wheel | âœ… `S3PluginFrame` |
| Player / camera positions, frame time | âœ… |
| Sphere **sweep through the world's collision** (ground, buildings, rails, props) | âœ… `host->sweep(a, b, radius, &hit)` |
| Take the player: hide + pin the skater, own camera (eye / forward / FOV), stream world around focus | âœ… `possess`, `eye`, `forward`, `fov_y_degrees`, `focus` |
| Put the skater on foot (teleport + facing) | âœ… `place`, `place_at`, `place_forward` |
| HUD text line + crosshair | âœ… (only while the plugin possesses) |
| Mod settings rows (saved, shown on Game Settings > Mods) | âœ… `S3PluginSetting` |
| Draw custom 3D meshes (car, ball) | yes - appended `draw_mesh` on `S3PluginHost` (host size 56 -> 64); ABI stays v1 |

Coordinates are the game's world: **metres, +Y up**. The framework uses **uu, +Z up** â†’ the
adapter converts with `Units`: `(x, y, z)_RL â†’ (x, z, y)_S3 * 0.01` (1 uu = 1 cm), including the
matching quaternion conjugation for orientations (`Units::rot_to_engine_yup`).

## How the plugin is built (this repository)

* `crates/rl_mechanics_skate3/src/abi.rs` â€” C-layout mirrors of `S3PluginHit`, `S3PluginHost`,
  `S3PluginSetting`, `S3PluginFrame`, `S3PluginOutput`, `S3PluginApi` (incl. appended `draw_mesh`); the exported
  `s3_plugin_api(host_abi_version)`; `create`/`destroy`/`set_setting`/`frame` callbacks with
  `catch_unwind` guards. Sizes and offsets are unit-tested against MSVC's layout of
  `plugin_abi.h` (e.g. `S3PluginFrame` 360 bytes, `player` at 316, `S3PluginApi` 64 bytes,
  `frame` at 56).
* `src/host.rs` â€” `Host` trait (`log`, `sweep`, `draw_mesh` in game coordinates) implemented over `S3PluginHost`
  (`FfiHost`) or a fake in tests. `WorldAdapter` implements the framework's `CollisionWorld`
  (`raycast` + `sweep_sphere`) on top of sphere sweeps:
  * `sweep_sphere` forwards directly to `host->sweep` and maps fraction/point/normal back to core
    coordinates;
  * `raycast` sweeps a **1 uu (1 cm) probe sphere** along the ray and compensates `distance` by
    that radius (the host has no ray query); `fraction == 0` means already touching â†’ distance 0.
* `src/game.rs` â€” the state machine (`Game`), independent of FFI:
  * **Skater mode** (default): no `possess`; listens for spawn / switch / enter edges. F5 or D-pad
    Up spawns/moves the car 3.6 m ahead on ground found with a downward sweep; F6 or D-pad Down
    spawns/resets the ball 2.6 m ahead; F7 or D-pad Left/Right switches Octane â†” Dominus;
    F/Enter/Y enters when the skater is within 2.5 m of the car's **hitbox surface**
    (`CarHitbox::signed_distance`). While on foot the ball keeps simulating (rolls/bounces); the
    car stays parked.
  * **Car mode**: `possess = 1`. A fixed 120 Hz accumulator (max 16 ticks/frame) runs
    `step_car_with` + `step_ball_with` with `WorldAdapter`, then:
    * **car hull collision**: the hitbox's 8 corners (`CarHitbox::local_corners`) are raycast
      along the car's displacement; the earliest non-floor hit (normal.z â‰¤ 0.5) clamps the car's
      position and cancels the velocity component into the wall (ceiling hits included; floors
      and shallow slopes are left to the core's ground probe). Probe origins are raised to at
      least 3 uu above the car origin (`HULL_PROBE_MIN_UP_UU`): the hitbox bottom corners sit
      2.7 uu up on the Octane but only 0.1 uu on the Dominus, and the world ray probe is a 1 uu
      sphere, so probing from the true bottom corners put the sphere inside the ground and
      snagged on kerbs, low lips and steep terrain triangles beside the road (the car was pinned
      and its speed cancelled every tick). A probe that starts already touching only counts when
      the car is moving into it;
    * **ball hit**: `collide_car_ball` (framework) â€” pushes the ball out of the box, contact
      impulse with 180:30 mass ratio, RocketSim `Ball::_OnHit` extra hit impulse (two-tick
      cooldown), speed clamp; extra impulses > 50 uu/s are logged;
    * **fall safety**: more than 120 m below the last ground, or 8 s in the air 20 m below it,
      recovers to the last grounded pose;
    * **hidden skater follow**: when grounded and more than 20 m from the last placement for
      1.5 s, `place` moves the hidden skater to the car so the world streams along (like bhop);
    * **exit**: F/Enter/Back (View) (press edge) -> `place` the skater on the first free ground
      spot to the left / right / behind the car, probing walkable ground with the host sweep at
      8 m below, then 40 m below, falling back to the car's last grounded pose for exits high
      in the air over a drop; park the car (zero velocity), `possess = 0`. (Pad `Y` now toggles
      ball cam in the car; on foot `Y` still enters.)
  * **Camera**: Rocket League chase/ball camera from the interpolated car pose (previous/current
    tick + accumulator fraction): `eye = car + height up - heading * distance`, look target is the
    car (car cam) or the ball (ball cam, when toggled on and a ball exists); unit forward, vertical
    FOV from the horizontal FOV row. Heading is the car's flattened forward (car cam) or the
    horizontal car->ball direction (ball cam); right-stick swivel rotates it about the car.
    Stiffness trails the camera further back at speed by `(1 - stiffness) * 120 uu * (speed / 2300)`.
    Car cam forward is level tilted down by `|angle|` degrees (default 3). `focus` is the car
    position in game metres. The camera stays horizontal (no roll/pitch from car rotation). The
    car mesh is drawn (`submit_draws`) at the same interpolated pose as the camera, so it moves
    smoothly at display rates above the 120 Hz tick rate (300 fps with vsync off).
  * **HUD**: `"<Car>  <speed> uu/s (<m/s>)  Boost <n>%[  SUPERSONIC]"` (â‰¤ 63 bytes).
  * **Pause / loss of control**: `held` stops ticks but keeps `possess` and the camera; `allowed=0`
    or `enabled=0` releases the car and places the skater; a new `scene` clears car and ball.
  * **Test scripts** (`SKATE3_PLUGIN_TEST="drive|ball|spawn"` in hidden runs) drive the same
    functions the inputs use and log state every 0.5 s.
* `tools/build_pack.py` â€” release build with `-C target-feature=+crt-static` (DLL depends only on
  system DLLs, exports `s3_plugin_api`), stages `dist/RocketLeague/` (`info.json`, `thumb.png`,
  `README.txt`, `mod/plugin.dll`, optional `mod/models/` incl. `.s3mesh`), zips `dist/RocketLeague.sce`.
  `--install <plugins dir>` copies the pack to `<dir>/rocket-league` (the game's plugins folder is
  `gamedata/plugins`; the launcher only imports signed packs, a folder placed there by hand is
  left alone).

## Hitboxes (used in game)

From the framework (`rl_mechanics::CarHitbox`), real Rocket League boxes in uu:

| Car | Length | Width | Height | Forward | Elevation | Front / back wheel |
|---|---|---|---|---|---|---|
| Octane | 118.007 | 84.1994 | 36.1591 | 13.8757 | 20.755 | 12.5 / 15.0 |
| Dominus | 127.927 | 83.2799 | 31.3 | 9.0 | 15.75 | 12.0 / 13.5 |

Ball radius 91.25 uu. Sources: RocketSim `Sim/Car/CarConfig/CarConfig.cpp:20-50` (sizes include
Bullet's 2.5 uu margin; offsets are the real ones), public tables at
<https://rl.source.gs/hitboxes/>. The hitbox is used for entering range, wall/prop/ceiling hull
sweeps and ball contacts. The ball also collides with the map with its sphere (radius 91.25 uu)
through `host->sweep`.

## Visual models (drawn via the draw hook)

The user supplied FBX models + textures (`ball`, `Dominus`, `Octane`). They are third-party
assets and stay outside this repo in a local folder. Two Blender scripts convert them:
`blender_convert_models.py` exports GLBs scaled to the real hitboxes and records `models.json`;
`blender_export_s3mesh.py` exports the game static mesh (`.s3mesh`) with embedded PNG atlas
textures (decimated: Octane 6980 tris / 6 materials / 4 textures, Dominus 6778 tris / 7 materials
/ 4 textures, Ball 1766 tris / 2 materials / 1 texture). The pack build takes `--assets-dir DIR`
to copy `octane.glb`, `dominus.glb`, `ball.glb`, `models.json`, `*.s3mesh` and `s3mesh.json` into
`mod/models/`. `models.json` records the per-model uniform scale and offset that fit each model to
its hitbox: length = hitbox length, box centre aligned to the hitbox centre (+forward,
+elevation), wheels on the ground (bbox min z = 0), ball centre at the origin, diameter = 2 x
91.25 uu. In engine coordinates (metres, +Y up) the car's visual uses the same pose as
`CarState` (`Units`); `game.rs` `submit_draws()` queues the car at its core pose mapped with
`Units::pos_to_engine_yup` / `rot_to_engine_yup` and the ball at its position plus a visual roll
quaternion integrated from `ang_vel`. Nothing is drawn while the mod is disabled.

## Session flow

1. **Skater mode (default)** â€” plugin does not possess; Skate 3 runs normally.
2. Spawn the car in front, walk near it, press F/Enter (or pad `Y`) â†’ `possess`: skater hidden &
   pinned by the game, Rocket League camera, car state starts from the car's parked pose with the
   configured start boost and the Ball Cam row's state. No animation.
3. **Car mode** â€” 120 Hz ticks, car + ball + collisions, camera + HUD.
4. Press F/Enter (or pad `Back`/View) â†’ release `possess`, `place` the skater beside the car;
   car and ball stay. Back to 1.

## Tested

* `cargo test -p rl_mechanics_skate3`: 5 unit tests (host adapter, ABI layout/table, settings rows
  match the game option tables and RL defaults) + 22 integration tests with a fake flat-floor/arena
  world (incl. draw hook behaviour and old 56-byte host compatibility): skater default, spawn
  positions, enter range + instant enter, exit placement, model switch + settings (Dominus hitbox,
  start boost, camera FOV), pad + keyboard driving to 2300 uu/s with HUD and camera checks,
  jump/air roll/recover, wall stops on x and z bounds with the real nose offset, car-ball hit at the
  box with extra impulse + pop-up, held frames, allowed=0 release, scene reset, skater-mode ball
  roll, hidden test scripts, C ABI round trip, plus camera_settings_shape_the_chase_camera,
  right_stick_swivels_the_camera_at_the_swivel_speed_and_springs_back,
  controller_keybinds_follow_the_settings, ball_cam_aims_at_the_ball_and_toggles,
  keyboard_layout_setting_switches_between_rocket_league_and_classic,
  deadzone_dodge_deadzone_and_sensitivities_change_the_drive,
  releasing_throttle_coasts_instead_of_stopping,
  hidden_keys_script_drives_and_coasts_through_the_real_controls,
  dominus_crosses_low_lips_instead_of_being_stopped_by_the_ground_level_probe (a 1.5 cm lip that
  the old ground-level Dominus probes snagged on). The hidden-run `keys` script drives the real
  keyboard path in the installed game at the University career spawn: with a Dominus it now coasts
  999 -> 859 -> 715 -> 571 -> 431 -> 286 -> 142 -> 0 uu/s over 1.9 s after W is released (the old
  hull probes pinned it at the snow-bank lip 0.9 m from the spawn with `hit=f0.00` every tick);
  `trace` logs the car state and mapped controls every 0.25 s in normal play too.
* Hidden runs in the real installed game (0.3.x build 931377, University career spawn
  `308.68, 75.05, -438.96`), scratch profile/config, `--hidden --mute-audio --no-controller
  --menu-open 0 --mod rocket-league=on --plugins-dir dist`:
  * plugin loads and lists as `PLUGIN "Rocket League Mechanics" 0.1.0 (rocket-league) â€¦, 21 settings`;
  * the host calls `set_setting` for all 21 rows with the Rocket League defaults (car Octane, start
    boost 100, pad Cross/A, Circle/B, Square/X, Triangle/Y, air roll unbound, exit Share/Back,
    keyboard Rocket League, deadzone 0.20,
    dodge deadzone 0.80, sensitivities 1.0, ball cam On, FOV 90, distance 270, height 100, angle -3,
    stiffness 0.5, swivel 2.5);
  * `SKATE3_PLUGIN_TEST=spawn`: spawned Octane at `(305.34, 74.00, -437.62) m, yaw 158 deg`,
    entered, report lines with `mode=car â€¦ ground=1`;
  * `SKATE3_PLUGIN_TEST=drive` (280 frames): accelerated `0 â†’ 2300 uu/s` with boost draining
    `100 â†’ 0`, jumped/left the ground (`ground=0`, height rose ~2 m), landed on the map at a
    lower spot (`y = 70.00 m`), exited at 6 s and `place` applied (skater back with skater);
  * `SKATE3_PLUGIN_TEST=ball` (190 frames): ball spawned at `(302.93, 74.91, -436.65) m` (ground
    + radius), hit by the Octane with extra impulse `(-385, 155, 140) uu/s`, ball speed 905 uu/s,
    flew ahead and kept rolling on the map after the exit.
* Not checked in game: real pad/keyboard play by a person (hidden runs have no window input â€”
  input mapping is covered by the integration tests), the Mods page rows by eye, plugins' behavior
  with multiple scenes while driving (travel). Camera framing is now checked via hidden-run
  screenshots (`SKATE3_PLUGIN_TEST=drive`: car bottom-centre, 90 deg horizontal -> 58.7 deg
  vertical FOV; `=ball`: ball centred, car at the bottom).

## Open items

* Car-world hits could bounce/tumble via a rigid-body response instead of cancelling normal
  velocity; wall-riding is not supported (ground model is flat-floor yaw only).
* A prompt in skater mode ("Press F to enter") needs a HUD that is visible without `possess`
  (ABI v1 only draws HUD while possessing); today the press is logged only.
