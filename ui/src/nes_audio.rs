//! One NES producer and one hardware consumer; no locks or allocation on audio.
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering::*},
    Arc, OnceLock,
};
pub const RATE: u32 = 44100;
const CAP: u32 = 32768;
pub struct Monitor {
    samples: Box<[AtomicU32]>,
    head: AtomicU32,
    tail: AtomicU32,
    pub active: AtomicBool,
    pub available: AtomicBool,
    pub playing: AtomicBool,
    pub gain: AtomicU32,
    flush: AtomicBool,
    prefill: AtomicBool,
    mix: AtomicU32,
    last_game: AtomicU32,
    consumer_active: AtomicBool,
    tail_anchor: AtomicU32,
    tail_remaining: AtomicU32,
    pub underruns: AtomicU32,
    pub dropped: AtomicU32,
}
impl Default for Monitor {
    fn default() -> Self {
        Self {
            samples: (0..CAP).map(|_| AtomicU32::new(0)).collect(),
            head: AtomicU32::new(0),
            tail: AtomicU32::new(0),
            active: AtomicBool::new(false),
            available: AtomicBool::new(false),
            playing: AtomicBool::new(false),
            gain: AtomicU32::new(0.35f32.to_bits()),
            flush: AtomicBool::new(false),
            prefill: AtomicBool::new(false),
            mix: AtomicU32::new(0),
            last_game: AtomicU32::new(0),
            consumer_active: AtomicBool::new(false),
            tail_anchor: AtomicU32::new(0),
            tail_remaining: AtomicU32::new(0),
            underruns: AtomicU32::new(0),
            dropped: AtomicU32::new(0),
        }
    }
}
impl Monitor {
    pub fn global() -> Arc<Self> {
        static MONITOR: OnceLock<Arc<Monitor>> = OnceLock::new();
        MONITOR.get_or_init(|| Arc::new(Self::default())).clone()
    }
    pub fn clear(&self) {
        self.flush.store(true, Release);
    }
    pub fn push(&self, samples: &[f32]) {
        if !self.available.load(Acquire) {
            return;
        }
        let mut head = self.head.load(Relaxed);
        let tail = self.tail.load(Acquire);
        for &sample in samples {
            if head.wrapping_sub(tail) >= CAP {
                self.dropped.fetch_add(1, Relaxed);
                continue;
            }
            self.samples[(head % CAP) as usize].store(sample.to_bits(), Relaxed);
            head = head.wrapping_add(1);
        }
        self.head.store(head, Release);
    }
    fn sample(&self) -> Option<f32> {
        let tail = self.tail.load(Relaxed);
        if tail == self.head.load(Acquire) {
            return None;
        }
        let value = f32::from_bits(self.samples[(tail % CAP) as usize].load(Relaxed));
        self.tail.store(tail.wrapping_add(1), Release);
        Some(if value.is_finite() { value } else { 0. })
    }
    /// Called by exactly one audio consumer. Original samples pass bit-for-bit
    /// when inactive and the short entry/exit fade has completed.
    pub fn render_i32(&self, output: &mut [i32]) {
        let mut remaining = self.tail_remaining.load(Relaxed);
        let mut anchor = f32::from_bits(self.tail_anchor.load(Relaxed));
        let flush = self.flush.swap(false, AcqRel);
        let active = self.active.load(Acquire);
        let was_active = self.consumer_active.swap(active, Relaxed);
        if flush {
            self.tail.store(self.head.load(Acquire), Release);
            self.prefill.store(true, Release);
        }
        // Mode-off is observed independently of the worker's later clear.
        // An intervening callback must retain the tail even with an empty ring.
        if flush || (was_active && !active) {
            anchor = f32::from_bits(self.last_game.load(Relaxed));
            remaining = 441;
        }
        let mut mix = f32::from_bits(self.mix.load(Relaxed));
        if !active && mix == 0. {
            self.tail_remaining.store(0, Relaxed);
            self.last_game.store(0, Relaxed);
            return;
        }
        let gain = f32::from_bits(self.gain.load(Relaxed)).clamp(0., 0.5);
        let mut missing = false;
        let expected = active && self.playing.load(Acquire);
        // Only startup/resume waits for 50ms of PCM. Once started, real
        // starvation still increments the diagnostic on every affected callback.
        let buffering = expected
            && self.prefill.load(Acquire)
            && self
                .head
                .load(Acquire)
                .wrapping_sub(self.tail.load(Relaxed))
                < RATE / 20;
        if expected && !buffering {
            self.prefill.store(false, Release);
        }
        let mut last = 0.;
        for frame in output.chunks_exact_mut(2) {
            mix = (mix + if active { 1. / 441. } else { -1. / 441. }).clamp(0., 1.);
            let next = if mix > 0. && !buffering {
                self.sample().unwrap_or_else(|| {
                    missing |= expected;
                    0.
                })
            } else {
                0.
            };
            // Queue reset may race with mode exit or leave no samples. Keep a
            // consumer-owned tail and crossfade it over 10ms instead of jumping
            // to zero. No producer writes or callback allocation are needed.
            let game = if remaining > 0 {
                let old = remaining as f32 / 441.;
                remaining -= 1;
                anchor * old + next * (1. - old)
            } else {
                next
            };
            last = game;
            let game = game * gain;
            for channel in frame {
                if mix > 0. {
                    *channel = ((*channel as f64 * (1. - mix) as f64)
                        + (game.clamp(-1., 1.) as f64 * i32::MAX as f64 * mix as f64))
                        .round()
                        .clamp(i32::MIN as f64, i32::MAX as f64)
                        as i32;
                }
            }
        }
        self.mix.store(mix.to_bits(), Relaxed);
        self.last_game.store(last.to_bits(), Relaxed);
        self.tail_anchor.store(anchor.to_bits(), Relaxed);
        self.tail_remaining.store(remaining, Relaxed);
        if missing {
            self.underruns.fetch_add(1, Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn startup_prefills_then_reports_real_starvation() {
        let m = Monitor::default();
        m.available.store(true, Release);
        m.active.store(true, Release);
        m.playing.store(true, Release);
        m.clear();
        m.render_i32(&mut [0; 512]); // Consumer acknowledges the queue reset.
        m.push(&[0.25; 1024]);
        let mut output = [0; 512];
        m.render_i32(&mut output);
        assert!(output.iter().all(|v| *v == 0));
        assert_eq!(
            m.head.load(Relaxed).wrapping_sub(m.tail.load(Relaxed)),
            1024
        );
        assert_eq!(m.underruns.load(Relaxed), 0);
        m.push(&[0.25; 2048]);
        m.render_i32(&mut output);
        assert!(output.iter().any(|v| *v > 0));
        assert_eq!(m.underruns.load(Relaxed), 0);
        m.render_i32(&mut [0; 8192]);
        assert_eq!(m.underruns.load(Relaxed), 1);
        m.render_i32(&mut output);
        assert_eq!(m.underruns.load(Relaxed), 2);
    }
    #[test]
    fn stop_clear_fades_even_with_an_empty_queue_and_small_callbacks() {
        for clear_first in [false, true] {
            for queued in [1024, 4096] {
                let m = Monitor::default();
                m.available.store(true, Release);
                m.active.store(true, Release);
                m.push(&vec![0.25; queued]);
                let mut output = vec![0; 2048];
                m.render_i32(&mut output);
                let mut last = output[2046];
                let maximum_step = last / 200;
                let mut advance = || {
                    let mut block = [0; 128];
                    m.render_i32(&mut block);
                    for frame in block.chunks_exact(2) {
                        assert!(
                            (frame[0] - last).abs() <= maximum_step,
                            "interleaved callback jumped from {last} to {}",
                            frame[0]
                        );
                        last = frame[0];
                    }
                };
                if clear_first {
                    m.clear();
                    advance();
                }
                m.active.store(false, Release);
                if !clear_first {
                    advance(); // Worker clear may be delayed by WAV save/sync.
                    m.clear();
                }
                for _ in 0..9 {
                    let mut block = [0; 128];
                    m.render_i32(&mut block);
                    for frame in block.chunks_exact(2) {
                        assert_eq!(frame[0], frame[1]);
                        assert!(
                            (frame[0] - last).abs() <= maximum_step,
                            "queue reset jumped from {last} to {}",
                            frame[0]
                        );
                        last = frame[0];
                    }
                }
                assert_eq!(last, 0);
                let mut original = [12345678, -87654321];
                m.render_i32(&mut original);
                assert_eq!(original, [12345678, -87654321]);
            }
        }
    }
    #[test]
    fn diagnostics_count_starvation_only_when_game_audio_is_expected() {
        let m = Monitor::default();
        m.active.store(true, Release);
        m.render_i32(&mut [0; 1024]);
        assert_eq!(m.underruns.load(Relaxed), 0);
        m.playing.store(true, Release);
        m.render_i32(&mut [0; 1024]);
        assert_eq!(m.underruns.load(Relaxed), 1);
        m.playing.store(false, Release);
        m.render_i32(&mut [0; 1024]);
        assert_eq!(m.underruns.load(Relaxed), 1);
    }
}
