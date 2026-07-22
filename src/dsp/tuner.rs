use super::{freq_to_note, NoteInfo};
use pitch_detection::detector::mcleod::McLeodDetector;
use pitch_detection::detector::PitchDetector;
use std::collections::VecDeque;

/// Below this mean-square power the input is treated as silence.
const POWER_THRESHOLD: f32 = 1e-4;
/// RMS floor (~-54 dBFS): MPM happily tracks decaying note tails down into the
/// noise floor with ±20-cent wobble, so gate on level too.
const RMS_GATE: f32 = 0.002;
/// MPM clarity gate; readings below this are discarded as noise.
const CLARITY_THRESHOLD: f32 = 0.6;
/// Median filter length across frames, for a stable readout.
const MEDIAN_LEN: usize = 5;

#[derive(Clone, Copy, Debug)]
pub struct TunerReading {
    pub note: NoteInfo,
    pub clarity: f32,
}

pub struct Tuner {
    detector: McLeodDetector<f32>,
    window: usize,
    pub a4: f32,
    history: VecDeque<f32>,
}

impl Tuner {
    pub fn new(window: usize, a4: f32) -> Self {
        Tuner {
            detector: McLeodDetector::new(window, window / 2),
            window,
            a4,
            history: VecDeque::with_capacity(MEDIAN_LEN),
        }
    }

    pub fn window(&self) -> usize {
        self.window
    }

    /// `samples` must hold at least `self.window` samples; the tail window is analyzed.
    pub fn analyze(&mut self, samples: &[f32], sample_rate: u32) -> Option<TunerReading> {
        if samples.len() < self.window {
            return None;
        }
        let tail = &samples[samples.len() - self.window..];
        if super::rms(tail) < RMS_GATE {
            self.history.clear();
            return None;
        }
        let pitch = self.detector.get_pitch(
            tail,
            sample_rate as usize,
            POWER_THRESHOLD,
            CLARITY_THRESHOLD,
        );
        match pitch {
            Some(p) if p.frequency.is_finite() && p.frequency > 0.0 => {
                if self.history.len() == MEDIAN_LEN {
                    self.history.pop_front();
                }
                self.history.push_back(p.frequency);
                let mut sorted: Vec<f32> = self.history.iter().copied().collect();
                sorted.sort_by(|a, b| a.total_cmp(b));
                let median = sorted[sorted.len() / 2];
                Some(TunerReading {
                    note: freq_to_note(median, self.a4),
                    clarity: p.clarity,
                })
            }
            _ => {
                // Don't let a stale median bias the next note.
                self.history.clear();
                None
            }
        }
    }
}
