//! Only with the feature `demo`: `UIPLACE_DEMO=<folder>` walks through the app and saves pictures of
//! its window.

use std::time::Duration;

use gpui::{App, AsyncApp, Keystroke, Window, WindowHandle};

use crate::workspace::Workspace;

pub fn run_if_asked(ws: WindowHandle<Workspace>, cx: &mut App) {
    let Some(out) = std::env::var_os("UIPLACE_DEMO").map(std::path::PathBuf::from) else {
        return;
    };
    let _ = std::fs::create_dir_all(&out);
    // macOS stops redrawing a covered window, so keep it in front.
    let _ = ws.update(cx, |_, window, _| float_on_top(window));
    cx.spawn(async move |cx| {
        let exec = cx.background_executor().clone();
        let wait = |ms| exec.timer(Duration::from_millis(ms));
        let snap = |name: &str, cx: &mut AsyncApp| {
            let path = out.join(format!("{name}.png"));
            let r = ws.update(cx, |_, window, _| capture(window, &path));
            if !matches!(r, Ok(Ok(()))) {
                eprintln!("{name}: {r:?}");
            }
        };
        let key = |k: &str, cx: &mut AsyncApp| {
            let _ = gpui::AnyWindowHandle::from(ws).update(cx, |_, window, cx| {
                window.dispatch_keystroke(Keystroke::parse(k).unwrap(), cx)
            });
        };
        wait(1200).await;
        snap("1-grid", cx);
        key("cmd-k", cx);
        for c in "neon".chars() {
            key(&c.to_string(), cx);
        }
        wait(500).await;
        snap("2-search", cx);
        key("escape", cx);
        wait(200).await;
        let _ = ws.update(cx, |w, window, cx| w.demo_open(0, window, cx));
        wait(1200).await;
        snap("3-detail", cx);
        for i in 0..8 {
            let _ = ws.update(cx, |w, window, cx| w.demo_open(i, window, cx));
            wait(120).await;
        }
        let website = ws
            .update(cx, |w, window, cx| {
                w.demo_open_kind("website", 1, window, cx)
            })
            .unwrap_or(false);
        if website {
            wait(1500).await;
            snap("4-website", cx);
        }
        let video = ws
            .update(cx, |w, window, cx| w.demo_open_kind("video", 0, window, cx))
            .unwrap_or(false);
        if video {
            wait(1500).await;
            snap("7-video", cx);
        }
        key("escape", cx);
        wait(200).await;
        key("cmd-n", cx);
        wait(400).await;
        snap("5-add", cx);
        key("escape", cx);
        key("cmd-,", cx);
        wait(400).await;
        snap("6-settings", cx);
        let _ = cx.update(|cx| cx.quit());
    })
    .detach();
}

fn float_on_top(window: &Window) {
    use objc::{msg_send, runtime::Object, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        return;
    };
    let view = h.ns_view.as_ptr() as *mut Object;
    // SAFETY: the view belongs to this window and this is the main thread.
    unsafe {
        let ns_window: *mut Object = msg_send![view, window];
        if !ns_window.is_null() {
            // On every desktop, also over a full screen app.
            let _: () = msg_send![ns_window, setCollectionBehavior: (1usize | 256usize)];
            let _: () = msg_send![ns_window, setLevel: 3isize];
            let _: () = msg_send![ns_window, orderFrontRegardless];
        }
    }
}

fn capture(window: &Window, path: &std::path::Path) -> anyhow::Result<()> {
    use core_graphics::{
        geometry::{CGPoint, CGRect, CGSize},
        window::{
            create_image, kCGWindowImageBestResolution, kCGWindowImageBoundsIgnoreFraming,
            kCGWindowListOptionIncludingWindow,
        },
    };
    use objc::{msg_send, runtime::Object, sel, sel_impl};
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = HasWindowHandle::window_handle(window)
        .map_err(|e| anyhow::anyhow!("no window handle: {e:?}"))?;
    let RawWindowHandle::AppKit(h) = handle.as_raw() else {
        anyhow::bail!("not an AppKit window");
    };
    let view = h.ns_view.as_ptr() as *mut Object;
    // SAFETY: the view belongs to this window and this is the main thread. A message to a null
    // window answers zero.
    let number: isize = unsafe {
        let win: *mut Object = msg_send![view, window];
        msg_send![win, windowNumber]
    };
    anyhow::ensure!(number > 0, "the window is not on screen");
    let null = CGRect::new(
        &CGPoint::new(f64::INFINITY, f64::INFINITY),
        &CGSize::new(0.0, 0.0),
    );
    let img = create_image(
        null,
        kCGWindowListOptionIncludingWindow,
        number as u32,
        kCGWindowImageBoundsIgnoreFraming | kCGWindowImageBestResolution,
    )
    .ok_or_else(|| anyhow::anyhow!("could not read the window"))?;
    let (w, h, bpr) = (img.width(), img.height(), img.bytes_per_row());
    anyhow::ensure!(img.bits_per_pixel() == 32, "unexpected picture format");
    let data = img.data();
    let bytes = data.bytes();
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let row = &bytes[y * bpr..y * bpr + w * 4];
        for px in row.chunks_exact(4) {
            // premultiplied BGRA to RGBA
            let a = px[3] as u32;
            let un = |c: u8| {
                (c as u32 * 255 + a / 2)
                    .checked_div(a)
                    .map_or(0, |v| v.min(255) as u8)
            };
            rgba.extend_from_slice(&[un(px[2]), un(px[1]), un(px[0]), px[3]]);
        }
    }
    image::RgbaImage::from_raw(w as u32, h as u32, rgba)
        .ok_or_else(|| anyhow::anyhow!("bad image size"))?
        .save(path)?;
    Ok(())
}
