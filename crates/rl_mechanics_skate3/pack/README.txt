Rocket League Mechanics - Skate 3 Community Edition plugin
==========================================================

Pure-Rust plugin built on the engine-agnostic `rl_mechanics` framework (Rocket League physics
ported from RocketSim). The normal skater is untouched until you spawn the car or ball.

CONTROLS
--------
On foot (plugin watching, Skate 3 plays normally):
  F5 / D-pad Up            spawn (or move) the car 3.6 m ahead of you, on the ground
  F6 / D-pad Down          spawn / reset the ball 2.6 m ahead of you
  F7 / D-pad Left/Right    switch the car model: Octane <-> Dominus
  F / Enter / pad Triangle (Y)   enter the car when you are within 2.5 m of its hitbox (instant)

In the car (the plugin owns the camera and HUD; defaults are the Rocket League layout):
Pad buttons are the same positions on every controller: PlayStation names first, Xbox in brackets
(Cross/A, Circle/B, Square/X, Triangle/Y, L1/LB, R1/RB, L3/LS, R3/RS, Share/Back); the defaults
are Rocket League's defaults for both.
  W / S, RT / LT                     throttle / reverse
  A / D, left stick X                steer on the ground; yaw left/right in the air
  left stick Y (air) / W / S (air)   pitch (up = nose down)
  RMB / Cross (A) (Space in Classic) jump (hold for height; in the air = double jump / dodge)
  LMB / Circle (B) (Shift Classic)   boost
  Left Shift / Square (X) (C/Ctrl Classic) powerslide on the ground; free air roll with steer in the air
  Q / E / pad air-roll binds         directional air roll left / right (constant full roll while
                                     held; left stick still pitches and yaws)
  right stick X                      camera swivel around the car (springs back when released)
  Space / Triangle (Y) (B Classic)   toggle ball cam
  F6 / D-pad Down                    reset the ball 2.6 m ahead of the car
  F8 / D-pad Up                      recover: drop the car upright on the ground below it
  F / Enter / Share (Back)           leave the car; the skater is put on foot beside it

MOD SETTINGS (Game Settings > Mods > Rocket League Mechanics)
-------------------------------------------------------------
27 rows, saved under their key; Rocket League defaults in brackets. Pad option names show the
PlayStation button first and the Xbox name in brackets (the same button positions):
  Car                    Octane [default] / Dominus
  Start Boost            100 [default] / 33
  Jump (Pad)             Cross (A) [default] / Circle (B) / Square (X) / Triangle (Y) / L1..R3 / D-pad
  Boost (Pad)            Circle (B) [default] / Cross (A) / Square (X) / Triangle (Y) / L1..R3 / D-pad
  Powerslide (Pad)       Square (X) [default] / Cross (A) / Circle (B) / Triangle (Y) / L1..R3 / D-pad
                         (also free air roll)
  Ball Cam (Pad)         Triangle (Y) [default] / Cross (A) / Circle (B) / Square (X) / L1..R3 / D-pad
  Air Roll Left (Pad)    Unbound [default] / Cross (A) / Circle (B) / Square (X) / Triangle (Y) / L1..R3 / D-pad
  Air Roll Right (Pad)   Unbound [default] / Cross (A) / Circle (B) / Square (X) / Triangle (Y) / L1..R3 / D-pad
                         (directional air roll: rolls at full rate while held, stick keeps pitch/yaw;
                          e.g. move Boost to R1 and Powerslide to L1, then bind Circle / Square)
  Exit Car (Pad)         Share (Back) [default] / L3 (LS) / R3 (RS) / D-pad Down
  Keyboard               Rocket League [default] / Classic (plugin)
  Controller Deadzone    0.00..0.75 in 0.05 steps [default 0.20]
  Dodge Deadzone         0.10..1.00 in 0.05 steps [default 0.80]
  Steering Sensitivity   1.0, 1.1..2.0, 2.5, 3.0, 4.0..10.0 [default 1.0]
  Aerial Sensitivity     1.0, 1.1..2.0, 2.5, 3.0, 4.0..10.0 [default 1.0]
  Ball Cam               On [default] / Off  (state when entering the car)
  Camera FOV             60, 70, 80, 90, 95, 100, 105, 110 deg horizontal [default 90]
  Camera Distance        100, 150, 200, 250, 270, 300, 350, 400 uu [default 270]
  Camera Height          40, 60, 80, 90, 100, 120, 140, 160, 200 uu [default 100]
  Camera Angle           -15, -12, -10, -8, -6, -5, -4, -3, -2, -1, 0 deg [default -3]
  Camera Stiffness       0.0..1.0 in 0.1 [default 0.5]
  Swivel Speed           1.0, 1.5, 2.0, 2.5, 3.0, 3.5, 4.0, 4.5, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0 [default 2.5]
  World                  Rocket League arena [default] / Skate 3 map
  Game Mode              Free Play [default] / Match (arena only: Free Play disables goals/score/kickoff reset)
  Infinite Boost         On [default] / Off (Free Play only: keeps boost at 100% every tick, arena + map, in car)
  Free Play: Reset Ball  D-pad Down [default] / any pad button (also F6)
  Free Play: Reset Car    D-pad Up [default] / any pad button (also F8)
  Free Play: Reset All    D-pad Right [default] / any pad button (also R)

CAR HITBOXES
------------
The cars collide with the real Rocket League hitboxes (RocketSim CarConfig / public RL hitbox
data), in unreal units (1 uu = 1 cm):
  Octane   118.007 x 84.1994 x 36.1591, centre 13.8757 forward, 20.755 up, wheels 12.5 / 15.0
  Dominus  127.927 x 83.2799 x 31.3,    centre  9.0    forward, 15.75  up, wheels 12.0 / 13.5
  Ball     radius 91.25
The hitbox is used for map collision (corner sweeps against the game's own world collision, so it
works on any map) and for ball contacts (mass 180:30, RocketSim's car-ball extra hit impulse).

VISUALS
-------
The CE host's appended draw_mesh hook draws the car and ball (Octane / Dominus .s3mesh plus
embedded PNG textures) every frame, in both skater and car modes; nothing is drawn while the mod
is disabled. Model assets (converted from the user's FBX models, scaled to the hitboxes above:
Octane 6980 tris / 6 materials / 4 textures, Dominus 6778 tris / 7 materials / 4 textures,
Ball 1766 tris / 2 materials / 1 texture) live in mod/models/ when the pack is built with
--assets-dir.

DEVELOPMENT / TESTING
---------------------
SKATE3_PLUGIN_TEST="drive" | "ball" | "spawn" drives a hidden run without input and logs state
every 0.5 s (PLUGIN rocket-league: ...). Build the pack with
  python crates/rl_mechanics_skate3/tools/build_pack.py --install <game>/gamedata/plugins
Unsigned dev packs load when the folder is put in the game's plugins folder (the launcher imports
only signed packs; a folder placed there by hand is left alone).

World row: Rocket League arena (default) or Skate 3 map. Game Mode: Free Play (default) / Match.
In arena Free Play: goal/score/kickoff-reset disabled (ball may enter the net and stays; pads still
respawn); Match keeps goals/score/kickoff. Infinite Boost: On (default) / Off (Free Play only, keeps
boost at 100% every tick, arena + map, in car). Free Play resets: Reset Ball (pad default D-pad
Down / F6), Reset Car (pad default D-pad Up / F8), Reset All (pad default D-pad Right / R), rebindable.
In arena mode: F6 resets the ball to centre, F8 recovers the car to the kickoff spot, F/Enter or pad
Share/Back exits to the skater on the arena floor. 2D HUD draws via draw_rect/draw_text hooks (boost
bar, speed, scoreboard/FREE PLAY, hints, FLIP RESET flash); hosts without those hooks fall back to
the <=63-byte out.hud string. Arena meshes, wheels and boost flames are now drawn (draw_mesh); car audio is wired via the host sound_* hooks (engine/boost loops + one-shots) with graceful fallback. Assets
generated by make_arena_meshes.py + glb_split_car.py; pack includes arena/pad/flame/body/wheel meshes.
