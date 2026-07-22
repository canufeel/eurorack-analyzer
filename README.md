# Eurorack Analyzer

Portable eurorack companion: **tuner + spectrum analyzer + oscilloscope** on a
Raspberry Pi 3B with a HyperPixel 4.0 touchscreen. Single Rust binary; audio in
via a class-compliant USB interface; SDL2 renders straight to the display (no X).

## Hardware

- **Host:** Raspberry Pi 3 Model B. The HyperPixel display occupies *all* GPIO
  pins, so audio input must come over **USB** (the Pi's 3.5 mm jack is
  output-only anyway).
- **Display:** Pimoroni HyperPixel 4.0 (800×480 @ 60 fps over DPI), capacitive
  Goodix touch on evdev.
- **Audio input:** any USB Audio Class compliant interface with a line input
  (loads via `snd-usb-audio`, no drivers). 48 kHz is plenty for tuning;
  96/192 kHz sharpens scope edges.
- **Signal conditioning (required!):** eurorack audio is typically ±5 V
  (10 Vpp), up to ±10–12 V on hot signals — line inputs expect ~1–2 Vpp.
  Use a passive ~10:1 divider per channel (series ≈ 91 kΩ, shunt ≈ 10 kΩ,
  plus a 4.7–10 µF series film cap for AC coupling) between the module and
  the interface. Never patch a module straight into a line input.

## Tested on

| Role | Platform |
|---|---|
| Dev host | macOS 15 (Apple Silicon), Rust 1.86, Homebrew SDL2 2.32 |
| Target | Raspberry Pi 3 Model B · Raspbian 9 "Stretch" (RetroPie-based image) · kernel 4.19.66-v7+ · glibc 2.24 · SDL `2.0.8+1rpi` (dispmanx) · HyperPixel 4.0 with `display_rotate=1` |
| Audio devices | A class-compliant USB synth (44.1 kHz / S32) on the Pi; built-in microphones on macOS |

Desktop Linux should work (cpal/SDL2 are portable) but has not been tested.

## Dependencies

**Everywhere:** Rust stable (tested with 1.86; install via [rustup](https://rustup.rs)).

**macOS (desktop development):**

```sh
brew install sdl2 sdl2_ttf
```

(`.cargo/config.toml` already adds the Homebrew lib path for the linker.)

**Desktop Linux (untested):**

```sh
sudo apt install libsdl2-dev libsdl2-ttf-dev libasound2-dev pkg-config
```

**Cross-compiling for the Pi:** Docker, plus `ssh`/`scp`/`rsync` (standard on
macOS/Linux). The **Pi itself** must have the dev packages installed — they
provide the headers/libs the cross build links against:

```sh
sudo apt install libsdl2-dev libsdl2-ttf-dev libasound2-dev
```

Fonts (DejaVu) are bundled in `assets/fonts/` (see `DEJAVU-LICENSE`).

## Desktop development

```sh
cargo run                    # opens 800×480 window, captures from default mic
cargo run -- --list-devices  # show capture devices
cargo run -- --device USB    # pick device by name substring
```

Keys: `Tab` cycles modes; `Esc`/`Q`/`F4` quits. Mouse works as touch stand-in
(click tabs/buttons, drag trigger level in scope, click to place spectrum cursor).

The `Set` button (top right) opens **Settings**:

- **Input channel** — Left / Right / Mix
- **Sample rate** — 44.1k / 48k / 96k / 192k (a request; the device may
  override it, and the status line always shows the actual rate)
- **Input device** — Auto (first working device) or tap a specific one;
  the list refreshes every time Settings opens, plus a Rescan button

Any change restarts capture with the new selection and persists to config.
If the USB interface disappears mid-run the status line shows **INPUT LOST**;
plug it back in and open Settings — it reconnects automatically (the app
never exits over a missing device).

Config lives at `~/.config/eurorack-analyzer/config.toml` (created on first run)
and is re-saved on exit with the knobs you changed (A4, trigger).

Debug flags that help over SSH: `--print-pitch` (log tuner readings to
stderr), `--log-events` (log touch/pointer events — used for touch
calibration), `--frames N` (exit after N frames), `--config <path>`.

## Pi setup

### One-time SSH setup

The device scripts (`sync-sysroot`, `deploy`, `install`, `uninstall`) use
plain `ssh`/`scp`/`rsync` and expect **passwordless, key-based SSH** to the
Pi — without it every script degenerates into repeated password prompts:

```sh
# 1. On the Pi: enable SSH (raspi-config → Interface Options → SSH).
# 2. On your machine: create a key if you don't have one.
ssh-keygen -t ed25519
# 3. Install it on the Pi (enter the Pi's password one last time).
ssh-copy-id pi@<pi-ip>
# 4. Verify — this must succeed with no prompt:
ssh -o BatchMode=yes pi@<pi-ip> echo ok
```

### Configuring the target device

Every device-facing script resolves the Pi's address the same way
(implemented in `scripts/common.sh`), in order of precedence:

1. **First argument** — `scripts/deploy.sh alice@192.168.1.20`
2. **`PI` environment variable** — `PI=alice@192.168.1.20 scripts/deploy.sh`
3. **`.env` file at the repo root** (recommended for daily use):

   ```sh
   cp .env.example .env   # then edit PI_USER / PI_HOST
   ```

`.env` is gitignored — it never gets committed, and no password is stored
anywhere.

### The scripts

| Script | When | What it does |
|---|---|---|
| `scripts/sync-sysroot.sh` | Once, and again after installing new `-dev` packages on the Pi | rsyncs the Pi's headers/libraries into `./sysroot` (~600 MB) so cross-builds link against exactly what the device runs |
| `scripts/build-pi.sh` | Every Pi build | Cross-compiles a release binary in Docker → `target/pi/armv7-unknown-linux-gnueabihf/release/eurorack-analyzer`. Auto-runs the sysroot sync if `./sysroot` is missing. Fails hard if the binary references glibc symbols newer than the Pi's 2.24 |
| `scripts/deploy.sh` | Every deploy | Copies binary + fonts to `~/eurorack-analyzer` on the Pi and restarts the kiosk service if installed |
| `scripts/install-on-pi.sh` | Once, when you want boot-to-app | Installs + enables the kiosk service, disables the tty1 login prompt at boot (which also keeps RetroPie's EmulationStation from starting — it only launches from a tty1 login shell; no RetroPie files are touched), configures tty1 autologin as `pi` for the quit-to-console path, disables console blanking, starts the analyzer |
| `scripts/uninstall-on-pi.sh` | When you want the stock boot back | Removes the kiosk service and restores the login prompt (and RetroPie boot behavior, if present); the app stays in `~/eurorack-analyzer` for manual runs |

Typical daily loop:

```sh
scripts/build-pi.sh && scripts/deploy.sh
```

Manual run on the Pi (stop the kiosk service first if installed):

```sh
ssh pi@<pi-ip>
sudo systemctl stop eurorack-analyzer   # only if the kiosk is installed
cd eurorack-analyzer && SDL_VIDEODRIVER=rpi ./eurorack-analyzer --fullscreen
```

### Kiosk exit semantics

`Restart=on-failure`: a crash auto-restarts the app, but `F4`/`Esc`/`Q`
really exits — the app then hands tty1 to an **autologin getty**, so you
land in a logged-in `pi` console with no credentials (on a RetroPie image,
EmulationStation launches from there). Return to the analyzer with a reboot
or `sudo systemctl start eurorack-analyzer` (its `ExecStartPre` sweeps any
leftover tty1 session). Leave kiosk mode permanently with
`scripts/uninstall-on-pi.sh`.

### Why the cross build looks the way it does

The container is Debian **Stretch** (same era as the target OS, cross-glibc
2.24) and links against the Pi's **own** libraries via the rsynced sysroot,
so SDL2/ALSA/glibc versions match the device exactly. A modern base image
would emit `GLIBC_2.3x` symbols the Pi cannot load — don't "modernize" it.

## Diagnostics & health monitoring

The kiosk install also sets up an always-on health monitor so intermittent
problems (throttling, overheating, a stalled audio thread) leave a trail on
disk to analyze after the fact.

Two logs, both persisted under `~/eurorack-analyzer/` on the Pi and rotated:

- **`diagnostics/monitor.log`** — written by `eurorack-monitor.service` every
  15 s: board temp, throttle flags, core voltage, loadavg, the analyzer's
  total **and per-thread** CPU, RSS, and cumulative USB-reconnect /
  under-voltage counts. Runs unprivileged, `Nice=10`.
- **`metrics.log`** — written by the app every 5 s (via `EURORACK_METRICS`):
  frame rate, frame-time mean/p95/max, active mode, audio samples/sec, and
  input RMS.

Collect everything into `./diagnostics/<timestamp>/` in one command
(run it after observing a problem — logs cover the lead-up):

```sh
scripts/collect-diagnostics.sh
```

Reading the data — the two signatures that separate *our code* from the
*environment*:

- **A thread pegged near 100 %** in `monitor.log` `threads="..."` (or
  `audio_sps` dropping to 0 in `metrics.log` while `fps` stays ~60) → a
  runaway in our code. Normal is the render thread ~15–25 %, `cpal_alsa_in`
  ~1–2 %.
- **All threads modest while temp climbs / `throttled` is nonzero** → power
  or cooling, not the app.

`throttled` is a bitmask; low 4 bits = *now*, bits 16–19 = *has occurred*:
`0x1` under-voltage, `0x2` ARM-freq-capped, `0x4` throttled, `0x8`
soft-temp-limit. So `0x70005` = under-voltage **now** + throttled **now** +
all three previously — a power problem, not heat.

## Architecture

```
USB interface → ALSA → cpal callback (lock-free push, no alloc)
    → ringbuf SPSC → drained once per frame into a 32k sliding window
    → active mode's DSP (MPM pitch / Hann+FFT / trigger+decimate)
    → SDL2 canvas → HyperPixel (60 fps DPI)
```

- `src/audio.rs` — cpal capture: device pick with fallback scan, format
  dispatch (F32/I16/I32/U16/F64), channel select, rate request with
  device-default fallback, stream-death detection
- `src/dsp/` — `tuner` (MPM + clarity gate + median + RMS gate, rate-scaled
  window), `spectrum` (rustfft, dB, smoothing, peak-hold), `scope` (edge
  trigger, decimation), note math
- `src/ui/` — SDL2 shell: tab bar, level meter, three views, settings page,
  mouse/touch pointer
- `src/touch.rs` — direct evdev touchscreen reader (Linux). The Pi's SDL
  `2.0.8+1rpi` build delivers only uncalibrated touch, so we read the Goodix
  panel ourselves; `touch_cal_x`/`touch_cal_y` in the config map its
  swapped/inverted raw axes onto the screen (values for a HyperPixel 4.0
  with `display_rotate=1` are the defaults)
- `src/config.rs` — TOML config
- `src/metrics.rs` — optional per-frame metrics log (see Diagnostics)
- `src/compat.rs` — linker stub for the Pi's pre-2.0.12 SDL

## Status

Working end-to-end on desktop and on-device: all three modes, calibrated
touch, USB audio hot-plug recovery, boot-to-app kiosk (verified by reboot
test). Roadmap:

- Amplitude calibration screen → volts-scaled readouts (encodes the external
  attenuator ratio; `attenuation_scale` exists in config)
- Touch gestures: pinch timebase/zoom, tap-hold freeze
- Optional note gridlines on the spectrum
- Tuner octave-error hardening
- Kiosk polish: read-only root filesystem

## License

MIT — see [LICENSE](LICENSE). Bundled DejaVu fonts have their own license
([assets/fonts/DEJAVU-LICENSE](assets/fonts/DEJAVU-LICENSE)).
