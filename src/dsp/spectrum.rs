use super::hann_window;
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use std::sync::Arc;

/// Per-frame exponential smoothing factor (higher = smoother/slower).
const SMOOTHING: f32 = 0.65;
/// Peak-hold decay in dB per frame.
const PEAK_DECAY_DB: f32 = 0.15;
pub const DB_FLOOR: f32 = -90.0;

pub struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    size: usize,
    window: Vec<f32>,
    buf: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    /// Smoothed magnitudes in dBFS, one per bin 0..size/2.
    smoothed: Vec<f32>,
    peaks: Vec<f32>,
    pub peak_hold: bool,
}

impl Spectrum {
    pub fn new(size: usize) -> Self {
        let mut planner = FftPlanner::new();
        let fft = planner.plan_fft_forward(size);
        let scratch_len = fft.get_inplace_scratch_len();
        Spectrum {
            fft,
            size,
            window: hann_window(size),
            buf: vec![Complex::default(); size],
            scratch: vec![Complex::default(); scratch_len],
            smoothed: vec![DB_FLOOR; size / 2],
            peaks: vec![DB_FLOOR; size / 2],
            peak_hold: true,
        }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// `samples` must hold at least `size` samples; the tail window is analyzed.
    pub fn analyze(&mut self, samples: &[f32]) {
        if samples.len() < self.size {
            return;
        }
        let tail = &samples[samples.len() - self.size..];
        for (i, (&s, &w)) in tail.iter().zip(self.window.iter()).enumerate() {
            self.buf[i] = Complex::new(s * w, 0.0);
        }
        self.fft.process_with_scratch(&mut self.buf, &mut self.scratch);

        // Hann coherent gain: sum(w) = size/2 → amplitude = 2*|X| / (size/2 * 2) = |X| * 4 / size...
        // For a full-scale sine, |X| = A * sum(w) / 2, so A = 2*|X|/sum(w) = 4*|X|/size.
        let norm = 4.0 / self.size as f32;
        for i in 0..self.size / 2 {
            let amp = self.buf[i].norm() * norm;
            let db = (20.0 * (amp + 1e-10).log10()).max(DB_FLOOR);
            self.smoothed[i] = SMOOTHING * self.smoothed[i] + (1.0 - SMOOTHING) * db;
            if self.peak_hold {
                self.peaks[i] = (self.peaks[i] - PEAK_DECAY_DB).max(self.smoothed[i]);
            }
        }
    }

    pub fn bins_db(&self) -> &[f32] {
        &self.smoothed
    }

    pub fn peaks_db(&self) -> &[f32] {
        &self.peaks
    }

    pub fn reset_peaks(&mut self) {
        self.peaks.fill(DB_FLOOR);
    }
}
