//! One item in large, with everything known about it.

use super::*;

const INSPECTOR: f32 = 300.0;

impl Workspace {
    pub(super) fn open_item(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Ok(item) = self.lib.get(id) else { return };
        let notes = cx.new(|cx| {
            let mut i = TextInput::new("Why did you save it?", cx);
            i.set_text(item.notes.clone(), cx);
            i
        });
        let tag = cx.new(|cx| TextInput::new("Add a tag", cx));
        let subs = [
            cx.subscribe_in(&notes, window, move |this, input, e, window, cx| match e {
                InputEvent::Changed => {
                    let text = input.read(cx).text().to_string();
                    let Some(d) = this.detail.as_mut().filter(|d| d.item.notes != text) else {
                        return;
                    };
                    d.item.notes = text.clone();
                    let notes = Meta {
                        notes: Some(text),
                        ..Default::default()
                    };
                    // Nothing else on screen shows the notes, so there is nothing to reload.
                    if let Err(e) = this.lib.update_meta(id, &notes, false) {
                        this.show_toast(format!("{e:#}"), true, cx);
                    }
                }
                _ => window.focus(&this.focus),
            }),
            cx.subscribe_in(&tag, window, move |this, input, e, window, cx| match e {
                InputEvent::Submit => {
                    let tag: Vec<String> = input
                        .read(cx)
                        .text()
                        .split(',')
                        .map(str::to_string)
                        .collect();
                    if tag.iter().all(|t| t.trim().is_empty()) {
                        return;
                    }
                    input.update(cx, |i, cx| i.clear(cx));
                    this.edit(cx, |l| {
                        l.update_meta(
                            id,
                            &Meta {
                                tag,
                                ..Default::default()
                            },
                            false,
                        )
                    });
                }
                InputEvent::Cancel => window.focus(&this.focus),
                InputEvent::Changed => {}
            }),
        ];
        let fonts = item
            .asset("design")
            .and_then(|a| std::fs::read(&a.path).ok())
            .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
            .and_then(|v| {
                Some(
                    v["fonts"]
                        .as_array()?
                        .iter()
                        .take(3)
                        .filter_map(|f| f.as_str().map(str::to_string))
                        .collect(),
                )
            })
            .unwrap_or_default();
        self.detail = Some(Detail {
            item,
            asset: 0,
            player: None,
            fonts,
            scroll: ScrollHandle::new(),
            notes,
            tag,
            confirm_delete: false,
            _subs: subs,
        });
        self.show_part(0, cx);
        window.focus(&self.focus);
    }

    /// Shows one part of the open item, playing it if it is a video.
    pub(super) fn show_part(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(d) = &mut self.detail else { return };
        d.asset = i;
        d.scroll = ScrollHandle::new();
        d.player = None;
        if let Some(v) = d.item.media().get(i).filter(|a| a.is_video()) {
            match Player::open(&v.path, v.duration_ms, cx) {
                Ok(p) => d.player = Some(p),
                Err(e) => self.show_toast(format!("{e:#}"), true, cx),
            }
        }
        cx.notify();
    }

    pub(super) fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(d) = &self.detail else { return };
        let Some(i) = self.items.iter().position(|i| i.id == d.item.id) else {
            return;
        };
        if let Some(next) = i.checked_add_signed(by).and_then(|i| self.items.get(i)) {
            let id = next.id;
            self.open_item(id, window, cx);
        }
    }

    pub(super) fn render_detail(
        &self,
        d: &Detail,
        width: f32,
        height: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *Theme::get(cx);
        let media = d.item.media();
        let area = width - INSPECTOR;
        let (mut sections, mut frames) = (0, 0);
        let names: Vec<String> = media
            .iter()
            .enumerate()
            .map(|(i, a)| match a.role.as_str() {
                "video" => "Video".into(),
                "frame" => {
                    frames += 1;
                    format!("Frame {frames}")
                }
                "main" if d.item.kind == "website" => "First screen".into(),
                "full" => "Full page".into(),
                "section" => {
                    sections += 1;
                    format!("Section {sections}")
                }
                _ => format!("{}", i + 1),
            })
            .collect();
        let picture = media.get(d.asset).map(|a| {
            // Never stretch a small image beyond its own pixels.
            let mut w = (area - PAD * 2.0).min(a.width as f32).max(80.0);
            let ratio = a.height as f32 / a.width as f32;
            if let Some(p) = &d.player {
                // All of a video fits on screen, with its controls.
                w = w.min((height - 130.0 - CONTROLS) / ratio).max(80.0);
                return div()
                    .flex_none()
                    .w(px(w))
                    .h(px(w * ratio + CONTROLS))
                    .child(p.clone());
            }
            let h = w * ratio;
            div()
                .flex_none()
                .w(px(w))
                .h(px(h))
                .rounded(px(8.0))
                .overflow_hidden()
                .bg(t.elevated)
                .child(
                    img(a.display_path().to_path_buf())
                        .size_full()
                        .rounded(px(8.0)),
                )
        });
        let at = self.items.iter().position(|i| i.id == d.item.id);
        let (first, last) = (
            at.is_none_or(|i| i == 0),
            at.is_none_or(|i| i + 1 >= self.items.len()),
        );

        div()
            .flex()
            .size_full()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .w(px(area))
                    .h_full()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(6.0))
                            .h(px(44.0))
                            .px(px(12.0))
                            .child(
                                button("back", "Library")
                                    .kind(ButtonKind::Ghost)
                                    .icon(Icon::ArrowLeft)
                                    .on_click(
                                        cx.listener(|this, _, w, cx| this.back(&Back, w, cx)),
                                    ),
                            )
                            .child(
                                div()
                                    .id("parts")
                                    .flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(4.0))
                                    .overflow_x_scroll()
                                    .when(names.len() > 1, |s| {
                                        s.children(names.into_iter().enumerate().map(|(i, n)| {
                                            button(("part", i), n)
                                                .small()
                                                .kind(ButtonKind::Ghost)
                                                .selected(i == d.asset)
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.show_part(i, cx)
                                                }))
                                        }))
                                    }),
                            )
                            .child(
                                icon_button("prev", Icon::ChevronLeft)
                                    .disabled(first)
                                    .on_click(cx.listener(|this, _, w, cx| this.step(-1, w, cx))),
                            )
                            .child(
                                icon_button("next", Icon::ChevronRight)
                                    .disabled(last)
                                    .on_click(cx.listener(|this, _, w, cx| this.step(1, w, cx))),
                            ),
                    )
                    .child(
                        div()
                            .image_cache(self.large.clone())
                            .id("picture")
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .items_center()
                            .p(px(PAD))
                            .pt(px(4.0))
                            .overflow_y_scroll()
                            .track_scroll(&d.scroll)
                            .children(picture),
                    ),
            )
            .child(self.render_inspector(d, cx))
            .into_any_element()
    }

    pub(super) fn render_inspector(&self, d: &Detail, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let it = &d.item;
        let id = it.id;
        let label = |s: &'static str| {
            div()
                .text_size(px(TEXT_XS))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_muted)
                .child(s)
        };
        let block = || div().flex().flex_col().flex_none().gap(px(7.0));

        let mut body = div()
            .id("inspector")
            .flex()
            .flex_col()
            .flex_none()
            .w(px(INSPECTOR))
            .h_full()
            .gap(px(18.0))
            .p(px(16.0))
            .overflow_y_scroll()
            .border_l_1()
            .border_color(t.divider)
            .text_size(px(TEXT_MD));

        body = body.child(
            block()
                .child(
                    div()
                        .text_size(px(TEXT_LG))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(if it.title.is_empty() {
                            "Untitled".to_string()
                        } else {
                            it.title.clone()
                        }),
                )
                .when(!it.description.is_empty(), |b| {
                    b.child(
                        div()
                            .text_color(t.text_secondary)
                            .child(it.description.clone()),
                    )
                })
                .when(!it.author.is_empty(), |b| {
                    b.child(
                        div()
                            .text_size(px(TEXT_SM))
                            .text_color(t.text_muted)
                            .child(format!("By {}", it.author)),
                    )
                }),
        );

        let fav = it.favorite;
        body = body.child(
            div()
                .flex()
                .flex_none()
                .flex_wrap()
                .gap(px(6.0))
                .child(
                    button("favorite", if fav { "Favorited" } else { "Favorite" })
                        .icon(Icon::Heart)
                        .selected(fav)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit(cx, |l| l.set_favorite(id, !fav))
                        })),
                )
                .when(!it.url.is_empty(), |b| {
                    let url = it.url.clone();
                    b.child(
                        button("source", it.source.clone())
                            .icon(Icon::Link)
                            .on_click(move |_, _, cx| {
                                // It may come from another computer: only web pages.
                                if capture::check_url(&url).is_ok() {
                                    cx.open_url(&url)
                                }
                            }),
                    )
                })
                .child({
                    let text = format!(
                        "Use this saved UI as reference: UI Place item {id}, \"{}\" (run `uiplace show {id}`).",
                        it.title
                    );
                    button("for-agent", "Copy for agent")
                        .icon(Icon::Sparkles)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                            this.show_toast("Copied. Paste it in your agent", false, cx);
                        }))
                }),
        );

        // Tags of every kind together; the color of the text tells nothing, so no legend is needed.
        let mut chips = div().flex().flex_wrap().gap(px(5.0));
        let mut any = false;
        for facet in [Facet::Type, Facet::Style, Facet::Component, Facet::Tag] {
            for v in it.facet(facet) {
                any = true;
                let (pick, gone) = (v.clone(), v.clone());
                let key = format!("{}-{v}", facet.key());
                chips = chips.child(
                    div()
                        .id(SharedString::from(format!("chip-{key}")))
                        .group("chip")
                        .flex()
                        .items_center()
                        .gap(px(4.0))
                        .h(px(24.0))
                        .pl(px(9.0))
                        .pr(px(5.0))
                        .rounded_full()
                        .bg(t.elevated)
                        .hover(|s| s.bg(t.elevated_hover))
                        .text_size(px(TEXT_SM))
                        .cursor_pointer()
                        .child(v.clone())
                        .child(
                            div()
                                .id(SharedString::from(format!("x-{key}")))
                                .p(px(2.0))
                                .opacity(0.0)
                                .group_hover("chip", |s| s.opacity(1.0))
                                .child(icon(Icon::X, 10.0, t.text_muted))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.edit(cx, |l| l.remove_facet(id, facet, &gone));
                                })),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.filter.facets.clear();
                            this.toggle_facet(facet, &pick, cx)
                        })),
                );
            }
        }
        body = body.child(
            block()
                .child(label("Tags"))
                .when(any, |b| b.child(chips))
                .child(self.input_box(&d.tag, cx)),
        );

        if !it.palette.is_empty() {
            body =
                body.child(
                    block()
                        .child(label("Colors"))
                        .child(div().flex().gap(px(6.0)).children(
                            it.palette.iter().enumerate().map(|(i, hex)| {
                                let v = u32::from_str_radix(hex.trim_start_matches('#'), 16)
                                    .unwrap_or(0);
                                let copy = hex.clone();
                                div()
                                    .id(("swatch", i))
                                    .size(px(30.0))
                                    .rounded(px(7.0))
                                    .border_1()
                                    .border_color(t.border_strong)
                                    .bg(rgb_a(v, 0xff))
                                    .cursor_pointer()
                                    .hover(|s| s.border_color(t.accent))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            copy.clone(),
                                        ));
                                        this.show_toast(format!("Copied {copy}"), false, cx);
                                    }))
                            }),
                        )),
                );
        }
        if !d.fonts.is_empty() {
            body = body.child(block().child(label("Fonts")).child(d.fonts.join(", ")));
        }

        if !self.overview.collections.is_empty() {
            body = body.child(block().child(label("Collections")).child(
                div().flex().flex_wrap().gap(px(5.0)).children(
                    self.overview.collections.iter().enumerate().map(|(i, c)| {
                        let on = it.collections.contains(&c.name);
                        let name = c.name.clone();
                        button(("in-collection", i), c.name.clone())
                            .small()
                            .selected(on)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.edit(cx, |l| l.set_in_collection(id, &name, !on))
                            }))
                    }),
                ),
            ));
        }

        body = body.child(
            block()
                .child(label("Notes"))
                .child(self.input_box(&d.notes, cx)),
        );

        let mut files = div().flex().flex_wrap().gap(px(6.0));
        if let Some(a) = it.asset("offline") {
            let p = a.path.clone();
            files = files.child(
                button("offline", "Saved page")
                    .small()
                    .icon(Icon::Globe)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Err(e) = open_offline(&p) {
                            this.show_toast(format!("{e:#}"), true, cx);
                        }
                    })),
            );
        }
        if let Some(a) = it.assets.first() {
            let p = a.path.clone();
            files = files.child(
                button("finder", "Show in Finder")
                    .small()
                    .icon(Icon::Folder)
                    .on_click(move |_, _, cx| cx.reveal_path(&p)),
            );
        }
        body = body.child(block().child(label("Files")).child(files));

        body.child(div().flex_1()).child(if d.confirm_delete {
            div()
                .flex()
                .flex_none()
                .gap(px(6.0))
                .child(
                    button("really-delete", "Delete for good")
                        .danger()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.detail = None;
                            this.edit(cx, |l| l.delete(id));
                        })),
                )
                .child(
                    button("keep", "Keep it").on_click(cx.listener(|this, _, _, cx| {
                        if let Some(d) = &mut this.detail {
                            d.confirm_delete = false;
                            cx.notify();
                        }
                    })),
                )
        } else {
            div().flex().flex_none().child(
                button("delete", "Delete")
                    .kind(ButtonKind::Ghost)
                    .icon(Icon::Trash)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(d) = &mut this.detail {
                            d.confirm_delete = true;
                            cx.notify();
                        }
                    })),
            )
        })
    }
}

/// Safari cannot read this format, so it opens in the browser that made it.
fn open_offline(path: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(
        path.extension().is_some_and(|e| e == "mhtml"),
        "this is not a saved page"
    );
    let exe = place_core::cdp::find_browser()
        .ok_or_else(|| anyhow::anyhow!("Chrome is needed to open a saved page"))?;
    let app = exe
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .map(Path::to_path_buf)
        .unwrap_or(exe);
    let ok = std::process::Command::new("/usr/bin/open")
        .arg("-a")
        .arg(app)
        .arg(path)
        .status()?
        .success();
    anyhow::ensure!(ok, "could not open the saved page");
    Ok(())
}
