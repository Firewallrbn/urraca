//! Controls shared with Aula, another app by the same author: icons, buttons, segmented control,
//! toggle, settings rows.

use std::rc::Rc;

use gpui::{
    AnyElement, App, ClickEvent, ElementId, FontWeight, Hsla, IntoElement, ParentElement,
    RenderOnce, SharedString, Styled, Window, div, prelude::*, px, svg,
};

use crate::theme::{TEXT_MD, TEXT_SM, TEXT_XS, Theme};

pub type ClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

// ---------------------------------------------------------------- icons

type SelectHandler = Rc<dyn Fn(&usize, &mut Window, &mut App)>;
type ToggleHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    ArrowLeft,
    Check,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    Copy,
    Folder,
    HardDrive,
    House,
    Info,
    PanelLeft,
    Plus,
    Search,
    Settings,
    Sparkles,
    Trash,
    Upload,
    X,
    Heart,
    Link,
    Image,
    Globe,
    Play,
    Pause,
    Volume,
    VolumeOff,
}

impl Icon {
    pub fn path(self) -> &'static str {
        match self {
            Icon::ArrowLeft => "icons/arrow-left.svg",
            Icon::Check => "icons/check.svg",
            Icon::ChevronDown => "icons/chevron-down.svg",
            Icon::ChevronLeft => "icons/chevron-left.svg",
            Icon::ChevronRight => "icons/chevron-right.svg",
            Icon::Copy => "icons/copy.svg",
            Icon::Folder => "icons/folder.svg",
            Icon::HardDrive => "icons/hard-drive.svg",
            Icon::House => "icons/house.svg",
            Icon::Info => "icons/info.svg",
            Icon::PanelLeft => "icons/panel-left.svg",
            Icon::Plus => "icons/plus.svg",
            Icon::Search => "icons/search.svg",
            Icon::Settings => "icons/settings.svg",
            Icon::Sparkles => "icons/sparkles.svg",
            Icon::Trash => "icons/trash.svg",
            Icon::Upload => "icons/upload.svg",
            Icon::X => "icons/x.svg",
            Icon::Heart => "icons/heart.svg",
            Icon::Link => "icons/link.svg",
            Icon::Image => "icons/image.svg",
            Icon::Globe => "icons/globe.svg",
            Icon::Play => "icons/play.svg",
            Icon::Pause => "icons/pause.svg",
            Icon::Volume => "icons/volume-2.svg",
            Icon::VolumeOff => "icons/volume-x.svg",
        }
    }
}

pub fn icon(i: Icon, size: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(i.path())
        .size(px(size))
        .flex_none()
        .text_color(color)
}

// ---------------------------------------------------------------- buttons

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Ghost,
    Danger,
}

#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icon: Option<Icon>,
    kind: ButtonKind,
    small: bool,
    selected: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

pub fn button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    Button {
        id: id.into(),
        label: Some(label.into()),
        icon: None,
        kind: ButtonKind::Secondary,
        small: false,
        selected: false,
        disabled: false,
        on_click: None,
    }
}

pub fn icon_button(id: impl Into<ElementId>, i: Icon) -> Button {
    Button {
        id: id.into(),
        label: None,
        icon: Some(i),
        kind: ButtonKind::Ghost,
        small: false,
        selected: false,
        disabled: false,
        on_click: None,
    }
}

impl Button {
    pub fn icon(mut self, i: Icon) -> Self {
        self.icon = Some(i);
        self
    }
    pub fn kind(mut self, k: ButtonKind) -> Self {
        self.kind = k;
        self
    }
    pub fn primary(self) -> Self {
        self.kind(ButtonKind::Primary)
    }
    pub fn danger(self) -> Self {
        self.kind(ButtonKind::Danger)
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    pub fn selected(mut self, s: bool) -> Self {
        self.selected = s;
        self
    }
    pub fn disabled(mut self, d: bool) -> Self {
        self.disabled = d;
        self
    }
    pub fn on_click(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Button {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let h = if self.small { px(24.0) } else { px(28.0) };
        let icon_only = self.label.is_none();
        let (bg, fg, border, hover) = match self.kind {
            ButtonKind::Primary => (t.accent, t.on_accent, t.accent, t.accent_hover),
            ButtonKind::Secondary => (t.control_bg, t.text, t.control_border, t.elevated_hover),
            ButtonKind::Ghost => (
                gpui::transparent_black(),
                t.text_secondary,
                gpui::transparent_black(),
                t.hover,
            ),
            ButtonKind::Danger => (
                t.danger_soft,
                t.danger,
                t.danger_soft,
                t.danger.opacity(0.24),
            ),
        };
        let (bg, fg) = if self.selected {
            (t.accent_soft, t.accent)
        } else {
            (bg, fg)
        };
        let mut el = div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .gap(px(6.0))
            .h(h)
            .rounded(px(7.0))
            .border_1()
            .border_color(border)
            .bg(bg)
            .text_color(fg)
            .text_size(px(if self.small { TEXT_SM } else { TEXT_MD }))
            .font_weight(FontWeight::MEDIUM);
        el = if icon_only {
            el.w(h)
        } else {
            el.px(px(if self.small { 8.0 } else { 11.0 }))
        };
        if let Some(i) = self.icon {
            el = el.child(icon(i, if self.small { 13.0 } else { 15.0 }, fg));
        }
        if let Some(l) = self.label {
            el = el.child(l);
        }
        if self.disabled {
            return el.opacity(0.45);
        }
        el = el
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .active(move |s| s.opacity(0.85));
        if let Some(f) = self.on_click {
            el = el.on_click(move |e, w, cx| f(e, w, cx));
        }
        el
    }
}

// ---------------------------------------------------------------- segmented control

#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    options: Vec<SharedString>,
    selected: usize,
    on_select: Option<SelectHandler>,
}

pub fn segmented(id: impl Into<ElementId>, selected: usize) -> Segmented {
    Segmented {
        id: id.into(),
        options: Vec::new(),
        selected,
        on_select: None,
    }
}

impl Segmented {
    pub fn option(mut self, label: impl Into<SharedString>) -> Self {
        self.options.push(label.into());
        self
    }
    pub fn on_select(mut self, f: impl Fn(&usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_select = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Segmented {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .p(px(2.0))
            .gap(px(2.0))
            .rounded(px(8.0))
            .bg(t.elevated)
            .border_1()
            .border_color(t.border)
            .children(self.options.into_iter().enumerate().map(|(i, label)| {
                let on = i == self.selected;
                let f = self.on_select.clone();
                let fg = if on { t.on_accent } else { t.text_secondary };
                div()
                    .id(i)
                    .flex()
                    .items_center()
                    .gap(px(5.0))
                    .h(px(24.0))
                    .px(px(10.0))
                    .rounded(px(6.0))
                    .text_size(px(TEXT_SM))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(fg)
                    .when(on, |d| d.bg(t.accent))
                    .when(!on, |d| d.cursor_pointer().hover(|s| s.bg(t.hover)))
                    .child(label)
                    .on_click(move |_, w, cx| {
                        if let Some(f) = &f {
                            f(&i, w, cx)
                        }
                    })
            }))
    }
}

// ---------------------------------------------------------------- toggle

#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    on_toggle: Option<ToggleHandler>,
}

pub fn toggle(id: impl Into<ElementId>, on: bool) -> Toggle {
    Toggle {
        id: id.into(),
        on,
        on_toggle: None,
    }
}

impl Toggle {
    pub fn on_toggle(mut self, f: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_toggle = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = *Theme::get(cx);
        let on = self.on;
        let f = self.on_toggle;
        div()
            .id(self.id)
            .flex()
            .flex_none()
            .items_center()
            .w(px(34.0))
            .h(px(20.0))
            .p(px(2.0))
            .rounded_full()
            .cursor_pointer()
            .bg(if on { t.accent } else { t.active })
            .when(on, |d| d.justify_end())
            .child(
                div()
                    .size(px(16.0))
                    .rounded_full()
                    .bg(gpui::white())
                    .shadow_sm(),
            )
            .on_click(move |_, w, cx| {
                if let Some(f) = &f {
                    f(&!on, w, cx)
                }
            })
    }
}

// ---------------------------------------------------------------- small pieces

pub fn kbd(text: impl Into<SharedString>, cx: &App) -> impl IntoElement {
    let t = Theme::get(cx);
    div()
        .flex_none()
        .px(px(5.0))
        .h(px(18.0))
        .flex()
        .items_center()
        .rounded(px(4.0))
        .bg(t.keycap)
        .text_size(px(TEXT_XS))
        .text_color(t.text_muted)
        .child(text.into())
}

pub fn dot(color: Hsla, size: f32) -> impl IntoElement {
    div().flex_none().size(px(size)).rounded_full().bg(color)
}

/// Card with rows separated by lines, like macOS settings.
pub fn settings_group(title: Option<&str>, rows: Vec<AnyElement>, cx: &App) -> impl IntoElement {
    let t = *Theme::get(cx);
    let n = rows.len();
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .when_some(
            title.map(|s| SharedString::from(s.to_string())),
            |d, title| {
                d.child(
                    div()
                        .px(px(2.0))
                        .text_size(px(TEXT_MD))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text)
                        .child(title),
                )
            },
        )
        .child(
            div()
                .flex()
                .flex_col()
                .rounded(px(10.0))
                .bg(t.elevated)
                .border_1()
                .border_color(t.border)
                .children(rows.into_iter().enumerate().map(move |(i, r)| {
                    div()
                        .when(i + 1 < n, |d| d.border_b_1().border_color(t.divider))
                        .child(r)
                })),
        )
}

pub fn setting_row(
    title: impl Into<SharedString>,
    description: Option<&str>,
    control: impl IntoElement,
    cx: &App,
) -> AnyElement {
    let t = *Theme::get(cx);
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.0))
        .min_h(px(44.0))
        .px(px(14.0))
        .py(px(8.0))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(TEXT_MD))
                        .text_color(t.text)
                        .child(title.into()),
                )
                .when_some(
                    description.map(|s| SharedString::from(s.to_string())),
                    |d, desc| {
                        d.child(
                            div()
                                .text_size(px(TEXT_SM))
                                .text_color(t.text_muted)
                                .child(desc),
                        )
                    },
                ),
        )
        .child(control)
        .into_any_element()
}

/// Thin vertical line for toolbars.
pub fn vsep(cx: &App) -> impl IntoElement {
    div()
        .w(px(1.0))
        .h(px(18.0))
        .mx(px(4.0))
        .bg(Theme::get(cx).divider)
}
