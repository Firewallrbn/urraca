//! Saves a live page: screenshots, its code and its design values.

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use base64::Engine;
use serde_json::{Value, json};

use crate::{cdp::Browser, store::AssetInput};

const WIDTH: u32 = 1440;
const HEIGHT: u32 = 900;
/// Metal cannot show a taller image at once, and longer pages add little.
const MAX_FULL: u32 = 16_000;
const MAX_SECTIONS: usize = 8;
/// Screens share this much, and join in the middle of it: text that slides into place near an
/// edge would otherwise be cut, doubled or lost.
const OVERLAP: u32 = 160;

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Ask the page for its dark version.
    pub dark: bool,
}

pub struct Captured {
    pub url: String,
    pub title: String,
    pub description: String,
    pub assets: Vec<AssetInput>,
    /// Parts that could not be saved. The capture is still good without them.
    pub warnings: Vec<String>,
}

pub fn check_url(url: &str) -> Result<url::Url> {
    let with_scheme = if url.contains("://") {
        url.to_string()
    } else {
        format!("https://{url}")
    };
    let u = url::Url::parse(&with_scheme).with_context(|| format!("not a link: {url}"))?;
    if !matches!(u.scheme(), "http" | "https") || u.host_str().is_none() {
        bail!("not a web link: {url}");
    }
    Ok(u)
}

/// Opens the page and waits until it is quiet.
pub fn open(b: &mut Browser, url: &str, dark: bool) -> Result<()> {
    for m in ["Page.enable", "Network.enable", "DOM.enable", "CSS.enable"] {
        b.call(m, json!({}))?;
    }
    metrics(b, 2, HEIGHT)?;
    b.call(
        "Emulation.setEmulatedMedia",
        json!({"features": [
            {"name": "prefers-reduced-motion", "value": "reduce"},
            {"name": "prefers-color-scheme", "value": if dark { "dark" } else { "light" }},
        ]}),
    )?;
    let nav = b.call("Page.navigate", json!({"url": url}))?;
    if let Some(e) = nav["errorText"].as_str().filter(|e| !e.is_empty()) {
        if e.contains("RESPONSE_CODE") || e.contains("BLOCKED") {
            bail!("{}", blocked(url, "it answered with an error"));
        }
        bail!("could not open {url}: {e}");
    }
    let frame = nav["frameId"].clone();
    let loaded = |v: &Value| v["method"] == "Page.loadEventFired";
    if !b.events.iter().any(loaded) {
        b.pump(Duration::from_secs(25), loaded)?;
    }
    // Quiet means nothing arrived from the network for a moment.
    for _ in 0..12 {
        let busy = b.pump(Duration::from_millis(500), |v| {
            v["method"]
                .as_str()
                .is_some_and(|m| m == "Network.responseReceived")
        })?;
        if !busy {
            break;
        }
    }
    let status = b
        .events
        .iter()
        .rfind(|e| {
            e["method"] == "Network.responseReceived"
                && e["params"]["type"] == "Document"
                && e["params"]["frameId"] == frame
        })
        .and_then(|e| e["params"]["response"]["status"].as_i64())
        .unwrap_or(200);
    let title = b.eval("document.title")?;
    let wall = title.as_str().is_some_and(|t| {
        let t = t.to_lowercase();
        t.starts_with("just a moment") || t.contains("attention required")
    });
    if status >= 400 || wall {
        bail!("{}", blocked(url, &format!("status {status}")));
    }
    Ok(())
}

fn blocked(url: &str, why: &str) -> String {
    format!(
        "{url} did not let the private browser in ({why}). Open it in the user's own browser, \
         take the screenshots there and save them with `uiplace add <files> --url {url} --website`"
    )
}

fn metrics(b: &mut Browser, scale: u32, height: u32) -> Result<()> {
    b.call(
        "Emulation.setDeviceMetricsOverride",
        json!({"width": WIDTH, "height": height, "deviceScaleFactor": scale, "mobile": false}),
    )?;
    Ok(())
}

pub fn capture(url: &str, opts: Options) -> Result<Captured> {
    let url = check_url(url)?.to_string();
    let mut b = Browser::launch()?;
    open(&mut b, &url, opts.dark)?;
    let mut warnings = Vec::new();

    b.eval(HELPERS)?;
    // Down the page once, joining what each screen shows when it has finished moving.
    metrics(&mut b, 1, HEIGHT)?;
    let full = full_page(&mut b);
    let layout = b.eval(SECTIONS)?;

    // The cover, back at the top and at double size.
    metrics(&mut b, 2, HEIGHT)?;
    b.eval("window.__uiplace.top()")?;
    wait_until_still(&mut b, Duration::from_secs(5))?;
    let info = b.eval(INFO)?;
    let hero = clean_shot(&mut b)?;
    let mut assets = vec![AssetInput::image("main", hero)];

    match full {
        Ok(img) if img.height() > HEIGHT + 100 => {
            assets.push(AssetInput::image("full", png(&img)?));
            for r in layout["sections"].as_array().into_iter().flatten() {
                let y = r["y"].as_f64().unwrap_or(0.0).max(0.0) as u32;
                let h = r["h"].as_f64().unwrap_or(0.0) as u32;
                if y.saturating_add(120) > img.height() {
                    continue;
                }
                let part = img.crop_imm(0, y, img.width(), h.min(img.height() - y));
                if is_blank(&part) {
                    continue;
                }
                assets.push(AssetInput::image("section", png(&part)?));
                if assets.len() >= MAX_SECTIONS + 2 {
                    break;
                }
            }
        }
        Ok(_) => {}
        Err(e) => warnings.push(format!("full page: {e}")),
    }

    match b.eval(DESIGN) {
        Ok(v) => assets.push(AssetInput::file(
            "design",
            "json",
            serde_json::to_vec_pretty(&v)?,
        )),
        Err(e) => warnings.push(format!("design values: {e}")),
    }
    let styles = stylesheets(&mut b);
    if !styles.is_empty() {
        assets.push(AssetInput::file("styles", "css", styles.into_bytes()));
    }
    match b.eval(HTML) {
        Ok(v) => assets.push(AssetInput::file(
            "page",
            "html",
            v.as_str().unwrap_or_default().as_bytes().to_vec(),
        )),
        Err(e) => warnings.push(format!("page code: {e}")),
    }
    match b.call("Page.captureSnapshot", json!({"format": "mhtml"})) {
        Ok(v) => assets.push(AssetInput::file(
            "offline",
            "mhtml",
            v["data"].as_str().unwrap_or_default().as_bytes().to_vec(),
        )),
        Err(e) => warnings.push(format!("offline copy: {e}")),
    }

    let text = |k: &str| info[k].as_str().unwrap_or_default().trim().to_string();
    Ok(Captured {
        url,
        title: text("title"),
        description: text("description"),
        assets,
        warnings,
    })
}

fn png(img: &image::DynamicImage) -> Result<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png)?;
    Ok(out.into_inner())
}

/// Photographs the page one screen at a time and joins the pieces. Unlike a single tall shot,
/// this gets the parts that a page only draws, or only animates in, while they are on screen.
fn full_page(b: &mut Browser) -> Result<image::DynamicImage> {
    let mut page = image::RgbaImage::new(WIDTH, 0);
    let end = Instant::now() + Duration::from_secs(60);
    let mut y = 0;
    loop {
        let at = b.eval(&format!("window.__uiplace.go({y})"))?;
        wait_until_still(b, Duration::from_millis(2600))?;
        // Late effects and pop-ups that opened meanwhile.
        if b.eval("window.__uiplace.finish()")? == true {
            b.pump(Duration::from_millis(250), |_| false)?;
        }
        let tile = image::load_from_memory(&clean_shot(b)?)?.to_rgba8();
        let top = at["y"].as_f64().unwrap_or(0.0).round() as u32;
        // Read again: pages grow and shrink as they load.
        let total = b.eval("window.__uiplace.height()")?.as_f64().unwrap_or(0.0) as u32;
        let bottom = top.saturating_add(tile.height()).min(MAX_FULL);
        if bottom > page.height() {
            // Rows go one after another in memory, so a taller page only needs more at the end.
            let mut pixels = page.into_raw();
            pixels.resize(WIDTH as usize * bottom as usize * 4, 0);
            page = image::RgbaImage::from_raw(WIDTH, bottom, pixels).context("page too large")?;
        }
        let skip = if top == 0 { 0 } else { OVERLAP / 2 }.min(tile.height());
        let part = image::imageops::crop_imm(&tile, 0, skip, WIDTH, tile.height() - skip);
        image::imageops::replace(&mut page, &*part, 0, (top + skip) as i64);
        // `top < y` means the page would not scroll any further.
        if bottom >= total.min(MAX_FULL) || top < y || Instant::now() > end {
            break;
        }
        y = top + HEIGHT - OVERLAP;
    }
    let img = image::DynamicImage::ImageRgba8(page);
    let keep = without_empty_end(&img);
    Ok(img.crop_imm(0, 0, WIDTH, keep))
}

/// A picture of the screen, taken again if a pop-up opened right before it.
fn clean_shot(b: &mut Browser) -> Result<Vec<u8>> {
    let mut picture = shot(b, json!({"format": "png"}))?;
    for _ in 0..3 {
        if b.eval("window.__uiplace.clean()")? != true {
            break;
        }
        b.pump(Duration::from_millis(400), |_| false)?;
        picture = shot(b, json!({"format": "png"}))?;
    }
    Ok(picture)
}

/// Waits until two looks in a row are the same. Video and endless loops stop at `limit`.
fn wait_until_still(b: &mut Browser, limit: Duration) -> Result<()> {
    let end = Instant::now() + limit;
    b.eval("window.__uiplace.ready()")?;
    let mut last = look(b)?;
    let mut same = 0;
    while Instant::now() < end {
        b.pump(Duration::from_millis(220), |_| false)?;
        let now = look(b)?;
        same = if moved(&last, &now) { 0 } else { same + 1 };
        if same == 2 {
            break;
        }
        last = now;
    }
    Ok(())
}

/// A small, quick picture of the screen, only to compare.
fn look(b: &mut Browser) -> Result<image::GrayImage> {
    let clip = b.eval(
        "({x: scrollX, y: scrollY, width: innerWidth, height: innerHeight, scale: 0.2 / devicePixelRatio})",
    )?;
    let bytes = shot(b, json!({"format": "jpeg", "quality": 60, "clip": clip}))?;
    Ok(image::load_from_memory(&bytes)?.to_luma8())
}

/// A blinking cursor or a counter does not count as movement.
fn moved(a: &image::GrayImage, b: &image::GrayImage) -> bool {
    if a.dimensions() != b.dimensions() {
        return true;
    }
    let changed = a
        .as_raw()
        .iter()
        .zip(b.as_raw())
        .filter(|(x, y)| x.abs_diff(**y) > 10)
        .count();
    changed * 250 > a.as_raw().len()
}

/// Where the page really ends, without a long flat stretch after the footer.
fn without_empty_end(img: &image::DynamicImage) -> u32 {
    let rgb = img.to_rgb8();
    let flat = |y: u32| {
        let first = rgb.get_pixel(0, y).0;
        (0..rgb.width())
            .step_by(4)
            .all(|x| (0..3).all(|i| rgb.get_pixel(x, y).0[i].abs_diff(first[i]) < 5))
    };
    let mut end = rgb.height();
    while end > HEIGHT && flat(end - 1) {
        end -= 1;
    }
    if rgb.height() - end > 200 {
        end + 40
    } else {
        rgb.height()
    }
}

fn shot(b: &mut Browser, params: Value) -> Result<Vec<u8>> {
    let r = b.call("Page.captureScreenshot", params)?;
    let data = r["data"].as_str().context("empty screenshot")?;
    Ok(base64::engine::general_purpose::STANDARD.decode(data)?)
}

/// Nearly one single color: a section that never drew anything.
fn is_blank(img: &image::DynamicImage) -> bool {
    let s = img.thumbnail_exact(64, 64).to_luma8();
    let (min, max) = s
        .as_raw()
        .iter()
        .fold((255u8, 0u8), |(a, b), v| (a.min(*v), b.max(*v)));
    max - min < 6
}

fn stylesheets(b: &mut Browser) -> String {
    let sheets: Vec<(String, String)> = b
        .events
        .iter()
        .filter(|e| e["method"] == "CSS.styleSheetAdded")
        .map(|e| &e["params"]["header"])
        .filter(|h| h["origin"] == "regular")
        .filter_map(|h| {
            Some((
                h["styleSheetId"].as_str()?.to_string(),
                h["sourceURL"].as_str().unwrap_or_default().to_string(),
            ))
        })
        .collect();
    let mut out = String::new();
    for (id, src) in sheets {
        // Sheets that were removed meanwhile no longer answer.
        let Ok(r) = b.call("CSS.getStyleSheetText", json!({"styleSheetId": id})) else {
            continue;
        };
        let text = r["text"].as_str().unwrap_or_default();
        if !text.trim().is_empty() {
            out += &format!(
                "/* {} */\n{}\n\n",
                src.replace("*/", ""),
                absolute_urls(text, &src)
            );
        }
    }
    out
}

/// `url(../a.png)` in a sheet is relative to that sheet, which will no longer be there.
fn absolute_urls(css: &str, base: &str) -> String {
    let Ok(base) = url::Url::parse(base) else {
        return css.to_string();
    };
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("url(") {
        out += &rest[..i + 4];
        rest = &rest[i + 4..];
        let Some(end) = rest.find(')') else { break };
        let raw = rest[..end].trim().trim_matches(['"', '\'']);
        if raw.is_empty() || raw.starts_with('#') || raw.starts_with("data:") {
            out += &rest[..end];
        } else {
            match base.join(raw) {
                Ok(u) => out += &format!("\"{u}\""),
                Err(_) => out += &rest[..end],
            }
        }
        rest = &rest[end..];
    }
    out + rest
}

/// Installed in the page once. `clean` runs again before every picture, because many pop-ups
/// open some seconds later or after the first scroll.
const HELPERS: &str = include_str!("js/helpers.js");

const INFO: &str = include_str!("js/info.js");

const SECTIONS: &str = include_str!("js/sections.js");

/// The values a designer would write down, most used first.
const DESIGN: &str = include_str!("js/design.js");

/// The page as it is now, without scripts, with full links and pointing at the saved styles.
const HTML: &str = include_str!("js/page.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_links_become_absolute() {
        let css =
            "a{background:url(../i/a.png)}b{src:url('/f.woff2')}c{x:url(data:abc)}d{y:url(#g)}";
        assert_eq!(
            absolute_urls(css, "https://x.com/css/m.css"),
            "a{background:url(\"https://x.com/i/a.png\")}b{src:url(\"https://x.com/f.woff2\")}c{x:url(data:abc)}d{y:url(#g)}"
        );
    }

    #[test]
    fn a_long_flat_end_is_cut() {
        let page = |footer: u32| {
            image::DynamicImage::ImageRgb8(image::RgbImage::from_fn(400, 3000, |x, y| {
                if y < footer && x > 100 {
                    image::Rgb([20, 20, 20])
                } else {
                    image::Rgb([250, 250, 250])
                }
            }))
        };
        assert_eq!(without_empty_end(&page(2000)), 2040);
        assert_eq!(without_empty_end(&page(2900)), 3000);
    }

    #[test]
    fn a_blinking_cursor_is_not_movement() {
        let a = image::GrayImage::new(288, 180);
        let mut b = a.clone();
        for y in 0..5 {
            b.put_pixel(10, y, image::Luma([255]));
        }
        assert!(!moved(&a, &b));
        for p in b.pixels_mut().take(5000) {
            p.0 = [255];
        }
        assert!(moved(&a, &b));
    }

    #[test]
    fn only_web_links() {
        assert_eq!(
            check_url("linear.app").unwrap().as_str(),
            "https://linear.app/"
        );
        assert!(check_url("file:///etc/passwd").is_err());
        assert!(check_url("javascript:alert(1)").is_err());
    }
}
