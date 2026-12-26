//! Search bar, filters and the grid of saved items.

use super::*;

const TAG_PROMPT: &str = "Tag the untagged items in my UI Place library.";

impl Workspace {
    pub(super) fn render_toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let hidden = !self.settings.sidebar_visible;
        let searching = !self.filter.text.is_empty();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(px(52.0))
            .px(px(12.0))
            // Room for the window buttons.
            .when(hidden, |d| d.pl(px(78.0)))
            .border_b_1()
            .border_color(t.divider)
            .when(hidden, |d| {
                d.child(icon_button("show-sidebar", Icon::PanelLeft).on_click(
                    cx.listener(|this, _, w, cx| this.toggle_sidebar(&ToggleSidebar, w, cx)),
                ))
            })
            .child(
                div()
                    .id("search")
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(32.0))
                    .px(px(10.0))
                    .rounded(px(8.0))
                    .bg(t.elevated)
                    .border_1()
                    .border_color(t.border)
                    .text_size(px(TEXT_MD))
                    .on_click(cx.listener(|this, _, w, cx| w.focus(&this.search.focus_handle(cx))))
                    .child(icon(Icon::Search, 14.0, t.text_muted))
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .child(if searching {
                        icon_button("clear-search", Icon::X)
                            .small()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.search.update(cx, |i, cx| i.clear(cx))
                            }))
                            .into_any_element()
                    } else {
                        kbd("⌘K", cx).into_any_element()
                    }),
            )
            .child(
                button("add", "Add")
                    .primary()
                    .icon(Icon::Plus)
                    .on_click(cx.listener(|this, _, w, cx| this.open_dialog(Dialog::Add, w, cx))),
            )
    }

    /// Colors, dark or light, sources and the filters in use.
    pub(super) fn render_filters(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let f = &self.filter;
        let chip = |id: SharedString, label: String, on: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.0))
                .h(px(24.0))
                .px(px(9.0))
                .rounded_full()
                .text_size(px(TEXT_SM))
                .cursor_pointer()
                .when(on, |d| d.bg(t.accent_soft).text_color(t.accent))
                .when(!on, |d| {
                    d.bg(t.elevated)
                        .text_color(t.text_secondary)
                        .hover(|s| s.bg(t.elevated_hover))
                })
                .child(label)
        };
        let mut row = div()
            .id("filters")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.0))
            .h(px(44.0))
            .px(px(PAD))
            .overflow_x_scroll();
        for m in ["dark", "light"] {
            let on = f.mode.as_deref() == Some(m);
            row = row.child(chip(m.into(), capitalized(m), on).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.filter.mode = (!on).then(|| m.to_string());
                    this.filter_changed(cx);
                },
            )));
        }
        if !self.overview.colors.is_empty() {
            row = row.child(vsep(cx));
        }
        for (c, n) in &self.overview.colors {
            let on = f.facets.iter().any(|(a, b)| *a == Facet::Color && b == c);
            let v = c.clone();
            row = row.child(
                div()
                    .id(SharedString::from(format!("color-{c}-{n}")))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(22.0))
                    .rounded_full()
                    .border_2()
                    .border_color(if on {
                        t.accent
                    } else {
                        gpui::transparent_black()
                    })
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(14.0))
                            .rounded_full()
                            .border_1()
                            .border_color(t.border_strong)
                            .bg(swatch(c)),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.toggle_facet(Facet::Color, &v, cx)),
                    ),
            );
        }
        if self.overview.sources.len() > 1 {
            row = row.child(vsep(cx));
            for (s, _) in self.overview.sources.iter().take(8) {
                let on = f.source.as_ref() == Some(s);
                let v = s.clone();
                row = row.child(chip(format!("source-{s}").into(), s.clone(), on).on_click(
                    cx.listener(move |this, _, _, cx| {
                        this.filter.source = (!on).then(|| v.clone());
                        this.filter_changed(cx);
                    }),
                ));
            }
        }
        // Tags picked from an item have no place of their own in the sidebar.
        for (_, v) in f.facets.iter().filter(|(k, _)| *k == Facet::Tag) {
            let tag = v.clone();
            row = row.child(
                chip(format!("tag-{v}").into(), format!("#{v}"), true)
                    .child(icon(Icon::X, 10.0, t.accent))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.toggle_facet(Facet::Tag, &tag, cx)),
                    ),
            );
        }
        row
    }

    pub(super) fn render_grid(
        &self,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);
        if self.items.is_empty() {
            return self.render_empty(cx);
        }
        let (places, total) = masonry::layout(
            self.items.iter().map(|i| i.thumb_ratio),
            width - PAD * 2.0,
            self.settings.card_width,
        );
        // Only build what is on screen, plus some margin so scrolling never shows a gap.
        let top = -f32::from(self.grid_scroll.offset().y) - 600.0;
        let bottom = top + height + 1200.0;
        let cards: Vec<AnyElement> = self
            .items
            .iter()
            .zip(&places)
            .filter(|(_, p)| p.bottom() >= top && p.y <= bottom)
            .map(|(item, p)| self.render_card(item, *p, cx))
            .collect();
        div()
            .flex()
            .flex_col()
            .size_full()
            .when(self.partial, |d| {
                d.child(
                    div()
                        .flex_none()
                        .px(px(PAD))
                        .pb(px(10.0))
                        .text_size(px(TEXT_SM))
                        .text_color(t.text_muted)
                        .child("Nothing matches every word. These match some of them."),
                )
            })
            .when(self.filter.untagged, |d| d.child(self.render_untagged(cx)))
            .child(
                div()
                    .image_cache(self.thumbs.clone())
                    .id("grid")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.grid_scroll)
                    .child(
                        div()
                            .relative()
                            .mx(px(PAD))
                            .h(px(total + PAD))
                            .children(cards),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_untagged(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.0))
            .mx(px(PAD))
            .mb(px(12.0))
            .p(px(10.0))
            .rounded(px(10.0))
            .bg(t.elevated)
            .text_size(px(TEXT_MD))
            .child(icon(Icon::Sparkles, 15.0, t.accent))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child("Your agent can look at these and add the title, style and tags."),
            )
            .child(
                button("copy-tag-prompt", "Copy request")
                    .small()
                    .icon(Icon::Copy)
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.write_to_clipboard(ClipboardItem::new_string(TAG_PROMPT.into()));
                        this.show_toast("Copied. Paste it in your agent", false, cx);
                    })),
            )
    }

    pub(super) fn render_card(
        &self,
        item: &Card,
        p: masonry::Place,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);
        let id = item.id;
        let fav = item.favorite;
        div()
            .id(("card", id as usize))
            .group("card")
            .absolute()
            .left(px(p.x))
            .top(px(p.y))
            .w(px(p.w))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, w, cx| this.open_item(id, w, cx)))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(p.image_h))
                    .rounded(px(10.0))
                    .overflow_hidden()
                    .bg(t.elevated)
                    .child(
                        img(item.thumb.clone())
                            .size_full()
                            .rounded(px(10.0))
                            .object_fit(ObjectFit::Cover),
                    )
                    .child(
                        // A line over the image, so white pages do not melt into a light theme.
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(t.border)
                            .group_hover("card", |s| s.border_color(t.accent)),
                    )
                    .when(item.duration_ms > 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .left(px(8.0))
                                .bottom(px(8.0))
                                .flex()
                                .items_center()
                                .gap(px(4.0))
                                .h(px(20.0))
                                .px(px(7.0))
                                .rounded_full()
                                .bg(rgb_a(0x000000, 0x99))
                                .text_size(px(TEXT_XS))
                                .text_color(gpui::white())
                                .child(icon(Icon::Play, 10.0, gpui::white()))
                                .child(clock(f64::from(item.duration_ms) / 1000.0)),
                        )
                    })
                    .child(
                        div()
                            .id(("fav", id as usize))
                            .absolute()
                            .top(px(8.0))
                            .right(px(8.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .size(px(26.0))
                            .rounded_full()
                            .bg(rgb_a(0x000000, 0x99))
                            .when(!fav, |d| d.invisible().group_hover("card", |s| s.visible()))
                            .child(icon(
                                Icon::Heart,
                                14.0,
                                if fav {
                                    rgb_a(0xff6b81, 0xff)
                                } else {
                                    gpui::white()
                                },
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.edit(cx, |l| l.set_favorite(id, !fav));
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .h(px(masonry::CAPTION))
                    .pt(px(7.0))
                    .px(px(2.0))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(TEXT_MD))
                            .font_weight(FontWeight::MEDIUM)
                            .child(if item.title.is_empty() {
                                "Untitled".to_string()
                            } else {
                                item.title.clone()
                            }),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(TEXT_XS))
                            .text_color(t.text_muted)
                            .child(
                                std::iter::once(item.source.clone())
                                    .chain(item.style.iter().cloned())
                                    .collect::<Vec<_>>()
                                    .join(" · "),
                            ),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_empty(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        let first = self.overview.all == 0;
        let (title, text) = if first {
            (
                "Save the UI you like",
                "Paste a link or an image, drop images or videos here, or tell your agent: “save this UI”.",
            )
        } else {
            ("Nothing here", "Try other words or remove a filter.")
        };
        div()
            .flex()
            .flex_col()
            .size_full()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .pb(px(60.0))
            .child(icon(
                if first { Icon::Image } else { Icon::Search },
                30.0,
                t.text_disabled,
            ))
            .child(
                div()
                    .mt(px(6.0))
                    .text_size(px(TEXT_LG))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(TEXT_MD))
                    .text_color(t.text_muted)
                    .child(text),
            )
            .child(div().mt(px(10.0)).child(if first {
                button("first-add", "Add your first one")
                    .primary()
                    .icon(Icon::Plus)
                    .on_click(cx.listener(|this, _, w, cx| this.open_dialog(Dialog::Add, w, cx)))
            } else {
                button("reset", "Show everything").on_click(cx.listener(|this, _, _, cx| {
                    this.filter = Filter::default();
                    if this.search.read(cx).text().is_empty() {
                        this.filter_changed(cx);
                    } else {
                        this.search.update(cx, |i, cx| i.clear(cx));
                    }
                }))
            }))
            .into_any_element()
    }
}

fn swatch(name: &str) -> Hsla {
    rgb_a(
        match name {
            "red" => 0xe5484d,
            "orange" => 0xf2803a,
            "yellow" => 0xf2c744,
            "green" => 0x46b36b,
            "teal" => 0x2fb5ac,
            "blue" => 0x3f82f0,
            "purple" => 0x8e5cf0,
            "pink" => 0xe85aad,
            "brown" => 0x8a5a3c,
            "black" => 0x111113,
            "white" => 0xfafafa,
            _ => 0x8c8c90,
        },
        0xff,
    )
}
