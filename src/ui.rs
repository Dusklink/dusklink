pub(crate) mod close;
pub(crate) mod share;
use super::*;
use gpui_kit::{
    component::{Icon, input::Input},
    prelude::FluentBuilder,
};

// Shared dark palette for community windows, dialogs and classic calls.
const BG: u32 = 0x08090a;
const PANEL: u32 = 0x0f1011;
const SURFACE: u32 = 0x141516;
const BUTTON: u32 = 0x1c1d1f;
const SELECTED: u32 = 0x292a2d;
const LINE: u32 = 0xffffff14;
const WHITE: u32 = 0xf7f8f8;
const LIGHT: u32 = 0xd1d3d6;
const SOFT: u32 = 0xa1a4a9;
const PRIMARY: u32 = 0x6754e6;
const PRIMARY_HOVER: u32 = 0x725df0;
const PRIMARY_PRESSED: u32 = 0x5642ce;
const ON_PRIMARY: u32 = 0xffffff;
const ACCENT: u32 = 0xb7acff;
const FOCUS: u32 = 0x927fff;
const SPEAKING: u32 = 0x16332e;
const MINT: u32 = 0x67dcb4;
const RED: u32 = 0xff9097;
const DANGER: u32 = 0x392327;
const STOP: u32 = 0xbb434a;
const TINT: [u32; 4] = [0x30294c, 0x403124, 0x193733, 0x402637];
const COLORS: [u32; 4] = [0xc2b4ff, 0xffc789, 0x77e2ca, 0xffabc9];

fn row() -> Div {
    div().flex().flex_row().items_center()
}
fn col() -> Div {
    div().flex().flex_col()
}
fn spaced_row(gap: f32) -> Div {
    row().gap(px(gap))
}
fn spaced_col(gap: f32) -> Div {
    col().gap(px(gap))
}
fn fill() -> Div {
    div().flex_1().min_w_0()
}
fn fill_col() -> Div {
    col().flex_1().min_w_0()
}
fn scroll_list(tag: &'static str) -> Stateful<Div> {
    col().id(tag).flex_1().min_h_0().overflow_y_scroll()
}
fn tip(label: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let label = label.into();
    move |w, cx| component::tooltip::Tooltip::new(label.clone()).build(w, cx)
}
pub(super) fn clear(input: &Entity<InputState>, win: &mut Window, cx: &mut App) {
    input.update(cx, |s, cx| s.set_value("", win, cx));
}
pub(super) fn focus(input: &Entity<InputState>, win: &mut Window, cx: &mut App) {
    input.update(cx, |s, cx| s.focus(win, cx));
}

/// Redraw after a click that changes local view state.
fn redraw_after<T: 'static>(
    cx: &Context<T>,
    change: impl Fn(&mut T, &mut Window, &mut Context<T>) + 'static,
) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    cx.listener(move |s, _, win, cx| {
        change(s, win, cx);
        cx.notify();
    })
}

/// Run blocking work off the UI thread and deliver the result if the view still exists.
fn background<T: 'static, R: Send + 'static>(
    cx: &mut Context<T>,
    work: impl FnOnce() -> R + Send + 'static,
    finish: impl FnOnce(&mut T, R, &mut Context<T>) + 'static,
) {
    let task = cx.background_executor().spawn(async move { work() });
    cx.spawn(async move |weak, cx| {
        let result = task.await;
        let _ = weak.update(cx, |s, cx| finish(s, result, cx));
    })
    .detach();
}

/// Each tick returns the delay in milliseconds until the next one.
pub(super) fn poll_window<T: 'static>(
    win: &mut Window,
    cx: &mut Context<T>,
    mut interval: u64,
    tick: fn(&mut T, &mut Window, &mut Context<T>) -> u64,
) {
    let executor = cx.background_executor().clone();
    cx.spawn_in(win, async move |weak, cx| {
        loop {
            executor.timer(Duration::from_millis(interval)).await;
            let Ok(Ok(next)) = cx.update(|win, app| weak.update(app, |s, cx| tick(s, win, cx)))
            else {
                break;
            };
            interval = next;
        }
    })
    .detach();
}
fn text(s: impl Into<SharedString>, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .line_height(px(size * 1.5))
        .text_color(rgb(color))
        .child(s.into())
}
fn bold(s: impl Into<SharedString>, size: f32, color: u32) -> Div {
    text(s, size, color).font_weight(FontWeight::SEMIBOLD)
}
fn app_icon() -> Img {
    static LOGO: std::sync::LazyLock<Arc<Image>> = std::sync::LazyLock::new(|| {
        Arc::new(Image::from_bytes(
            ImageFormat::Svg,
            include_bytes!("../assets/dusklink.svg").to_vec(),
        ))
    });
    img(Arc::clone(&LOGO)).size(px(19.))
}
fn icon(s: &str, size: f32, color: u32) -> Icon {
    Icon::default()
        .path(format!("icons/{s}.svg"))
        .size(px(size))
        .text_color(rgb(color))
}
fn control(id: impl Into<ElementId>) -> Stateful<Div> {
    row()
        .id(id)
        .cursor_pointer()
        .flex_shrink_0()
        .justify_center()
        .gap(px(8.))
        .rounded(px(9.))
}
fn quiet_button(id: impl Into<ElementId>) -> Stateful<Div> {
    control(id)
        .hover(|s| s.bg(rgba(LINE)))
        .active(|s| s.bg(rgba(0xffffff29)))
}
fn button(id: impl Into<ElementId>) -> Stateful<Div> {
    control(id)
        .hover(|s| s.opacity(0.88))
        .active(|s| s.opacity(0.68))
}
fn solid(id: &'static str, label: impl Into<SharedString>, glyph: &str) -> Stateful<Div> {
    labeled_control(control(id), label, glyph)
        .bg(rgb(PRIMARY))
        .hover(|b| b.bg(rgb(PRIMARY_HOVER)))
        .active(|b| b.bg(rgb(PRIMARY_PRESSED)))
}
fn labeled_control(
    button: Stateful<Div>,
    label: impl Into<SharedString>,
    glyph: &str,
) -> Stateful<Div> {
    button
        .px(px(16.))
        .h(px(42.))
        .child(icon(glyph, 18., ON_PRIMARY))
        .child(text(label, 14., ON_PRIMARY).font_weight(FontWeight::MEDIUM))
}
fn stop_button(id: &'static str, label: &'static str, glyph: &str) -> Stateful<Div> {
    labeled_control(stop_control(id), label, glyph)
}
fn stop_control(id: &'static str) -> Stateful<Div> {
    control(id)
        .bg(rgb(STOP))
        .hover(|b| b.bg(rgb(0xc74a52)))
        .active(|b| b.bg(rgb(0xa53741)))
}
fn badge(label: impl Into<SharedString>, fg: u32, bg: u32) -> Div {
    row()
        .rounded(px(5.))
        .px(px(7.))
        .py(px(2.))
        .bg(rgb(bg))
        .child(bold(label, 11., fg))
}
fn modal_layer(shade: u32) -> Div {
    col()
        .absolute()
        .inset_0()
        .bg(rgba(shade))
        .items_center()
        .justify_center()
        .occlude()
}

fn emoji_picker<T: 'static>(
    cx: &Context<T>,
    compact: bool,
    select: fn(&mut T, &'static str, &mut Window, &mut Context<T>),
) -> Div {
    let symbols = [
        "👍", "❤️", "😂", "🎉", "🔥", "👏", "🥰", "👋", "😎", "🎮", "🎧", "✨", "🍿", "😉", "🤝",
        "🚀",
    ];
    let (layout, count, size, font) = if compact {
        (row().justify_between(), 8, 42., 24.)
    } else {
        (spaced_row(6.).flex_wrap(), symbols.len(), 43., 23.)
    };
    layout.children(
        symbols
            .into_iter()
            .take(count)
            .enumerate()
            .map(|(i, symbol)| {
                button(("reaction", i))
                    .size(px(size))
                    .child(text(symbol, font, WHITE))
                    .on_click(redraw_after(cx, move |s, w, cx| select(s, symbol, w, cx)))
            }),
    )
}
fn bars(color: u32) -> Div {
    spaced_row(2.).children(
        [7., 15., 21., 12., 6.].map(|h| div().bg(rgb(color)).w(px(3.)).h(px(h)).rounded_full()),
    )
}
const DEMO_CHANNELS: [(&str, &str); 4] = [
    ("深夜放映室", "clapperboard"),
    ("游戏开黑", "gamepad-2"),
    ("音乐小屋", "music"),
    ("休闲闲聊", "coffee"),
];
const ROOM_LABEL: &str = "语音房间";
impl ClassicRoom {
    fn avatar(&self, i: usize, d: f32) -> impl IntoElement + use<> {
        img(self.avatars[i % self.avatars.len()].clone())
            .size(px(d))
            .rounded_full()
            .flex_shrink_0()
    }
    fn talking(&self, i: usize, member: &Member) -> bool {
        member.mic && (member.last_spoke.is_some() || self.room.is_none() && i == 0)
    }
    fn status_icon(talking: bool, mic: bool) -> Icon {
        if talking {
            icon("audio-lines", 18., MINT)
        } else if mic {
            icon("mic", 15., LIGHT)
        } else {
            icon("mic-off", 15., SOFT)
        }
    }
    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let room = self.room.is_some();
        let mut list = scroll_list("room-members")
            .px(px(13.))
            .gap(px(6.))
            .pt(px(20.));
        let channels: &[_] = if room {
            list = list.child(bold("当前房间", 13., SOFT).ml(px(9.)).mb(px(10.)));
            &[(ROOM_LABEL, "radio")]
        } else {
            list = list.child(
                row()
                    .px(px(10.))
                    .mb(px(10.))
                    .child(bold("语音频道", 13., SOFT)),
            );
            &DEMO_CHANNELS
        };
        for (i, &(label, glyph)) in channels.iter().enumerate() {
            let selected = room || self.channel == i;
            let fg = if selected { MINT } else { LIGHT };
            list = list.child(
                button(("channel", i))
                    .w_full()
                    .h(px(42.))
                    .px(px(12.))
                    .justify_start()
                    .gap(px(11.))
                    .when(selected, |s| s.bg(rgb(SELECTED)))
                    .child(icon(glyph, 18., fg))
                    .child(bold(label, 14., fg))
                    .child(fill())
                    .when(selected, |s| s.child(icon("volume-2", 16., MINT)))
                    .on_click(cx.listener(move |s, _, win, cx| {
                        if s.room.is_none() && !selected {
                            s.demo(i, win);
                            clear(&s.input, win, cx);
                            cx.notify();
                        }
                    })),
            );
            if selected {
                let mut people = col()
                    .ml(px(20.))
                    .pl(px(15.))
                    .pr(px(11.))
                    .my(px(5.))
                    .gap(px(13.));
                for (&j, member) in &self.members {
                    let talking = self.talking(j, member);
                    let color = if talking { MINT } else { LIGHT };
                    people = people.child(
                        spaced_row(9.)
                            .child(self.avatar(j, 25.))
                            .child(text(member.name.clone(), 13., color).truncate().flex_1())
                            .when(j == self.me, |r| r.child(text("我", 11., SOFT)))
                            .when(self.source_id() == Some(j), |r| {
                                r.child(icon("monitor-up", 15., MINT))
                            })
                            .child(Self::status_icon(talking, member.mic)),
                    );
                }
                list = list.child(people);
            }
        }
        let mic = if self.audio.mic_enabled() {
            "mic"
        } else {
            "mic-off"
        };
        col()
            .w(px(222.))
            .h_full()
            .flex_shrink_0()
            .bg(rgb(PANEL))
            .child(
                row()
                    .h(px(64.))
                    .px(px(22.))
                    .gap(px(11.))
                    .child(app_icon().size(px(26.)))
                    .child(bold("Dusklink", 21., WHITE)),
            )
            .child(list)
            .child(
                spaced_col(10.)
                    .px(px(17.))
                    .pb(px(20.))
                    .when(self.room.is_none(), |s| {
                        s.child(
                            button("lobby")
                                .h(px(42.))
                                .bg(rgb(BUTTON))
                                .child(icon("radio", 18., MINT))
                                .child(bold("返回房间大厅", 13., WHITE))
                                .on_click(redraw_after(cx, |s, win, _| s.reset(win))),
                        )
                    })
                    .when(self.room.is_some(), |s| {
                        s.child(spaced_row(8.).child(icon("signal", 18., MINT)).child(
                            text(self.endpoint.clone().unwrap_or_default(), 13., MINT).truncate(),
                        ))
                    }),
            )
            .child(
                row()
                    .h(px(80.))
                    .gap(px(11.))
                    .px(px(19.))
                    .child(self.avatar(self.me, 38.))
                    .child(
                        fill_col()
                            .gap(px(2.))
                            .child(bold(self.name(self.me), 14., WHITE).truncate())
                            .child(
                                spaced_row(6.)
                                    .child(div().rounded_full().size(px(7.)).bg(rgb(MINT)))
                                    .child(text("在线", 12., SOFT)),
                            ),
                    )
                    .child(
                        button("profile-mic")
                            .size(px(31.))
                            .child(icon(mic, 18., LIGHT))
                            .on_click(redraw_after(cx, |s, _, _| s.mic_action())),
                    ),
            )
    }
    fn source_id(&self) -> Option<usize> {
        if self.capture.is_some() {
            Some(self.me)
        } else {
            self.screen_source
        }
    }
    fn header(&self, cx: &mut Context<Self>) -> Div {
        let (title, glyph, label) = if self.room.is_some() {
            (ROOM_LABEL, "user-round-plus", "邀请")
        } else {
            (DEMO_CHANNELS[self.channel].0, "arrow-left", "返回大厅")
        };
        let minutes = self.seconds / 60;
        let elapsed = format!(
            "{:02}:{:02}:{:02}",
            minutes / 60,
            minutes % 60,
            self.seconds % 60
        );
        row()
            .w_full()
            .flex_shrink_0()
            .h(px(64.))
            .px(px(23.))
            .gap(px(11.))
            .child(icon("volume-2", 22., MINT))
            .child(bold(title, 18., WHITE))
            .child(icon("users", 16., SOFT).ml(px(10.)))
            .child(text(self.members.len().to_string(), 14., LIGHT))
            .child(text(elapsed, 13., SOFT).ml(px(5.)))
            .child(fill())
            .child(
                button("invite")
                    .h(px(34.))
                    .px(px(13.))
                    .bg(rgb(BUTTON))
                    .child(icon(glyph, 16., WHITE))
                    .child(bold(label, 13., WHITE))
                    .on_click(redraw_after(cx, |s, win, _| {
                        if s.room.is_some() {
                            s.popup = Some(Popup::Invite);
                        } else {
                            s.reset(win);
                        }
                    })),
            )
            .when(!self.chat, |r| {
                r.child(
                    button("open-chat")
                        .h(px(34.))
                        .px(px(10.))
                        .child(icon("message-circle", 19., LIGHT))
                        .when(self.unread > 0, |r| {
                            r.child(badge(self.unread.to_string(), BG, MINT))
                        })
                        .on_click(redraw_after(cx, |s, _, _| s.open_chat())),
                )
            })
    }
    fn stage(&self, cx: &mut Context<Self>) -> Div {
        let Some(source) = self.source_id() else {
            return col()
                .flex_1()
                .items_center()
                .justify_center()
                .gap(px(16.))
                .child(icon("audio-lines", 56., MINT))
                .child(bold("语音通话中", 21., WHITE))
                .child(text("打开麦克风说话，或与大家共享屏幕", 14., SOFT));
        };
        if !ffmpeg::ready() || self.legacy_screen {
            return share::viewer_prompt(
                format!("{} 的屏幕", self.name(source)),
                &self.component,
                Self::download_component,
                cx,
            );
        }
        let label = if self.capture.is_some() && self.room.is_none() {
            "本机预览".into()
        } else {
            format!("{} 的屏幕", self.name(source))
        };
        share::screen(
            self.frame.clone(),
            self.expanded,
            label,
            None,
            redraw_after(cx, |s, _, _| s.expanded = !s.expanded),
        )
    }
    fn tiles(&self, small: bool) -> Stateful<Div> {
        let mut tiles = row()
            .w_full()
            .gap(px(12.))
            .flex_shrink_0()
            .id("classic-tiles")
            .overflow_x_scroll();
        for (&i, m) in &self.members {
            let active = self.talking(i, m);
            let name = if i == self.me {
                format!("{} (我)", m.name)
            } else {
                m.name.clone()
            };
            tiles = tiles.child(
                col()
                    .flex_1()
                    .min_w(px(130.))
                    .relative()
                    .h(px(if small { 108. } else { 132. }))
                    .rounded(px(10.))
                    .bg(rgb(if active {
                        SPEAKING
                    } else {
                        TINT[i % TINT.len()]
                    }))
                    .justify_center()
                    .items_center()
                    .gap(px(9.))
                    .child(self.avatar(i, if small { 50. } else { 62. }))
                    .child(
                        spaced_row(7.)
                            .max_w_full()
                            .px(px(7.))
                            .child(bold(name, 13., if active { MINT } else { WHITE }).truncate())
                            .child(Self::status_icon(active, m.mic)),
                    )
                    .when(self.source_id() == Some(i), |s| s.child(share::indicator())),
            );
        }
        tiles
    }
    fn mic_action(&mut self) {
        if !self.audio.mic_enabled() {
            self.popup = Some(Popup::Mic);
        } else {
            self.toggle_mic();
        }
    }
    fn controls(&self, cx: &mut Context<Self>) -> Div {
        let muted = !self.audio.mic_enabled();
        let sharing = self.capture.is_some();
        let mut controls = row()
            .justify_center()
            .gap(px(12.))
            .h(px(84.))
            .flex_shrink_0();
        let normal = (BUTTON, WHITE);
        let disabled = (DANGER, RED);
        let stop = (STOP, WHITE);
        for (id, label, glyph, (bg, fg)) in [
            if muted {
                ("mic", "取消静音", "mic-off", disabled)
            } else {
                ("mic", "静音", "mic", normal)
            },
            if self.deaf {
                ("sound", "恢复声音", "headphone-off", disabled)
            } else {
                ("sound", "关闭房间声音", "headphones", normal)
            },
            if sharing {
                ("share", "停止共享", "screen-share-off", stop)
            } else {
                ("share", "共享屏幕", "screen-share", (PRIMARY, ON_PRIMARY))
            },
            ("emoji", "表情", "face-slightly-smiling", normal),
            ("exit", "离开", "phone-off", stop),
        ] {
            controls = controls.child(
                button(id)
                    .h(px(46.))
                    .px(px(if id == "share" { 20. } else { 15. }))
                    .rounded(px(10.))
                    .bg(rgb(bg))
                    .child(icon(glyph, 21., fg))
                    .when(id == "share" || id == "exit", |r| {
                        r.child(bold(label, 14., fg))
                    })
                    .tooltip(tip(label))
                    .on_click(redraw_after(cx, move |s, win, _| match id {
                        "mic" => s.mic_action(),
                        "sound" => {
                            if s.deaf {
                                s.open_speakers();
                                if !s.deaf {
                                    s.note("已恢复声音");
                                }
                            } else {
                                s.deaf = true;
                                let _ = s.audio.output(false);
                                s.note("已关闭房间声音");
                            }
                        }
                        "share" => {
                            if sharing {
                                s.stop_share(win);
                            } else {
                                s.popup = Some(Popup::Share);
                                if ffmpeg::ready() {
                                    s.picker.refresh();
                                }
                            }
                        }
                        "emoji" => s.popup = Some(Popup::Emoji),
                        _ => s.popup = Some(Popup::Leave),
                    })),
            );
        }
        controls.child(close::settings_button(&self.close_settings))
    }
    fn open_chat(&mut self) {
        self.chat = true;
        self.unread = 0;
    }
    fn chat_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut log = scroll_list("history")
            .track_scroll(&self.scroll)
            .gap(px(23.))
            .px(px(19.))
            .py(px(22.));
        if self.messages.is_empty() {
            log = log.child(text("还没有消息，打个招呼吧", 13., SOFT));
        }
        for msg in &self.messages {
            log = log.child(
                div()
                    .flex()
                    .gap(px(11.))
                    .flex_shrink_0()
                    .child(self.avatar(msg.id, 33.))
                    .child(
                        fill_col()
                            .gap(px(5.))
                            .child(
                                spaced_row(9.)
                                    .child(
                                        bold(msg.name.clone(), 14., COLORS[msg.id % COLORS.len()])
                                            .truncate(),
                                    )
                                    .child(text(msg.time.clone(), 11., SOFT)),
                            )
                            .child(text(msg.text.clone(), 14., 0xe0e3eb)),
                    ),
            );
        }
        col()
            .h_full()
            .flex_shrink_0()
            .bg(rgb(PANEL))
            .w(px(300.))
            .child(
                row()
                    .h(px(64.))
                    .flex_shrink_0()
                    .px(px(19.))
                    .gap(px(10.))
                    .child(icon("message-circle", 19., LIGHT))
                    .child(bold("房间聊天", 16., WHITE))
                    .child(fill())
                    .child(
                        button("close-chat")
                            .size(px(30.))
                            .child(icon("x", 18., SOFT))
                            .on_click(redraw_after(cx, |s, _, _| s.chat = false)),
                    ),
            )
            .child(log)
            .child(
                row().h(px(84.)).flex_shrink_0().px(px(15.)).child(
                    row()
                        .w_full()
                        .h(px(48.))
                        .rounded(px(12.))
                        .bg(rgb(BUTTON))
                        .px(px(8.))
                        .gap(px(5.))
                        .child(
                            button("add-emoji")
                                .size(px(25.))
                                .child(icon("face-slightly-smiling", 19., LIGHT))
                                .on_click(redraw_after(cx, |s, _, _| s.popup = Some(Popup::Emoji))),
                        )
                        .child(fill().child(Input::new(&self.input).appearance(false)))
                        .child(
                            button("send")
                                .size(px(31.))
                                .rounded(px(9.))
                                .bg(rgb(PRIMARY))
                                .child(icon("arrow-up", 19., ON_PRIMARY))
                                .on_click(cx.listener(|s, _, win, cx| s.send(win, cx))),
                        ),
                ),
            )
    }
    fn download_component(&mut self, cx: &mut Context<Self>) {
        let client = crate::client::Client {
            addr: self.endpoint.clone().unwrap_or_default(),
            ..Default::default()
        };
        share::download(
            client,
            self,
            |s| &mut s.component,
            |s, result| {
                s.component.error = result.err();
                if ffmpeg::ready() && s.popup == Some(Popup::Share) {
                    if s.screen_source.is_some() {
                        s.popup = None;
                    } else {
                        s.picker.refresh();
                    }
                }
            },
            cx,
        );
    }
    fn start_share(&mut self, win: &mut Window) {
        if !ffmpeg::ready() {
            self.popup = Some(Popup::Share);
        } else if self.screen_source.is_some() && self.room.is_some() {
            self.note("已有成员在共享屏幕，请等对方结束共享");
        } else {
            self.clear_frame(win);
            if let Some(source) = self.picker.selected {
                match dusklink_screen::Capture::share(source, 720, 30, 1) {
                    Ok(capture) => self.capture = Some(capture),
                    Err(e) => self.note(e),
                }
            }
        }
    }
    fn dialog(&self, p: Popup, cx: &mut Context<Self>) -> Div {
        let card = |title: &'static str, description: &'static str| {
            let cancel = button("cancel")
                .size(px(30.))
                .child(icon("x", 19., LIGHT))
                .on_click(redraw_after(cx, |s, _, _| {
                    s.popup = None;
                    s.connecting = None;
                }));
            col()
                .w(px(426.))
                .p(px(24.))
                .rounded(px(12.))
                .bg(rgb(PANEL))
                .gap(px(17.))
                .child(
                    row()
                        .child(bold(title, 19., WHITE))
                        .child(fill())
                        .child(cancel),
                )
                .when(!description.is_empty(), |r| {
                    r.child(text(description, 14., LIGHT))
                })
        };
        let confirm =
            |label: &'static str,
             glyph: &str,
             accept: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                solid("confirm", label, glyph).on_click(redraw_after(cx, move |s, win, cx| {
                    s.popup = None;
                    accept(s, win, cx);
                }))
            };
        let card = match p {
            Popup::Invite => card(
                "邀请朋友",
                "朋友连接到同一台服务器后，在大厅粘贴邀请码即可加入。仅与信任的人分享邀请码。",
            )
            .when_some(self.room.as_ref(), |c, r| {
                let address = self.endpoint.clone().unwrap_or_default();
                c.child(
                    spaced_col(8.)
                        .child(text(address, 13., LIGHT).truncate())
                        .child(
                            text(r.invite.clone(), 13., MINT)
                                .bg(rgb(BG))
                                .p(px(10.))
                                .rounded(px(8.)),
                        ),
                )
            })
            .child(confirm("复制邀请码", "copy", |s, _, cx| {
                if let Some(r) = &s.room {
                    cx.write_to_clipboard(ClipboardItem::new_string(r.invite.clone()));
                    s.note("邀请码已复制");
                }
            })),
            Popup::Share if !ffmpeg::ready() => card(
                "屏幕共享设置",
                "从当前 Dusklink 服务器下载 FFmpeg 插件，安装后即可观看或发起共享。",
            )
            .when_some(self.component.error.clone(), |c, e| {
                c.child(text(e, 13., RED))
            })
            .child(
                solid("classic-ffmpeg", self.component.label(), "download")
                    .on_click(cx.listener(|s, _, _, cx| s.download_component(cx))),
            ),
            Popup::Share => {
                let (title, description, label) = if self.room.is_some() {
                    (
                        "选择共享内容",
                        "已安装 FFmpeg 插件的成员可观看画面，不含系统声音。",
                        "开始共享",
                    )
                } else {
                    (
                        "选择预览内容",
                        "仅在本机预览，不会发送给其他人。",
                        "开始预览",
                    )
                };
                let start = if self.picker.selected.is_some() {
                    confirm(label, "screen-share", |s, win, _| s.start_share(win))
                } else {
                    solid("pending-share", label, "screen-share")
                        .opacity(0.45)
                        .cursor_default()
                };
                card(title, description)
                    .child(self.picker.view(|s| &mut s.picker, cx))
                    .child(start)
            }
            Popup::Mic => {
                let (title, description, label) = if self.room.is_some() {
                    (
                        "开启麦克风",
                        "使用系统默认麦克风，房间里的所有人都能听到你的声音。",
                        "开启麦克风",
                    )
                } else {
                    (
                        "测试麦克风",
                        "演示模式下，头像旁的音量指示会随声音变化。声音不会发送给其他人。",
                        "开始测试",
                    )
                };
                card(title, description).child(confirm(label, "mic", |s, _, _| s.toggle_mic()))
            }
            Popup::Leave => card(
                "离开房间",
                "将停止语音和共享，清空当前聊天记录。最后一人离开后房间会关闭。",
            )
            .child(confirm("确认离开", "phone-off", |s, win, cx| {
                s.reset(win);
                clear(&s.input, win, cx);
            })),
            Popup::Emoji => card("发送表情", "").child(emoji_picker(cx, true, |s, glyph, _, _| {
                s.post(glyph.to_owned());
                s.popup = None;
                s.open_chat();
            })),
        };
        modal_layer(0x0000009e).child(card)
    }
}

impl Render for ClassicRoom {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let small = win.viewport_size().height < px(760.);
        let wide = win.viewport_size().width >= px(1150.);
        let mut center = col().flex_1().h_full().min_w_0();
        if self.joined {
            center = center
                .when(!self.expanded, |s| s.child(self.header(cx)))
                .child(
                    col()
                        .flex_1()
                        .min_h_0()
                        .gap(px(16.))
                        .pt(px(20.))
                        .px(px(22.))
                        .child(self.stage(cx))
                        .when(!self.expanded, |s| s.child(self.tiles(small))),
                )
                .child(self.controls(cx));
        } else {
            center = self.entry(cx);
        }
        col()
            .relative()
            .size_full()
            .bg(rgb(BG))
            .text_color(rgb(WHITE))
            .font_family(crate::UI_FONT)
            .child(
                TitleBar::new().bg(rgb(0x141619)).border_0().child(
                    spaced_row(10.)
                        .pl(px(5.))
                        .child(app_icon())
                        .child(text("Dusklink  语音空间", 12., LIGHT))
                        .when(self.joined && self.room.is_none(), |r| {
                            r.child(badge("演示模式", LIGHT, BUTTON))
                        }),
                ),
            )
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .when(self.joined && !self.expanded && (wide || !self.chat), |r| {
                        r.child(self.sidebar(cx))
                    })
                    .child(center)
                    .when(self.chat && !self.expanded && self.joined, |r| {
                        r.child(self.chat_panel(cx))
                    }),
            )
            .when_some(self.popup, |s, p| s.child(self.dialog(p, cx)))
            .when_some(self.notice.as_ref(), |s, (msg, _)| {
                s.child(
                    row()
                        .absolute()
                        .bottom(px(94.))
                        .w_full()
                        .justify_center()
                        .child(
                            text(msg.clone(), 14., WHITE)
                                .bg(rgb(SELECTED))
                                .px(px(20.))
                                .py(px(11.))
                                .rounded(px(10.)),
                        ),
                )
            })
    }
}

pub(super) fn server_address(win: &mut Window, cx: &mut App) -> (Entity<InputState>, bool) {
    let (saved, remembered) = settings::load();
    let address = cx.new(|cx| {
        InputState::new(win, cx)
            .placeholder("例如 192.168.1.8:47830")
            .default_value(saved)
    });
    (address, remembered)
}

fn field(state: &Entity<InputState>, glyph: &str, busy: bool) -> Div {
    spaced_row(10.)
        .px(px(14.))
        .h(px(50.))
        .w_full()
        .rounded(px(8.))
        .border_1()
        .border_color(rgba(LINE))
        .bg(rgb(SURFACE))
        .child(icon(glyph, 17., SOFT))
        .child(fill().child(Input::new(state).appearance(false).readonly(busy)))
}
fn server_field(address: &Entity<InputState>, busy: bool, hint: &'static str) -> Div {
    let group = spaced_col(9.).child(bold("服务器地址", 14., WHITE));
    if settings::FIXED {
        group.child(
            spaced_row(10.)
                .px(px(14.))
                .h(px(50.))
                .rounded(px(11.))
                .bg(rgb(BUTTON))
                .child(icon("server", 19., ACCENT))
                .child(text(settings::PRESET, 16., WHITE)),
        )
    } else {
        group
            .child(field(address, "globe", busy))
            .child(text(hint, 13., SOFT))
    }
}

fn server_note() -> Div {
    row()
        .justify_center()
        .gap(px(7.))
        .child(icon("check", 15., SOFT))
        .child(text(
            if settings::FIXED {
                "此版本的服务器地址已固定"
            } else {
                "验证成功后，本机会记住该地址"
            },
            13.,
            SOFT,
        ))
}

impl ClassicRoom {
    fn entry(&self, cx: &mut Context<Self>) -> Div {
        let busy = self.checking.is_some() || self.connecting.is_some();
        let mut form = col().w(px(372.)).gap(px(16.));
        let heading = |label: &'static str, size| {
            row()
                .child(bold(label, size, WHITE))
                .child(fill())
                .child(close::settings_button(&self.close_settings))
        };
        let connect = |button: Stateful<Div>, create| {
            button
                .h(px(46.))
                .when(busy, |r| r.opacity(0.5))
                .on_click(redraw_after(cx, move |s, _, cx| s.connect(create, cx)))
        };
        if let Some(address) = &self.endpoint {
            form = form
                .child(heading("语音大厅", 28.))
                .child(
                    spaced_row(9.)
                        .mb(px(9.))
                        .child(icon("server", 17., MINT))
                        .child(text(address.clone(), 14., LIGHT).truncate().flex_1())
                        .when(!busy && !settings::FIXED, |r| {
                            r.child(
                                button("switch-server")
                                    .h(px(28.))
                                    .child(text("更换服务器", 13., MINT))
                                    .on_click(redraw_after(cx, |s, win, cx| {
                                        s.endpoint = None;
                                        s.error = None;
                                        clear(&s.code, win, cx);
                                        focus(&s.address, win, cx);
                                    })),
                            )
                        }),
                )
                .child(
                    spaced_col(8.)
                        .child(bold("你的昵称", 14., WHITE))
                        .child(field(&self.nickname, "user", busy)),
                )
                .child(connect(solid("create", "创建房间", "plus"), true))
                .child(
                    row()
                        .my(px(5.))
                        .justify_center()
                        .child(text("或使用邀请码", 13., SOFT)),
                )
                .child(field(&self.code, "key-round", busy))
                .child(connect(
                    button("join")
                        .bg(rgb(BUTTON))
                        .child(icon("log-in", 17., WHITE))
                        .child(bold("加入房间", 14., WHITE)),
                    false,
                ))
                .when(!busy, |f| {
                    f.child(
                        button("demo")
                            .h(px(34.))
                            .child(icon("headphones", 16., SOFT))
                            .child(text("体验演示频道", 13., SOFT))
                            .on_click(redraw_after(cx, |s, win, _| s.demo(0, win))),
                    )
                });
        } else {
            form = form
                .child(
                    row()
                        .size(px(52.))
                        .rounded(px(10.))
                        .bg(rgb(SELECTED))
                        .justify_center()
                        .child(icon("server", 26., MINT)),
                )
                .child(
                    spaced_col(8.)
                        .mb(px(19.))
                        .child(heading("连接服务器", 29.))
                        .child(text(
                            if settings::FIXED {
                                "连接指定服务器，进入语音大厅。"
                            } else {
                                "输入 Dusklink 服务端地址，进入语音大厅。"
                            },
                            15.,
                            LIGHT,
                        )),
                )
                .child(server_field(
                    &self.address,
                    busy,
                    "支持 IP 或域名，请在末尾加上端口号。",
                ))
                .child(
                    solid(
                        "verify",
                        if busy {
                            "正在验证…"
                        } else {
                            "连接服务器"
                        },
                        "arrow-right",
                    )
                    .mt(px(6.))
                    .h(px(48.))
                    .when(busy, |r| r.opacity(0.55))
                    .on_click(redraw_after(cx, |s, _, cx| s.verify(cx))),
                )
                .child(server_note());
        }
        if busy {
            form = form.child(
                button("cancel-request")
                    .h(px(32.))
                    .child(text("取消连接", 14., LIGHT))
                    .on_click(redraw_after(cx, |s, _, _| {
                        s.checking = None;
                        s.connecting = None;
                    })),
            );
        }
        if let Some(error) = self.error {
            form = form.child(text(error, 14., RED));
        }
        cover(form)
    }
}
fn cover(form: Div) -> Div {
    col()
        .size_full()
        .items_center()
        .justify_center()
        .gap(px(21.))
        .child(col().bg(rgb(PANEL)).rounded(px(12.)).p(px(32.)).child(form))
        .child(spaced_row(7.).child(icon("info", 14., SOFT)).child(text(
            "服务器连接未加密，请使用可信网络。",
            12.,
            SOFT,
        )))
}
pub mod desk;
