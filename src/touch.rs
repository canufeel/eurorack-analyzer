//! Direct evdev touchscreen input (Linux only).
//!
//! The Pi's SDL 2.0.8+1rpi build has no libudev, so its console backend
//! (dispmanx) never sees the Goodix panel. We read it ourselves on a thread
//! and hand normalized panel coordinates to the UI, which applies the
//! rotation configured by `touch_rotate` (the DPI display is rotated via
//! `display_rotate=1`, but evdev coordinates are always in raw panel space).

use evdev::{AbsoluteAxisType, Device, InputEventKind, Key, PropType};
use std::sync::mpsc::{channel, Receiver};

/// One touch state snapshot in raw evdev coordinates. No normalization here:
/// this panel's driver emits values outside its advertised absinfo range
/// (negative Y), so mapping to screen space is left to the configurable
/// calibration in the UI layer.
#[derive(Clone, Copy, Debug)]
pub struct RawTouch {
    pub down: bool,
    pub x: i32,
    pub y: i32,
}

fn is_touchscreen(d: &Device) -> bool {
    let name = d.name().unwrap_or("").to_lowercase();
    if name.contains("goodix") || name.contains("touchscreen") {
        return true;
    }
    // Generic: a direct-input device (screen, not touchpad) with absolute X.
    d.properties().contains(PropType::DIRECT)
        && d.supported_absolute_axes()
            .map_or(false, |a| a.contains(AbsoluteAxisType::ABS_X))
}

/// Find the touchscreen and start the reader thread. Returns None (with a
/// note on stderr) when no panel is present — e.g. desktop Linux.
pub fn spawn() -> Option<Receiver<RawTouch>> {
    let (path, mut dev) = evdev::enumerate().find(|(_, d)| is_touchscreen(d))?;

    let abs = dev.get_abs_state().ok()?;
    let xi = abs[AbsoluteAxisType::ABS_X.0 as usize];
    let yi = abs[AbsoluteAxisType::ABS_Y.0 as usize];
    if xi.maximum <= xi.minimum || yi.maximum <= yi.minimum {
        return None;
    }
    eprintln!(
        "touch: {} ({}) x {}..{} y {}..{}",
        path.display(),
        dev.name().unwrap_or("?"),
        xi.minimum,
        xi.maximum,
        yi.minimum,
        yi.maximum
    );

    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let (mut x, mut y, mut down) = (xi.minimum, yi.minimum, false);
        loop {
            let events = match dev.fetch_events() {
                Ok(e) => e,
                Err(_) => return,
            };
            let mut dirty = false;
            for ev in events {
                match ev.kind() {
                    InputEventKind::AbsAxis(AbsoluteAxisType::ABS_X) => {
                        x = ev.value();
                        dirty = true;
                    }
                    InputEventKind::AbsAxis(AbsoluteAxisType::ABS_Y) => {
                        y = ev.value();
                        dirty = true;
                    }
                    InputEventKind::Key(Key::BTN_TOUCH) => {
                        down = ev.value() != 0;
                        dirty = true;
                    }
                    _ => {}
                }
            }
            if dirty {
                if tx.send(RawTouch { down, x, y }).is_err() {
                    return;
                }
            }
        }
    });
    Some(rx)
}
