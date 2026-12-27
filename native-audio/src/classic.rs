//! Keep the classic room wire format at 320 signed PCM samples per packet.
//! The device streams, capture DSP and playback mixer still work at 48 kHz.
use super::*;

pub(super) const PCM_RATE: u32 = 16_000;
const BYTES: usize = 640;

pub(super) fn encode(resample: &mut Resample, pcm: &[f32; SAMPLES]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(BYTES);
    for &x in pcm {
        resample.push(x, |sample| {
            bytes.extend_from_slice(&((sample * 32767.).round() as i16).to_le_bytes());
        });
    }
    bytes
}

fn decode(resample: &mut Resample, bytes: &[u8]) -> [f32; SAMPLES] {
    let mut pcm = [0.; SAMPLES];
    let mut i = 0;
    for &word in bytes.as_chunks::<2>().0 {
        resample.push(i16::from_le_bytes(word) as f32 / 32768., |sample| {
            pcm[i] = sample;
            i += 1;
        });
    }
    pcm
}

pub(super) struct Sink {
    pub send: Box<dyn Fn(Vec<u8>) + Send + Sync>,
    pub speaking: AtomicBool,
}

pub struct ClassicAudio {
    engine: Audio,
    peers: HashMap<usize, Resample>,
}

impl Default for ClassicAudio {
    fn default() -> Self {
        // Entering the lobby or demo must not open any hardware.
        let mut engine = Audio::detached(None, None);
        engine.microphone_processing(Some(NoiseMode::Light), true, true);
        Self {
            engine,
            peers: HashMap::new(),
        }
    }
}

impl ClassicAudio {
    /// Send directly from the DSP worker, independently of UI rendering.
    /// The callback must not block.
    pub fn start_mic(
        &mut self,
        send: impl Fn(Vec<u8>) + Send + Sync + 'static,
    ) -> Result<(), String> {
        if self.mic_enabled() {
            return Ok(());
        }
        self.engine.classic = Some(Arc::new(Sink {
            send: Box::new(send),
            speaking: AtomicBool::new(false),
        }));
        if let Err(error) = self.engine.mic(true) {
            self.engine.classic = None;
            return Err(error);
        }
        Ok(())
    }
    pub fn stop_mic(&mut self) {
        self.engine.classic = None;
        let _ = self.engine.mic(false);
    }
    pub fn mic_enabled(&self) -> bool {
        self.engine.mic_enabled()
    }
    pub fn output(&mut self, enabled: bool) -> Result<(), String> {
        self.peers.clear();
        self.engine.deafen(true);
        self.engine.speaker = None;
        self.engine.played.lock().unwrap().reference.clear();
        if enabled {
            self.engine.select_output(None)?;
            self.engine.deafen(false);
        }
        Ok(())
    }
    pub fn take_activity(&self) -> bool {
        self.engine
            .classic
            .as_ref()
            .is_some_and(|sink| sink.speaking.swap(false, Ordering::Relaxed))
    }
    pub fn take_error(&self) -> Option<String> {
        self.engine.take_error()
    }
    pub fn remove(&mut self, id: usize) {
        self.peers.remove(&id);
        self.engine.remove(id as i64);
    }
    pub fn receive(&mut self, id: usize, bytes: &[u8]) {
        if bytes.len() != BYTES || self.engine.deaf || self.engine.speaker.is_none() {
            return;
        }
        let resample = self
            .peers
            .entry(id)
            .or_insert_with(|| Resample::new(PCM_RATE, RATE));
        let pcm = decode(resample, bytes);
        self.engine
            .played
            .lock()
            .unwrap()
            .enqueue(id as i64, &pcm, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classic_keeps_pcm_framing_and_filters_aliases() {
        let mut room = ClassicAudio::default();
        assert!(!room.mic_enabled() && room.engine.speaker.is_none());
        room.receive(2, &[0; BYTES]);
        assert!(room.peers.is_empty());
        for hz in [400., 12000.] {
            let mut down = Resample::new(RATE, PCM_RATE);
            let mut up = Resample::new(PCM_RATE, RATE);
            for n in 0..10 {
                let samples = std::array::from_fn(|i| {
                    0.4 * (std::f64::consts::TAU * hz * (n * SAMPLES + i) as f64 / RATE as f64)
                        .sin() as f32
                });
                let bytes = encode(&mut down, &samples);
                assert_eq!(bytes.len(), BYTES);
                let pcm = decode(&mut up, &bytes);
                if n > 0 {
                    let power = pcm.iter().map(|x| x * x).sum::<f32>() / SAMPLES as f32;
                    if hz < 8000. {
                        assert!((power - 0.08).abs() < 0.001);
                    } else {
                        assert!(power < 1e-8);
                    }
                }
            }
        }
    }
}
