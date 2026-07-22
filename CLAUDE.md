# eurorack-analyzer

Rust + SDL2 + cpal audio analyzer (tuner / spectrum / scope) for Raspberry Pi 3B
+ HyperPixel touchscreen. Develop desktop-first on macOS; deploy to the Pi.
Read README.md first — it records the device facts and locked decisions.

## Commands

- Desktop run: `cargo run` (Tab cycles modes, Esc quits). Headless smoke test:
  `SDL_VIDEODRIVER=dummy cargo run -- --frames 90 --config /tmp/t.toml`
- Pi build: `scripts/build-pi.sh` (Docker, Debian Stretch image, links against
  `./sysroot` rsynced from the Pi — never "fix" it to a modern base image: the
  Pi runs Raspbian Stretch with glibc 2.24)
- Deploy: `scripts/deploy.sh` → `~/eurorack-analyzer` on the Pi (passwordless SSH).
  All device scripts read the target from `.env` (PI_USER/PI_HOST; see
  `.env.example`), overridable via `PI=user@host` or a first argument.

## Constraints

- The Pi has SDL 2.0.8 — avoid sdl2 crate APIs introduced after that at runtime.
- cpal audio callback must stay allocation- and lock-free.
- USB interfaces expose varied ALSA formats (I16/I32/…) — keep the
  sample-format dispatch in `src/audio.rs` intact.
- UI is fixed 800×480 (HyperPixel), touch-first: hit targets ≥ ~48 px.
- Touch comes from `src/touch.rs` (direct evdev) on Linux — SDL's own touch
  events are uncalibrated on the Pi and deliberately ignored there. The
  panel's raw axes are swapped/inverted; `touch_cal_x`/`touch_cal_y` in the
  config hold the affine calibration. Don't switch touch back to SDL events.
