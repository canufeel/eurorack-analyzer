mod views;

use crate::audio::AudioInput;
use crate::config::{Config, Mode};
use crate::dsp::scope::ScopeParams;
use crate::dsp::spectrum::Spectrum;
use crate::dsp::tuner::{Tuner, TunerReading};
use crate::dsp::SlidingBuffer;
use anyhow::{anyhow, Result};
use ringbuf::traits::Consumer;
use ringbuf::HeapCons;
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use sdl2::rect::Rect;
use std::path::PathBuf;
use std::time::Instant;

pub const SCREEN_W: u32 = 800;
pub const SCREEN_H: u32 = 480;
pub const TAB_H: u32 = 52;
pub const STATUS_H: u32 = 24;

pub struct UiOptions {
    /// Exit after this many frames (headless smoke testing).
    pub max_frames: Option<u64>,
    /// Log tuner readings to stderr (debugging over SSH).
    pub print_pitch: bool,
    /// Log pointer/touch events to stderr (touch calibration over SSH).
    pub log_events: bool,
}

/// Map raw evdev touch coordinates to screen pixels via the per-axis affine
/// calibration in the config (handles the HyperPixel overlay's inverted,
/// offset axes; inversion = cal[0] > cal[1]).
#[cfg(target_os = "linux")]
fn touch_to_screen(cfg: &Config, raw_x: i32, raw_y: i32) -> (i32, i32) {
    let (rx, ry) = if cfg.touch_swap_xy {
        (raw_y as f32, raw_x as f32)
    } else {
        (raw_x as f32, raw_y as f32)
    };
    let map = |v: f32, cal: [f32; 2], to: u32| -> i32 {
        let span = cal[1] - cal[0];
        if span.abs() < 1.0 {
            return 0;
        }
        (((v - cal[0]) / span) * to as f32).clamp(0.0, (to - 1) as f32) as i32
    };
    (
        map(rx, cfg.touch_cal_x, SCREEN_W),
        map(ry, cfg.touch_cal_y, SCREEN_H),
    )
}

/// Mouse and touch collapsed into one pointer.
pub struct PointerState {
    pub down: bool,
    pub pos: (i32, i32),
    /// Press positions seen this frame.
    pub clicks: Vec<(i32, i32)>,
    /// Position while held, if it moved this frame.
    pub drag: Option<(i32, i32)>,
}

pub struct App {
    pub cfg: Config,
    pub mode: Mode,
    pub sliding: SlidingBuffer,
    pub tuner: Tuner,
    pub last_reading: Option<(TunerReading, Instant)>,
    pub spectrum: Spectrum,
    pub spectrum_cursor: Option<i32>,
    pub scope: ScopeParams,
    pub scope_yscale: f32,
    pub trace: Vec<f32>,
    pub triggered: bool,
    pub sample_rate: u32,
    pub device_label: String,
    pub audio_ok: bool,
    pub show_settings: bool,
    /// Input devices shown on the settings page; refreshed when it opens.
    pub device_list: Vec<String>,
}

fn device_label(audio_in: &Option<AudioInput>) -> String {
    match audio_in {
        Some(a) => format!(
            "{}  ·  {} Hz · {} ch",
            a.device_name, a.sample_rate, a.channels
        ),
        None => "NO AUDIO INPUT".to_string(),
    }
}

/// (Re)open the capture stream from the current config and refresh the
/// audio-related app state. Used at channel/rate/device changes and for
/// reconnecting after a device disappears.
fn restart_audio(
    app: &mut App,
    audio_in: &mut Option<AudioInput>,
    consumer: &mut Option<HeapCons<f32>>,
) {
    // Release the current device BEFORE reopening: a second stream opened
    // while the first still holds the same ALSA plug/dsnoop chain fails
    // spuriously and rate-dependently.
    *audio_in = None;
    *consumer = None;
    match crate::audio::start(&app.cfg) {
        Ok((a, c)) => {
            *audio_in = Some(a);
            *consumer = Some(c);
        }
        Err(e) => {
            eprintln!("audio (re)start failed: {e:#}");
            *audio_in = None;
            *consumer = None;
        }
    }
    app.sample_rate = audio_in
        .as_ref()
        .map(|a| a.sample_rate)
        .unwrap_or(app.cfg.sample_rate);
    app.device_label = device_label(audio_in);
    app.audio_ok = audio_in.is_some();
    app.sliding = SlidingBuffer::new(crate::audio::RING_CAPACITY);
    app.last_reading = None;
    // Keep the tuner's low-note reach constant across rate changes.
    let win = crate::dsp::tuner_window_for(app.cfg.tuner_window, app.sample_rate);
    if app.tuner.window() != win {
        app.tuner = Tuner::new(win, app.tuner.a4);
    }
}

fn next_mode(m: Mode) -> Mode {
    let i = Mode::ALL.iter().position(|&x| x == m).unwrap_or(0);
    Mode::ALL[(i + 1) % Mode::ALL.len()]
}

pub fn run(
    cfg: Config,
    cfg_path: PathBuf,
    audio: Option<(AudioInput, HeapCons<f32>)>,
    opts: UiOptions,
) -> Result<()> {
    let sdl = sdl2::init().map_err(anyhow::Error::msg)?;
    let video = sdl.video().map_err(anyhow::Error::msg)?;
    let mut wb = video.window("Eurorack Analyzer", SCREEN_W, SCREEN_H);
    wb.position_centered();
    if cfg.fullscreen {
        wb.fullscreen();
    }
    let window = wb.build()?;
    if cfg.fullscreen {
        sdl.mouse().show_cursor(false);
    }
    let mut canvas = window.into_canvas().accelerated().present_vsync().build()?;
    let texture_creator = canvas.texture_creator();
    let ttf = sdl2::ttf::init()?;

    let font_reg = find_asset("fonts/DejaVuSans.ttf")?;
    let font_bold = find_asset("fonts/DejaVuSans-Bold.ttf")?;
    let fonts = views::Fonts {
        small: ttf.load_font(&font_reg, 14).map_err(anyhow::Error::msg)?,
        body: ttf.load_font(&font_reg, 19).map_err(anyhow::Error::msg)?,
        title: ttf.load_font(&font_bold, 26).map_err(anyhow::Error::msg)?,
        huge: ttf.load_font(&font_bold, 120).map_err(anyhow::Error::msg)?,
    };

    let (mut audio_in, mut consumer) = match audio {
        Some((a, c)) => (Some(a), Some(c)),
        None => (None, None),
    };
    let sample_rate = audio_in
        .as_ref()
        .map(|a| a.sample_rate)
        .unwrap_or(cfg.sample_rate);
    let initial_label = device_label(&audio_in);

    let mut app = App {
        mode: cfg.default_mode,
        sliding: SlidingBuffer::new(crate::audio::RING_CAPACITY),
        tuner: Tuner::new(
            crate::dsp::tuner_window_for(cfg.tuner_window, sample_rate),
            cfg.a4_hz,
        ),
        last_reading: None,
        spectrum: Spectrum::new(cfg.fft_size),
        spectrum_cursor: None,
        scope: ScopeParams {
            trigger_level: cfg.trigger_level,
            edge: cfg.trigger_edge,
            samples_per_px: 4.0,
            frozen: false,
        },
        scope_yscale: 1.0,
        trace: Vec::with_capacity(SCREEN_W as usize),
        triggered: false,
        sample_rate,
        device_label: initial_label,
        audio_ok: audio_in.is_some(),
        show_settings: false,
        device_list: Vec::new(),
        cfg,
    };
    let mut settings_was_open = false;

    let mut pointer = PointerState {
        down: false,
        pos: (0, 0),
        clicks: Vec::new(),
        drag: None,
    };
    let mut events = sdl.event_pump().map_err(anyhow::Error::msg)?;
    let mut drain = vec![0.0f32; 8192];
    let mut frame: u64 = 0;
    let mut metrics = crate::metrics::Metrics::from_env();
    let mut frame_start = Instant::now();

    // Direct evdev touch. When active, SDL's own finger/mouse events are
    // ignored: the Pi's SDL build turns out to deliver touch too, but in
    // uncalibrated panel coordinates that would fight the calibrated path.
    #[cfg(target_os = "linux")]
    let touch_rx = crate::touch::spawn();
    #[cfg(target_os = "linux")]
    let native_touch = touch_rx.is_some();
    #[cfg(not(target_os = "linux"))]
    let native_touch = false;

    'main: loop {
        pointer.clicks.clear();
        pointer.drag = None;
        for event in events.poll_iter() {
            match event {
                Event::Quit { .. } => break 'main,
                Event::KeyDown {
                    keycode: Some(k), ..
                } => {
                    if opts.log_events {
                        eprintln!("[input] key {k:?}");
                    }
                    match k {
                        Keycode::Escape | Keycode::Q | Keycode::F4 => break 'main,
                        Keycode::Tab => app.mode = next_mode(app.mode),
                        _ => {}
                    }
                }
                Event::MouseButtonDown {
                    mouse_btn: MouseButton::Left,
                    x,
                    y,
                    ..
                } if !native_touch => {
                    pointer.down = true;
                    pointer.pos = (x, y);
                    pointer.clicks.push((x, y));
                }
                Event::MouseMotion { x, y, .. } if !native_touch => {
                    pointer.pos = (x, y);
                    if pointer.down {
                        pointer.drag = Some((x, y));
                    }
                }
                Event::MouseButtonUp {
                    mouse_btn: MouseButton::Left,
                    ..
                } if !native_touch => pointer.down = false,
                Event::FingerDown { x, y, .. } if !native_touch => {
                    let (w, h) = canvas.window().size();
                    let p = ((x * w as f32) as i32, (y * h as f32) as i32);
                    pointer.down = true;
                    pointer.pos = p;
                    pointer.clicks.push(p);
                }
                Event::FingerMotion { x, y, .. } if !native_touch => {
                    let (w, h) = canvas.window().size();
                    let p = ((x * w as f32) as i32, (y * h as f32) as i32);
                    pointer.pos = p;
                    pointer.drag = Some(p);
                }
                Event::FingerUp { .. } if !native_touch => pointer.down = false,
                _ => {}
            }
        }

        #[cfg(target_os = "linux")]
        if let Some(rx) = &touch_rx {
            for t in rx.try_iter() {
                let p = touch_to_screen(&app.cfg, t.x, t.y);
                if t.down {
                    if !pointer.down {
                        pointer.clicks.push(p);
                    } else {
                        pointer.drag = Some(p);
                    }
                    pointer.pos = p;
                }
                pointer.down = t.down;
                if opts.log_events {
                    eprintln!(
                        "[input] raw ({},{}) down={} -> screen ({},{})",
                        t.x, t.y, t.down, p.0, p.1
                    );
                }
            }
        }

        if opts.log_events {
            for &(x, y) in &pointer.clicks {
                eprintln!("[input] click ({x},{y})");
            }
        }

        // Surface a died stream (e.g. USB unplug) instead of silently
        // showing a frozen buffer.
        if let Some(a) = &audio_in {
            if a.is_dead() && app.audio_ok {
                app.audio_ok = false;
                app.device_label = format!("INPUT LOST ({}) — open Set to reconnect", a.device_name);
            }
        }

        if let Some(c) = consumer.as_mut() {
            loop {
                let n = c.pop_slice(&mut drain);
                if n == 0 {
                    break;
                }
                app.sliding.push(&drain[..n]);
                metrics.add_samples(n);
            }
        }

        canvas.set_draw_color(views::BG);
        canvas.clear();
        let content = Rect::new(
            0,
            TAB_H as i32,
            SCREEN_W,
            SCREEN_H - TAB_H - STATUS_H,
        );
        let mut audio_cfg_changed = false;
        if app.show_settings {
            audio_cfg_changed =
                views::settings_view(&mut canvas, &texture_creator, &fonts, content, &mut app, &pointer)?;
        } else {
            match app.mode {
                Mode::Tuner => {
                    views::tuner_view(&mut canvas, &texture_creator, &fonts, content, &mut app, &pointer)?
                }
                Mode::Spectrum => {
                    views::spectrum_view(&mut canvas, &texture_creator, &fonts, content, &mut app, &pointer)?
                }
                Mode::Scope => {
                    views::scope_view(&mut canvas, &texture_creator, &fonts, content, &mut app, &pointer)?
                }
            }
        }
        if audio_cfg_changed {
            if let Err(e) = app.cfg.save(&cfg_path) {
                eprintln!("failed to save config: {e:#}");
            }
            restart_audio(&mut app, &mut audio_in, &mut consumer);
        }
        views::tab_bar(&mut canvas, &texture_creator, &fonts, &mut app, &pointer)?;

        // Entering settings rescans devices and reconnects a lost input, so
        // plugging in an interface + opening Set is all it takes.
        if app.show_settings && !settings_was_open {
            app.device_list = crate::audio::list_input_names();
            if !app.audio_ok {
                restart_audio(&mut app, &mut audio_in, &mut consumer);
            }
        }
        settings_was_open = app.show_settings;
        views::status_line(&mut canvas, &texture_creator, &fonts, &app)?;
        canvas.present();

        if opts.print_pitch && frame % 30 == 0 {
            let rms = crate::dsp::rms(app.sliding.latest(2048));
            match app.last_reading {
                Some((r, t)) if t.elapsed() < std::time::Duration::from_millis(750) => {
                    eprintln!(
                        "[pitch] {}{} {:+.1}c  {:.2} Hz  clarity {:.2}  rms {:.4}",
                        r.note.name, r.note.octave, r.note.cents, r.note.freq, r.clarity, rms
                    )
                }
                _ => eprintln!("[pitch] none  rms {:.4}", rms),
            }
        }

        if metrics.enabled() {
            let mode_str = if app.show_settings {
                "settings"
            } else {
                app.mode.label()
            };
            let rms = crate::dsp::rms(app.sliding.latest(1024));
            metrics.record_frame(frame_start.elapsed());
            metrics.maybe_flush(mode_str, app.audio_ok, rms);
        }
        frame_start = Instant::now();

        frame += 1;
        if let Some(max) = opts.max_frames {
            if frame >= max {
                break 'main;
            }
        }
    }

    // Persist the knobs the user can turn at runtime.
    app.cfg.a4_hz = app.tuner.a4;
    app.cfg.trigger_level = app.scope.trigger_level;
    app.cfg.trigger_edge = app.scope.edge;
    if let Err(e) = app.cfg.save(&cfg_path) {
        eprintln!("failed to save config: {e:#}");
    }
    Ok(())
}

fn find_asset(rel: &str) -> Result<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("assets").join(rel));
        }
    }
    candidates.push(PathBuf::from("assets").join(rel));
    // Raspbian / Debian system fonts as a last resort.
    if let Some(name) = rel.strip_prefix("fonts/") {
        candidates.push(PathBuf::from("/usr/share/fonts/truetype/dejavu").join(name));
    }
    for c in &candidates {
        if c.exists() {
            return Ok(c.clone());
        }
    }
    Err(anyhow!("asset {rel} not found; looked in {candidates:?}"))
}
