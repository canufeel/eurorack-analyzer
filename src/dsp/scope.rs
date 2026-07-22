use crate::config::TriggerEdge;

pub struct ScopeParams {
    pub trigger_level: f32,
    pub edge: TriggerEdge,
    /// Horizontal zoom: input samples per screen pixel.
    pub samples_per_px: f32,
    pub frozen: bool,
}

impl ScopeParams {
    pub fn window_len(&self, width: usize) -> usize {
        (width as f32 * self.samples_per_px).ceil() as usize
    }
}

/// Extract a stable, trigger-aligned trace of `width` points from the most
/// recent samples. Returns true if a trigger crossing was found (otherwise
/// the newest window is shown free-running).
pub fn extract_trace(
    samples: &[f32],
    params: &ScopeParams,
    width: usize,
    out: &mut Vec<f32>,
) -> bool {
    out.clear();
    let win = params.window_len(width).max(2);
    if samples.len() < win + 2 {
        out.extend(samples.iter().copied().take(width));
        out.resize(width, 0.0);
        return false;
    }

    // Search the region that still leaves a full window after the crossing.
    let search_end = samples.len() - win;
    let level = params.trigger_level;
    let mut start = search_end; // fallback: newest full window, free-run
    let mut triggered = false;
    // Scan newest-first so the display follows the most recent signal.
    for i in (1..search_end).rev() {
        let (a, b) = (samples[i - 1], samples[i]);
        let crossed = match params.edge {
            TriggerEdge::Rising => a < level && b >= level,
            TriggerEdge::Falling => a > level && b <= level,
        };
        if crossed {
            start = i;
            triggered = true;
            break;
        }
    }

    let spp = params.samples_per_px;
    for px in 0..width {
        let idx = start + (px as f32 * spp) as usize;
        out.push(samples[idx.min(samples.len() - 1)]);
    }
    triggered
}
