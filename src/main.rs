#![cfg_attr(windows, windows_subsystem = "windows")]
mod call;
mod client;
mod ffmpeg;
mod keys;
mod media;
mod room;
mod session;
mod settings;
#[cfg(windows)]
mod tray;
mod ui;
mod update;

use gpui_kit::{
    component::{
        Theme, ThemeMode, TitleBar,
        input::{InputEvent, InputState},
    },
    *,
};
use image::{DynamicImage, Frame};
use room::{Packet, Room};
use std::{
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};
type Picture = Arc<RenderImage>;

fn picture(img: DynamicImage) -> Picture {
    let mut pixels = img.into_rgba8();
    for p in pixels.pixels_mut() {
        p.0.swap(0, 2);
    }
    picture_bgra(pixels)
}

fn picture_bgra(pixels: image::RgbaImage) -> Picture {
    Arc::new(RenderImage::new([Frame::new(pixels)]))
}

const CHANNELS: [&str; 4] = ["深夜放映室", "游戏开黑", "音乐小屋", "休闲闲聊"];
const NAMES: [&str; 4] = ["小满", "阿柴", "北岛", "桃子"];
#[derive(Clone, Copy, PartialEq)]
enum Popup {
    Invite,
    Share,
    Emoji,
    Leave,
    Mic,
}
struct Member {
    name: String,
    mic: bool,
    last_spoke: Option<Instant>,
}
impl Member {
    fn new(name: &str, mic: bool) -> Self {
        Self {
            name: name.to_owned(),
            mic,
            last_spoke: None,
        }
    }
}
struct Message {
    id: usize,
    name: String,
    text: String,
    time: String,
}
struct ClassicRoom {
    close_settings: Entity<ui::close::CloseSettings>,
    address: Entity<InputState>,
    endpoint: Option<String>,
    checking: Option<(String, mpsc::Receiver<std::io::Result<()>>)>,
    error: Option<&'static str>,
    avatars: [Picture; 4],
    input: Entity<InputState>,
    nickname: Entity<InputState>,
    code: Entity<InputState>,
    room: Option<Room>,
    connecting: Option<mpsc::Receiver<std::io::Result<Room>>>,
    channel: usize,
    joined: bool,
    me: usize,
    members: std::collections::BTreeMap<usize, Member>,
    messages: Vec<Message>,
    scroll: ScrollHandle,
    started: Instant,
    seconds: u64,
    popup: Option<Popup>,
    component: ffmpeg::Download,
    chat: bool,
    expanded: bool,
    unread: usize,
    notice: Option<(String, Instant)>,
    picker: ui::share::Picker,
    capture: Option<dusklink_screen::Capture>,
    screen_source: Option<usize>,
    legacy_screen: bool,
    preview: Option<dusklink_screen::Decoder>,
    frame: Option<(usize, Picture)>,
    audio: dusklink_audio::ClassicAudio,
    deaf: bool,
}
impl ClassicRoom {
    fn new(win: &mut Window, cx: &mut Context<Self>) -> Self {
        let sheet = image::load_from_memory(include_bytes!("../assets/avatars.png"))
            .expect("embedded default avatars");
        let side = sheet.width() / 2;
        let avatars = std::array::from_fn(|i| {
            picture(
                sheet
                    .crop_imm(
                        i as u32 % 2 * side + 6,
                        i as u32 / 2 * side + 6,
                        side - 12,
                        side - 12,
                    )
                    .thumbnail(180, 180),
            )
        });
        let (initial, remembered) = settings::load();
        let address = cx.new(|cx| {
            InputState::new(win, cx)
                .placeholder("例如 192.168.1.8:47830")
                .default_value(initial)
        });
        cx.subscribe_in(&address, win, |this, _, event, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && !this.joined
                && this.endpoint.is_none()
            {
                this.verify(cx);
                cx.notify();
            }
        })
        .detach();
        let input = cx.new(|cx| InputState::new(win, cx).placeholder("发送消息…"));
        let nickname = cx.new(|cx| {
            InputState::new(win, cx)
                .default_value(NAMES[2])
                .placeholder("你的昵称")
        });
        let code = cx.new(|cx| InputState::new(win, cx).placeholder("粘贴房间邀请码"));
        cx.subscribe_in(&code, win, |this, _, event, _, cx| {
            if matches!(event, InputEvent::PressEnter { .. })
                && !this.joined
                && this.endpoint.is_some()
            {
                this.connect(false, cx);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&input, win, |this, _, event, win, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) && this.popup.is_none() {
                this.send(win, cx);
            }
        })
        .detach();
        let executor = cx.background_executor().clone();
        cx.spawn_in(win, async move |weak, cx| {
            let mut interval = 18;
            loop {
                executor.timer(Duration::from_millis(interval)).await;
                interval = match cx.update(|win, cx| {
                    weak.update(cx, |this, cx| {
                        this.tick(win, cx);
                        if this.room.is_some() { 6 } else { 18 }
                    })
                }) {
                    Ok(Ok(ms)) => ms,
                    _ => break,
                };
            }
        })
        .detach();
        let mut app = Self {
            close_settings: ui::close::install(win, cx),
            address,
            endpoint: None,
            checking: None,
            error: None,
            avatars,
            input,
            nickname,
            code,
            room: None,
            connecting: None,
            channel: 0,
            joined: false,
            me: 2,
            members: Default::default(),
            messages: vec![],
            scroll: ScrollHandle::new(),
            started: Instant::now(),
            seconds: 0,
            popup: None,
            component: Default::default(),
            chat: true,
            expanded: false,
            unread: 0,
            notice: None,
            picker: Default::default(),
            capture: None,
            screen_source: None,
            legacy_screen: false,
            preview: None,
            frame: None,
            audio: Default::default(),
            deaf: false,
        };
        if remembered {
            app.verify(cx);
        } else if !settings::FIXED {
            app.address.update(cx, |a, cx| a.focus(win, cx));
        }
        app
    }
    fn reset(&mut self) {
        self.room = None;
        self.error = None;
        self.chat = true;
        self.connecting = None;
        self.capture = None;
        self.audio = Default::default();
        self.deaf = false;
        self.expanded = false;
        self.popup = None;
        self.unread = 0;
        self.members = Default::default();
        self.messages.clear();
        self.started = Instant::now();
        self.seconds = 0;
        self.joined = false;
    }
    fn demo(&mut self, index: usize) {
        self.reset();
        self.channel = index;
        self.me = 2;
        self.joined = true;
        for (i, name) in NAMES.into_iter().enumerate() {
            if index == 0 || i == 2 || i == index - 1 {
                self.members.insert(i, Member::new(name, i < 2));
            }
        }
        if index == 0 {
            for (id, time, msg) in [
                (0, "21:06", "都到齐了吗？我要开播啦～"),
                (1, "21:06", "来了来了！🍿"),
                (3, "21:07", "画面好清晰，声音也刚刚好"),
                (2, "21:08", "这个夕阳也太好看了吧"),
                (0, "21:09", "等一下，还有流星！✨"),
                (1, "21:10", "右边那只小黑猫好可爱"),
                (3, "21:10", "截图当壁纸了 🥰"),
            ] {
                self.messages.push(Message {
                    id,
                    name: NAMES[id].into(),
                    text: msg.into(),
                    time: time.into(),
                });
            }
        }
    }
    fn note(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }
    fn name(&self, id: usize) -> String {
        self.members
            .get(&id)
            .map(|m| m.name.clone())
            .unwrap_or_else(|| NAMES[id % NAMES.len()].into())
    }
    fn message(&mut self, id: usize, text: String) {
        if self.messages.len() >= 200 {
            self.messages.remove(0);
        }
        self.messages.push(Message {
            id,
            name: self.name(id),
            text,
            time: jiff::Zoned::now().strftime("%H:%M").to_string(),
        });
        self.scroll.scroll_to_bottom();
        if !self.chat {
            self.unread += 1;
        }
    }
    fn post(&mut self, text: String) -> bool {
        if text.is_empty() || !self.joined {
            return false;
        }
        if text.len() > 2048 {
            self.note("消息太长，请分段发送");
            return false;
        }
        if let Some(room) = &self.room
            && room
                .tx
                .try_send(Packet(room::TEXT, 0, text.as_bytes().to_vec()))
                .is_err()
        {
            self.note("发送失败，请重试");
            return false;
        }
        self.message(self.me, text);
        true
    }
    fn send(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value();
        if self.post(text.trim().into()) {
            self.input.update(cx, |s, cx| s.set_value("", win, cx));
        }
        cx.notify();
    }
    fn verify(&mut self, cx: &App) {
        if self.checking.is_some() {
            return;
        }
        self.error = None;
        let addr = settings::connection_address(&self.address.read(cx).value());
        if addr.is_empty() {
            self.error = Some("请输入服务器地址和端口。");
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.checking = Some((addr.clone(), rx));
        std::thread::spawn(move || {
            let _ = tx.send(room::check(&addr));
        });
    }
    fn connect(&mut self, create: bool, cx: &App) {
        let Some(address) = self.endpoint.clone() else {
            return;
        };
        if self.connecting.is_some() {
            return;
        }
        self.error = None;
        let name = self.nickname.read(cx).value().trim().to_string();
        if name.is_empty() || name.chars().count() > 12 || name.contains(char::is_control) {
            self.error = Some("昵称需要 1 到 12 个字符。");
            return;
        }
        let invite = self.code.read(cx).value();
        let (tx, rx) = mpsc::channel();
        self.connecting = Some(rx);
        std::thread::spawn(move || {
            let result = Room::connect(&address, (!create).then_some(invite.as_ref()), &name);
            let _ = tx.send(result);
        });
    }
    fn clear_frame(&mut self, win: &mut Window) {
        self.screen_source = None;
        self.legacy_screen = false;
        self.preview = None;
        if let Some((_, frame)) = self.frame.take() {
            let _ = win.drop_image(frame);
        }
    }
    fn receive_screen(&mut self, id: usize, data: Vec<u8>, win: &mut Window) {
        let legacy = data.starts_with(&[0xff, 0xd8]);
        if !legacy && !dusklink_screen::is_h264(&data) {
            return;
        }
        if self.screen_source != Some(id) || self.legacy_screen != legacy {
            self.clear_frame(win);
            self.screen_source = Some(id);
            self.legacy_screen = legacy;
        }
        if legacy || !ffmpeg::ready() {
            return;
        }
        if self.preview.is_none() {
            self.preview = dusklink_screen::Decoder::for_display(720).ok();
        }
        if let Some(decoder) = &mut self.preview {
            // Inter-frame prediction requires all access units in order.
            decoder.push(data);
        }
    }
    fn stop_share(&mut self, win: &mut Window) {
        self.capture = None;
        self.clear_frame(win);
        self.expanded = false;
        if let Some(r) = &self.room {
            let _ = r.tx.try_send(Packet(room::STOP, 0, vec![]));
        }
    }
    fn tick(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        if self.component.progress.is_some() {
            cx.notify();
        }
        let sec = self.started.elapsed().as_secs();
        let mut redraw = self.picker.tick(self.popup == Some(Popup::Share))
            || (sec != self.seconds && self.joined);
        self.seconds = sec;
        if self
            .notice
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed().as_secs() >= 4)
        {
            self.notice = None;
            redraw = true;
        }
        if let Some((addr, rx)) = &self.checking
            && let Ok(result) = rx.try_recv()
        {
            let addr = addr.clone();
            self.checking = None;
            match result {
                Ok(()) => {
                    if settings::save(&addr).is_err() {
                        self.note("验证成功，但无法保存地址，下次启动需重新填写");
                    }
                    self.address
                        .update(cx, |v, cx| v.set_value(addr.clone(), win, cx));
                    self.endpoint = Some(addr);
                    self.nickname.update(cx, |v, cx| v.focus(win, cx));
                }
                Err(e) => {
                    use std::io::ErrorKind::*;
                    self.error = Some(match e.kind() {
                        InvalidInput => "请使用 主机名:端口 或 IP:端口 格式。",
                        InvalidData | UnexpectedEof => "未识别到 Dusklink 服务，请检查端口和版本。",
                        ResourceBusy => "服务器繁忙，请稍后重试。",
                        _ => "连接失败，请检查地址并确认服务端已启动。",
                    });
                    if !settings::FIXED {
                        self.address.update(cx, |v, cx| v.focus(win, cx));
                    }
                }
            }
            redraw = true;
        }
        if let Some(rx) = &self.connecting
            && let Ok(result) = rx.try_recv()
        {
            self.connecting = None;
            match result {
                Ok(room) => {
                    self.clear_frame(win);
                    self.reset();
                    self.me = room.id;
                    self.members.insert(self.me, Member::new(&room.name, false));
                    let created = room.created;
                    self.code.update(cx, |v, cx| v.set_value("", win, cx));
                    self.joined = true;
                    self.room = Some(room);
                    self.input.update(cx, |s, cx| s.set_value("", win, cx));
                    self.open_speakers();
                    if created {
                        self.popup = Some(Popup::Invite);
                    }
                }
                Err(e) => {
                    use std::io::ErrorKind::*;
                    self.error = Some(match e.kind() {
                        InvalidInput => "请输入完整的房间邀请码。",
                        NotFound => "房间不存在或已关闭，请确认服务器和邀请码。",
                        ResourceBusy => "服务器繁忙，请稍后重试。",
                        _ => "无法进入房间，请检查服务器连接。",
                    });
                }
            }
            redraw = true;
        }
        for _ in 0..40 {
            let Some(room) = &self.room else { break };
            let Packet(kind, id, data) = match room.rx.try_recv() {
                Ok(p) => p,
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => {
                    self.clear_frame(win);
                    self.reset();
                    self.error = Some("已与服务器断开连接。请重试。");
                    redraw = true;
                    break;
                }
            };
            let i = id;
            match kind {
                room::JOIN => {
                    self.members
                        .insert(i, Member::new(&String::from_utf8_lossy(&data), false));
                }
                room::LEFT | room::STOP => {
                    if kind == room::LEFT {
                        self.members.remove(&i);
                        self.audio.remove(i);
                    }
                    if self.screen_source == Some(i) {
                        self.clear_frame(win);
                        self.expanded = false;
                    }
                }
                room::TEXT => self.message(i, String::from_utf8_lossy(&data).to_string()),
                room::MIC => {
                    if let Some(m) = self.members.get_mut(&i) {
                        m.mic = data[0] != 0;
                    }
                }
                room::SCREEN => {
                    if self.capture.is_none() && self.members.contains_key(&i) {
                        self.receive_screen(i, data, win);
                    }
                }
                room::AUDIO => {
                    if !self.deaf && self.members.contains_key(&i) {
                        self.audio.receive(i, &data);
                    }
                    if data
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .any(|&v| i16::from_le_bytes(v).unsigned_abs() > 1100)
                        && let Some(m) = self.members.get_mut(&i)
                    {
                        m.last_spoke = Some(Instant::now());
                        redraw = true;
                    }
                    continue;
                }
                _ => (),
            }
            redraw = true;
        }
        if let Some(error) = self.audio.take_error() {
            self.note(error);
            redraw = true;
        }
        if self.audio.take_activity()
            && let Some(m) = self.members.get_mut(&self.me)
            && m.last_spoke.is_none_or(|t| t.elapsed().as_millis() > 100)
        {
            m.last_spoke = Some(Instant::now());
            redraw = true;
        }
        for m in self.members.values_mut() {
            if m.last_spoke.is_some_and(|t| t.elapsed().as_millis() > 400) {
                m.last_spoke = None;
                redraw = true;
            }
        }
        if let Some(cap) = &mut self.capture {
            match cap.poll() {
                Ok(Some(bytes)) => {
                    if let Some(room) = &self.room
                        && bytes.len() <= 1024 * 1024
                    {
                        let _ = room.tx.try_send(Packet(room::SCREEN, 0, bytes.clone()));
                    }
                    self.receive_screen(self.me, bytes, win);
                }
                Ok(None) => {}
                Err(e) => {
                    self.stop_share(win);
                    self.note(e);
                    redraw = true;
                }
            }
        }
        if let (Some(id), Some(decoder)) = (self.screen_source, &mut self.preview) {
            match decoder.poll() {
                Ok(Some(image)) => {
                    if let Some((_, old)) = self.frame.replace((id, picture_bgra(image))) {
                        let _ = win.drop_image(old);
                    }
                    redraw = true;
                }
                Err(e) => {
                    self.note(e);
                    redraw = true;
                }
                Ok(None) => {}
            }
        }
        if redraw {
            cx.notify();
        }
    }
}

#[cfg(windows)]
const UI_FONT: &str = "Microsoft YaHei UI";
#[cfg(target_os = "macos")]
const UI_FONT: &str = "PingFang SC";

fn main() {
    ffmpeg::init();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            #[cfg(windows)]
            {
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
                };
                let mut enabled = 1i32;
                // SPI_GETCLIENTAREAANIMATION writes one Windows BOOL to pvParam.
                let read = unsafe {
                    SystemParametersInfoW(
                        SPI_GETCLIENTAREAANIMATION,
                        0,
                        (&raw mut enabled).cast(),
                        0,
                    )
                };
                if read != 0 {
                    cx.set_reduce_motion(enabled == 0);
                }
            }
            Theme::change(ThemeMode::Dark, None, cx);
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            let preferred = size(px(1340.), px(840.));
            let bounds = if let Some(screen) = cx.primary_display() {
                let area = screen.visible_bounds();
                let size = preferred.min(&area.size);
                Bounds::new(area.center() - (size / 2.).into(), size)
            } else {
                Bounds::centered(None, preferred, cx)
            };
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(1040.), px(680.))),
                ..TitleBar::window_options()
            };
            if std::env::args().any(|a| a == "--classic") {
                gpui_kit::open_window(options, cx, |win, cx| {
                    win.set_window_title("Dusklink · 经典房间");
                    cx.new(|cx| ClassicRoom::new(win, cx))
                })
                .detach_and_log_err(cx);
            } else {
                gpui_kit::open_window(options, cx, |win, cx| {
                    win.set_window_title("Dusklink · 社区");
                    cx.new(|cx| ui::desk::Desk::new(win, cx))
                })
                .detach_and_log_err(cx);
            }
        });
}
