pub mod scope;
pub mod spectrum;
pub mod tuner;

pub const NOTE_NAMES: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];

#[derive(Clone, Copy, Debug)]
pub struct NoteInfo {
    pub name: &'static str,
    pub octave: i32,
    /// Deviation from the nearest equal-tempered note, -50..+50.
    pub cents: f32,
    pub freq: f32,
}

pub fn freq_to_note(freq: f32, a4: f32) -> NoteInfo {
    let midi = 69.0 + 12.0 * (freq / a4).log2();
    let nearest = midi.round();
    let idx = ((nearest as i32 % 12) + 12) % 12;
    NoteInfo {
        name: NOTE_NAMES[idx as usize],
        octave: (nearest as i32) / 12 - 1,
        cents: (midi - nearest) * 100.0,
        freq,
    }
}

/// Scale the configured tuner window (sized for 48 kHz) to the actual
/// capture rate so low-note reach stays constant in *time*, not samples.
/// Capped so MPM stays affordable on the Pi at 96k+ rates.
pub fn tuner_window_for(base_at_48k: usize, rate: u32) -> usize {
    let scaled = (base_at_48k as u64 * rate as u64 / 48_000) as usize;
    scaled.next_power_of_two().clamp(2048, 16384)
}

pub fn hann_window(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| {
            let x = std::f32::consts::TAU * i as f32 / n as f32;
            0.5 * (1.0 - x.cos())
        })
        .collect()
}

pub fn rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

/// Fixed-capacity sliding window over the most recent samples.
/// The UI drains the ring buffer into this once per frame; analyzers
/// then read whatever tail slice they need.
pub struct SlidingBuffer {
    data: Vec<f32>,
}

impl SlidingBuffer {
    pub fn new(capacity: usize) -> Self {
        SlidingBuffer {
            data: vec![0.0; capacity],
        }
    }

    pub fn push(&mut self, incoming: &[f32]) {
        let cap = self.data.len();
        if incoming.len() >= cap {
            self.data.copy_from_slice(&incoming[incoming.len() - cap..]);
        } else {
            let k = incoming.len();
            self.data.copy_within(k.., 0);
            self.data[cap - k..].copy_from_slice(incoming);
        }
    }

    /// Most recent `n` samples (clamped to capacity), oldest first.
    pub fn latest(&self, n: usize) -> &[f32] {
        let n = n.min(self.data.len());
        &self.data[self.data.len() - n..]
    }

    pub fn as_slice(&self) -> &[f32] {
        &self.data
    }
}
