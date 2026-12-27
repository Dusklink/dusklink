use super::*;

impl ClassicRoom {
    pub(super) fn toggle_mic(&mut self) {
        self.popup = None;
        if self.audio.mic_enabled() {
            self.audio.stop_mic();
        } else {
            let tx = self.room.as_ref().map(|room| room.tx.clone());
            if let Err(e) = self.audio.start_mic(move |pcm| {
                if let Some(tx) = &tx {
                    let _ = tx.try_send(Packet(room::AUDIO, 0, pcm));
                }
            }) {
                self.note(format!("麦克风不可用 · {e}"));
            }
        }
        let active = self.audio.mic_enabled();
        if let Some(m) = self.members.get_mut(&self.me) {
            m.mic = active;
        }
        if let Some(room) = &self.room {
            let _ = room.tx.try_send(Packet(room::MIC, 0, vec![active as u8]));
        }
    }

    pub(super) fn open_speakers(&mut self) {
        self.deaf = false;
        if self.room.is_some()
            && let Err(e) = self.audio.output(true)
        {
            self.deaf = true;
            self.note(format!("播放设备不可用 · {e}"));
        }
    }
}
