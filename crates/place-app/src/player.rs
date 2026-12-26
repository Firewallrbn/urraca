//! Plays a video inside the window. The system decodes it, and each picture goes straight from
//! its memory to the screen as a GPUI surface, without being copied.

use std::{path::Path, time::Duration};

use anyhow::{Context as _, Result};
use core_foundation::base::TCFType;
use core_video::pixel_buffer::{CVPixelBuffer, CVPixelBufferRef};
use gpui::{
    App, Bounds, Context, Entity, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels,
    Point, Render, WeakEntity, Window, canvas, div, prelude::*, px, surface,
};
use objc2::{AnyThread, MainThreadMarker, rc::Retained, runtime::AnyObject};
use objc2_av_foundation::{
    AVPlayer, AVPlayerItem, AVPlayerItemStatus, AVPlayerItemVideoOutput,
    AVVideoColorPrimaries_ITU_R_709_2, AVVideoColorPrimariesKey, AVVideoColorPropertiesKey,
    AVVideoTransferFunction_ITU_R_709_2, AVVideoTransferFunctionKey,
    AVVideoYCbCrMatrix_ITU_R_601_4, AVVideoYCbCrMatrixKey,
};
use objc2_core_foundation::CFString;
use objc2_core_media::{CMTime, kCMTimeZero};
use objc2_core_video::{
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey,
    kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};

use crate::{
    theme::{TEXT_SM, Theme},
    ui::{Icon, icon_button},
};

/// Height of the controls under the picture.
pub const CONTROLS: f32 = 40.0;
/// Short enough to never miss a picture of a 60 fps video.
const TICK: Duration = Duration::from_millis(8);
const IDLE_TICK: Duration = Duration::from_millis(60);

pub struct Player {
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    output: Retained<AVPlayerItemVideoOutput>,
    frame: Option<CVPixelBuffer>,
    /// The file is gone or damaged.
    failed: bool,
    seconds: f64,
    playing: bool,
    muted: bool,
    /// Where the timeline was drawn, to turn a click into a moment.
    timeline: Bounds<Pixels>,
}

impl Player {
    /// Starts at once, without sound and in a loop, like the sites these videos come from.
    pub fn open(path: &Path, duration_ms: u32, cx: &mut App) -> Result<Entity<Self>> {
        let main = MainThreadMarker::new().context("videos play from the main thread")?;
        let path = path.to_str().context("the file name is not valid text")?;
        // SAFETY: plain calls on objects owned here, on the main thread, and the settings are of
        // the types that `AVVideoSettings.h` asks for.
        let (player, item, output) = unsafe {
            let url = NSURL::fileURLWithPath(&NSString::from_str(path));
            let item = AVPlayerItem::playerItemWithURL(&url, main);
            let output = AVPlayerItemVideoOutput::initWithOutputSettings(
                AVPlayerItemVideoOutput::alloc(),
                Some(&*picture_format()?),
            );
            item.addOutput(&output);
            let player = AVPlayer::playerWithPlayerItem(Some(&item), main);
            player.setMuted(true);
            player.play();
            (player, item, output)
        };
        Ok(cx.new(|cx| {
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                // Ends when the player is closed.
                while let Ok(playing) = this.update(cx, |this, cx| this.tick(cx)) {
                    let wait = if playing { TICK } else { IDLE_TICK };
                    cx.background_executor().timer(wait).await;
                }
            })
            .detach();
            Self {
                player,
                item,
                output,
                failed: false,
                frame: None,
                seconds: f64::from(duration_ms) / 1000.0,
                playing: true,
                muted: true,
                timeline: Bounds::default(),
            }
        }))
    }

    /// Takes the next picture if there is one, so the window is only drawn again for new ones.
    fn tick(&mut self, cx: &mut Context<Self>) -> bool {
        // SAFETY: `itemTimeForDisplay` may be null, and the buffer comes with its own reference,
        // which `wrap_under_create_rule` takes over.
        unsafe {
            let now = self.player.currentTime();
            if self.output.hasNewPixelBufferForItemTime(now)
                && let Some(b) = self
                    .output
                    .copyPixelBufferForItemTime_itemTimeForDisplay(now, std::ptr::null_mut())
            {
                let raw = Retained::into_raw(b);
                self.frame = Some(CVPixelBuffer::wrap_under_create_rule(
                    raw as CVPixelBufferRef,
                ));
                cx.notify();
            }
            if !self.failed && self.item.status() == AVPlayerItemStatus::Failed {
                self.failed = true;
                self.playing = false;
                cx.notify();
            }
            // The player stops by itself at the end. Both times are "not a number" while loading,
            // and then neither comparison is true.
            let (at, end) = (now.seconds(), self.item.duration().seconds());
            if self.playing && self.player.rate() == 0.0 && at > 0.0 && at >= end - 0.1 {
                self.player.seekToTime(kCMTimeZero);
                self.player.play();
            }
        }
        self.playing
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.playing = !self.playing;
        // SAFETY: plain calls on an object owned here.
        unsafe {
            if self.playing {
                self.player.play()
            } else {
                self.player.pause()
            }
        }
        cx.notify();
    }

    fn toggle_sound(&mut self, cx: &mut Context<Self>) {
        self.muted = !self.muted;
        // SAFETY: a plain call on an object owned here.
        unsafe { self.player.setMuted(self.muted) };
        cx.notify();
    }

    fn go_to(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let width = f32::from(self.timeline.size.width).max(1.0);
        let part = (f32::from(at.x - self.timeline.origin.x) / width).clamp(0.0, 1.0);
        // SAFETY: plain calls on an object owned here.
        unsafe {
            let time = CMTime::with_seconds(self.seconds * f64::from(part), 600);
            self.player
                .seekToTime_toleranceBefore_toleranceAfter(time, kCMTimeZero, kCMTimeZero);
        }
        cx.notify();
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: a plain call on an object owned here.
        unsafe { self.player.pause() };
    }
}

/// The only format GPUI draws, with the color matrix its shader expects. Without this last part
/// the colors of most videos come out slightly wrong.
fn picture_format() -> Result<Retained<NSDictionary<NSString, AnyObject>>> {
    let missing = "this version of macOS cannot play the video";
    // SAFETY: these constants always exist in the macOS versions the app runs on, and Core
    // Foundation strings are also `NSString`s.
    unsafe {
        let text = |s: &'static CFString| &*(s as *const CFString as *const NSString);
        let object = |s: Option<&'static NSString>| -> Result<&'static AnyObject> {
            Ok(s.context(missing)?.as_ref())
        };
        let colors = NSDictionary::<NSString, AnyObject>::from_slices(
            &[
                AVVideoColorPrimariesKey.context(missing)?,
                AVVideoTransferFunctionKey.context(missing)?,
                AVVideoYCbCrMatrixKey.context(missing)?,
            ],
            &[
                object(AVVideoColorPrimaries_ITU_R_709_2)?,
                object(AVVideoTransferFunction_ITU_R_709_2)?,
                object(AVVideoYCbCrMatrix_ITU_R_601_4)?,
            ],
        );
        let format = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarFullRange);
        let yes = NSNumber::new_bool(true);
        let empty = NSDictionary::<NSString, AnyObject>::new();
        Ok(NSDictionary::from_slices(
            &[
                text(kCVPixelBufferPixelFormatTypeKey),
                text(kCVPixelBufferMetalCompatibilityKey),
                text(kCVPixelBufferIOSurfacePropertiesKey),
                AVVideoColorPropertiesKey.context(missing)?,
            ],
            &[
                format.as_ref() as &AnyObject,
                yes.as_ref(),
                empty.as_ref(),
                colors.as_ref(),
            ],
        ))
    }
}

/// 0:07, 12:40
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *Theme::get(cx);
        // SAFETY: a plain call on an object owned here.
        let now = unsafe { self.player.currentTime().seconds() };
        // "Not a number" until the file has loaded.
        let now = if now.is_finite() { now } else { 0.0 }.clamp(0.0, self.seconds);
        let part = (now / self.seconds.max(0.001)) as f32;
        let this = cx.entity().downgrade();
        let timeline = div()
            .id("timeline")
            .relative()
            .flex()
            .flex_1()
            .items_center()
            .h(px(20.0))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, e: &MouseDownEvent, _, cx| this.go_to(e.position, cx)),
            )
            .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) {
                    this.go_to(e.position, cx)
                }
            }))
            .child(
                div()
                    .w_full()
                    .h(px(4.0))
                    .rounded_full()
                    .bg(t.elevated_hover)
                    .child(
                        div()
                            .h_full()
                            .w(gpui::relative(part))
                            .rounded_full()
                            .bg(t.accent),
                    ),
            )
            .child(
                canvas(
                    move |bounds, _, cx| {
                        let _ = this.update(cx, |this, _| this.timeline = bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            );
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .id("screen")
                    .flex_1()
                    .min_h_0()
                    .bg(t.elevated)
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.toggle(cx)))
                    .when(self.failed, |d| {
                        d.flex()
                            .items_center()
                            .justify_center()
                            .text_color(t.text_muted)
                            .child("This video could not be played")
                    })
                    .children(
                        self.frame
                            .clone()
                            .map(|f| surface(f).size_full().object_fit(ObjectFit::Contain)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.0))
                    .h(px(CONTROLS))
                    .text_size(px(TEXT_SM))
                    .text_color(t.text_muted)
                    .child(
                        icon_button(
                            "play",
                            if self.playing {
                                Icon::Pause
                            } else {
                                Icon::Play
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle(cx))),
                    )
                    .child(timeline)
                    .child(format!("{} / {}", clock(now), clock(self.seconds)))
                    .child(
                        icon_button(
                            "sound",
                            if self.muted {
                                Icon::VolumeOff
                            } else {
                                Icon::Volume
                            },
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_sound(cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn writes_times() {
        assert_eq!(clock(6.6), "0:07");
        assert_eq!(clock(760.0), "12:40");
        assert_eq!(clock(-1.0), "0:00");
    }
}
