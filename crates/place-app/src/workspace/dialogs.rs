//! Adding a link, and settings.

use super::*;

impl Workspace {
    pub(super) fn open_dialog(&mut self, d: Dialog, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = Some(d);
        match d {
            Dialog::Add => window.focus(&self.link.focus_handle(cx)),
            Dialog::Settings => window.focus(&self.focus),
        }
        cx.notify();
    }

    pub(super) fn input_box(&self, input: &Entity<TextInput>, cx: &App) -> gpui::Div {
        let t = *Theme::get(cx);
        div()
            .flex()
            .flex_none()
            .items_center()
            .h(px(30.0))
            .px(px(9.0))
            .rounded(px(7.0))
            .bg(t.input_bg)
            .border_1()
            .border_color(t.border_strong)
            .text_size(px(TEXT_MD))
            .text_color(t.text)
            .child(input.clone())
    }

    pub(super) fn render_add(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = *Theme::get(cx);
        div()
            .flex()
            .flex_col()
            .gap(px(14.0))
            .w(px(480.0))
            .p(px(18.0))
            .child(
                div()
                    .text_size(px(TEXT_LG))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Add to your library"),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.0))
                    .child(self.input_box(&self.link, cx).flex_1().min_w_0())
                    .child(
                        button("save-link", "Save")
                            .primary()
                            .on_click(cx.listener(|this, _, w, cx| this.submit_link(w, cx))),
                    ),
            )
            .child(
                div().text_size(px(TEXT_SM)).text_color(t.text_muted).child(
                    "A website, a post on X, a Pinterest pin, a Behance or Dribbble page, or a link to an image or video.",
                ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .pt(px(12.0))
                    .border_t_1()
                    .border_color(t.divider)
                    .child(
                        button("choose", "Choose files…")
                            .icon(Icon::Upload)
                            .on_click(
                                cx.listener(|this, _, w, cx| {
                                    this.choose_files(&ChooseFiles, w, cx)
                                }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .text_size(px(TEXT_SM))
                            .text_color(t.text_muted)
                            .child("or paste anywhere")
                            .child(kbd("⌘V", cx)),
                    ),
            )
            .into_any_element()
    }

    pub(super) fn render_settings(&self, cx: &mut Context<Self>) -> AnyElement {
        let s = &self.settings;
        let themes = |list: &'static [Preset], chosen: &str, cx: &mut Context<Self>| {
            let t = *Theme::get(cx);
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.0))
                .p(px(12.0))
                .children(list.iter().map(|p| {
                    let on = p.id == chosen;
                    div()
                        .id(p.id)
                        .flex()
                        .flex_col()
                        .gap(px(7.0))
                        .w(px(112.0))
                        .p(px(9.0))
                        .rounded(px(9.0))
                        .bg(rgb_a(p.bg, 0xff))
                        .border_2()
                        .border_color(if on { t.accent } else { t.border })
                        .cursor_pointer()
                        .child(
                            div()
                                .text_size(px(TEXT_SM))
                                .text_color(rgb_a(p.fg, 0xff))
                                .child(p.name),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.0))
                                .children(p.dots.iter().map(|c| dot(rgb_a(*c, 0xff), 9.0))),
                        )
                        .on_click(cx.listener(move |this, _, w, cx| {
                            this.change_settings(w, cx, |s| {
                                if p.dark {
                                    s.dark_theme = p.id.into()
                                } else {
                                    s.light_theme = p.id.into()
                                }
                            })
                        }))
                }))
                .into_any_element()
        };
        let mode = match s.color_scheme {
            ColorScheme::System => 0,
            ColorScheme::Light => 1,
            ColorScheme::Dark => 2,
        };
        let size = match s.card_width {
            w if w < 230.0 => 0,
            w if w < 300.0 => 1,
            _ => 2,
        };
        let look = vec![
            setting_row(
                "Mode",
                None,
                segmented("mode", mode)
                    .option("System")
                    .option("Light")
                    .option("Dark")
                    .on_select(cx.listener(|this, i: &usize, w, cx| {
                        let m = [ColorScheme::System, ColorScheme::Light, ColorScheme::Dark][*i];
                        this.change_settings(w, cx, |s| s.color_scheme = m)
                    })),
                cx,
            ),
            setting_row(
                "Glass",
                Some("See the desktop softly through the window."),
                toggle("glass", s.glass).on_toggle(cx.listener(|this, on: &bool, w, cx| {
                    let on = *on;
                    this.change_settings(w, cx, |s| s.glass = on)
                })),
                cx,
            ),
            setting_row(
                "Card size",
                None,
                segmented("size", size)
                    .option("Small")
                    .option("Medium")
                    .option("Large")
                    .on_select(cx.listener(|this, i: &usize, w, cx| {
                        let v = [200.0, 260.0, 360.0][*i];
                        this.change_settings(w, cx, |s| s.card_width = v)
                    })),
                cx,
            ),
        ];
        let dark = themes(&DARK_THEMES, &s.dark_theme, cx);
        let light = themes(&LIGHT_THEMES, &s.light_theme, cx);
        let on = self.sync.config.on;
        let mut sync_rows = vec![setting_row(
            "Sync with Google Drive",
            Some(&self.sync_status()),
            toggle("sync", on)
                .on_toggle(cx.listener(|this, on: &bool, _, cx| this.turn_sync(*on, cx))),
            cx,
        )];
        if on {
            let folder = self.sync.config.folder.clone();
            sync_rows.push(setting_row(
                "Folder",
                Some(&short_folder(&folder)),
                div()
                    .flex()
                    .flex_none()
                    .gap(px(6.0))
                    .child(
                        button("sync-open", "Show")
                            .on_click(move |_, _, cx| cx.reveal_path(&folder)),
                    )
                    .child(
                        button("sync-folder", "Change…")
                            .on_click(cx.listener(|this, _, _, cx| this.choose_sync_folder(cx))),
                    ),
                cx,
            ));
        }
        let root = self.lib.root().to_path_buf();
        let library = vec![
            setting_row(
                "Library folder",
                Some("Every image and page you saved."),
                button("open-folder", "Show in Finder")
                    .icon(Icon::HardDrive)
                    .on_click(move |_, _, cx| cx.reveal_path(&root)),
                cx,
            ),
            setting_row(
                "Agents",
                Some("Teach Claude Code, Codex and others to save and search here."),
                button("skill", "Connect")
                    .icon(Icon::Sparkles)
                    .on_click(cx.listener(|this, _, _, cx| match connect_agents() {
                        Ok(f) => {
                            this.show_toast(format!("Connected {} agents", f.len()), false, cx)
                        }
                        Err(e) => this.show_toast(format!("{e:#}"), true, cx),
                    })),
                cx,
            ),
        ];
        div()
            .id("settings-body")
            .flex()
            .flex_col()
            .gap(px(20.0))
            .w(px(560.0))
            .max_h(px(620.0))
            .p(px(20.0))
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(TEXT_XL))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    )
                    .child(
                        icon_button("close-settings", Icon::X)
                            .on_click(cx.listener(|this, _, w, cx| this.back(&Back, w, cx))),
                    ),
            )
            .child(settings_group(Some("Sync"), sync_rows, cx))
            .child(settings_group(Some("Look"), look, cx))
            .child(settings_group(Some("Dark theme"), vec![dark], cx))
            .child(settings_group(Some("Light theme"), vec![light], cx))
            .child(settings_group(Some("Library"), library, cx))
            .into_any_element()
    }
}

/// Installs the command that comes next to the app, and teaches the agents to use it.
fn connect_agents() -> anyhow::Result<Vec<PathBuf>> {
    let command = std::env::current_exe()?.with_file_name("uiplace");
    if command.is_file() {
        place_core::skill::link_command(&command)?;
    }
    place_core::skill::install()
}

/// "My Drive › UI Place": the whole path of a cloud folder is long and holds the user's email.
fn short_folder(p: &Path) -> String {
    let names: Vec<_> = p.iter().map(|s| s.to_string_lossy().into_owned()).collect();
    names[names.len().saturating_sub(2)..].join(" › ")
}
