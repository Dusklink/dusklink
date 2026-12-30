use super::*;
use dusklink_screen::{Source, Target};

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
        let mut tabs = row().gap(px(8.));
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
                    .on_click(cx.listener(move |s, _, _, cx| {
                        get(s).selected = Some(source);
                        cx.notify();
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
        col().gap(px(7.)).child(tabs).child(list).child(text(
            hint,
            13.,
            if self.displays { RED } else { SOFT },
        ))
    }
}
