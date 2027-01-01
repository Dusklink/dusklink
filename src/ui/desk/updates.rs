use super::*;
use crate::update::{self, Release};

pub(super) struct Updates {
    generation: u64,
    auto: bool,
    busy: bool,
    last: Option<Instant>,
    release: Option<Release>,
    ready: bool,
    status: String,
}
impl Updates {
    pub(super) fn reset_source(&mut self) {
        *self = Self::for_source(self.generation + 1, self.auto);
    }
    pub(super) fn new() -> Self {
        update::cleanup();
        Self::for_source(0, settings::automatic_updates(update::installed()))
    }
    fn for_source(generation: u64, auto: bool) -> Self {
        Self {
            generation,
            auto,
            busy: false,
            last: None,
            release: None,
            ready: false,
            status: "从当前 Dusklink 服务器获取正式版".into(),
        }
    }
}
impl Desk {
    pub(super) fn poll_update(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Home
            && self.updates.auto
            && !self.updates.busy
            && !self.updates.ready
            && self
                .updates
                .last
                .is_none_or(|t| t.elapsed() >= Duration::from_secs(86400))
        {
            self.check_update(cx);
        }
    }
    fn run_update<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&Client) -> Result<T, String> + Send + 'static,
        success: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
    ) {
        self.updates.busy = true;
        let client = self.client.clone();
        let generation = self.updates.generation;
        background(
            cx,
            move || work(&client),
            move |s, result, cx| {
                if s.updates.generation != generation {
                    return;
                }
                s.updates.busy = false;
                match result {
                    Ok(v) => success(s, v, cx),
                    Err(e) => {
                        s.updates.ready = false;
                        s.updates.release = None;
                        s.updates.status = e;
                    }
                }
                cx.notify();
            },
        );
        cx.notify();
    }
    fn check_update(&mut self, cx: &mut Context<Self>) {
        if self.updates.busy {
            return;
        }
        self.updates.last = Some(Instant::now());
        self.updates.ready = false;
        self.updates.release = None;
        self.updates.status = "正在从服务器检查更新…".into();
        self.run_update(cx, update::check, |s, release, cx| {
            if let Some(r) = release {
                s.updates.status = format!("发现新版本 {}", r.version);
                s.updates.release = Some(r);
                if s.updates.auto {
                    s.download_update(cx);
                }
            } else {
                s.updates.status = "没有可用的新版本".into();
            }
        });
    }
    fn download_update(&mut self, cx: &mut Context<Self>) {
        let Some(r) = self.updates.release.clone() else {
            return;
        };
        self.updates.status = format!("正在从服务器下载并校验 {}…", r.version);
        self.run_update(
            cx,
            move |client| update::download(client, &r),
            |s, (), _| {
                s.updates.ready = true;
                s.updates.status = if cfg!(target_os = "macos") {
                    "校验通过，打开磁盘映像后将 Dusklink 拖到原位置替换"
                } else {
                    "校验通过，退出后安装"
                }
                .into();
                s.notify("新版已就绪，打开设置即可安装");
            },
        );
    }
    fn update_action(&mut self, cx: &mut Context<Self>) {
        if self.updates.busy {
            return;
        }
        let Some(r) = self.updates.release.clone() else {
            return self.check_update(cx);
        };
        if !self.updates.ready {
            return self.download_update(cx);
        }
        if self.call.is_some() || self.busy {
            self.updates.status = "请结束通话并等待操作完成".into();
        } else {
            // Re-check the file immediately before launch. No network access.
            match update::launch(&r) {
                Ok(()) => cx.quit(),
                Err(e) => {
                    self.updates.status = e;
                    self.updates.ready = false;
                }
            }
        }
        cx.notify();
    }
    pub(super) fn update_panel(&self, cx: &mut Context<Self>) -> Div {
        let state = &self.updates;
        let label = if state.busy {
            "请稍候".to_string()
        } else if state.ready {
            let version = &state.release.as_ref().unwrap().version;
            if cfg!(target_os = "macos") {
                format!("退出并打开 {version} 安装包")
            } else {
                format!("退出并安装 {version}")
            }
        } else if state.release.is_some() {
            "下载更新".into()
        } else {
            "检查更新".into()
        };
        spaced_col(6.)
            .child(
                spaced_row(8.)
                    .child(toggle_chip("auto-update", "自动下载", state.auto).on_click(
                        redraw_after(cx, |s, _, cx| {
                            let on = !s.updates.auto;
                            if settings::save_updates(on).is_ok() {
                                s.updates.auto = on;
                                if on && !s.updates.busy && !s.updates.ready {
                                    s.check_update(cx);
                                }
                            } else {
                                s.updates.status = "保存更新偏好失败".into();
                            }
                        }),
                    ))
                    .child(fill())
                    .child(
                        chip("get-update", "refresh-cw", &label)
                            .on_click(cx.listener(|s, _, _, cx| s.update_action(cx))),
                    ),
            )
            .child(text(
                format!("v{}   ·   {}", env!("CARGO_PKG_VERSION"), state.status),
                12.,
                SOFT,
            ))
    }
}
