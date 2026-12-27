//! Per-link loss recovery for ordered, partially reliable desktop audio.
//! Legacy clients and browser RTP keep their original payloads.
use std::time::{Duration, Instant};

pub(super) const SEQUENCED: u8 = 2;
pub(super) const REQUEST: u8 = 3;
const MAX_OPUS: usize = 1275;
const HEADER: usize = 7;
const PROTECT: Duration = Duration::from_secs(5);
const CONTIGUOUS: Duration = Duration::from_millis(60);

#[derive(Default)]
pub(super) struct Voice {
    pub enabled: bool,
    next: u32,
    expected: Option<u32>,
    last_received: Option<Instant>,
    requested: Option<Instant>,
    protect_until: Option<Instant>,
    previous: Option<(Instant, Vec<u8>)>,
}

#[derive(Debug)]
pub(super) struct Packet {
    pub current: Vec<u8>,
    pub previous: Vec<u8>,
    pub missing: u8,
    pub request: bool,
}

impl Voice {
    pub fn mute(&mut self) {
        self.previous = None;
    }

    pub fn protect(&mut self, now: Instant) {
        if self.enabled {
            self.protect_until = Some(now + PROTECT);
        }
    }

    pub fn encode(&mut self, data: &[u8], now: Instant) -> Option<Vec<u8>> {
        if !self.enabled || data.first() != Some(&0) || !(2..=MAX_OPUS + 1).contains(&data.len()) {
            return None;
        }
        let current = &data[1..];
        let protected = self.protect_until.is_some_and(|until| now < until);
        let previous = self
            .previous
            .take()
            .filter(|(sent, bytes)| {
                protected
                    && now.duration_since(*sent) < CONTIGUOUS
                    && HEADER + bytes.len() + current.len() <= 1000
            })
            .map(|(_, bytes)| bytes)
            .unwrap_or_default();
        let mut out = Vec::with_capacity(HEADER + previous.len() + current.len());
        out.push(SEQUENCED);
        out.extend_from_slice(&self.next.to_be_bytes());
        out.extend_from_slice(&(previous.len() as u16).to_be_bytes());
        out.extend_from_slice(&previous);
        out.extend_from_slice(current);
        self.next = self.next.wrapping_add(1);
        if protected {
            self.previous = Some((now, current.to_vec()));
        }
        Some(out)
    }

    pub fn receive(&mut self, data: &[u8], now: Instant) -> Option<Packet> {
        let [SEQUENCED, a, b, c, d, hi, lo, rest @ ..] = data else {
            return None;
        };
        let seq = u32::from_be_bytes([*a, *b, *c, *d]);
        let size = u16::from_be_bytes([*hi, *lo]) as usize;
        let (backup, current) = rest.split_at_checked(size)?;
        if size > MAX_OPUS || !(1..=MAX_OPUS).contains(&current.len()) {
            return None;
        }
        let gap = seq.wrapping_sub(self.expected.unwrap_or(seq));
        if gap > i32::MAX as u32 {
            return None; // Late or duplicate. Do not advance the decoder twice.
        }
        self.expected = Some(seq.wrapping_add(1));
        let recent = self
            .last_received
            .replace(now)
            .is_some_and(|t| now.duration_since(t) < Duration::from_millis(100));
        let missing = if recent && gap <= 2 { gap as u8 } else { 0 };
        let request = recent
            && gap > 0
            && self
                .requested
                .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(1));
        if request {
            self.requested = Some(now);
        }
        Some(Packet {
            current: current.to_vec(),
            previous: if missing != 0 {
                backup.to_vec()
            } else {
                vec![]
            },
            missing,
            request,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protection_is_negotiated_bounded_and_mic_only() {
        let t = Instant::now();
        let mut tx = Voice::default();
        assert!(tx.encode(&[0, 42], t).is_none());
        tx.enabled = true;
        tx.protect(t);
        tx.encode(&[0, 42], t).unwrap();
        assert!(tx.encode(&[1, 9], t).is_none());
        let data = tx.encode(&[0, 11], t).unwrap();
        assert_eq!(&data[HEADER..], &[42, 11]);
        tx.mute();
        assert_eq!(tx.encode(&[0, 12], t).unwrap().len(), HEADER + 1);
        assert_eq!(
            tx.encode(&[0, 13], t + CONTIGUOUS).unwrap().len(),
            HEADER + 1
        );
        assert_eq!(tx.encode(&[0, 14], t + PROTECT).unwrap().len(), HEADER + 1);
    }

    #[test]
    fn repairs_isolated_loss_across_wrap_and_rejects_stale_data() {
        let now = Instant::now();
        let mut tx = Voice {
            enabled: true,
            next: u32::MAX - 2,
            ..Default::default()
        };
        let mut rx = Voice::default();
        let mut requests = 0;
        let mut recovered = 0;
        for n in 0..=200 {
            let t = now + Duration::from_millis(n * 20);
            let data = tx.encode(&[0, n as u8], t).unwrap();
            if n % 10 == 1 {
                continue;
            }
            let p = rx.receive(&data, t).unwrap();
            if p.request {
                tx.protect(t);
                requests += 1;
            }
            assert_eq!(p.current, [n as u8]);
            if n % 10 == 2 {
                assert_eq!(p.missing, 1);
                if n > 2 {
                    assert_eq!(p.previous, [n as u8 - 1]);
                    recovered += 1;
                }
            } else {
                assert_eq!(p.missing, 0);
                assert!(p.previous.is_empty());
            }
            assert!(rx.receive(&data, t).is_none());
        }
        assert_eq!(requests, 4);
        assert_eq!(recovered, 19);
    }

    #[test]
    fn ignores_invalid_lengths_and_does_not_fill_a_pause() {
        let t = Instant::now();
        let mut rx = Voice::default();
        for bad in [
            &[][..],
            &[2],
            &[2, 0, 0, 0, 1, 0, 1, 8],
            &[2, 0, 0, 0, 1, 255, 255, 8],
        ] {
            assert!(rx.receive(bad, t).is_none());
        }
        rx.receive(&[2, 0, 0, 0, 1, 0, 0, 8], t).unwrap();
        let p = rx
            .receive(&[2, 0, 0, 0, 3, 0, 1, 9, 10], t + Duration::from_secs(1))
            .unwrap();
        assert_eq!(p.missing, 0);
        assert!(p.previous.is_empty() && !p.request);
    }
}
