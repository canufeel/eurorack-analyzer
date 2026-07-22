use anyhow::{anyhow, Context, Result};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SizedSample};
use ringbuf::traits::{Producer, Split};
use ringbuf::{HeapCons, HeapProd, HeapRb};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::config::{Config, InputChannel};

/// ~0.68 s @ 48 kHz — comfortably holds the largest analysis window (16384).
pub const RING_CAPACITY: usize = 1 << 15;

pub struct AudioInput {
    /// Held to keep capture running; dropping it stops the stream.
    #[allow(dead_code)]
    pub stream: cpal::Stream,
    pub sample_rate: u32,
    pub channels: u16,
    pub device_name: String,
    /// Set by the stream error callback when the device disappears
    /// (e.g. USB unplug) so the UI can surface it and offer a reconnect.
    pub dead: Arc<AtomicBool>,
}

impl AudioInput {
    pub fn is_dead(&self) -> bool {
        self.dead.load(Ordering::Relaxed)
    }
}

/// Input device names for the settings page. ALSA lists many aliases per
/// card; collapse to one entry per card (preferring `default:CARD=x`).
pub fn list_input_names() -> Vec<String> {
    let host = cpal::default_host();
    let all: Vec<String> = match host.input_devices() {
        Ok(devs) => devs.filter_map(|d| d.name().ok()).collect(),
        Err(_) => Vec::new(),
    };
    if !all.iter().any(|n| n.contains("CARD=")) {
        return all;
    }
    let mut seen = std::collections::HashSet::new();
    let filtered: Vec<String> = all
        .iter()
        .filter(|n| {
            let card = match n.split("CARD=").nth(1) {
                Some(rest) => rest.split([',', ':']).next().unwrap_or(rest).to_string(),
                None => return false,
            };
            (n.starts_with("default:") || n.starts_with("sysdefault:")) && seen.insert(card)
        })
        .cloned()
        .collect();
    if filtered.is_empty() {
        all
    } else {
        filtered
    }
}

pub fn list_input_devices() -> Result<()> {
    let host = cpal::default_host();
    for dev in host.input_devices().context("enumerating input devices")? {
        let name = dev.name().unwrap_or_else(|_| "<unknown>".into());
        match dev.default_input_config() {
            Ok(c) => println!(
                "{name}  ({} ch, {} Hz, {:?})",
                c.channels(),
                c.sample_rate().0,
                c.sample_format()
            ),
            Err(_) => println!("{name}"),
        }
    }
    Ok(())
}

pub fn start(cfg: &Config) -> Result<(AudioInput, HeapCons<f32>)> {
    let host = cpal::default_host();
    let (device, default) = pick_device(&host, cfg)?;
    let device_name = device.name().unwrap_or_else(|_| "<unknown>".into());
    let sample_format = default.sample_format();
    let mut default_config: cpal::StreamConfig = default.config();
    default_config.buffer_size = cpal::BufferSize::Default;

    // Prefer the configured rate when the device claims to support it.
    let mut requested = default_config.clone();
    if requested.sample_rate.0 != cfg.sample_rate {
        if let Ok(ranges) = device.supported_input_configs() {
            for r in ranges {
                if r.sample_format() == sample_format
                    && r.min_sample_rate().0 <= cfg.sample_rate
                    && cfg.sample_rate <= r.max_sample_rate().0
                {
                    requested = r
                        .with_sample_rate(cpal::SampleRate(cfg.sample_rate))
                        .config();
                    requested.buffer_size = cpal::BufferSize::Default;
                    break;
                }
            }
        }
    }

    // Claimed support can still fail at open time (ALSA plug quirks) — never
    // let a rate preference take the whole input down; retry at the default.
    let (stream, consumer, dead, used) =
        match try_open(&device, sample_format, &requested, cfg.input_channel) {
            Ok((s, c, d)) => (s, c, d, requested),
            Err(e) if requested.sample_rate != default_config.sample_rate => {
                eprintln!(
                    "rate {} Hz failed on {device_name} ({e:#}); using device default {} Hz",
                    requested.sample_rate.0, default_config.sample_rate.0
                );
                let (s, c, d) =
                    try_open(&device, sample_format, &default_config, cfg.input_channel)?;
                (s, c, d, default_config)
            }
            Err(e) => return Err(e),
        };
    stream.play().context("starting capture stream")?;

    Ok((
        AudioInput {
            stream,
            sample_rate: used.sample_rate.0,
            channels: used.channels,
            device_name,
            dead,
        },
        consumer,
    ))
}

type OpenedStream = (cpal::Stream, HeapCons<f32>, Arc<AtomicBool>);

fn try_open(
    device: &cpal::Device,
    sample_format: cpal::SampleFormat,
    config: &cpal::StreamConfig,
    pick: InputChannel,
) -> Result<OpenedStream> {
    let (producer, consumer) = HeapRb::<f32>::new(RING_CAPACITY).split();
    let dead = Arc::new(AtomicBool::new(false));
    let stream = match sample_format {
        cpal::SampleFormat::F32 => build_stream::<f32>(device, config, producer, pick, &dead)?,
        cpal::SampleFormat::I16 => build_stream::<i16>(device, config, producer, pick, &dead)?,
        cpal::SampleFormat::I32 => build_stream::<i32>(device, config, producer, pick, &dead)?,
        cpal::SampleFormat::U16 => build_stream::<u16>(device, config, producer, pick, &dead)?,
        cpal::SampleFormat::F64 => build_stream::<f64>(device, config, producer, pick, &dead)?,
        other => return Err(anyhow!("unsupported sample format {other:?}")),
    };
    Ok((stream, consumer, dead))
}

/// Choose a capture device. With a configured name, match by substring.
/// Otherwise try the system default, then fall back to the first device that
/// actually offers an input config — on the Pi the ALSA "default" PCM is the
/// output-only onboard audio, while the USB interface sits further down the
/// list.
fn pick_device(
    host: &cpal::Host,
    cfg: &Config,
) -> Result<(cpal::Device, cpal::SupportedStreamConfig)> {
    if let Some(pat) = &cfg.device_name {
        let pat = pat.to_lowercase();
        let device = host
            .input_devices()?
            .find(|d| {
                d.name()
                    .map(|n| n.to_lowercase().contains(&pat))
                    .unwrap_or(false)
            })
            .ok_or_else(|| anyhow!("no input device matching {pat:?}"))?;
        let config = device
            .default_input_config()
            .context("querying input config of the configured device")?;
        return Ok((device, config));
    }
    if let Some(device) = host.default_input_device() {
        if let Ok(config) = device.default_input_config() {
            return Ok((device, config));
        }
    }
    for device in host.input_devices()? {
        if let Ok(config) = device.default_input_config() {
            return Ok((device, config));
        }
    }
    Err(anyhow!("no usable capture device found"))
}

fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    mut producer: HeapProd<f32>,
    pick: InputChannel,
    dead: &Arc<AtomicBool>,
) -> Result<cpal::Stream>
where
    T: SizedSample,
    f32: FromSample<T>,
{
    let dead = Arc::clone(dead);
    let ch = config.channels.max(1) as usize;
    // Reused across callbacks; capacity bounds keep the callback allocation-free.
    let mut mono: Vec<f32> = Vec::with_capacity(RING_CAPACITY / 2);
    let stream = device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            mono.clear();
            for frame in data.chunks_exact(ch) {
                let v = match pick {
                    InputChannel::Left => f32::from_sample(frame[0]),
                    InputChannel::Right => f32::from_sample(frame[if ch >= 2 { 1 } else { 0 }]),
                    InputChannel::Mix => {
                        frame.iter().map(|&s| f32::from_sample(s)).sum::<f32>() / ch as f32
                    }
                };
                if mono.len() < mono.capacity() {
                    mono.push(v);
                }
            }
            // If the UI stalls the ring fills up; dropping newest samples here
            // is fine — the next frame drains and catches back up.
            producer.push_slice(&mono);
        },
        move |err| {
            eprintln!("audio stream error: {err}");
            dead.store(true, Ordering::Relaxed);
        },
        None,
    )?;
    Ok(stream)
}
