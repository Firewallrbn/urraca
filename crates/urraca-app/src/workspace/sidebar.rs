//! Sidebar: everything, favorites, collections and what there is of each type.

use super::*;

impl Workspace {
    pub(super) fn nav_row(
        &self,
        id: impl Into<gpui::ElementId>,
        lead: AnyElement,
        label: String,
        count: usize,
        on: bool,
        cx: &App,
    ) -> gpui::Stateful<gpui::Div> {
        let t = *Theme::get(cx);
        div()
            .id(id)
            .group("nav")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.0))
            .h(t.row_h())
            .px(px(8.0))
            .rounded(px(7.0))
            .text_size(px(TEXT_MD))
            .text_color(if on { t.text } else { t.text_secondary })
            .when(on, |d| d.bg(t.selected))
            .when(!on, |d| d.hover(|s| s.bg(t.hover)))
            .cursor_pointer()
            .child(lead)
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(
                div()
                    .text_size(px(TEXT_SM))
                    .text_color(t.text_muted)
                    .child(count.to_string()),
            )
    }

    fn is_open(&self, section: &str) -> bool {
        !self.settings.collapsed.contains(section)
    }

    fn toggle_section(&mut self, section: &str, cx: &mut Context<Self>) {
        if !self.settings.collapsed.remove(section) {
            self.settings.collapsed.insert(section.into());
        }
        self.settings.save();
        cx.notify();
    }

    /// The title of a section, which hides or shows what is under it.
    fn heading(
        &self,
        text: &'static str,
        action: Option<AnyElement>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);
        let arrow = if self.is_open(text) {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        div()
            .id(text)
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .h(px(28.0))
            .mt(px(10.0))
            .px(px(8.0))
            .rounded(px(7.0))
            .text_size(px(TEXT_SM))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(t.text_muted)
            .cursor_pointer()
            .hover(|s| s.text_color(t.text))
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_section(text, cx)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.0))
                    .child(text)
                    .child(icon(arrow, 12.0, t.text_muted)),
            )
            .children(action)
            .into_any_element()
    }

    pub(super) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let f = &self.filter;
        let plain = f.facets.is_empty()
            && f.mode.is_none()
            && f.source.is_none()
            && f.collection.is_none()
            && !f.favorite
            && !f.untagged;
        let lead = |i: Icon, on: bool| {
            icon(i, 15.0, if on { t.text } else { t.text_muted }).into_any_element()
        };

        let mut list = div()
            .id("sidebar-list")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px(px(10.0))
            .pb(px(10.0))
            .gap(px(1.0))
            .child(
                self.nav_row(
                    "all",
                    lead(Icon::House, plain),
                    "All".into(),
                    self.overview.all,
                    plain,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| this.show(Filter::default(), cx))),
            )
            .child(
                self.nav_row(
                    "favorites",
                    lead(Icon::Heart, f.favorite),
                    "Favorites".into(),
                    self.overview.favorites,
                    f.favorite,
                    cx,
                )
                .on_click(cx.listener(|this, _, _, cx| {
                    this.show(
                        Filter {
                            favorite: true,
                            ..Default::default()
                        },
                        cx,
                    )
                })),
            )
            .when(self.overview.untagged > 0 || f.untagged, |d| {
                d.child(
                    self.nav_row(
                        "untagged",
                        lead(Icon::Sparkles, f.untagged),
                        "Untagged".into(),
                        self.overview.untagged,
                        f.untagged,
                        cx,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show(
                            Filter {
                                untagged: true,
                                ..Default::default()
                            },
                            cx,
                        )
                    })),
                )
            });

        let plus = icon_button("new-collection", Icon::Plus)
            .small()
            .on_click(cx.listener(|this, _, w, cx| {
                cx.stop_propagation();
                this.begin_collection(w, cx)
            }))
            .into_any_element();
        list = list.child(self.heading("Collections", Some(plus), cx));
        let open = self.is_open("Collections");
        for (i, c) in self.overview.collections.iter().enumerate() {
            let on = f.collection.as_deref() == Some(&c.name);
            // What is filtering now stays in sight.
            if !open && !on {
                continue;
            }
            let (name, gone) = (c.name.clone(), c.name.clone());
            let mut row = self
                .nav_row(
                    ("collection", i),
                    lead(Icon::Folder, on),
                    c.name.clone(),
                    c.count,
                    on,
                    cx,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.show(
                        Filter {
                            collection: Some(name.clone()),
                            ..Default::default()
                        },
                        cx,
                    )
                }));
            // Only an empty one, so nothing is lost with a stray click.
            if c.count == 0 {
                row = row.child(
                    div()
                        .id(("collection-x", i))
                        .invisible()
                        .group_hover("nav", |s| s.visible())
                        .child(icon(Icon::X, 12.0, t.text_muted))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if this.filter.collection.as_ref() == Some(&gone) {
                                this.filter.collection = None;
                            }
                            this.edit(cx, |l| l.delete_collection(&gone));
                        })),
                );
            }
            list = list.child(row);
        }
        if let Some((input, _)) = &self.new_collection {
            list = list.child(self.input_box(input, cx));
        } else if open && self.overview.collections.is_empty() {
            list = list.child(
                div()
                    .px(px(8.0))
                    .text_size(px(TEXT_SM))
                    .text_color(t.text_muted)
                    .child("Group what you save by project."),
            );
        }

        for (title, facet, values, max) in [
            ("Type", Facet::Type, &self.overview.types, 8),
            ("Style", Facet::Style, &self.overview.styles, 10),
            (
                "Components",
                Facet::Component,
                &self.overview.components,
                10,
            ),
        ] {
            if values.is_empty() {
                continue;
            }
            list = list.child(self.heading(title, None, cx));
            let open = self.is_open(title);
            for (value, count) in values.iter().take(max) {
                let on = f.facets.iter().any(|(a, b)| *a == facet && b == value);
                if !open && !on {
                    continue;
                }
                let v = value.clone();
                list = list.child(
                    self.nav_row(
                        SharedString::from(format!("{}-{value}", facet.key())),
                        dot(if on { t.accent } else { t.text_disabled }, 7.0).into_any_element(),
                        capitalized(value),
                        *count,
                        on,
                        cx,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_facet(facet, &v, cx))),
                );
            }
        }

        div()
            .flex()
            .flex_col()
            .flex_none()
            .w(px(SIDEBAR))
            .h_full()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_end()
                    .h(px(44.0))
                    .px(px(10.0))
                    .child(
                        icon_button("hide-sidebar", Icon::PanelLeft)
                            .small()
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.toggle_sidebar(&ToggleSidebar, w, cx)
                            })),
                    ),
            )
            .child(list)
            .child(
                div().px(px(10.0)).py(px(8.0)).child(
                    div()
                        .id("settings")
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .h(t.row_h())
                        .px(px(8.0))
                        .rounded(px(7.0))
                        .text_size(px(TEXT_MD))
                        .text_color(t.text_secondary)
                        .cursor_pointer()
                        .hover(|s| s.bg(t.hover))
                        .child(lead(Icon::Settings, false))
                        .child("Settings")
                        .on_click(
                            cx.listener(|this, _, w, cx| this.open_dialog(Dialog::Settings, w, cx)),
                        ),
                ),
            )
    }

    pub(super) fn toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.settings.sidebar_visible = !self.settings.sidebar_visible;
        self.settings.save();
        cx.notify();
    }

    pub(super) fn begin_collection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| TextInput::new("Collection name", cx));
        window.focus(&input.focus_handle(cx));
        let sub = cx.subscribe_in(&input, window, |this, input, e, window, cx| match e {
            InputEvent::Changed => {}
            e => {
                let name = input.read(cx).text().trim().to_string();
                this.new_collection = None;
                window.focus(&this.focus);
                if *e == InputEvent::Submit && !name.is_empty() {
                    this.edit(cx, |l| l.create_collection(&name));
                }
                cx.notify();
            }
        });
        // So the new one is seen when it is done.
        if self.settings.collapsed.remove("Collections") {
            self.settings.save();
        }
        self.new_collection = Some((input, sub));
        cx.notify();
    }
}
