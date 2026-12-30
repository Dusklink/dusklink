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
fn fill() -> Div {
    div().flex_1().min_w_0()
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
fn bars(color: u32) -> Div {
    row().gap(px(2.)).children(
        [7., 15., 21., 12., 6.].map(|h| div().bg(rgb(color)).w(px(3.)).h(px(h)).rounded_full()),
    )
}
impl ClassicRoom {
    fn avatar(&self, i: usize, d: f32) -> impl IntoElement + use<> {
        img(self.avatars[i % self.avatars.len()].clone())
            .size(px(d))
            .rounded_full()
            .flex_shrink_0()
    }
    fn talking(&self, i: usize) -> bool {
        self.members
            .get(&i)
            .is_some_and(|m| m.mic && (m.last_spoke.is_some() || self.room.is_none() && i == 0))
    }
    fn status_icon(&self, i: usize) -> AnyElement {
        if self.talking(i) {
            return icon("audio-lines", 18., MINT).into_any_element();
        }
        let on = self.members.get(&i).is_some_and(|m| m.mic);
        icon(
            if on { "mic" } else { "mic-off" },
            15.,
            if on { LIGHT } else { SOFT },
        )
        .into_any_element()
    }
    fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let mut list = col().px(px(13.)).gap(px(6.)).pt(px(20.));
        if self.room.is_none() {
            list = list.child(
                row()
                    .px(px(10.))
                    .mb(px(10.))
                    .child(bold("语音频道", 13., SOFT)),
            );
        } else {
            list = list.child(bold("当前房间", 13., SOFT).ml(px(9.)).mb(px(10.)));
        }
        for (i, name) in CHANNELS.iter().enumerate() {
            if self.room.is_some() && i > 0 {
                break;
            }
            let selected = self.joined && (self.room.is_some() || self.channel == i);
            let fg = if selected { MINT } else { LIGHT };
            let label = if self.room.is_some() {
                "语音房间"
            } else {
                *name
            };
            list = list.child(
                button(("channel", i))
                    .w_full()
                    .h(px(42.))
                    .px(px(12.))
                    .justify_start()
                    .gap(px(11.))
                    .when(selected, |s| s.bg(rgb(SELECTED)))
                    .child(icon(
                        if self.room.is_some() {
                            "radio"
                        } else {
                            ["clapperboard", "gamepad-2", "music", "coffee"][i]
                        },
                        18.,
                        fg,
                    ))
                    .child(bold(label, 14., fg))
                    .child(fill())
                    .when(selected, |s| s.child(icon("volume-2", 16., MINT)))
                    .on_click(cx.listener(move |s, _, win, cx| {
                        if s.room.is_none() && !selected {
                            s.clear_frame(win);
                            s.demo(i);
                            s.input.update(cx, |v, cx| v.set_value("", win, cx));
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
                for &j in self.members.keys() {
                    people = people.child(
                        row()
                            .gap(px(9.))
                            .child(self.avatar(j, 25.))
                            .child(
                                text(
                                    self.name(j),
                                    13.,
                                    if self.talking(j) { MINT } else { LIGHT },
                                )
                                .truncate()
                                .flex_1(),
                            )
                            .when(j == self.me, |r| r.child(text("我", 11., SOFT)))
                            .when(self.source_id() == Some(j), |r| {
                                r.child(icon("monitor-up", 15., MINT))
                            })
                            .child(self.status_icon(j)),
                    );
                }
                list = list.child(people);
            }
        }
        let me = if self.joined { self.me } else { 2 };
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
            .child(
                list.id("room-members")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll(),
            )
            .child(
                col()
                    .gap(px(10.))
                    .px(px(17.))
                    .pb(px(20.))
                    .when(self.room.is_none(), |s| {
                        s.child(
                            button("lobby")
                                .h(px(42.))
                                .bg(rgb(BUTTON))
                                .child(icon("radio", 18., MINT))
                                .child(bold("返回房间大厅", 13., WHITE))
                                .on_click(cx.listener(|s, _, win, cx| {
                                    s.clear_frame(win);
                                    s.reset();
                                    cx.notify();
                                })),
                        )
                    })
                    .when(self.room.is_some(), |s| {
                        s.child(row().gap(px(8.)).child(icon("signal", 18., MINT)).child(
                            text(self.endpoint.clone().unwrap_or_default(), 13., MINT).truncate(),
                        ))
                    }),
            )
            .child(
                row()
                    .h(px(80.))
                    .gap(px(11.))
                    .px(px(19.))
                    .child(self.avatar(me, 38.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(bold(self.name(me), 14., WHITE).truncate())
                            .child(
                                row()
                                    .gap(px(6.))
                                    .child(
                                        div().rounded_full().size(px(7.)).bg(rgb(if self.joined {
                                            MINT
                                        } else {
                                            SOFT
                                        })),
                                    )
                                    .child(text(
                                        if self.joined { "在线" } else { "已离开" },
                                        12.,
                                        SOFT,
                                    )),
                            ),
                    )
                    .when(self.joined, |r| {
                        r.child(
                            button("profile-mic")
                                .size(px(31.))
                                .child(icon(
                                    if self.audio.mic_enabled() {
                                        "mic"
                                    } else {
                                        "mic-off"
                                    },
                                    18.,
                                    LIGHT,
                                ))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.mic_action();
                                    cx.notify();
                                })),
                        )
                    }),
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
        let n = self.members.len();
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
            .child(bold(
                if self.room.is_some() {
                    "语音房间"
                } else {
                    CHANNELS[self.channel]
                },
                18.,
                WHITE,
            ))
            .child(icon("users", 16., SOFT).ml(px(10.)))
            .child(text(format!("{n}"), 14., LIGHT))
            .child(text(elapsed, 13., SOFT).ml(px(5.)))
            .child(fill())
            .child(
                button("invite")
                    .h(px(34.))
                    .px(px(13.))
                    .bg(rgb(BUTTON))
                    .child(icon(
                        if self.room.is_some() {
                            "user-round-plus"
                        } else {
                            "arrow-left"
                        },
                        16.,
                        WHITE,
                    ))
                    .child(bold(
                        if self.room.is_some() {
                            "邀请"
                        } else {
                            "返回大厅"
                        },
                        13.,
                        WHITE,
                    ))
                    .on_click(cx.listener(|s, _, win, cx| {
                        if s.room.is_some() {
                            s.popup = Some(Popup::Invite);
                        } else {
                            s.clear_frame(win);
                            s.reset();
                        }
                        cx.notify();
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
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.chat = true;
                            s.unread = 0;
                            cx.notify();
                        })),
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
        let frame = self.frame.as_ref().map(|f| f.1.clone());
        let label = if self.capture.is_some() && self.room.is_none() {
            "本机预览".into()
        } else {
            format!("{} 的屏幕", self.name(source))
        };
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .rounded(px(10.))
            .overflow_hidden()
            .bg(rgb(BG))
            .when_some(frame, |s, f| {
                s.child(
                    img(f)
                        .absolute()
                        .inset_0()
                        .size_full()
                        .rounded(px(10.))
                        .object_fit(ObjectFit::Contain),
                )
            })
            .child(
                row()
                    .absolute()
                    .left(px(16.))
                    .top(px(16.))
                    .bg(rgba(0x101117d9))
                    .rounded(px(8.))
                    .gap(px(8.))
                    .px(px(12.))
                    .h(px(33.))
                    .child(div().size(px(7.)).bg(rgb(0xff616c)).rounded_full())
                    .child(bold(label, 13., WHITE)),
            )
            .child(
                button("expand")
                    .absolute()
                    .right(px(15.))
                    .bottom(px(15.))
                    .size(px(36.))
                    .bg(rgba(0x0b0d13c9))
                    .child(icon(
                        if self.expanded {
                            "minimize"
                        } else {
                            "maximize"
                        },
                        19.,
                        WHITE,
                    ))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.expanded = !s.expanded;
                        cx.notify();
                    })),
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
            let active = self.talking(i);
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
                        row()
                            .gap(px(7.))
                            .max_w_full()
                            .px(px(7.))
                            .child(bold(name, 13., if active { MINT } else { WHITE }).truncate())
                            .child(self.status_icon(i)),
                    )
                    .when(self.source_id() == Some(i), |s| {
                        s.child(div().absolute().top(px(9.)).left(px(10.)).child(icon(
                            "monitor-up",
                            16.,
                            MINT,
                        )))
                    }),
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
        for (id, label, glyph) in [
            (
                "mic",
                if muted { "取消静音" } else { "静音" },
                if muted { "mic-off" } else { "mic" },
            ),
            (
                "sound",
                if self.deaf {
                    "恢复声音"
                } else {
                    "关闭房间声音"
                },
                if self.deaf {
                    "headphone-off"
                } else {
                    "headphones"
                },
            ),
            (
                "share",
                if sharing {
                    "停止共享"
                } else {
                    "共享屏幕"
                },
                if sharing {
                    "screen-share-off"
                } else {
                    "screen-share"
                },
            ),
            ("emoji", "表情", "face-slightly-smiling"),
            ("exit", "离开", "phone-off"),
        ] {
            let (bg, fg) = match id {
                "share" if !sharing => (PRIMARY, ON_PRIMARY),
                "share" | "exit" => (STOP, WHITE),
                "mic" if muted => (DANGER, RED),
                "sound" if self.deaf => (DANGER, RED),
                _ => (BUTTON, WHITE),
            };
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
                    .tooltip(move |win, cx| component::tooltip::Tooltip::new(label).build(win, cx))
                    .on_click(cx.listener(move |s, _, win, cx| {
                        match id {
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
                        }
                        cx.notify();
                    })),
            );
        }
        controls.child(close::settings_button(&self.close_settings))
    }
    fn chat_panel(&self, cx: &mut Context<Self>) -> Div {
        let mut log = col()
            .id("history")
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex_1()
            .min_h_0()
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
                        col()
                            .flex_1()
                            .min_w_0()
                            .gap(px(5.))
                            .child(
                                row()
                                    .gap(px(9.))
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
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.chat = false;
                                cx.notify();
                            })),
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
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.popup = Some(Popup::Emoji);
                                    cx.notify();
                                })),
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
        if self.component.progress.is_some() || ffmpeg::ready() {
            return;
        }
        let client = crate::client::Client {
            addr: self.endpoint.clone().unwrap_or_default(),
            ..Default::default()
        };
        let progress = Arc::default();
        self.component.progress = Some(Arc::clone(&progress));
        self.component.error = None;
        let task = cx
            .background_executor()
            .spawn(async move { ffmpeg::install(&client, &progress) });
        cx.spawn(async move |weak, cx| {
            let result = task.await;
            let _ = weak.update(cx, |s, cx| {
                s.component.progress = None;
                s.component.error = result.err();
                if ffmpeg::ready() && s.popup == Some(Popup::Share) {
                    if s.screen_source.is_some() {
                        s.popup = None;
                    } else {
                        s.picker.refresh();
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    fn dialog(&self, p: Popup, cx: &mut Context<Self>) -> Div {
        let (title, description, action) = match p {
            Popup::Invite => (
                "邀请朋友",
                "朋友连接到同一台服务器后，在大厅粘贴邀请码即可加入。仅与信任的人分享邀请码。",
                "复制邀请码",
            ),
            Popup::Share if !ffmpeg::ready() => (
                "屏幕共享设置",
                "从当前 Dusklink 服务器下载 FFmpeg 插件，安装后即可观看或发起共享。",
                "下载组件",
            ),
            Popup::Share => {
                if self.room.is_some() {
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
                }
            }
            Popup::Mic => {
                if self.room.is_some() {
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
                }
            }
            Popup::Emoji => ("发送表情", "", ""),
            Popup::Leave => (
                "离开房间",
                "将停止语音和共享，清空当前聊天记录。最后一人离开后房间会关闭。",
                "确认离开",
            ),
        };
        let mut card = col()
            .w(px(426.))
            .p(px(24.))
            .rounded(px(12.))
            .bg(rgb(PANEL))
            .gap(px(17.))
            .child(
                row().child(bold(title, 19., WHITE)).child(fill()).child(
                    button("cancel")
                        .size(px(30.))
                        .child(icon("x", 19., LIGHT))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.popup = None;
                            s.connecting = None;
                            cx.notify();
                        })),
                ),
            )
            .when(!description.is_empty(), |r| {
                r.child(text(description, 14., LIGHT))
            });
        match p {
            Popup::Share if !ffmpeg::ready() => {
                card = card
                    .when_some(self.component.error.clone(), |c, e| {
                        c.child(text(e, 13., RED))
                    })
                    .child(
                        solid("classic-ffmpeg", self.component.label(), "download").on_click(
                            cx.listener(|s, _, _, cx| {
                                s.download_component(cx);
                            }),
                        ),
                    );
            }
            Popup::Emoji => {
                let mut emojis = row().justify_between();
                for (i, glyph) in ["👍", "❤️", "😂", "🎉", "🔥", "👏", "🥰", "👋"]
                    .into_iter()
                    .enumerate()
                {
                    emojis = emojis.child(
                        button(("reaction", i))
                            .size(px(42.))
                            .child(text(glyph, 24., WHITE))
                            .on_click(cx.listener(move |s, _, _, cx| {
                                s.post(glyph.to_owned());
                                s.popup = None;
                                s.chat = true;
                                s.unread = 0;
                                cx.notify();
                            })),
                    );
                }
                card = card.child(emojis);
            }
            _ => {
                if p == Popup::Share {
                    card = card.child(self.picker.view(|s| &mut s.picker, cx));
                    if self.picker.selected.is_none() {
                        card = card.child(
                            solid("pending-share", action, "screen-share")
                                .opacity(0.45)
                                .cursor_default(),
                        );
                    }
                }
                if p == Popup::Invite
                    && let Some(r) = &self.room
                {
                    card = card.child(
                        col()
                            .gap(px(8.))
                            .child(
                                text(self.endpoint.clone().unwrap_or_default(), 13., LIGHT)
                                    .truncate(),
                            )
                            .child(
                                text(r.invite.clone(), 13., MINT)
                                    .bg(rgb(BG))
                                    .p(px(10.))
                                    .rounded(px(8.)),
                            ),
                    );
                }
                if p != Popup::Share || self.picker.selected.is_some() {
                    card = card.child(
                        solid(
                            "confirm",
                            action,
                            match p {
                                Popup::Invite => "copy",
                                Popup::Share => "screen-share",
                                Popup::Mic => "mic",
                                _ => "phone-off",
                            },
                        )
                        .on_click(cx.listener(move |s, _, win, cx| {
                            s.popup = None;
                            match p {
                                Popup::Invite => {
                                    if let Some(r) = &s.room {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            r.invite.clone(),
                                        ));
                                        s.note("邀请码已复制");
                                    }
                                }
                                Popup::Mic => s.toggle_mic(),
                                Popup::Share => {
                                    if !ffmpeg::ready() {
                                        s.popup = Some(Popup::Share);
                                        cx.notify();
                                        return;
                                    }
                                    if s.screen_source.is_some() && s.room.is_some() {
                                        s.note("已有成员在共享屏幕，请等对方结束共享");
                                    } else {
                                        s.clear_frame(win);
                                        if let Some(source) = s.picker.selected {
                                            match dusklink_screen::Capture::share(
                                                source, 720, 30, 1,
                                            ) {
                                                Ok(capture) => s.capture = Some(capture),
                                                Err(e) => s.note(e),
                                            }
                                        }
                                    }
                                }
                                Popup::Leave => {
                                    s.clear_frame(win);
                                    s.reset();
                                    s.input.update(cx, |v, cx| v.set_value("", win, cx));
                                }
                                _ => (),
                            }
                            cx.notify();
                        })),
                    );
                }
            }
        }
        col()
            .absolute()
            .inset_0()
            .bg(rgba(0x0000009e))
            .items_center()
            .justify_center()
            .occlude()
            .child(card)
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
                    row()
                        .gap(px(10.))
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

fn field(state: &Entity<InputState>, glyph: &str, busy: bool) -> Div {
    row()
        .gap(px(10.))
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
    let group = col().gap(px(9.)).child(bold("服务器地址", 14., WHITE));
    if settings::FIXED {
        group.child(
            row()
                .gap(px(10.))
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
        if let Some(address) = &self.endpoint {
            form = form
                .child(
                    row()
                        .child(bold("语音大厅", 28., WHITE))
                        .child(fill())
                        .child(close::settings_button(&self.close_settings)),
                )
                .child(
                    row()
                        .gap(px(9.))
                        .mb(px(9.))
                        .child(icon("server", 17., MINT))
                        .child(text(address.clone(), 14., LIGHT).truncate().flex_1())
                        .when(!busy && !settings::FIXED, |r| {
                            r.child(
                                button("switch-server")
                                    .h(px(28.))
                                    .child(text("更换服务器", 13., MINT))
                                    .on_click(cx.listener(|s, _, win, cx| {
                                        s.endpoint = None;
                                        s.error = None;
                                        s.code.update(cx, |v, cx| v.set_value("", win, cx));
                                        s.address.update(cx, |v, cx| v.focus(win, cx));
                                        cx.notify();
                                    })),
                            )
                        }),
                )
                .child(
                    col()
                        .gap(px(8.))
                        .child(bold("你的昵称", 14., WHITE))
                        .child(field(&self.nickname, "user", busy)),
                )
                .child(
                    solid("create", "创建房间", "plus")
                        .h(px(46.))
                        .when(busy, |r| r.opacity(0.5))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.connect(true, cx);
                            cx.notify();
                        })),
                )
                .child(
                    row()
                        .my(px(5.))
                        .justify_center()
                        .child(text("或使用邀请码", 13., SOFT)),
                )
                .child(field(&self.code, "key-round", busy))
                .child(
                    button("join")
                        .h(px(46.))
                        .bg(rgb(BUTTON))
                        .child(icon("log-in", 17., WHITE))
                        .child(bold("加入房间", 14., WHITE))
                        .when(busy, |r| r.opacity(0.5))
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.connect(false, cx);
                            cx.notify();
                        })),
                )
                .when(!busy, |f| {
                    f.child(
                        button("demo")
                            .h(px(34.))
                            .child(icon("headphones", 16., SOFT))
                            .child(text("体验演示频道", 13., SOFT))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.demo(0);
                                cx.notify();
                            })),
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
                    col()
                        .gap(px(8.))
                        .mb(px(19.))
                        .child(
                            row()
                                .child(bold("连接服务器", 29., WHITE))
                                .child(fill())
                                .child(close::settings_button(&self.close_settings)),
                        )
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
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.verify(cx);
                        cx.notify();
                    })),
                )
                .child(server_note());
        }
        if busy {
            form = form.child(
                button("cancel-request")
                    .h(px(32.))
                    .child(text("取消连接", 14., LIGHT))
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.checking = None;
                        s.connecting = None;
                        cx.notify();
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
        .child(row().gap(px(7.)).child(icon("info", 14., SOFT)).child(text(
            "服务器连接未加密，请使用可信网络。",
            12.,
            SOFT,
        )))
}
pub mod desk;
