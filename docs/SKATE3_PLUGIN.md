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
    * **terrain (framework `sim.rs` / `rl_mechanics` 27507a1)**: `step_car_with` runs the Rocket
      League ground model in the ground's tangent plane: the body's up axis follows the terrain
      normal on slopes, steering turns about it, drive/brake/boost act along the plane and
      gravity's tangential component pulls along the slope (zero on flat ground, so all RocketSim
      fixtures are unchanged). The ground probe starts 30 uu above the car and reaches 25 uu below
      it (`GROUND_PROBE_UP`, `GROUND_SNAP_DOWN`): kerbs / low lips up to ~25 cm are climbed by
      snapping onto them, downhills keep the wheels planted at any speed, drops deeper than 25 cm
      go airborne. Airborne landings cast a ray from 8 uu above the previous position to 1 uu
      below the new one, at the new x/y, so fast falls cannot tunnel and a probe that starts
      touching or slightly inside the surface still lands (the old 2 uu / 4 uu probe failed on any
      uphill and the old landing ray, starting on/inside the floor, missed: the car went airborne
      and fell through the map);
    * **car hull collision**: while driving, the hitbox's 8 corners (`CarHitbox::local_corners`)
      are lifted to 26 uu above the car origin (`HULL_STEP_CLEARANCE_UU`), swept along the
      displacement and slid along the first non-floor surface (normal.z < 0.5; ceilings included,
      floors/drivable slopes skipped). Kerbs and stairs below 26 cm are therefore climbed by the
      ground probe instead of blocking the car, and anything taller blocks. On contact the car
      advances to the surface and the rest of the displacement is projected onto the wall (up to 3
      slides, 0.05 uu skin), the velocity component into the surface is removed, and the heading
      is turned toward the wall direction (at most 0.10 rad/tick): the car rubs along a wall
      nose-first and keeps its speed instead of grinding to a halt. In the air the true hitbox
      corners are swept;
    * **ball hit**: `collide_car_ball` (framework) â€” pushes the ball out of the box, contact
      impulse with 180:30 mass ratio, RocketSim `Ball::_OnHit` extra hit impulse (two-tick
      cooldown), speed clamp; extra impulses > 50 uu/s are logged;
    * **fall safety**: recovers to the last grounded pose when more than 50 m below the last
      ground, or 5 s in the air 15 m below it, or (driving off a map edge into the void) after
      0.6 s airborne more than 5 m below the last ground with a 500 m downward probe finding no
      walkable surface below; a fall with ground under it (e.g. off a roof) is left alone to land;
    * **hidden skater follow**: when grounded and more than 20 m from the last placement for
      1.5 s, `place` moves the hidden skater to the car so the world streams along (like bhop);
    * **exit**: F/Enter/Back (View) (press edge) -> `place` the skater on the first free ground
      spot to the left / right / behind the car, probing walkable ground with the host sweep at
      8 m below, then 40 m below, falling back to the car's last grounded pose for exits high
      in the air over a drop; park the car (zero velocity), `possess = 0`. (Pad `Y` now toggles
      ball cam in the car; on foot `Y` still enters.)
  * **Camera**: Rocket League chase/ball camera from the interpolated car pose (previous/current
    tick + accumulator fraction), stateful:
    * `eye = anchor + height up - heading * distance`, look target is the car (car cam) or the
      ball (ball cam, when toggled on and a ball exists); unit forward, vertical FOV from the
      horizontal FOV row; `focus` is the car position in game metres. Car cam forward is level
      tilted down by `|angle|` degrees (default 3). The camera stays horizontal (no roll/pitch
      from car rotation).
    * **Heading** is a unit horizontal vector that swings behind its target: the car's flattened
      forward (car cam) or the horizontal car->ball direction (ball cam). It turns with an
      exponential approach whose rate is the Stiffness row: `1.5 + 38.5 * stiffness^2` per second
      (stiffness 0 = loose ~0.7 s swing, default 0.5 = ~0.09 s, 1.0 = locked). Toggling ball cam
      swings around smoothly instead of snapping. When the car points within ~11 degrees of
      straight up/down the flattened forward is unusable and the heading is held (no flip through
      vertical). Right-stick swivel rotates the heading about the car and springs back; Swivel
      Speed is unchanged (default 2.5 = 150 deg/s).
    * **Anchor**: horizontal follow is direct (the car stays put on screen at speed); vertical
      follow eases at 22/s (and snaps only on >3 m jumps such as recovery), so landings, drops
      and kerb step-ups do not snap the view.
    * **Drawn car** (`submit_draws`): at the same interpolated position as the camera, with the
      orientation eased toward the physics one at 18/s while driving: a landing snaps the physics
      car upright to the ground normal in one tick, and the mesh settles into it (~0.1 s) instead
      of popping. The ball is drawn rolled by its spin. Smooth at display rates above the 120 Hz
      tick rate (300 fps with vsync off).
  * **Air roll** (`read_controls` / `simulate_tick`): core/RocketSim sign is +roll = roll right.
    * **Directional air roll**: the `Air Roll Left (Pad)` and `Air Roll Right (Pad)` rows (default
      Unbound like Rocket League; also `Q`/`E` on the RL keyboard layout) roll at full rate in
      that direction while held, no stick needed. The other stick axes keep working: left stick Y
      pitches and left stick X still yaws (tornado-style). A row's options are Unbound first, then
      Cross (A), Circle (B), Square (X), Triangle (Y), L1 (LB), R1 (RB), L3 (LS), R3 (RS), D-pad
      Up/Down/Left/Right.
    * **Free air roll** (held powerslide + left stick X in the air, when no directional roll is
      active) uses `roll = steer` and sets yaw to 0 for that stick (stick right rolls right, no
      corkscrew).
    * Wings/buttons that were the defaults freed up by rebinding (e.g. Boost Circle -> R1,
      Powerslide Square -> L1) can then be used for Air Roll Left/Right, as in Rocket League.
  * **HUD**: `"<Car>  <speed> uu/s (<m/s>)  Boost <n>%[  SUPERSONIC]"` (â‰¤ 63 bytes).
  * **Pause / loss of control**: `held` stops ticks but keeps `possess` and the camera; `allowed=0`
    or `enabled=0` releases the car and places the skater; a new `scene` clears car and ball.
  * **Test scripts** (`SKATE3_PLUGIN_TEST="drive|ball|spawn|keys|tour"` in hidden runs) drive the
    same functions the inputs use and log state every 0.5 s; `keys` and `tour` synthesise keyboard
    input so the real `read_controls` path runs (`tour`: W 0.6-3.2 s, W+D 3.2-4.2 s, W 4.2-6.2 s,
    W+A 6.2-7.2 s, W 7.2-9.4 s, S brake 9.4-10.4 s, exit 11.2 s). `trace` (also in normal play)
    logs position, velocity, ground flag, body tilt, mapped controls and hull contact every 0.25 s.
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
  match the game option tables and RL defaults) + 55 integration tests with a fake flat-floor/arena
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
  the old ground-level Dominus probes snagged on), car_climbs_a_16cm_kerb_without_stopping (a
  16 cm kerb world: up onto the top at y = 0.16 m and keeps > 300 uu/s past it) and
  car_slides_along_a_wall_when_hitting_it_at_an_angle (45 degree hit on an arena wall: stays
  scraping at ~4.0 m, slides > 3 m along the wall and keeps > 300 uu/s), and
  driving_off_the_map_edge_recovers_within_about_a_second_not_seconds_of_falling (a cliff world
  with the void beyond: recovery fires within 2.7 s of spawning and puts the car back on the last
  ground at the edge), camera_heading_swings_behind_the_car_with_stiffness (hard right turn: the
  loose stiffness 0.0 camera lags > 15 deg behind the heading, stiffness 1.0 stays within 5 deg,
  and the loose camera settles within 2 deg behind the car on a straight),
  camera_glides_through_landings_and_kerbs_instead_of_snapping (the eye lags below the car while
  rising, sits above the resting camera height on the landing frame instead of snapping to the
  floor, and settles to car + height shortly after), camera_stays_stable_when_the_car_is_vertical_in_the_air
  (pitching up through vertical drifts the camera heading < 12 deg) and
  air_roll_right_uses_stick_right_and_does_not_yaw (stick right + powerslide rolls right with up
  tilting to the car's right side, forward unchanged; Air Roll Left bind rolls left; E rolls
  right) and directional_air_roll_rolls_constantly_and_keeps_pitch_and_yaw (Boost R1, Powerslide
  L1, Air Roll Right Circle as saved by the user: holding Circle alone rolls right at full rate
  without boosting and keeps the heading; adding stick right then yaws while still rolling right).
  The framework `rl_mechanics` has its own terrain tests (52 tests + 2 doctests): climbing and
  descending a 20 degree slope aligned to its normal with gravity along it, jumping and landing
  back on the slope, climbing an 18 uu step and stepping down 12 uu, and landing through a host
  that ignores rays starting touching or inside the floor.
  The hidden-run `keys` script drives the real keyboard path in the installed game at the
  University career spawn: with a Dominus it coasts 999 -> 859 -> 715 -> 571 -> 431 -> 286 -> 142
  -> 0 uu/s over 1.9 s after W is released. The `tour` script (same spawn) climbs the curved bank
  smoothly from y = 74.0 m to 81.0 m (body tilt up.z = 0.90, a 26 degree slope) at 1000-1200
  uu/s with no speed loss at the crest (the old 2 uu probe went airborne and free-fell out of
  the world right here, and the old plane-lifted hull probes clamped the car at the crest and at
  the bottom of the slope). The blind script then drives into a steep 69 degree face at the top
  (it blocks and the heading scrapes along it) and off the edge of the top platform over the
  void, where the void probe recovers the car to the last ground about 1 s later instead of
  free-falling for 4 s. `trace` logs the car state and mapped controls every 0.25 s in normal
  play too; hull contacts add `trace wall` lines with the normal speed at contact.
* Hidden runs in the real installed game (0.3.x build 931377, University career spawn
  `308.68, 75.05, -438.96`), scratch profile/config, `--hidden --mute-audio --no-controller
  --menu-open 0 --mod rocket-league=on --plugins-dir dist`:
  * plugin loads and lists as `PLUGIN "Rocket League Mechanics" 0.1.0 (rocket-league) â€¦, 27 settings`;
  * the host calls `set_setting` for all 27 rows with the Rocket League defaults (car Octane, start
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

* Car-world hits slide along walls with the nose turned toward the wall (no bounce/tumble via a
  rigid-body response); wall-riding is not supported (no full 3D ground frame: the ground probe
  is a single downward ray, so the car follows the terrain normal under its centre, not four
  independent wheel contacts).
* A prompt in skater mode ("Press F to enter") needs a HUD that is visible without `possess`
  (ABI v1 only draws HUD while possessing); today the press is logged only.
## Rocket League arena mode

The plugin now also supports a built-in Rocket League soccar arena (core `SoccarArena`), toggled by the
new `World` settings row (`world`, default 0 = Rocket League arena; 1 = Skate 3 map). Arena mode
runs the car and ball against `SoccarArena`'s analytic collision world (no host sweeps) and places
the arena high above the Skate 3 map at `ARENA_ORIGIN_M = [0.0, 300.0, 0.0]` game metres (+Y up).

- Kickoff: ball at `(0,0,ball_radius)` core, car at `(-2048,0,0)` core facing +X, start boost from
  settings, all pads active, score 0-0. Initial arena entry auto-enters the car (`possess`) and snaps
  the camera. Goals reset to kickoff after a 1.2 s delay while keeping the score; scene change
  resets the score.
- Goals: `|ball.pos.x| > 5120 && |ball.pos.y| < 893 && ball.pos.z < 642.775`; +X goal scores for
  blue, -X for orange. Logged as `goal: blue N - M orange`.
- Boost pads: 6 big (100 boost, radius 160 uu, respawn 10 s) + 28 small (12 boost, radius 100 uu,
  respawn 4 s). Pickup only when `boost.amount < 100`.
- Wall driving uses `try_stick_to_wall` in both worlds: a grounded car hitting a wall faster than
  550 uu/s rides up it; slower/sideways bumps still slide and are blocked.
- HUD in arena mode: `"BLU {b} - {o} ORG  Boost {boost}%  {speed} uu/s"` plus `"  SUP"` when
  supersonic (<= 63 bytes).
- Hidden test aid: add `arena` to `SKATE3_PLUGIN_TEST` for Free Play arena, `match` for Match arena
  (e.g. `arena match drive`); omit both (or add `map`) for Skate 3 map mode. Tests use
  `Game::new("arena")` (Free Play) and `Game::new("arena match")` (Match).
- Free Play vs Match: Free Play disables arena goal/score/kickoff-reset (ball may enter the net and
  stays; pads still respawn); Match keeps goals/score/kickoff. HUD top-centre shows `FREE PLAY` in
  Free Play, scoreboard + goal banner in Match.
- Infinite Boost (On default): in Free Play the car's boost stays at 100% every tick (arena and
  map, in car).
- Free Play reset controls: Reset Ball (pad default D-pad Down / F6), Reset Car (pad default
  D-pad Up / F8), Reset All (pad default D-pad Right / R); rebindable via settings rows.
- 2D HUD via appended `draw_rect`/`draw_text` hooks: boost bar fill follows boost, `FREE PLAY` /
  score text, current pad names in hints, `FLIP RESET` tag for 0.6 s after an airborne
  all-wheel ball touch (log contains `flip reset`). Hosts without the hooks get zero 2D calls and a
  <=63-byte `out.hud` fallback.
- Arena collision has no curved corners yet (rectangular box); car audio is now wired through the host's appended sound_* hooks (engine/boost loops + jump/land/ball-hit/wall-hit/pad/goal/flip-reset/supersonic one-shots), with graceful fallback on hosts without them.
- Visuals now draw: arena, boost pads, boost flames, car body + wheels (Octane/Dominus), ball via
  draw_mesh; assets from make_arena_meshes.py + glb_split_car.py; fork exe installed at
  D:\RocketLeagueFork (draw_mesh + sound_* + draw_rect/draw_text hooks).
`ARENA_ORIGIN_M` must be added to all core->engine positions in arena mode (draws, camera, place).
Hidden runs (non-empty `SKATE3_PLUGIN_TEST`) lock the world implied by their words (arena/map) so the
host's default `set_setting("world", ...)` cannot flip a map run into arena mode.
