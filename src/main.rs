mod audio;
mod compat;
mod config;
mod dsp;
mod metrics;
#[cfg(target_os = "linux")]
mod touch;
mod ui;

use anyhow::{bail, Context, Result};
use std::path::PathBuf;

const USAGE: &str = "eurorack-analyzer [options]

Options:
  --config <path>    config file (default: ~/.config/eurorack-analyzer/config.toml)
  --device <substr>  pick input device by name substring
  --list-devices     list capture devices and exit
  --fullscreen       fullscreen kiosk mode (used on the Pi)
  --frames <n>       exit after n frames (headless smoke testing)
  --print-pitch      log tuner readings to stderr (debugging over SSH)
  --log-events       log pointer/touch events to stderr (touch calibration)
  --help             show this help";

fn main() -> Result<()> {
    let mut cfg_path: Option<PathBuf> = None;
    let mut device: Option<String> = None;
    let mut list_devices = false;
    let mut fullscreen = false;
    let mut max_frames: Option<u64> = None;
    let mut print_pitch = false;
    let mut log_events = false;

    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" => cfg_path = Some(args.next().context("--config needs a path")?.into()),
            "--device" => device = Some(args.next().context("--device needs a name")?),
            "--list-devices" => list_devices = true,
            "--fullscreen" => fullscreen = true,
            "--print-pitch" => print_pitch = true,
            "--log-events" => log_events = true,
            "--frames" => {
                max_frames = Some(
                    args.next()
                        .context("--frames needs a number")?
                        .parse()
                        .context("--frames needs a number")?,
                )
            }
            "--help" | "-h" => {
                println!("{USAGE}");
                return Ok(());
            }
            other => bail!("unknown argument {other:?}\n{USAGE}"),
        }
    }

    if list_devices {
        return audio::list_input_devices();
    }

    let cfg_path = cfg_path.unwrap_or_else(config::default_path);
    let mut cfg = config::Config::load_or_create(&cfg_path)?;
    if device.is_some() {
        cfg.device_name = device;
    }
    if fullscreen {
        cfg.fullscreen = true;
    }

    // Run the UI even without audio so display bring-up on the Pi can be
    // tested before an interface is connected.
    let audio_in = match audio::start(&cfg) {
        Ok(pair) => Some(pair),
        Err(e) => {
            eprintln!("WARNING: audio capture unavailable: {e:#}");
            None
        }
    };

    let result = ui::run(
        cfg,
        cfg_path,
        audio_in,
        ui::UiOptions {
            max_frames,
            print_pitch,
            log_events,
        },
    );

    // Deliberate quit under the kiosk (F4/Esc/Q): hand the console back by
    // starting the autologin getty on tty1. Crashes skip this, so systemd's
    // Restart=on-failure never races a starting getty.
    if result.is_ok() && std::env::var_os("EURORACK_KIOSK").is_some() {
        let _ = std::process::Command::new("sudo")
            .args(["systemctl", "--no-block", "start", "getty@tty1"])
            .spawn();
    }
    result
}
