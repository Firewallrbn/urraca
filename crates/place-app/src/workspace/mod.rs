//! The main window: its state, and how its parts go together.

mod adding;
mod detail;
mod dialogs;
mod grid;
mod sidebar;
mod syncing;

use std::{
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use gpui::{
    AnyElement, App, ClickEvent, ClipboardEntry, ClipboardItem, Context, Entity, ExternalPaths,
    FocusHandle, Focusable, FontWeight, Hsla, KeyBinding, KeyDownEvent, ObjectFit,
    PathPromptOptions, ScrollHandle, SharedString, StyledImage, Subscription, Window,
    WindowBackgroundAppearance, actions, div, img, prelude::*, px,
};
use place_core::{
    Added, AssetInput, Card, Collection, Facet, Filter, Item, Library, Meta, NewItem, capture,
    grab, sync,
};

use crate::{
    cache::LruImages,
    masonry,
    player::{CONTROLS, Player, clock},
    settings::{AppSettings, ColorScheme},
    text_input::{InputEvent, TextInput},
    theme::{
        DARK_THEMES, FONT_UI, LIGHT_THEMES, Preset, TEXT_LG, TEXT_MD, TEXT_SM, TEXT_XL, TEXT_XS,
        Theme, rgb_a,
    },
    ui::{
        ButtonKind, Icon, button, dot, icon, icon_button, kbd, segmented, setting_row,
        settings_group, toggle, vsep,
    },
};

actions!(
    ui_place,
    [
        Quit,
        CloseWindow,
        FocusSearch,
        AddLink,
        ChooseFiles,
        Paste,
        Back,
        Next,
        Previous,
        ToggleSidebar,
        OpenSettings,
    ]
);

const SIDEBAR: f32 = 236.0;
const PAD: f32 = 18.0;

pub fn bind_keys(cx: &mut App) {
    let c = Some("Workspace");
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-w", CloseWindow, c),
        KeyBinding::new("cmd-k", FocusSearch, c),
        KeyBinding::new("cmd-f", FocusSearch, c),
        KeyBinding::new("cmd-n", AddLink, c),
        KeyBinding::new("cmd-o", ChooseFiles, c),
        KeyBinding::new("cmd-v", Paste, c),
        KeyBinding::new("escape", Back, c),
        KeyBinding::new("right", Next, c),
        KeyBinding::new("left", Previous, c),
        KeyBinding::new("cmd-b", ToggleSidebar, c),
        KeyBinding::new("cmd-,", OpenSettings, c),
    ]);
}

pub fn background(glass: bool) -> WindowBackgroundAppearance {
    if glass {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    }
}

/// What the sidebar and filters show.
#[derive(Default)]
struct Overview {
    all: usize,
    favorites: usize,
    untagged: usize,
    collections: Vec<Collection>,
    types: Vec<(String, usize)>,
    styles: Vec<(String, usize)>,
    components: Vec<(String, usize)>,
    colors: Vec<(String, usize)>,
    sources: Vec<(String, usize)>,
}

struct Detail {
    item: Item,
    /// Which part of `item.media()` is on screen.
    asset: usize,
    /// Only while that part is a video.
    player: Option<Entity<Player>>,
    /// Fonts and background read from the saved design values of a website.
    fonts: Vec<String>,
    scroll: ScrollHandle,
    notes: Entity<TextInput>,
    tag: Entity<TextInput>,
    confirm_delete: bool,
    _subs: [Subscription; 2],
}

#[derive(Clone, Copy, PartialEq)]
enum Dialog {
    Add,
    Settings,
}

pub struct Workspace {
    lib: Library,
    settings: AppSettings,
    focus: FocusHandle,
    filter: Filter,
    items: Vec<Card>,
    partial: bool,
    overview: Overview,
    search: Entity<TextInput>,
    link: Entity<TextInput>,
    new_collection: Option<(Entity<TextInput>, Subscription)>,
    grid_scroll: ScrollHandle,
    thumbs: Entity<LruImages>,
    large: Entity<LruImages>,
    detail: Option<Detail>,
    dialog: Option<Dialog>,
    /// Links and files being saved right now.
    jobs: Vec<(usize, SharedString)>,
    next_job: usize,
    toast: Option<(usize, SharedString, bool)>,
    data_version: i64,
    sync: SyncState,
    _subs: Vec<Subscription>,
}

/// Sync with Drive runs in the background, on every change and every some seconds.
#[derive(Default)]
struct SyncState {
    config: sync::Config,
    running: bool,
    /// The library as it was when the last pass began.
    version: (i64, u64),
    last: Option<Instant>,
    /// How long it took. A slow folder is looked at less often.
    took: Duration,
    waiting: usize,
    error: Option<SharedString>,
}

const SYNC_EVERY: Duration = Duration::from_secs(5);

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Workspace {
    pub fn new(
        lib: Library,
        settings: AppSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| TextInput::new("Search: neon analytics, panel oscuro…", cx));
        let link = cx.new(|cx| TextInput::new("https://…", cx));
        let focus = cx.focus_handle();
        window.focus(&focus);
        let subs = vec![
            cx.subscribe_in(&search, window, |this, input, e, window, cx| match e {
                InputEvent::Changed => {
                    this.filter.text = input.read(cx).text().to_string();
                    this.detail = None;
                    this.filter_changed(cx);
                }
                InputEvent::Submit => window.focus(&this.focus),
                InputEvent::Cancel => {
                    if !input.read(cx).text().is_empty() {
                        input.update(cx, |i, cx| i.clear(cx));
                    }
                    window.focus(&this.focus);
                }
            }),
            cx.subscribe_in(&link, window, |this, _, e, window, cx| match e {
                InputEvent::Submit => this.submit_link(window, cx),
                InputEvent::Cancel => this.back(&Back, window, cx),
                InputEvent::Changed => {}
            }),
            cx.observe_window_appearance(window, |this, window, cx| this.apply_theme(window, cx)),
        ];
        let thumbs = cx.new(|cx| LruImages::new(140, cx));
        let large = cx.new(|cx| LruImages::new(4, cx));
        let data_version = lib.data_version();
        let sync_config = sync::Config::load(lib.root());
        let mut this = Self {
            lib,
            settings,
            focus,
            filter: Filter::default(),
            items: Vec::new(),
            partial: false,
            overview: Overview::default(),
            search,
            link,
            new_collection: None,
            grid_scroll: ScrollHandle::new(),
            thumbs,
            large,
            detail: None,
            dialog: None,
            jobs: Vec::new(),
            next_job: 0,
            toast: None,
            data_version,
            sync: SyncState {
                config: sync_config,
                ..Default::default()
            },
            _subs: subs,
        };
        this.reload(cx);
        // Agents save from another process: notice it and refresh.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(600))
                    .await;
                let alive = this.update(cx, |this, cx| {
                    let v = this.lib.data_version();
                    if v != this.data_version {
                        this.data_version = v;
                        this.reload(cx);
                    }
                    this.sync_if_needed(cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
        this
    }

    // ------------------------------------------------------------ data

    fn filter_changed(&mut self, cx: &mut Context<Self>) {
        self.grid_scroll.set_offset(gpui::point(px(0.0), px(0.0)));
        self.reload_items(cx);
        cx.notify();
    }

    fn reload_items(&mut self, cx: &mut Context<Self>) {
        match self.lib.cards(&self.filter) {
            Ok(r) => {
                self.items = r.items;
                self.partial = r.partial;
            }
            Err(e) => self.show_toast(format!("Search failed: {e:#}"), true, cx),
        }
    }

    /// Reads again everything on screen, after a change in the library.
    fn reload(&mut self, cx: &mut Context<Self>) {
        self.reload_items(cx);
        if let Ok((all, favorites, untagged)) = self.lib.totals() {
            let f = |facet| self.lib.facet_counts(facet).unwrap_or_default();
            self.overview = Overview {
                all,
                favorites,
                untagged,
                collections: self.lib.collections().unwrap_or_default(),
                types: f(Facet::Type),
                styles: f(Facet::Style),
                components: f(Facet::Component),
                colors: f(Facet::Color),
                sources: self.lib.source_counts().unwrap_or_default(),
            };
        }
        if let Some(d) = &mut self.detail {
            match self.lib.get(d.item.id) {
                Ok(item) => {
                    d.asset = d.asset.min(item.media().len().saturating_sub(1));
                    // Changed by an agent or from another computer.
                    let notes =
                        (item.notes != d.item.notes).then(|| (d.notes.clone(), item.notes.clone()));
                    d.item = item;
                    if let Some((input, text)) = notes {
                        input.update(cx, |i, cx| i.set_text(text, cx));
                    }
                }
                Err(_) => self.detail = None,
            }
        }
        cx.notify();
    }

    /// Runs a change and shows what went wrong, if anything.
    fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Library) -> anyhow::Result<()>) {
        if let Err(e) = f(&mut self.lib) {
            self.show_toast(format!("{e:#}"), true, cx);
        }
        self.reload(cx);
    }

    fn show_toast(&mut self, msg: impl Into<SharedString>, bad: bool, cx: &mut Context<Self>) {
        self.next_job += 1;
        let id = self.next_job;
        self.toast = Some((id, msg.into(), bad));
        cx.notify();
        let time = if bad { 9000 } else { 2600 };
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(time))
                .await;
            let _ = this.update(cx, |this, cx| {
                if this.toast.as_ref().is_some_and(|t| t.0 == id) {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn back(&mut self, _: &Back, window: &mut Window, cx: &mut Context<Self>) {
        if self.dialog.take().is_none() && self.detail.take().is_none() {
            self.search.update(cx, |i, cx| {
                if !i.text().is_empty() {
                    i.clear(cx)
                }
            });
        }
        window.focus(&self.focus);
        cx.notify();
    }

    fn show(&mut self, f: Filter, cx: &mut Context<Self>) {
        self.detail = None;
        self.filter = Filter {
            text: std::mem::take(&mut self.filter.text),
            ..f
        };
        self.filter_changed(cx);
    }

    fn toggle_facet(&mut self, facet: Facet, value: &str, cx: &mut Context<Self>) {
        let key = (facet, value.to_string());
        if let Some(i) = self.filter.facets.iter().position(|f| *f == key) {
            self.filter.facets.remove(i);
        } else {
            self.filter.facets.push(key);
        }
        self.detail = None;
        self.filter_changed(cx);
    }

    fn apply_theme(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        cx.set_global(Theme::new(&self.settings, window.appearance()));
        window.set_background_appearance(background(self.settings.glass));
        cx.notify();
    }

    fn change_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut AppSettings),
    ) {
        f(&mut self.settings);
        self.settings.save();
        self.apply_theme(window, cx);
    }

    #[cfg(feature = "demo")]
    pub fn demo_open(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.items.get(i).map(|i| i.id) {
            self.open_item(id, window, cx);
        }
    }

    #[cfg(feature = "demo")]
    pub fn demo_open_kind(
        &mut self,
        kind: &str,
        part: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.items.iter().find(|i| i.kind == kind).map(|i| i.id) else {
            return false;
        };
        self.open_item(id, window, cx);
        self.show_part(part, cx);
        true
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        let sidebar = self.settings.sidebar_visible;
        let size = window.viewport_size();
        // Card: 8 of margin on each side (the sidebar takes the left one) and a 1 px border.
        let width = f32::from(size.width) - if sidebar { SIDEBAR + 8.0 } else { 16.0 } - 2.0;
        let height = f32::from(size.height);

        let content = match &self.detail {
            Some(d) => self.render_detail(d, width, height, cx),
            None => div()
                .flex()
                .flex_col()
                .size_full()
                .when(self.overview.all > 0, |d| d.child(self.render_filters(cx)))
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .child(self.render_grid(width, height, cx)),
                )
                .into_any_element(),
        };
        let card = div()
            .id("card-main")
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(t.surface)
            .rounded(t.radius_lg())
            .border_1()
            .border_color(t.border)
            .when(t.glass, |d| d.shadow_md())
            .drag_over::<ExternalPaths>(move |s, _, _, _| s.border_color(t.accent))
            .on_drop(cx.listener(|this, p: &ExternalPaths, _, cx| {
                let paths = p.paths().to_vec();
                this.save_paths(&paths, cx)
            }))
            .child(self.render_toolbar(cx))
            .child(div().flex_1().min_h_0().child(content));

        let dialog = self.dialog.map(|d| {
            let body = match d {
                Dialog::Add => self.render_add(cx),
                Dialog::Settings => self.render_settings(cx),
            };
            div()
                .id("scrim")
                .absolute()
                .inset_0()
                .occlude()
                .bg(t.scrim)
                .flex()
                .justify_center()
                .items_start()
                .pt(px(84.0))
                .on_click(cx.listener(|this, _, w, cx| this.back(&Back, w, cx)))
                .child(
                    div()
                        .id("dialog")
                        .rounded(px(14.0))
                        .bg(t.overlay)
                        .border_1()
                        .border_color(t.border_strong)
                        .shadow_lg()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(body),
                )
        });

        let pill = |lead: AnyElement, text: SharedString| {
            div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .max_w(px(620.0))
                .px(px(14.0))
                .py(px(9.0))
                .rounded(px(10.0))
                .bg(t.overlay)
                .border_1()
                .border_color(t.border_strong)
                .shadow_lg()
                .text_size(px(TEXT_MD))
                .child(lead)
                .child(div().min_w_0().child(text))
        };
        let mut status: Vec<AnyElement> = Vec::new();
        if let Some((_, msg, bad)) = &self.toast {
            let lead = if *bad {
                icon(Icon::Info, 14.0, t.danger)
            } else {
                icon(Icon::Check, 14.0, t.success)
            };
            status.push(pill(lead.into_any_element(), msg.clone()).into_any_element());
        }
        if let Some((_, first)) = self.jobs.first() {
            let more = self.jobs.len() - 1;
            let text = if more > 0 {
                format!("{first}… and {more} more")
            } else {
                format!("{first}…")
            };
            status
                .push(pill(dot(t.accent, 8.0).into_any_element(), text.into()).into_any_element());
        }

        div()
            .id("workspace")
            .key_context("Workspace")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &CloseWindow, w, _| w.remove_window()))
            .on_action(cx.listener(|this, _: &FocusSearch, w, cx| {
                this.dialog = None;
                w.focus(&this.search.focus_handle(cx));
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &AddLink, w, cx| this.open_dialog(Dialog::Add, w, cx)))
            .on_action(cx.listener(|this, _: &OpenSettings, w, cx| {
                this.open_dialog(Dialog::Settings, w, cx)
            }))
            .on_action(cx.listener(Self::choose_files))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(Self::toggle_sidebar))
            // Not a key binding, which would also take the spaces typed in a text field.
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "space"
                    && this.focus.is_focused(w)
                    && let Some(p) = this.detail.as_ref().and_then(|d| d.player.clone())
                {
                    p.update(cx, |p, cx| p.toggle(cx));
                }
            }))
            .on_action(cx.listener(|this, _: &Next, w, cx| this.step(1, w, cx)))
            .on_action(cx.listener(|this, _: &Previous, w, cx| this.step(-1, w, cx)))
            .relative()
            .size_full()
            .flex()
            .bg(t.window_bg)
            .font_family(FONT_UI)
            .text_color(t.text)
            .when(sidebar, |d| d.child(self.render_sidebar(cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .py(px(8.0))
                    .pr(px(8.0))
                    .when(!sidebar, |d| d.pl(px(8.0)))
                    .child(card),
            )
            .children(dialog)
            .when(!status.is_empty(), |d| {
                d.child(
                    div()
                        .absolute()
                        .bottom(px(22.0))
                        .left_0()
                        .right_0()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(8.0))
                        .children(status),
                )
            })
    }
}

fn capitalized(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}
