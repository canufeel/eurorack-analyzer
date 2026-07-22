use super::{App, PointerState, SCREEN_H, SCREEN_W, STATUS_H, TAB_H};
use crate::config::{InputChannel, Mode, TriggerEdge};
use crate::dsp::{self, freq_to_note, scope, spectrum::DB_FLOOR};
use anyhow::Result;
use sdl2::pixels::Color;
use sdl2::rect::{Point, Rect};
use sdl2::render::{TextureCreator, WindowCanvas};
use sdl2::ttf::Font;
use sdl2::video::WindowContext;
use std::time::{Duration, Instant};

pub const BG: Color = Color::RGB(16, 18, 22);
const PANEL: Color = Color::RGB(28, 31, 38);
const PANEL_DARK: Color = Color::RGB(10, 12, 15);
const ACCENT: Color = Color::RGB(80, 200, 255);
const TEXT: Color = Color::RGB(225, 228, 235);
const DIM: Color = Color::RGB(120, 126, 140);
const GOOD: Color = Color::RGB(90, 220, 130);
const WARN: Color = Color::RGB(250, 190, 80);
const BAD: Color = Color::RGB(240, 90, 90);
const GRID: Color = Color::RGB(45, 50, 60);
const TRACE: Color = Color::RGB(120, 230, 160);
const PEAK: Color = Color::RGB(85, 105, 135);

type Canvas = WindowCanvas;
type Tc = TextureCreator<WindowContext>;

pub struct Fonts<'ttf> {
    pub small: Font<'ttf, 'static>,
    pub body: Font<'ttf, 'static>,
    pub title: Font<'ttf, 'static>,
    pub huge: Font<'ttf, 'static>,
}

#[derive(Clone, Copy)]
pub enum Align {
    Left,
    Center,
    Right,
}

fn fill(canvas: &mut Canvas, rect: Rect, color: Color) -> Result<()> {
    canvas.set_draw_color(color);
    canvas.fill_rect(rect).map_err(anyhow::Error::msg)
}

fn line(canvas: &mut Canvas, a: Point, b: Point, color: Color) -> Result<()> {
    canvas.set_draw_color(color);
    canvas.draw_line(a, b).map_err(anyhow::Error::msg)
}

fn polyline(canvas: &mut Canvas, pts: &[Point], color: Color) -> Result<()> {
    if pts.len() < 2 {
        return Ok(());
    }
    canvas.set_draw_color(color);
    canvas.draw_lines(pts).map_err(anyhow::Error::msg)
}

pub fn draw_text(
    canvas: &mut Canvas,
    tc: &Tc,
    font: &Font,
    text: &str,
    color: Color,
    x: i32,
    y: i32,
    align: Align,
) -> Result<Rect> {
    if text.is_empty() {
        return Ok(Rect::new(x, y, 0, 0));
    }
    let surface = font.render(text).blended(color)?;
    let texture = tc.create_texture_from_surface(&surface)?;
    let q = texture.query();
    let dst_x = match align {
        Align::Left => x,
        Align::Center => x - q.width as i32 / 2,
        Align::Right => x - q.width as i32,
    };
    let dst = Rect::new(dst_x, y, q.width, q.height);
    canvas.copy(&texture, None, Some(dst)).map_err(anyhow::Error::msg)?;
    Ok(dst)
}

fn button(
    canvas: &mut Canvas,
    tc: &Tc,
    font: &Font,
    rect: Rect,
    label: &str,
    active: bool,
    pointer: &PointerState,
) -> Result<bool> {
    let hit = pointer
        .clicks
        .iter()
        .any(|&(x, y)| rect.contains_point(Point::new(x, y)));
    fill(canvas, rect, if active { Color::RGB(40, 80, 100) } else { PANEL })?;
    canvas.set_draw_color(if active { ACCENT } else { GRID });
    canvas.draw_rect(rect).map_err(anyhow::Error::msg)?;
    draw_text(
        canvas,
        tc,
        font,
        label,
        TEXT,
        rect.x() + rect.width() as i32 / 2,
        rect.y() + (rect.height() as i32 - font.height()) / 2,
        Align::Center,
    )?;
    Ok(hit)
}

pub fn tab_bar(
    canvas: &mut Canvas,
    tc: &Tc,
    fonts: &Fonts,
    app: &mut App,
    pointer: &PointerState,
) -> Result<()> {
    fill(canvas, Rect::new(0, 0, SCREEN_W, TAB_H), PANEL_DARK)?;
    let tab_w: u32 = 150;
    for (i, m) in Mode::ALL.iter().enumerate() {
        let r = Rect::new(8 + i as i32 * (tab_w as i32 + 8), 8, tab_w, TAB_H - 16);
        let active = app.mode == *m && !app.show_settings;
        if button(canvas, tc, &fonts.body, r, m.label(), active, pointer)? {
            app.mode = *m;
            app.show_settings = false;
        }
    }

    // Settings toggle.
    let gear = Rect::new(SCREEN_W as i32 - 60, 8, 52, TAB_H - 16);
    if button(canvas, tc, &fonts.body, gear, "Set", app.show_settings, pointer)? {
        app.show_settings = !app.show_settings;
    }

    // Input level meter (the original "capture proof").
    let recent = app.sliding.latest(1024);
    let rms = dsp::rms(recent);
    let peak = recent.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    let db = 20.0 * (rms + 1e-6).log10();
    let meter = Rect::new(SCREEN_W as i32 - 300, 16, 140, TAB_H - 32);
    fill(canvas, meter, Color::RGB(5, 6, 8))?;
    let frac = ((db + 60.0) / 60.0).clamp(0.0, 1.0);
    let w = (frac * meter.width() as f32) as u32;
    if w > 0 {
        let color = if peak > 0.98 {
            BAD
        } else if db > -12.0 {
            WARN
        } else {
            GOOD
        };
        fill(canvas, Rect::new(meter.x(), meter.y(), w, meter.height()), color)?;
    }
    draw_text(
        canvas,
        tc,
        &fonts.small,
        &format!("{db:>5.1} dB"),
        TEXT,
        SCREEN_W as i32 - 68,
        (TAB_H as i32 - fonts.small.height()) / 2,
        Align::Right,
    )?;
    Ok(())
}

/// Returns true when an audio-affecting setting changed (channel, sample
/// rate, device) — the caller persists the config and restarts capture.
pub fn settings_view(
    canvas: &mut Canvas,
    tc: &Tc,
    fonts: &Fonts,
    rect: Rect,
    app: &mut App,
    pointer: &PointerState,
) -> Result<bool> {
    let mut changed = false;
    let x = rect.x() + 30;
    draw_text(canvas, tc, &fonts.title, "Settings", TEXT, x, rect.y() + 10, Align::Left)?;

    // Input channel.
    draw_text(canvas, tc, &fonts.body, "Input channel", DIM, x, rect.y() + 58, Align::Left)?;
    let choices = [
        (InputChannel::Left, "Left"),
        (InputChannel::Right, "Right"),
        (InputChannel::Mix, "Mix"),
    ];
    for (i, (ch, label)) in choices.iter().enumerate() {
        let r = Rect::new(x + i as i32 * 122, rect.y() + 88, 110, 48);
        if button(canvas, tc, &fonts.body, r, label, app.cfg.input_channel == *ch, pointer)?
            && app.cfg.input_channel != *ch
        {
            app.cfg.input_channel = *ch;
            changed = true;
        }
    }

    // Sample rate (a request — the device may override; the status line
    // shows the actual rate).
    let x2 = x + 400;
    draw_text(canvas, tc, &fonts.body, "Sample rate", DIM, x2, rect.y() + 58, Align::Left)?;
    let rates: [(u32, &str); 4] = [
        (44_100, "44.1k"),
        (48_000, "48k"),
        (96_000, "96k"),
        (192_000, "192k"),
    ];
    for (i, (rate, label)) in rates.iter().enumerate() {
        let r = Rect::new(x2 + i as i32 * 86, rect.y() + 88, 80, 48);
        if button(canvas, tc, &fonts.body, r, label, app.cfg.sample_rate == *rate, pointer)?
            && app.cfg.sample_rate != *rate
        {
            app.cfg.sample_rate = *rate;
            changed = true;
        }
    }

    // Input device.
    draw_text(canvas, tc, &fonts.body, "Input device", DIM, x, rect.y() + 156, Align::Left)?;
    let rescan = Rect::new(rect.x() + rect.width() as i32 - 150, rect.y() + 150, 120, 38);
    if button(canvas, tc, &fonts.body, rescan, "Rescan", false, pointer)? {
        app.device_list = crate::audio::list_input_names();
        if !app.audio_ok {
            changed = true;
        }
    }
    let mut row_y = rect.y() + 194;
    let row_w = rect.width() - 60;
    let auto = Rect::new(x, row_y, row_w, 34);
    if button(canvas, tc, &fonts.small, auto, "Auto (first working device)", app.cfg.device_name.is_none(), pointer)?
        && app.cfg.device_name.is_some()
    {
        app.cfg.device_name = None;
        changed = true;
    }
    row_y += 38;
    let devices = app.device_list.clone();
    for name in devices.iter().take(3) {
        let selected = app.cfg.device_name.as_deref() == Some(name.as_str());
        let r = Rect::new(x, row_y, row_w, 34);
        if button(canvas, tc, &fonts.small, r, name, selected, pointer)? && !selected {
            app.cfg.device_name = Some(name.clone());
            changed = true;
        }
        row_y += 38;
    }
    if devices.is_empty() {
        draw_text(canvas, tc, &fonts.small, "no capture devices found", BAD, x, row_y + 4, Align::Left)?;
        row_y += 38;
    }

    draw_text(
        canvas,
        tc,
        &fonts.small,
        &format!("Active: {}", app.device_label),
        if app.audio_ok { DIM } else { BAD },
        x,
        row_y + 6,
        Align::Left,
    )?;
    Ok(changed)
}

pub fn status_line(canvas: &mut Canvas, tc: &Tc, fonts: &Fonts, app: &App) -> Result<()> {
    let y = (SCREEN_H - STATUS_H) as i32;
    fill(canvas, Rect::new(0, y, SCREEN_W, STATUS_H), PANEL_DARK)?;
    let color = if app.audio_ok { DIM } else { BAD };
    draw_text(canvas, tc, &fonts.small, &app.device_label, color, 10, y + 4, Align::Left)?;
    Ok(())
}

pub fn tuner_view(
    canvas: &mut Canvas,
    tc: &Tc,
    fonts: &Fonts,
    rect: Rect,
    app: &mut App,
    pointer: &PointerState,
) -> Result<()> {
    if let Some(r) = app
        .tuner
        .analyze(app.sliding.latest(app.tuner.window()), app.sample_rate)
    {
        app.last_reading = Some((r, Instant::now()));
    }
    let reading = match app.last_reading {
        Some((r, t)) if t.elapsed() < Duration::from_millis(750) => Some(r),
        _ => None,
    };

    let cx = rect.x() + rect.width() as i32 / 2;
    match reading {
        Some(r) => {
            let in_tune = r.note.cents.abs() < 3.0;
            draw_text(
                canvas,
                tc,
                &fonts.huge,
                &format!("{}{}", r.note.name, r.note.octave),
                if in_tune { GOOD } else { TEXT },
                cx,
                rect.y() + 20,
                Align::Center,
            )?;
            draw_text(
                canvas,
                tc,
                &fonts.title,
                &format!("{:.2} Hz", r.note.freq),
                ACCENT,
                cx,
                rect.y() + 170,
                Align::Center,
            )?;
            draw_text(
                canvas,
                tc,
                &fonts.small,
                &format!("{:+.1} cents · clarity {:.2}", r.note.cents, r.clarity),
                DIM,
                cx,
                rect.y() + 205,
                Align::Center,
            )?;
        }
        None => {
            draw_text(canvas, tc, &fonts.huge, "--", DIM, cx, rect.y() + 20, Align::Center)?;
            draw_text(
                canvas,
                tc,
                &fonts.small,
                "no stable pitch",
                DIM,
                cx,
                rect.y() + 205,
                Align::Center,
            )?;
        }
    }

    cents_bar(
        canvas,
        tc,
        fonts,
        Rect::new(rect.x() + 60, rect.y() + 240, rect.width() - 120, 56),
        reading.map(|r| r.note.cents),
    )?;

    // A4 reference row.
    let y = rect.y() + rect.height() as i32 - 60;
    if button(canvas, tc, &fonts.title, Rect::new(cx - 160, y, 52, 48), "-", false, pointer)? {
        app.tuner.a4 = (app.tuner.a4 - 1.0).max(400.0);
    }
    if button(canvas, tc, &fonts.title, Rect::new(cx + 108, y, 52, 48), "+", false, pointer)? {
        app.tuner.a4 = (app.tuner.a4 + 1.0).min(480.0);
    }
    draw_text(
        canvas,
        tc,
        &fonts.body,
        &format!("A4 = {:.0} Hz", app.tuner.a4),
        TEXT,
        cx,
        y + 12,
        Align::Center,
    )?;
    Ok(())
}

fn cents_bar(
    canvas: &mut Canvas,
    tc: &Tc,
    fonts: &Fonts,
    rect: Rect,
    cents: Option<f32>,
) -> Result<()> {
    fill(canvas, rect, PANEL_DARK)?;
    let cx = rect.x() + rect.width() as i32 / 2;
    // In-tune zone (±3 cents).
    let zone_w = (rect.width() as f32 * 3.0 / 100.0) as u32;
    fill(
        canvas,
        Rect::new(cx - zone_w as i32, rect.y(), zone_w * 2, rect.height()),
        Color::RGB(25, 55, 35),
    )?;
    // Ticks every 10 cents.
    for i in -5..=5i32 {
        let x = cx + i * rect.width() as i32 / 10;
        let h = if i == 0 { rect.height() as i32 } else { 10 };
        line(
            canvas,
            Point::new(x, rect.y()),
            Point::new(x, rect.y() + h),
            GRID,
        )?;
    }
    draw_text(canvas, tc, &fonts.small, "-50", DIM, rect.x() + 4, rect.y() + 4, Align::Left)?;
    draw_text(
        canvas,
        tc,
        &fonts.small,
        "+50",
        DIM,
        rect.x() + rect.width() as i32 - 4,
        rect.y() + 4,
        Align::Right,
    )?;
    if let Some(c) = cents {
        let c = c.clamp(-50.0, 50.0);
        let x = cx + (c / 100.0 * rect.width() as f32) as i32;
        let color = if c.abs() < 3.0 { GOOD } else if c.abs() < 15.0 { WARN } else { BAD };
        fill(
            canvas,
            Rect::new(x - 2, rect.y(), 5, rect.height()),
            color,
        )?;
    }
    Ok(())
}

pub fn spectrum_view(
    canvas: &mut Canvas,
    tc: &Tc,
    fonts: &Fonts,
    rect: Rect,
    app: &mut App,
    pointer: &PointerState,
) -> Result<()> {
    app.spectrum.analyze(app.sliding.as_slice());

    let plot = Rect::new(
        rect.x() + 46,
        rect.y() + 12,
        rect.width() - 58,
        rect.height() - 74,
    );

    for &(x, y) in &pointer.clicks {
        if plot.contains_point(Point::new(x, y)) {
            app.spectrum_cursor = Some(x - plot.x());
        }
    }
    if let Some((x, y)) = pointer.drag {
        if plot.contains_point(Point::new(x, y)) {
            app.spectrum_cursor = Some(x - plot.x());
        }
    }

    fill(canvas, plot, PANEL_DARK)?;

    let f_min = 20.0f32;
    let f_max = (app.sample_rate as f32 / 2.0).max(f_min * 2.0);
    let log_span = (f_max / f_min).ln();
    let w = plot.width() as i32;
    let h = plot.height() as i32;
    let freq_to_x = |f: f32| -> i32 { plot.x() + ((f / f_min).ln() / log_span * w as f32) as i32 };
    let x_to_freq = |px: i32| -> f32 { f_min * ((px as f32 / w as f32) * log_span).exp() };
    let db_to_y = |db: f32| -> i32 {
        plot.y() + ((1.0 - (db - DB_FLOOR) / (0.0 - DB_FLOOR)).clamp(0.0, 1.0) * h as f32) as i32
    };

    // dB gridlines every 20 dB.
    let mut db_line = 0.0f32;
    while db_line >= DB_FLOOR + 10.0 {
        let y = db_to_y(db_line);
        line(canvas, Point::new(plot.x(), y), Point::new(plot.x() + w, y), GRID)?;
        draw_text(
            canvas,
            tc,
            &fonts.small,
            &format!("{:.0}", db_line),
            DIM,
            plot.x() - 6,
            y - 8,
            Align::Right,
        )?;
        db_line -= 20.0;
    }
    // Frequency gridlines.
    for &f in &[
        20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0, 5_000.0, 10_000.0, 20_000.0, 50_000.0,
    ] {
        if f < f_min || f > f_max {
            continue;
        }
        let x = freq_to_x(f);
        line(canvas, Point::new(x, plot.y()), Point::new(x, plot.y() + h), GRID)?;
        let label = if f >= 1000.0 {
            format!("{:.0}k", f / 1000.0)
        } else {
            format!("{f:.0}")
        };
        draw_text(canvas, tc, &fonts.small, &label, DIM, x, plot.y() + h + 4, Align::Center)?;
    }

    // Column-wise max over the bins that land in each pixel.
    let bins = app.spectrum.bins_db();
    let peaks = app.spectrum.peaks_db();
    let n = app.spectrum.size();
    let bin_hz = app.sample_rate as f32 / n as f32;
    let col_db = |px: i32, data: &[f32]| -> f32 {
        let f0 = x_to_freq(px);
        let f1 = x_to_freq(px + 1);
        let b0 = ((f0 / bin_hz) as usize).clamp(1, data.len() - 1);
        let b1 = ((f1 / bin_hz).ceil() as usize).clamp(b0 + 1, data.len());
        data[b0..b1].iter().copied().fold(DB_FLOOR, f32::max)
    };

    if app.spectrum.peak_hold {
        let pts: Vec<Point> = (0..w)
            .map(|px| Point::new(plot.x() + px, db_to_y(col_db(px, peaks))))
            .collect();
        polyline(canvas, &pts, PEAK)?;
    }
    let pts: Vec<Point> = (0..w)
        .map(|px| Point::new(plot.x() + px, db_to_y(col_db(px, bins))))
        .collect();
    polyline(canvas, &pts, TRACE)?;

    // Readout cursor.
    if let Some(cpx) = app.spectrum_cursor {
        let cpx = cpx.clamp(0, w - 1);
        let x = plot.x() + cpx;
        line(canvas, Point::new(x, plot.y()), Point::new(x, plot.y() + h), ACCENT)?;
        let f = x_to_freq(cpx);
        let db = col_db(cpx, bins);
        let note = freq_to_note(f, app.tuner.a4);
        draw_text(
            canvas,
            tc,
            &fonts.body,
            &format!("{f:.0} Hz · {db:.1} dB · {}{} {:+.0}c", note.name, note.octave, note.cents),
            ACCENT,
            plot.x() + w - 8,
            plot.y() + 6,
            Align::Right,
        )?;
    }

    // Controls.
    let by = rect.y() + rect.height() as i32 - 46;
    let label = if app.spectrum.peak_hold { "Peak hold: on" } else { "Peak hold: off" };
    if button(canvas, tc, &fonts.body, Rect::new(rect.x() + 10, by, 170, 40), label, app.spectrum.peak_hold, pointer)? {
        let on = !app.spectrum.peak_hold;
        app.spectrum.peak_hold = on;
        app.spectrum.reset_peaks();
    }
    if button(canvas, tc, &fonts.body, Rect::new(rect.x() + 190, by, 120, 40), "Clear", false, pointer)? {
        app.spectrum.reset_peaks();
        app.spectrum_cursor = None;
    }
    Ok(())
}

pub fn scope_view(
    canvas: &mut Canvas,
    tc: &Tc,
    fonts: &Fonts,
    rect: Rect,
    app: &mut App,
    pointer: &PointerState,
) -> Result<()> {
    let plot = Rect::new(
        rect.x() + 10,
        rect.y() + 12,
        rect.width() - 20,
        rect.height() - 74,
    );

    if !app.scope.frozen {
        app.triggered = scope::extract_trace(
            app.sliding.as_slice(),
            &app.scope,
            plot.width() as usize,
            &mut app.trace,
        );
    }

    // Smoothed vertical auto-range.
    let peak = app
        .trace
        .iter()
        .fold(0.0f32, |m, s| m.max(s.abs()))
        .max(0.05);
    app.scope_yscale = app.scope_yscale * 0.9 + (peak * 1.25) * 0.1;
    let scale = app.scope_yscale;

    // Drag inside the plot sets the trigger level.
    if let Some((x, y)) = pointer.drag {
        if plot.contains_point(Point::new(x, y)) {
            let frac = (plot.center().y() - y) as f32 / (plot.height() as f32 / 2.0);
            app.scope.trigger_level = (frac * scale).clamp(-1.0, 1.0);
        }
    }

    fill(canvas, plot, PANEL_DARK)?;
    let cy = plot.center().y();
    // Horizontal graticule.
    for i in 1..4 {
        let dy = i * plot.height() as i32 / 4;
        line(canvas, Point::new(plot.x(), cy - dy), Point::new(plot.x() + plot.width() as i32, cy - dy), GRID)?;
        line(canvas, Point::new(plot.x(), cy + dy), Point::new(plot.x() + plot.width() as i32, cy + dy), GRID)?;
    }
    for i in 1..10 {
        let x = plot.x() + i * plot.width() as i32 / 10;
        line(canvas, Point::new(x, plot.y()), Point::new(x, plot.y() + plot.height() as i32), GRID)?;
    }
    line(canvas, Point::new(plot.x(), cy), Point::new(plot.x() + plot.width() as i32, cy), DIM)?;

    // Trigger level (dashed).
    let ty = cy - (app.scope.trigger_level / scale * plot.height() as f32 / 2.0) as i32;
    if ty > plot.y() && ty < plot.y() + plot.height() as i32 {
        canvas.set_draw_color(WARN);
        let mut x = plot.x();
        while x < plot.x() + plot.width() as i32 {
            canvas
                .draw_line(Point::new(x, ty), Point::new((x + 6).min(plot.x() + plot.width() as i32), ty))
                .map_err(anyhow::Error::msg)?;
            x += 14;
        }
    }

    // The trace itself.
    let half_h = plot.height() as f32 / 2.0;
    let pts: Vec<Point> = app
        .trace
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let y = cy - ((s / scale).clamp(-1.0, 1.0) * half_h) as i32;
            Point::new(plot.x() + i as i32, y)
        })
        .collect();
    polyline(canvas, &pts, TRACE)?;

    // Controls.
    let by = rect.y() + rect.height() as i32 - 46;
    let mut bx = rect.x() + 10;
    if button(canvas, tc, &fonts.body, Rect::new(bx, by, 90, 40), "Zoom -", false, pointer)? {
        app.scope.samples_per_px = (app.scope.samples_per_px * 2.0).min(64.0);
    }
    bx += 98;
    if button(canvas, tc, &fonts.body, Rect::new(bx, by, 90, 40), "Zoom +", false, pointer)? {
        app.scope.samples_per_px = (app.scope.samples_per_px / 2.0).max(0.5);
    }
    bx += 98;
    let edge_label = match app.scope.edge {
        TriggerEdge::Rising => "Edge /",
        TriggerEdge::Falling => "Edge \\",
    };
    if button(canvas, tc, &fonts.body, Rect::new(bx, by, 90, 40), edge_label, false, pointer)? {
        app.scope.edge = match app.scope.edge {
            TriggerEdge::Rising => TriggerEdge::Falling,
            TriggerEdge::Falling => TriggerEdge::Rising,
        };
    }
    bx += 98;
    let freeze_label = if app.scope.frozen { "Run" } else { "Freeze" };
    if button(canvas, tc, &fonts.body, Rect::new(bx, by, 90, 40), freeze_label, app.scope.frozen, pointer)? {
        app.scope.frozen = !app.scope.frozen;
    }

    let win_ms =
        plot.width() as f32 * app.scope.samples_per_px / app.sample_rate as f32 * 1000.0;
    let status = format!(
        "{}  ·  {:.1} ms window  ·  ±{:.2}  ·  trig {:+.2}",
        if app.scope.frozen {
            "FROZEN"
        } else if app.triggered {
            "TRIG"
        } else {
            "free-run"
        },
        win_ms,
        scale,
        app.scope.trigger_level,
    );
    draw_text(
        canvas,
        tc,
        &fonts.small,
        &status,
        if app.triggered { GOOD } else { DIM },
        rect.x() + rect.width() as i32 - 10,
        by + 12,
        Align::Right,
    )?;
    Ok(())
}
