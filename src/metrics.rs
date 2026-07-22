//! Optional in-app performance metrics, written to a file for correlation
//! with the on-device health monitor (see scripts/monitor/). Enabled by the
//! `EURORACK_METRICS` env var (`1` → `metrics.log` in the working dir, or an
//! explicit path). A no-op when unset, so desktop runs pay nothing.
//!
//! Each interval it records what the render loop actually did — frame rate,
//! frame-time distribution, active mode, and how much audio flowed — so a
//! CPU/heat spike in the monitor log can be attributed to a code path
//! (e.g. frame time exploding, or audio samples/sec collapsing to zero while
//! the loop keeps spinning).

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const FLUSH_INTERVAL: Duration = Duration::from_secs(5);
const MAX_BYTES: u64 = 4 * 1024 * 1024;

pub struct Metrics {
    path: Option<PathBuf>,
    interval_start: Instant,
    frame_ms: Vec<f32>,
    samples: u64,
}

impl Metrics {
    pub fn from_env() -> Self {
        let path = std::env::var_os("EURORACK_METRICS").map(|v| {
            let s = v.to_string_lossy().into_owned();
            if s == "1" {
                PathBuf::from("metrics.log")
            } else {
                PathBuf::from(s)
            }
        });
        Metrics {
            path,
            interval_start: Instant::now(),
            frame_ms: Vec::with_capacity(512),
            samples: 0,
        }
    }

    pub fn enabled(&self) -> bool {
        self.path.is_some()
    }

    pub fn record_frame(&mut self, dt: Duration) {
        if self.path.is_some() {
            self.frame_ms.push(dt.as_secs_f32() * 1000.0);
        }
    }

    pub fn add_samples(&mut self, n: usize) {
        if self.path.is_some() {
            self.samples += n as u64;
        }
    }

    /// Flush a line if the interval elapsed. `rms` is the current input level
    /// so a flat/dead pipeline is visible alongside the timing.
    pub fn maybe_flush(&mut self, mode: &str, audio_ok: bool, rms: f32) {
        let path = match &self.path {
            Some(p) => p.clone(),
            None => return,
        };
        let elapsed = self.interval_start.elapsed();
        if elapsed < FLUSH_INTERVAL || self.frame_ms.is_empty() {
            return;
        }
        let secs = elapsed.as_secs_f32();
        let n = self.frame_ms.len();
        let fps = n as f32 / secs;
        let mut sorted = std::mem::take(&mut self.frame_ms);
        sorted.sort_by(|a, b| a.total_cmp(b));
        let mean = sorted.iter().sum::<f32>() / n as f32;
        let p95 = sorted[((n as f32 * 0.95) as usize).min(n - 1)];
        let max = sorted[n - 1];
        let sps = self.samples as f32 / secs;
        let epoch_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);

        let line = format!(
            "epoch_ms={epoch_ms} fps={fps:.1} frame_ms_mean={mean:.2} frame_ms_p95={p95:.2} \
             frame_ms_max={max:.2} mode={mode} audio_ok={audio_ok} audio_sps={sps:.0} rms={rms:.5}\n"
        );

        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.len() > MAX_BYTES {
                let _ = std::fs::rename(&path, path.with_extension("log.1"));
            }
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
            let _ = f.write_all(line.as_bytes());
        }

        sorted.clear();
        self.frame_ms = sorted;
        self.samples = 0;
        self.interval_start = Instant::now();
    }
}
