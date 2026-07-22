use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum InputChannel {
    Left,
    Right,
    Mix,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Tuner,
    Spectrum,
    Scope,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::Tuner, Mode::Spectrum, Mode::Scope];

    pub fn label(self) -> &'static str {
        match self {
            Mode::Tuner => "Tuner",
            Mode::Spectrum => "Spectrum",
            Mode::Scope => "Scope",
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TriggerEdge {
    Rising,
    Falling,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    /// Reference pitch for the tuner.
    pub a4_hz: f32,
    /// Requested capture rate; the device's actual rate wins if it can't do this one.
    pub sample_rate: u32,
    /// Which channel(s) feed the analyzers.
    pub input_channel: InputChannel,
    /// Substring match against ALSA/CoreAudio device names; None = system default input.
    pub device_name: Option<String>,
    pub default_mode: Mode,
    /// Multiply raw samples by this to recover volts at the module output
    /// (encodes the external attenuator ratio; set via calibration).
    pub attenuation_scale: f32,
    pub trigger_level: f32,
    pub trigger_edge: TriggerEdge,
    pub fft_size: usize,
    /// Analysis window for pitch detection. 8192 @ 48 kHz resolves down to ~C1.
    pub tuner_window: usize,
    pub fullscreen: bool,
    pub brightness: f32,
    /// Raw evdev touch values at the screen's [left, right] edges. The
    /// HyperPixel overlay on this Pi reports a swapped/inverted coordinate
    /// system (X right->left over ~320..799, Y bottom->top over ~-320..479),
    /// so calibration is affine per axis; inversion = first value > second.
    pub touch_cal_x: [f32; 2],
    /// Raw evdev touch values at the screen's [top, bottom] edges.
    pub touch_cal_y: [f32; 2],
    /// Swap raw X/Y before applying the calibration (not needed on this panel).
    pub touch_swap_xy: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            a4_hz: 440.0,
            sample_rate: 48_000,
            input_channel: InputChannel::Left,
            device_name: None,
            default_mode: Mode::Tuner,
            attenuation_scale: 1.0,
            trigger_level: 0.0,
            trigger_edge: TriggerEdge::Rising,
            fft_size: 4096,
            tuner_window: 8192,
            fullscreen: false,
            brightness: 1.0,
            touch_cal_x: [799.0, 320.0],
            touch_cal_y: [479.0, -320.0],
            touch_swap_xy: false,
        }
    }
}

impl Config {
    pub fn load_or_create(path: &Path) -> Result<Config> {
        if path.exists() {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("reading config {}", path.display()))?;
            let cfg = toml::from_str(&text)
                .with_context(|| format!("parsing config {}", path.display()))?;
            Ok(cfg)
        } else {
            let cfg = Config::default();
            cfg.save(path)?;
            Ok(cfg)
        }
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("creating config dir {}", dir.display()))?;
        }
        let text = toml::to_string_pretty(self)?;
        std::fs::write(path, text)
            .with_context(|| format!("writing config {}", path.display()))?;
        Ok(())
    }
}

pub fn default_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("eurorack-analyzer")
        .join("config.toml")
}
