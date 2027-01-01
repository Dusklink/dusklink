use super::*;
use dusklink_screen::{Source, Target};

pub(super) fn download<T: 'static>(
    client: crate::client::Client,
    view: &mut T,
    component: fn(&mut T) -> &mut ffmpeg::Download,
    finish: impl FnOnce(&mut T, Result<(), String>) + 'static,
    cx: &mut Context<T>,
) {
    let state = component(view);
    if state.progress.is_some() || ffmpeg::ready() {
        return;
    }
    let progress = Arc::default();
    state.progress = Some(Arc::clone(&progress));
    state.error = None;
    background(
        cx,
        move || ffmpeg::install(&client, &progress),
        move |s, result, cx| {
            component(s).progress = None;
            finish(s, result);
            cx.notify();
        },
    );
    cx.notify();
}

pub(super) fn indicator() -> Div {
    div()
        .absolute()
        .top(px(9.))
        .left(px(10.))
        .child(icon("monitor-up", 16., MINT))
}

pub(super) fn screen(
    frame: Option<Picture>,
    expanded: bool,
    caption: String,
    stats: Option<String>,
    on_expand: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    let community = stats.is_some();
    let info = spaced_row(8.).absolute();
    let (info, dot, inset, size, color) = if community {
        let info = info
            .left(px(13.))
            .top(px(13.))
            .rounded(px(9.))
            .bg(rgba(0x101112da))
            .p(px(9.));
        (info, RED, 12., 38., 0x101112db)
    } else {
        let info = info
            .left(px(16.))
            .top(px(16.))
            .rounded(px(8.))
            .bg(rgba(0x101117d9))
            .px(px(12.))
            .h(px(33.));
        (info, 0xff616c, 15., 36., 0x0b0d13c9)
    };
    let info = info
        .child(div().size(px(7.)).rounded_full().bg(rgb(dot)))
        .child(bold(caption, 13., WHITE))
        .when_some(stats, |r, label| r.child(text(label, 11., LIGHT)));
    let glyph = if expanded { "minimize" } else { "maximize" };
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .w_full()
        .bg(rgb(BG))
        .rounded(px(10.))
        .overflow_hidden()
        .when(community && frame.is_none(), |s| {
            s.child(
                row()
                    .absolute()
                    .inset_0()
                    .justify_center()
                    .child(text("等待首帧…", 14., SOFT)),
            )
        })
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
        .child(info)
        .child(
            button("expand")
                .absolute()
                .right(px(inset))
                .bottom(px(inset))
                .size(px(size))
                .bg(rgba(color))
                .child(icon(glyph, 19., WHITE))
                .on_click(on_expand),
        )
}

/// Clicking here only installs the viewer. It never opens the source picker.
pub(super) fn viewer_prompt<T: 'static>(
    caption: String,
    component: &ffmpeg::Download,
    download: fn(&mut T, &mut Context<T>),
    cx: &mut Context<T>,
) -> Div {
    let prompt = col()
        .flex_1()
        .min_h_0()
        .w_full()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .bg(rgb(BG))
        .rounded(px(10.))
        .child(bold(caption, 17., WHITE).truncate().max_w_full());
    if ffmpeg::ready() {
        return prompt.child(text("请让共享者更新客户端后重新共享。", 14., LIGHT));
    }
    prompt
        .child(text(
            "从当前服务器下载 FFmpeg 插件即可观看，语音通话可继续。",
            14.,
            LIGHT,
        ))
        .child(
            solid("watch-download", component.label(), "download")
                .when(component.progress.is_some(), |b| b.opacity(0.7))
                .on_click(cx.listener(move |s, _, _, cx| download(s, cx))),
        )
        .when_some(component.error.clone(), |c, e| c.child(text(e, 13., RED)))
}

#[derive(Default)]
pub(crate) struct Picker {
    pending: Option<mpsc::Receiver<Result<Vec<Target>, String>>>,
    targets: Vec<Target>,
    pub selected: Option<Source>,
    displays: bool,
    error: Option<String>,
}

impl Picker {
    pub fn refresh(&mut self) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        self.targets.clear();
        self.selected = None;
        self.error = None;
        std::thread::spawn(move || {
            let _ = tx.send(dusklink_screen::targets());
        });
    }

    pub fn tick(&mut self, open: bool) -> bool {
        if !open {
            *self = Self::default();
            return false;
        }
        let Some(rx) = &self.pending else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(list)) => self.targets = list,
            Ok(Err(e)) => self.error = Some(e),
            Err(mpsc::TryRecvError::Empty) => return false,
            Err(_) => self.error = Some("读取共享来源失败，请刷新".into()),
        }
        self.pending = None;
        true
    }

    pub fn view<T: 'static>(&self, get: fn(&mut T) -> &mut Self, cx: &mut Context<T>) -> Div {
        let mut tabs = spaced_row(8.);
        for (display, name) in [(false, "单个窗口"), (true, "整个屏幕")] {
            let active = self.displays == display;
            tabs = tabs.child(
                button(("share-type", display as usize))
                    .h(px(32.))
                    .px(px(12.))
                    .bg(rgb(if active { SELECTED } else { BUTTON }))
                    .child(bold(name, 13., if active { ACCENT } else { LIGHT }))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let picker = get(s);
                        if picker.displays != display {
                            picker.displays = display;
                            picker.selected = None;
                            cx.notify();
                        }
                    })),
            );
        }
        tabs = tabs.child(fill()).child(
            quiet_button("refresh-sources")
                .h(px(32.))
                .px(px(8.))
                .child(text("刷新列表", 13., ACCENT))
                .on_click(cx.listener(move |s, _, _, cx| {
                    if get(s).pending.is_none() {
                        get(s).refresh();
                        cx.notify();
                    }
                })),
        );
        let mut list = col()
            .id(("source-list", self.displays as usize))
            .h(px(112.))
            .bg(rgb(BG))
            .rounded(px(10.))
            .p(px(4.))
            .overflow_y_scroll();
        let mut empty = true;
        for (i, item) in self.targets.iter().enumerate() {
            let source = item.source;
            if matches!(source, Source::Display(_)) != self.displays {
                continue;
            }
            empty = false;
            let chosen = self.selected == Some(source);
            list = list.child(
                quiet_button(("source", i))
                    .h(px(34.))
                    .px(px(10.))
                    .justify_start()
                    .when(chosen, |b| b.bg(rgb(SELECTED)))
                    .child(icon(
                        if chosen { "check" } else { "screen-share" },
                        15.,
                        if chosen { MINT } else { SOFT },
                    ))
                    .child(
                        text(item.label.clone(), 13., if chosen { MINT } else { WHITE })
                            .flex_1()
                            .min_w_0()
                            .truncate(),
                    )
                    .on_click(redraw_after(cx, move |s, _, _| {
                        get(s).selected = Some(source)
                    })),
            );
        }
        if empty {
            let message = self.error.as_deref().unwrap_or(if self.pending.is_some() {
                "正在读取可共享的内容…"
            } else if self.displays {
                "未找到显示器，请刷新列表"
            } else {
                "未找到可共享窗口，请打开或还原窗口后刷新"
            });
            list = list.child(text(message.to_owned(), 13., SOFT).p(px(10.)));
        }
        let hint = if self.displays {
            "此屏幕上的所有窗口和通知都将可见。"
        } else if cfg!(windows) {
            "仅共享选中的窗口。关闭或最小化该窗口会停止共享。"
        } else {
            "仅共享选中的窗口。请允许 Dusklink 录制屏幕。"
        };
        spaced_col(7.).child(tabs).child(list).child(text(
            hint,
            13.,
            if self.displays { RED } else { SOFT },
        ))
    }
}
