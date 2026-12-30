use super::*;

pub(super) struct Station {
    poster: Picture,
    pub(super) horizon: Picture,
}

pub(super) fn entrance() -> Animation {
    Animation::new(Duration::from_millis(460)).with_easing(ease_out_quint())
}

impl Station {
    pub(super) fn new() -> Self {
        let scene = image::load_from_memory(include_bytes!("../../../server/src/web/station.jpg"))
            .expect("embedded station artwork");
        let horizon = image::load_from_memory(include_bytes!("../../../server/src/web/ridge.jpg"))
            .expect("embedded ridge artwork");
        // Keep the summit in view when the wide banner is center-cropped.
        let horizon = horizon.crop_imm(0, 0, horizon.width(), horizon.height() * 2 / 5);
        Self {
            poster: picture(scene),
            horizon: picture(horizon),
        }
    }

    pub(super) fn banner(&self, title: String, caption: String) -> Div {
        col()
            .relative()
            .w_full()
            .h(px(108.))
            .flex_shrink_0()
            .overflow_hidden()
            .rounded(px(12.))
            .child(
                img(self.horizon.clone())
                    .absolute()
                    .size_full()
                    .rounded(px(12.))
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                col()
                    .relative()
                    .size_full()
                    .justify_center()
                    .px(px(24.))
                    .gap(px(3.))
                    .rounded(px(12.))
                    .bg(linear_gradient(
                        90.,
                        linear_color_stop(rgba(0x08090aee), 0.),
                        linear_color_stop(rgba(0x08090a26), 1.),
                    ))
                    .child(bold(title, 24., WHITE).truncate())
                    .child(text(caption, 13., LIGHT).truncate()),
            )
    }

    fn poster(&self, side: f32) -> Div {
        let hero = col()
            .size(px(side))
            .relative()
            .rounded(px(12.))
            .overflow_hidden()
            .child(
                img(self.poster.clone())
                    .absolute()
                    .size_full()
                    .rounded(px(12.)),
            );
        let pad = side * 0.075;
        let title = (side * 0.08).min(44.);
        hero.child(
            col()
                .relative()
                .size_full()
                .p(px(pad))
                .rounded(px(12.))
                .bg(linear_gradient(
                    112.,
                    linear_color_stop(rgba(0x07112c87), 0.),
                    linear_color_stop(rgba(0x07112c0a), 1.),
                ))
                .child(
                    row()
                        .gap(px(10.))
                        .child(app_icon().size(px(26.)))
                        .child(bold("Dusklink", 21., WHITE)),
                )
                .child(
                    col()
                        .mt(px(pad * 0.85))
                        .gap(px(2.))
                        .child(bold("好久不见，", title, WHITE).line_height(px(title * 1.18)))
                        .child(bold("进来聊聊。", title, WHITE).line_height(px(title * 1.18)))
                        .child(text("从一条消息，到一场深夜长谈。", 14., WHITE).mt(px(9.)))
                        .with_animation("poster-title", entrance(), |title, t| {
                            title.relative().top(px((1. - t) * 14.)).opacity(t)
                        }),
                )
                .child(fill())
                .child(
                    row()
                        .gap(px(10.))
                        .child(bars(MINT))
                        .child(bold("海岸电台", 13., WHITE)),
                ),
        )
    }

    pub(super) fn cover(&self, form: Div, size: Size<Pixels>, page: Page) -> Div {
        let side = (f32::from(size.width) - 496.)
            .min(f32::from(size.height) - 100.)
            .clamp(440., 580.);
        col()
            .size_full()
            .items_center()
            .justify_center()
            .bg(rgb(BG))
            .child(
                row()
                    .rounded(px(18.))
                    .border_1()
                    .border_color(rgba(LINE))
                    .p(px(8.))
                    .bg(rgb(PANEL))
                    .child(self.poster(side))
                    .child(
                        div()
                            .id("signin-scroll")
                            .w(px(440.))
                            .max_h(px(side))
                            .overflow_y_scroll()
                            .px(px(34.))
                            .child(form.with_animation(
                                ("auth-page", page as usize),
                                entrance(),
                                |form, t| form.relative().top(px((1. - t) * 9.)).opacity(t),
                            )),
                    ),
            )
    }
}

impl Desk {
    pub(super) fn overview(&self, actions: Div, cx: &mut Context<Self>) -> Div {
        let now = jiff::Zoned::now();
        let hello = match now.hour() {
            5..=10 => "早上好",
            11..=13 => "中午好",
            14..=17 => "下午好",
            _ => "晚上好",
        };
        let name = st(&self.user, "name");
        let summary = col()
            .relative()
            .h(px(234.))
            .mx(px(28.))
            .mt(px(22.))
            .flex_shrink_0()
            .child(
                img(self.station.horizon.clone())
                    .absolute()
                    .size_full()
                    .rounded(px(12.))
                    .object_fit(ObjectFit::Cover),
            )
            .child(
                col()
                    .relative()
                    .size_full()
                    .px(px(28.))
                    .py(px(22.))
                    .rounded(px(12.))
                    .bg(linear_gradient(
                        99.,
                        linear_color_stop(rgba(0x08090af5), 0.),
                        linear_color_stop(rgba(0x08090a35), 1.),
                    ))
                    .child(
                        row()
                            .gap(px(9.))
                            .child(icon("audio-lines", 17., WHITE))
                            .child(text(
                                now.strftime("%Y 年 %m 月 %d 日").to_string(),
                                13.,
                                WHITE,
                            )),
                    )
                    .child(
                        bold(format!("{hello}，{name}"), 30., WHITE)
                            .mt(px(4.))
                            .truncate()
                            .with_animation("greeting", entrance(), |title, t| {
                                title.relative().top(px(10. * (1. - t))).opacity(t)
                            }),
                    )
                    .child(fill())
                    .child(actions),
            );
        let friends = &self.data.friends;
        let unread_count: Id = self.data.servers.iter().chain(friends).map(unread).sum();
        let stats = [
            ("社区", "users", self.data.servers.len() as Id),
            (
                "好友",
                "user",
                friends.iter().filter(|f| f["status"] == "friend").count() as Id,
            ),
            (
                "好友申请",
                "user-plus",
                friends.iter().filter(|f| f["status"] == "incoming").count() as Id,
            ),
            ("未读消息", "inbox", unread_count),
        ];
        let mut strip = row()
            .mx(px(28.))
            .py(px(16.))
            .gap(px(8.))
            .border_b_1()
            .border_color(rgba(LINE))
            .flex_shrink_0();
        for (i, (label, glyph, count)) in stats.into_iter().enumerate() {
            let stat = row()
                .w_full()
                .h(px(36.))
                .px(px(10.))
                .gap(px(8.))
                .child(icon(glyph, 16., SOFT))
                .child(text(label, 13., SOFT))
                .child(bold(count.to_string(), 15., WHITE).truncate());
            strip = if i == 3 && self.inbox.enabled {
                strip.child(
                    quiet_button("overview-unread")
                        .flex_1()
                        .justify_start()
                        .child(stat.child(icon("arrow-up-right", 15., SOFT)))
                        .on_click(cx.listener(|s, _, w, cx| s.open_inbox(Some(1), w, cx))),
                )
            } else {
                strip.child(fill().child(stat))
            };
        }
        col().flex_shrink_0().child(summary).child(strip)
    }
}
