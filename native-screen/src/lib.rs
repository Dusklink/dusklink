//! Native window and display screen sharing. A wire packet is one Annex B H.264
//! access unit. No browser, web server, or page is needed.
#[cfg(windows)]
mod gdi;
#[cfg(target_os = "macos")]
mod macos;
mod process;

#[cfg(windows)]
use gdi as platform;
use image::RgbaImage;
#[cfg(target_os = "macos")]
use macos as platform;
pub use process::set_binary_resolver;
use process::{Process, binary, command};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
const MAX_PACKET: usize = 2 * 1024 * 1024;
const PREVIEW_HEIGHT: u32 = 720;
const ENCODERS: [&str; 4] = ["h264_nvenc", "h264_qsv", "h264_amf", "libx264"];

pub fn h264_available() -> bool {
    supports_decoder(binary())
}
fn supports_decoder(path: Option<std::path::PathBuf>) -> bool {
    // One short capability check at call startup. A shared FFmpeg executable
    // may be present without its codec DLLs, or built without H.264.
    let Some(exe) = path else { return false };
    command(&exe)
        .args(["-h", "decoder=h264"])
        .output()
        .is_ok_and(|o| o.status.success() && o.stdout.starts_with(b"Decoder h264 "))
}

/// Identifiers stay local. Neither titles nor handles belong in call signaling.
pub struct Target {
    pub source: Source,
    pub label: String,
}

pub fn targets() -> Result<Vec<Target>, String> {
    platform::targets()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Display(usize),
    Window {
        id: usize,
        pid: u32,
    },
    #[cfg(test)]
    Pattern,
}
#[derive(Clone, Copy)]
struct Preset {
    height: u32,
    fps: u32,
    kbps: u32,
    source: Source,
}

impl Preset {
    fn configure(self, cmd: &mut Command, codec: &str) -> Result<(), String> {
        let (height, fps) = (self.height, self.fps);
        let width = match height {
            720 => 1280,
            1080 => 1920,
            2160 => 3840,
            _ => return Err("不支持的分辨率".into()),
        };
        let bitrate = self.kbps;
        let rate = fps.to_string();
        match self.source {
            #[cfg(test)]
            Source::Pattern => {
                cmd.args([
                    "-re",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("testsrc2=s={width}x{height}:r={fps}"),
                    "-vf",
                    "format=nv12",
                ]);
            }
            #[cfg(windows)]
            source => {
                // Never resolve by title or capture a window's desktop rectangle.
                // WGC scales before download. NVENC accepts the D3D11 texture directly.
                let target = match source {
                    Source::Display(id) if id != 0 => format!("hmonitor={id}"),
                    Source::Window { id, .. } if id != 0 => format!("hwnd={id}"),
                    _ => return Err("共享来源已失效".into()),
                };
                // WGC rounds the interval up to a display refresh (e.g. 120
                // becomes 80 on a 160 Hz display). Sample at most twice the
                // target, keeping one real texture per interval before readback.
                let mut filter = format!(
                    "gfxcapture={target}:max_framerate={}:width={width}:height={height}:resize_mode=scale_aspect,\
                     select='isnan(prev_selected_t)+gt(floor(t*{fps}),floor(prev_selected_t*{fps}))'",
                    fps * 2
                );
                if codec != "h264_nvenc" {
                    filter.push_str(",hwdownload,format=bgra,format=nv12");
                }
                cmd.args(["-filter_complex", &filter]);
            }
            #[cfg(target_os = "macos")]
            _ => {
                cmd.stdin(Stdio::piped()).args([
                    "-f",
                    "rawvideo",
                    "-pix_fmt",
                    "rgba",
                    "-video_size",
                    &format!("{width}x{height}"),
                    "-framerate",
                    &rate,
                    "-i",
                    "pipe:0",
                    "-vf",
                    "format=nv12",
                ]);
            }
        }
        let bps = format!("{bitrate}k");
        cmd.args([
            "-an",
            "-c:v",
            codec,
            "-g",
            &rate,
            "-bf",
            "0",
            "-b:v",
            &bps,
            "-maxrate",
            &bps,
            "-bufsize",
            &format!("{}k", bitrate / 2),
        ]);
        match codec {
            "h264_nvenc" => cmd.args([
                "-preset",
                "p2",
                "-tune",
                "ull",
                "-rc",
                "cbr",
                "-zerolatency",
                "1",
                "-delay",
                "0",
                "-forced-idr",
                "1",
            ]),
            "h264_qsv" => cmd.args([
                "-aud",
                "0",
                "-preset",
                "veryfast",
                "-async_depth",
                "1",
                "-look_ahead",
                "0",
                "-forced_idr",
                "1",
            ]),
            "h264_amf" => cmd.args([
                // Some AMF drivers ignore GOP length in ultra-low latency mode.
                // Request IDRs explicitly so a late joiner can start decoding.
                "-forced_idr",
                "1",
                "-max_b_frames",
                "0",
                "-header_spacing",
                &rate,
                "-aud",
                "0",
                "-usage",
                "ultralowlatency",
                "-quality",
                "speed",
                "-rc",
                "cbr",
            ]),
            _ => cmd.args([
                "-preset",
                "ultrafast",
                "-tune",
                "zerolatency",
                "-x264-params",
                "repeat-headers=1:scenecut=0",
            ]),
        };
        cmd.args([
            "-force_key_frames",
            "expr:if(isnan(prev_forced_t),1,gte(t,prev_forced_t+1))",
            "-bsf:v",
            "h264_metadata=aud=insert",
            "-fps_mode",
            "passthrough",
            "-flush_packets",
            "1",
            "-f",
            "h264",
            "pipe:1",
        ]);
        Ok(())
    }
}

// Annex B prefixes can be either three or four bytes. NAL type 9 signals
// the start of a new access unit, independent of pipe read boundaries.
fn nal_at(bytes: &[u8], mut pos: usize, kind: u8) -> Option<usize> {
    pos = pos.max(3);
    while pos < bytes.len() {
        if bytes[pos] & 31 == kind && bytes[pos - 3..pos] == [0, 0, 1] {
            return Some(if pos >= 4 && bytes[pos - 4] == 0 {
                pos - 4
            } else {
                pos - 3
            });
        }
        pos += 1;
    }
    None
}

fn read_h264(mut reader: impl Read, tx: SyncSender<Vec<u8>>) {
    let mut pending = Vec::with_capacity(128 * 1024);
    let mut block = [0u8; 32 * 1024];
    let mut offset = 0;
    let mut synced = false;
    while let Ok(len) = reader.read(&mut block) {
        if len == 0 {
            break;
        }
        pending.extend_from_slice(&block[..len]);
        while let Some(i) = nal_at(&pending, offset, 9) {
            if synced {
                let frame: Vec<_> = pending.drain(..i).collect();
                if frame.len() <= MAX_PACKET && tx.send(frame).is_err() {
                    return;
                }
            } else {
                pending.drain(..i);
                synced = true;
            }
            offset = 5;
        }
        if pending.len() > MAX_PACKET + block.len() {
            break;
        }
        offset = pending.len();
    }
    if synced && pending.len() <= MAX_PACKET {
        let _ = tx.send(pending);
    }
}

pub fn is_h264(packet: &[u8]) -> bool {
    matches!(packet, [0, 0, 1, _, ..] | [0, 0, 0, 1, _, ..])
}

pub struct Capture {
    preset: Preset,
    index: usize,
    rx: Receiver<Vec<u8>>,
    worker: Option<Process>,
    last: Instant,
    #[cfg(windows)]
    requested: Instant,
}
/// H.264 target in kbit/s per viewer.
pub fn target_kbps(height: u32, fps: u32, tier: usize) -> Option<u32> {
    let rates = match (height, fps) {
        (720, 30) => [1500, 3000, 4500],
        (720, 60) => [2500, 4500, 6500],
        (720, 120) => [4000, 7000, 10000],
        (1080, 30) => [2500, 4500, 7000],
        (1080, 60) => [4000, 7000, 12000],
        (1080, 120) => [6500, 12000, 18000],
        (2160, 30) => [8000, 14000, 20000],
        (2160, 60) => [12000, 20000, 30000],
        _ => return None,
    };
    rates.get(tier).copied()
}
impl Capture {
    pub fn start(height: u32, fps: u32) -> Result<Self, String> {
        Self::with_bitrate(height, fps, 1)
    }
    pub fn with_bitrate(height: u32, fps: u32, tier: usize) -> Result<Self, String> {
        Self::share(platform::primary(), height, fps, tier)
    }
    pub fn source(&self) -> Source {
        self.preset.source
    }
    pub fn share(source: Source, height: u32, fps: u32, tier: usize) -> Result<Self, String> {
        let kbps = target_kbps(height, fps, tier).ok_or("不支持的共享画质")?;
        Self::open(
            Preset {
                height,
                fps,
                kbps,
                source,
            },
            if cfg!(windows) { 0 } else { 3 },
        )
    }
    fn open(preset: Preset, index: usize) -> Result<Self, String> {
        let mut capture = Self {
            preset,
            index,
            rx: mpsc::sync_channel(1).1,
            worker: None,
            last: Instant::now(),
            #[cfg(windows)]
            requested: Instant::now(),
        };
        capture.launch()?;
        Ok(capture)
    }
    fn launch(&mut self) -> Result<(), String> {
        self.worker = None;
        let (tx, rx) = mpsc::sync_channel(2);
        self.rx = rx;
        self.last = Instant::now();
        let source = self.source();
        #[cfg(windows)]
        if !gdi::valid(source) {
            return Err("共享来源已关闭或最小化，请重新选择".into());
        }
        let path = binary().ok_or("请先下载并安装 FFmpeg 共享插件")?;
        let codec = ENCODERS[self.index];
        let mut cmd = command(&path);
        self.preset.configure(&mut cmd, codec)?;
        let mut worker = Process::start(&mut cmd).map_err(|e| format!("无法启动共享插件：{e}"))?;
        #[cfg(target_os = "macos")]
        if let Some(mut input) = worker.child.stdin.take() {
            let preset = self.preset;
            thread::spawn(move || {
                let Some(mut screen) = macos::Screen::open(source, preset.height) else {
                    return;
                };
                let period = Duration::from_secs_f64(1. / preset.fps as f64);
                loop {
                    let t = Instant::now();
                    let Some(frame) = screen.frame() else { break };
                    if input.write_all(frame).is_err() {
                        break;
                    }
                    thread::sleep(period.saturating_sub(t.elapsed()));
                }
            });
        }
        let stdout = worker.child.stdout.take().unwrap();
        thread::spawn(move || read_h264(stdout, tx));
        self.worker = Some(worker);
        Ok(())
    }

    pub fn encoder(&self) -> String {
        match self.index {
            0 => "H.264 · NVIDIA NVENC",
            1 => "H.264 · Intel QSV",
            2 => "H.264 · AMD AMF",
            _ => "H.264 · x264 CPU",
        }
        .to_owned()
    }
    pub fn poll(&mut self) -> Result<Option<Vec<u8>>, String> {
        #[cfg(windows)]
        if !gdi::valid(self.source()) {
            return Err("共享来源已关闭或最小化，已停止共享".into());
        }
        match self.rx.try_recv() {
            Ok(frame) => {
                self.last = Instant::now();
                Ok(Some(frame))
            }
            Err(mpsc::TryRecvError::Empty) if self.last.elapsed() < Duration::from_secs(5) => {
                #[cfg(windows)]
                if let Source::Window { id, .. } = self.source()
                    && self.last.elapsed() >= Duration::from_millis(200)
                    && self.requested.elapsed() >= Duration::from_millis(200)
                {
                    self.requested = Instant::now();
                    gdi::request_frame(id);
                }
                Ok(None)
            }
            Err(_) if self.index + 1 < ENCODERS.len() => {
                self.index += 1;
                self.launch()?;
                Ok(None)
            }
            Err(_) => Err("H.264 共享启动失败，请检查共享来源、插件和录屏权限".into()),
        }
    }
}
type Latest = Arc<Mutex<Option<RgbaImage>>>;
struct Stream {
    worker: Process,
    tx: SyncSender<Vec<u8>>,
    latest: Latest,
    synced: bool,
}

impl Stream {
    fn avc(hardware: bool, height: u32, bgra: bool) -> Result<Self, String> {
        let width = height * 16 / 9;
        let mut cmd = command(&binary().ok_or("观看共享需要下载 FFmpeg 共享插件")?);
        if hardware {
            cmd.args(["-hwaccel", "auto"]);
        }
        cmd.stdin(Stdio::piped()).args([
            "-protocol_whitelist",
            "pipe",
            "-f",
            "h264",
            "-max_pixels",
            "8294400",
            "-probesize",
            "32",
            "-analyzeduration",
            "1",
            "-threads",
            "1",
            "-flags",
            "low_delay",
            "-i",
            "pipe:0",
            "-an",
            "-vf",
            &format!("scale={width}:{height}:flags=fast_bilinear"),
            "-pix_fmt",
            if bgra { "bgra" } else { "rgba" },
            "-threads",
            "1",
            "-fps_mode",
            "passthrough",
            "-flush_packets",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ]);
        let (mut worker, mut output) =
            Process::decoder(cmd).map_err(|e| format!("无法启动 H.264 解码器：{e}"))?;
        let mut input = worker.child.stdin.take().unwrap();
        // Allow a short burst while FFmpeg initializes its hardware decoder.
        // At 120 FPS the previous eight slots covered only 67 ms. Losing a
        // reference frame here stalls playback until the next keyframe.
        let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(16);
        thread::spawn(move || {
            for packet in rx {
                if input.write_all(&packet).is_err() {
                    break;
                }
            }
        });
        let latest: Latest = Default::default();
        let display = latest.clone();
        thread::spawn(move || {
            loop {
                let mut pixels = vec![0; (width * height * 4) as usize];
                if output.read_exact(&mut pixels).is_err() {
                    break;
                }
                let image = RgbaImage::from_raw(width, height, pixels);
                let old = std::mem::replace(&mut *display.lock().unwrap(), image);
                drop(old);
            }
        });
        Ok(Self {
            worker,
            tx,
            latest,
            synced: false,
        })
    }
}

pub struct Decoder {
    bgra: bool,
    stream: Option<Stream>,
    software: bool,
    error: Option<String>,
    height: u32,
}
impl Decoder {
    pub fn new() -> Result<Self, String> {
        Self::with_height(PREVIEW_HEIGHT)
    }
    /// H.264 output size for the GPUI texture. Recreating the decoder waits
    /// for the next keyframe.
    pub fn with_height(height: u32) -> Result<Self, String> {
        if !matches!(height, 720 | 1080 | 2160) {
            return Err("不支持的解码尺寸".to_owned());
        }
        Ok(Self {
            bgra: false,
            stream: None,
            software: false,
            error: None,
            height,
        })
    }

    /// Produce GPUI's BGRA byte order in the decoder, avoiding a full frame
    /// conversion on the caller's audio/RTC thread.
    pub fn for_display(height: u32) -> Result<Self, String> {
        let mut decoder = Self::with_height(height)?;
        decoder.bgra = true;
        Ok(decoder)
    }

    pub fn push(&mut self, encoded: Vec<u8>) {
        if self.error.is_some() || encoded.len() > MAX_PACKET {
            return;
        }
        if !is_h264(&encoded) {
            return;
        }
        if self.stream.is_none() {
            if nal_at(&encoded, 0, 7).is_none() {
                return;
            } // Wait for SPS on a late join.
            match Stream::avc(!self.software, self.height, self.bgra) {
                Ok(s) => self.stream = Some(s),
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        }
        let s = self.stream.as_mut().unwrap();
        if !s.synced && nal_at(&encoded, 0, 7).is_none() {
            return;
        }
        s.synced = s.tx.try_send(encoded).is_ok();
    }
    pub fn poll(&mut self) -> Result<Option<RgbaImage>, String> {
        if let Some(e) = self.error.take() {
            return Err(e);
        }
        let Some(stream) = &mut self.stream else {
            return Ok(None);
        };
        if stream.worker.child.try_wait().ok().flatten().is_some() {
            self.stream = None;
            if self.software {
                return Err("H.264 解码失败，请检查共享插件或重新加入通话".into());
            }
            self.software = true;
            return Ok(None);
        }
        Ok(stream.latest.lock().unwrap().take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_split_across_reads() {
        struct ByteReader(&'static [u8]);
        impl Read for ByteReader {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                self.0.read(&mut b[..1])
            }
        }
        let source = ByteReader(&[0, 0, 0, 1, 9, 41, 0, 0, 1, 103, 22, 0, 0, 1, 9, 42]);
        let (tx, rx) = mpsc::sync_channel(4);
        read_h264(source, tx);
        let frames: Vec<_> = rx.into_iter().collect();
        assert_eq!(
            frames,
            vec![
                vec![0, 0, 0, 1, 9, 41, 0, 0, 1, 103, 22],
                vec![0, 0, 1, 9, 42]
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn source_is_preserved_across_encoders() {
        for (source, target) in [
            (Source::Window { id: 53, pid: 7 }, "hwnd=53"),
            (Source::Display(86), "hmonitor=86"),
        ] {
            for codec in ENCODERS {
                let preset = Preset {
                    source,
                    height: 1080,
                    fps: 120,
                    kbps: 12000,
                };
                let mut cmd = Command::new("ffmpeg");
                preset.configure(&mut cmd, codec).unwrap();
                let args: Vec<_> = cmd.get_args().map(|a| a.to_string_lossy()).collect();
                let filter = &args[args.iter().position(|a| a == "-filter_complex").unwrap() + 1];
                assert!(filter.starts_with(&format!("gfxcapture={target}:")));
                assert_eq!(filter.contains("hwdownload"), codec != "h264_nvenc");
                assert!(!args.iter().any(|a| a == "desktop"));
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn invalid_window_never_starts_a_display() {
        let invalid = Source::Window { id: 0, pid: 0 };
        assert!(Capture::share(invalid, 1080, 120, 1).is_err());
    }

    #[test]
    fn rejects_legacy_jpeg_without_opening_decoder() {
        let mut d = Decoder::new().unwrap();
        d.push(vec![0xff, 0xd8, 0xff, 0xd9]);
        assert!(d.stream.is_none());
        assert!(d.poll().unwrap().is_none());
    }

    #[test]
    fn rejects_incorrect_sizes_and_payloads_without_starting_capture() {
        assert!(Capture::start(123, 15).is_err());
        assert!(Decoder::with_height(u32::MAX).is_err());
        let mut decoder = Decoder::new().unwrap();
        decoder.push(vec![0, 0, 1, 9, 1, 2, 3]);
        decoder.push(vec![0; MAX_PACKET + 1]);
        decoder.push(Vec::new());
        assert!(decoder.stream.is_none());
    }

    #[test]
    fn no_external_codec() {
        assert!(!supports_decoder(None));
        if std::env::var_os("DUSKLINK_FFMPEG").is_some() && binary().is_none() {
            assert!(!h264_available());
        }
    }

    #[test]
    fn target_rate_is_applied_to_the_encoder() {
        for (h, f, t, b) in [
            (1080, 60, 0, 4000),
            (1080, 60, 1, 7000),
            (1080, 60, 2, 12000),
            (1080, 30, 1, 4500),
            (720, 60, 1, 4500),
            (720, 120, 1, 7000),
            (1080, 120, 1, 12000),
            (2160, 60, 1, 20000),
        ] {
            let mut cmd = Command::new("ffmpeg");
            Preset {
                height: h,
                fps: f,
                kbps: target_kbps(h, f, t).unwrap(),
                source: Source::Pattern,
            }
            .configure(&mut cmd, "libx264")
            .unwrap();
            let args: Vec<_> = cmd
                .get_args()
                .map(|a| a.to_string_lossy().to_string())
                .collect();
            for flag in ["-b:v", "-maxrate"] {
                assert_eq!(
                    args[args.iter().position(|a| a == flag).unwrap() + 1],
                    format!("{b}k")
                );
            }
        }
        assert!(target_kbps(2160, 120, 1).is_none());
        assert!(target_kbps(1080, 60, 3).is_none());
    }
    // Only lavfi testsrc2, including when a codec fails. GDI never runs here.
    #[test]
    #[ignore = "uses local FFmpeg and optional GPU on synthetic input"]
    fn synthetic_h264() {
        assert!(h264_available());
        for (index, height, fps) in [
            (0, 720, 30),
            (0, 1080, 60),
            (0, 1080, 120),
            (0, 2160, 60),
            (0, 2160, 30),
            (2, 720, 30),
            (3, 720, 30),
        ] {
            let mut c = Capture::open(
                Preset {
                    height,
                    fps,
                    kbps: target_kbps(height, fps, 1).unwrap(),
                    source: Source::Pattern,
                },
                index,
            )
            .unwrap();
            let mut d = Decoder::with_height(height).unwrap();
            if index == 3 {
                d.software = true;
            }
            let mut sent = 0;
            let mut got = 0;
            let mut bytes = 0;
            let mut keys = vec![];
            let start = Instant::now();
            let mut first = None;
            while start.elapsed().as_secs() < 10 {
                while let Some(frame) = c.poll().unwrap() {
                    if nal_at(&frame, 0, 7).is_some() {
                        keys.push(sent);
                    }
                    if sent == fps {
                        first = Some(Instant::now());
                    }
                    bytes += frame.len();
                    sent += 1;
                    if sent > fps / 2 {
                        d.push(frame)
                    } // Connect partway through the GOP.
                }
                if let Some(decoded) = d.poll().unwrap() {
                    assert_eq!(decoded.dimensions(), (height * 16 / 9, height));
                    got += 1;
                }
                if sent >= fps * 3 && got > 0 {
                    break;
                }
                thread::sleep(Duration::from_millis(2));
            }
            let actual = (sent - fps) as f32 / first.unwrap().elapsed().as_secs_f32();
            eprintln!(
                "{} {height}p{fps}: {actual:.1}fps sent={sent} keys={keys:?} decoded={got} bytes={bytes}",
                c.encoder()
            );
            assert!(c.encoder().starts_with("H.264"));
            assert!(keys.len() >= 2, "no repeated headers");
            assert!(got > 0, "decoder could not join midstream");
        }
    }
}
