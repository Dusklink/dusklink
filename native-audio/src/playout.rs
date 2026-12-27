use super::{BLOCK, MAX_DECODED, RATE, SAMPLES};
use std::collections::VecDeque;

const RESERVE: usize = 2 * BLOCK; // 20 ms
const MAX_QUEUE: usize = 10 * BLOCK;
const FADE: usize = BLOCK / 5; // 2 ms
const BRIDGE: usize = BLOCK * 3 / 2; // At most 15 ms of voiced continuation.

// For late packets (not confirmed loss), use the last pitch cycle only
// when it closely matches the preceding waveform. All storage is allocated
// before the audio callback, and we search just once per underrun.
struct History {
    ring: Box<[f32; SAMPLES]>,
    next: usize,
    valid: usize,
    period: usize,
}

impl History {
    fn new() -> Self {
        Self {
            ring: Box::new([0.; SAMPLES]),
            next: 0,
            valid: 0,
            period: 0,
        }
    }

    fn push(&mut self, x: f32) {
        self.ring[self.next] = x;
        self.next = (self.next + 1) % SAMPLES;
        self.valid = (self.valid + 1).min(SAMPLES);
    }

    fn back(&self, age: usize) -> f32 {
        self.ring[(self.next + SAMPLES - age) % SAMPLES]
    }

    fn predict(&mut self) {
        self.period = 0;
        if self.valid < SAMPLES {
            return;
        }
        // Search 75–500 Hz using 6 ms of recent audio. Reject quiet
        // input, DC and unvoiced noise rather than creating a buzz.
        const N: usize = 288;
        let mean = (1..=N).map(|i| self.back(i)).sum::<f32>() / N as f32;
        let energy = (1..=N).map(|i| (self.back(i) - mean).powi(2)).sum::<f32>();
        if energy < N as f32 * 0.003f32.powi(2) {
            return;
        }
        let error = |lag: usize, step| {
            (1..=N)
                .step_by(step)
                .map(|i| (self.back(i) - self.back(i + lag)).powi(2))
                .sum::<f32>()
        };
        let mut best = f32::INFINITY;
        let mut period = 0;
        for lag in (96..=640).step_by(4) {
            let diff = error(lag, 4);
            if diff < best {
                best = diff;
                period = lag;
            }
        }
        if best > energy * 0.05 {
            return;
        }
        best = energy * 0.12;
        let mut matched = 0;
        for lag in period.saturating_sub(3).max(96)..=(period + 3).min(640) {
            let diff = error(lag, 1);
            if diff < best {
                best = diff;
                matched = lag;
            }
        }
        self.period = matched;
    }

    fn continuation(&self, offset: usize) -> f32 {
        if offset >= BRIDGE || self.period == 0 {
            return 0.;
        }
        let gain = (BRIDGE - offset).min(BLOCK) as f32 / BLOCK as f32;
        self.back(self.period - offset % self.period) * gain
    }
}

// Leave normal speech untouched. Round loud peaks gradually toward full
// scale instead of flattening every sample above it to the same value.
pub(super) fn limit(x: f32) -> f32 {
    let excess = x.abs() - 0.8;
    if excess <= 0. {
        x
    } else {
        (1. - 0.2 / (1. + 5. * excess)).copysign(x)
    }
}

pub(super) struct Track {
    samples: VecDeque<f32>,
    pub gain: f32,
    pub missing: usize,
    wait: usize,
    low_water: usize,
    window: usize,
    last: f32,
    fade_in: usize,
    fade_from: f32,
    history: History,
    resume: usize,
    hold: usize,
}

impl Track {
    pub fn new(gain: f32) -> Self {
        Self {
            samples: VecDeque::with_capacity(MAX_QUEUE + MAX_DECODED + 2 * SAMPLES),
            gain,
            missing: 0,
            wait: RESERVE,
            low_water: usize::MAX,
            window: 0,
            last: 0.,
            fade_in: 0,
            fade_from: 0.,
            history: History::new(),
            resume: 0,
            hold: 0,
        }
    }

    pub fn enqueue(&mut self, pcm: &[f32]) {
        if self.missing >= MAX_QUEUE {
            // A new talk spurt after a mute gets its own startup reserve.
            self.wait = RESERVE;
            self.hold = 0;
            self.window = 0;
            self.low_water = usize::MAX;
        }
        if self.missing != 0 {
            self.resume = self.missing;
            self.history.valid = 0;
            self.fade_in = FADE;
            self.fade_from = self.last;
            self.missing = 0;
        }
        // Use the minimum depth *before* arrivals, so transient bursts and
        // different Opus frame sizes don't look like sustained clock drift.
        // Keep the acquired reserve through recurring near-underruns.
        // A stable network can start repaying it after three seconds.
        if self.wait == 0 && self.samples.len() < BLOCK / 2 {
            self.hold = 3 * RATE as usize;
        }
        self.low_water = self.low_water.min(self.samples.len());
        self.window += pcm.len();
        self.hold = self.hold.saturating_sub(pcm.len());
        self.samples.extend(pcm);
        if self.samples.len() > MAX_QUEUE.max(RESERVE + pcm.len()) {
            self.skip(self.samples.len() - RESERVE - pcm.len());
            self.wait = 0;
            self.window = 0;
            self.low_water = usize::MAX;
        } else if self.window >= RATE as usize {
            // Reclaim at most 5 ms per second once the network settles.
            let extra = self.low_water.saturating_sub(RESERVE);
            if self.hold == 0 {
                self.skip(extra.min(BLOCK / 2));
            }
            self.window = 0;
            self.low_water = usize::MAX;
        }
    }

    fn skip(&mut self, count: usize) {
        if count == 0 {
            return;
        }
        // Blend across the splice. Copy the old head first because the
        // regions can overlap for sub-millisecond drift corrections.
        let mut head = [0.; FADE];
        for (dst, src) in head.iter_mut().zip(&self.samples) {
            *dst = *src;
        }
        self.samples.drain(..count);
        for (i, (x, old)) in self.samples.iter_mut().zip(head).enumerate() {
            *x = old + (*x - old) * (i as f32 / FADE as f32);
        }
    }

    pub fn next(&mut self) -> f32 {
        if self.wait > 0 {
            self.wait -= 1;
            return 0.;
        }
        if let Some(mut x) = self.samples.pop_front() {
            if self.fade_in > 0 {
                let from = if self.history.period != 0 {
                    self.history.continuation(self.resume + FADE - self.fade_in)
                } else {
                    self.fade_from
                };
                x += (from - x) * (self.fade_in as f32 / FADE as f32);
                self.fade_in -= 1;
            } else {
                self.history.push(x);
            }
            self.last = x;
        } else {
            if self.missing == 0 {
                self.history.predict();
            }
            if self.history.period != 0 {
                self.last = self.history.continuation(self.missing);
            } else if self.missing < FADE {
                self.last -= self.last / (FADE - self.missing) as f32;
            }
            self.missing = (self.missing + 1).min(MAX_QUEUE);
        }
        self.last * self.gain
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn absorbs_jitter_without_losing_samples_or_waiting_for_another_packet() {
        let mut track = Track::new(1.);
        let delays_ms = [0, 5, 13, 3, 18, 0, 4, 15, 10, 1];
        let mut sent = 0;
        let mut played = 0;
        // Each packet carries a unique level so skips/repeats are visible.
        for tick in 0..(100 * SAMPLES + RESERVE) {
            if sent < 100 && tick == sent * SAMPLES + delays_ms[sent % delays_ms.len()] * 48 {
                sent += 1;
                track.enqueue(&[sent as f32 / 128.; SAMPLES]);
            }
            let sample = track.next();
            if tick < RESERVE {
                assert_eq!(sample, 0.);
            } else {
                assert_eq!(sample, (played / SAMPLES + 1) as f32 / 128.);
                played += 1;
            }
        }
        assert_eq!(played, 96_000);
        assert!(track.samples.is_empty());
    }

    #[test]
    fn underrun_and_resume_fade_without_replaying_stale_audio() {
        let mut track = Track::new(1.);
        track.enqueue(&[0.7; SAMPLES]);
        for _ in 0..RESERVE + SAMPLES {
            track.next();
        }
        let mut prev = 0.7;
        for _ in 0..FADE {
            let x = track.next();
            assert!((prev - x).abs() < 0.01);
            prev = x;
        }
        assert_eq!(prev, 0.);
        track.enqueue(&[-0.7; SAMPLES]);
        for _ in 0..=FADE {
            let x = track.next();
            assert!((prev - x).abs() < 0.01);
            prev = x;
        }
        assert_eq!(prev, -0.7);
        for _ in 0..SAMPLES + MAX_QUEUE {
            track.next();
        }
        track.enqueue(&[0.25; SAMPLES]);
        assert!((0..RESERVE).all(|_| track.next() == 0.));
        for _ in 0..FADE {
            track.next();
        }
        assert_eq!(track.next(), 0.25);
    }

    #[test]
    fn bounds_bursts_and_gradually_recovers_the_reserve() {
        let mut track = Track::new(1.);
        for i in 1..=20 {
            track.enqueue(&[i as f32 / 32.; SAMPLES]);
            assert!(track.samples.len() <= MAX_QUEUE);
        }
        assert_eq!(track.samples.back(), Some(&(20. / 32.)));
        for _ in 0..700 {
            for _ in 0..SAMPLES {
                assert!(track.next() > 0.);
            }
            track.enqueue(&[0.25; SAMPLES]);
        }
        assert_eq!(track.samples.len(), SAMPLES + RESERVE);
        track.enqueue(&[0.5; MAX_DECODED]);
        assert!(track.samples.len() <= RESERVE + MAX_DECODED);
        assert!(
            track
                .samples
                .iter()
                .rev()
                .take(MAX_DECODED)
                .all(|&x| x == 0.5)
        );
    }

    #[test]
    fn late_voiced_packet_bridges_briefly_but_never_loops_on_mute() {
        let mut track = Track::new(1.);
        let wave = |i: usize| 0.2 * (i as f32 * std::f32::consts::TAU / 192.).sin();
        let pcm = std::array::from_fn::<_, SAMPLES, _>(wave);
        track.enqueue(&pcm);
        for _ in 0..RESERVE + SAMPLES {
            track.next();
        }
        let mut power = 0.;
        for i in 0..BLOCK {
            let x = track.next();
            if i < BLOCK / 2 {
                assert!((x - wave(i)).abs() < 0.0001);
            }
            power += x * x;
        }
        assert!(power / BLOCK as f32 > 0.012);
        for _ in BLOCK..BRIDGE {
            track.next();
        }
        assert!((0..MAX_QUEUE).all(|_| track.next() == 0.));
    }

    #[test]
    fn jitter_reserve_survives_recurring_stalls_then_decays() {
        let mut track = Track::new(1.);
        let mut silence = 0;
        let mut sent = 0;
        // 35 ms TCP stalls every 1.5 s. Each stalled packet arrives
        // in order with the next packet, then normal pacing resumes.
        for tick in 0..(600 * SAMPLES) {
            while sent < 600 {
                let n = sent % 75;
                let delay = match n {
                    20 => 35 * 48,
                    21 => 15 * 48,
                    _ => 0,
                };
                if sent * SAMPLES + delay > tick {
                    break;
                }
                track.enqueue(&[0.5; SAMPLES]);
                sent += 1;
            }
            if track.next() == 0. && tick >= RESERVE {
                silence += 1;
            }
        }
        println!(
            "Recurring 35 ms stalls: {:.2} ms silent",
            silence as f32 / 48.
        );
        assert!(silence < 15 * 48);
        for _ in 0..400 {
            track.enqueue(&[0.5; SAMPLES]);
            for _ in 0..SAMPLES {
                track.next();
            }
        }
        assert_eq!(track.samples.len(), RESERVE);
    }

    #[test]
    fn loud_peaks_remain_distinct_and_in_range() {
        assert_eq!(limit(0.75), 0.75);
        let mut last = 0.8;
        for peak in [0.81, 1., 1.25, 2., 4., 8., 32.] {
            let x = limit(peak);
            assert!(x > last && x < 1.);
            assert_eq!(limit(-peak), -x);
            last = x;
        }
    }
}
