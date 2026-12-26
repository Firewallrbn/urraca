//! Turns any link into something to save: a picture, a gallery page or a live website.

use std::{
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Duration,
};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::{
    capture::{self, Options},
    cdp::Browser,
    post::{self, Media},
    store::{Added, AssetInput, Library, Meta, NewItem, Video, source_name},
    video,
};

const MAX_IMAGE: u64 = 60 * 1024 * 1024;
const MAX_VIDEO: u64 = 500 * 1024 * 1024;
const MAX_GALLERY: usize = 16;
/// Pictures taken from a video: enough to follow an animation.
const FRAMES: usize = 8;

/// Shared, so several files of one site use the same connection.
static AGENT: LazyLock<ureq::Agent> = LazyLock::new(|| {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(300)))
        .http_status_as_error(false)
        .build()
        .into()
});

#[derive(Debug, Clone, Serialize)]
pub struct Found {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub alt: String,
}

pub struct Saved {
    pub added: Added,
    pub warnings: Vec<String>,
}

/// Something ready to be added, and what could not be saved of it.
pub type Prepared = (NewItem, Vec<String>);

/// What a link leads to.
enum Fetched {
    Image(Vec<u8>),
    Video(tempfile::TempPath, &'static str),
    Other,
}

fn fetch(url: &str, referer: Option<&str>) -> Result<Fetched> {
    let mut req = AGENT.get(url).header(
        "Accept",
        "image/png,image/jpeg,image/webp,image/*;q=0.8,*/*;q=0.5",
    );
    if let Some(r) = referer {
        req = req.header("Referer", r);
    }
    let mut res = req
        .call()
        .with_context(|| format!("could not open {url}"))?;
    let kind = res
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_lowercase();
    if !res.status().is_success() {
        return Ok(Fetched::Other);
    }
    if kind.starts_with("image/") && !kind.contains("svg") {
        let mut bytes = Vec::new();
        res.body_mut()
            .as_reader()
            .take(MAX_IMAGE + 1)
            .read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_IMAGE {
            bail!("the image is larger than 60 MB");
        }
        return Ok(Fetched::Image(bytes));
    }
    let Some(ext) = video_kind(url, &kind)? else {
        return Ok(Fetched::Other);
    };
    // The decoder tells the format by the extension.
    let mut file = tempfile::Builder::new()
        .prefix("uiplace-")
        .suffix(&format!(".{ext}"))
        .tempfile()?;
    let size = std::io::copy(
        &mut res.body_mut().as_reader().take(MAX_VIDEO + 1),
        &mut file,
    )
    .context("the video did not download completely")?;
    if size > MAX_VIDEO {
        bail!("the video is larger than 500 MB");
    }
    file.flush()?;
    Ok(Fetched::Video(file.into_temp_path(), ext))
}

/// The extension for a video, `None` for anything else.
fn video_kind(url: &str, kind: &str) -> Result<Option<&'static str>> {
    let kind = kind.split(';').next().unwrap_or_default().trim();
    let named = || {
        url::Url::parse(url)
            .ok()
            .and_then(|u| video::extension(Path::new(u.path())))
    };
    Ok(match kind {
        "video/mp4" => Some("mp4"),
        "video/quicktime" => Some("mov"),
        "video/x-m4v" => Some("m4v"),
        // Some file hosts do not say what a file is.
        "application/octet-stream" | "binary/octet-stream" => named(),
        k if k.starts_with("video/") => {
            bail!("this kind of video ({k}) cannot be played here. Convert it to MP4 first")
        }
        _ => None,
    })
}

/// The bytes if the link is directly a picture, `None` if it is something else.
fn download_image(url: &str, referer: Option<&str>) -> Result<Option<Vec<u8>>> {
    Ok(match fetch(url, referer)? {
        Fetched::Image(b) => Some(b),
        _ => None,
    })
}

// ------------------------------------------------------------ pictures and videos

/// Something to look at: a picture already in memory, or a video on disk.
enum Piece {
    Image(Vec<u8>),
    Video(PathBuf, &'static str, Option<tempfile::TempPath>),
}

impl Piece {
    fn downloaded(path: tempfile::TempPath, ext: &'static str) -> Self {
        Piece::Video(path.to_path_buf(), ext, Some(path))
    }
}

/// The files to save. A video goes with some of its frames, and one of them is the cover when
/// the video comes first.
fn assets(pieces: Vec<Piece>) -> Result<Vec<AssetInput>> {
    let mut out = Vec::new();
    for p in pieces {
        match p {
            Piece::Image(b) => {
                let role = if out.is_empty() { "main" } else { "image" };
                out.push(AssetInput::image(role, b));
            }
            Piece::Video(path, ext, temp) => {
                let s = video::stills(&path, FRAMES)?;
                if out.is_empty() {
                    out.push(AssetInput::image("main", s.cover().to_vec()));
                }
                out.push(AssetInput::video(Video {
                    path,
                    ext,
                    width: s.width,
                    height: s.height,
                    duration_ms: s.duration_ms,
                    temp,
                }));
                out.extend(s.frames.into_iter().map(|f| AssetInput::image("frame", f)));
            }
        }
    }
    Ok(out)
}

fn item(mut pieces: Vec<Piece>, url: String, meta: Meta, force: bool) -> Result<NewItem> {
    let is_video = |p: &Piece| matches!(p, Piece::Video(..));
    let kind = if pieces.iter().any(is_video) {
        "video"
    } else {
        "image"
    };
    // Videos first, because the cover comes from the first piece.
    pieces.sort_by_key(|p| !is_video(p));
    Ok(NewItem {
        kind: kind.into(),
        url,
        assets: assets(pieces)?,
        meta,
        force,
    })
}

/// Whether a file looks like something that can be saved.
pub fn is_media(file: &Path) -> bool {
    const IMAGES: [&str; 8] = ["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"];
    video::extension(file).is_some()
        || file
            .extension()
            .is_some_and(|e| IMAGES.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

fn read_image(file: &Path) -> Result<Vec<u8>> {
    let read = || -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        std::fs::File::open(file)?
            .take(MAX_IMAGE + 1)
            .read_to_end(&mut bytes)?;
        Ok(bytes)
    };
    let bytes = read().with_context(|| format!("could not read {}", file.display()))?;
    if bytes.len() as u64 > MAX_IMAGE {
        bail!("{} is larger than 60 MB", file.display());
    }
    Ok(bytes)
}

/// Images and videos on disk, saved together as one item.
pub fn prepare_files(
    files: &[PathBuf],
    page: Option<&str>,
    website: bool,
    mut meta: Meta,
    force: bool,
) -> Result<Prepared> {
    let first = files.first().context("nothing to save")?;
    let url = match page {
        Some(u) => capture::check_url(u)?.to_string(),
        None => String::new(),
    };
    let mut pieces = Vec::new();
    for f in files {
        pieces.push(match video::extension(f) {
            Some(ext) => Piece::Video(f.clone(), ext, None),
            None => Piece::Image(read_image(f)?),
        });
    }
    if meta.title.is_none() {
        meta.title = first.file_stem().map(|s| s.to_string_lossy().into());
    }
    if !website {
        return Ok((item(pieces, url, meta, force)?, vec![]));
    }
    let new = NewItem {
        kind: "website".into(),
        url,
        assets: assets(pieces)?,
        meta,
        force,
    };
    Ok((new, vec![]))
}

/// The images and videos of a post on X.
fn prepare_post(id: &str, mut meta: Meta, force: bool) -> Result<Prepared> {
    let post = post::read(id)?;
    let total = post.media.len();
    let pieces: Vec<Piece> = std::thread::scope(|s| {
        let all: Vec<_> = post
            .media
            .iter()
            .map(|m| {
                s.spawn(|| match m {
                    Media::Photo(u) => best_download(u, &post.url).map(Piece::Image),
                    Media::Video(u) => match fetch(u, None) {
                        Ok(Fetched::Video(p, ext)) => Some(Piece::downloaded(p, ext)),
                        _ => None,
                    },
                })
            })
            .collect();
        all.into_iter()
            .filter_map(|h| h.join().ok().flatten())
            .collect()
    });
    if pieces.is_empty() {
        bail!("the images or video of this post did not download. Try again in a moment");
    }
    let warnings = missing(total - pieces.len());
    meta.title = meta.title.or(Some(post.title));
    if meta.title.as_ref() != Some(&post.text) {
        meta.description = meta.description.or(Some(post.text));
    }
    meta.author = meta.author.or(Some(post.author));
    Ok((item(pieces, post.url, meta, force)?, warnings))
}

fn missing(n: usize) -> Vec<String> {
    match n {
        0 => vec![],
        1 => vec!["1 file did not download".into()],
        n => vec![format!("{n} files did not download")],
    }
}

// ------------------------------------------------------------ gallery pages

/// Pages that show someone's pictures, where the pictures matter and not the page.
fn is_gallery(url: &str) -> bool {
    matches!(
        source_name(url).as_str(),
        "Pinterest" | "Behance" | "Dribbble"
    )
}

pub struct GalleryPage {
    pub title: String,
    pub author: String,
    pub images: Vec<Found>,
}

/// Large pictures on a page, biggest version of each, in page order.
pub fn page_images(url: &str) -> Result<GalleryPage> {
    let url = capture::check_url(url)?.to_string();
    let private = || -> Result<serde_json::Value> {
        let mut b = Browser::launch()?;
        capture::open(&mut b, &url, false)?;
        b.eval(IMAGES)
    };
    // Behance turns every automated browser away, so go straight to the user's own.
    let v = if source_name(&url) == "Behance" {
        ardia_images(&url)?
    } else {
        let v = private();
        let empty = |v: &serde_json::Value| v["images"].as_array().is_none_or(|a| a.is_empty());
        match v {
            Ok(v) if !(empty(&v) && is_gallery(&url)) => v,
            // Only for galleries: other sites never reach the user's logged in browser from here.
            r if is_gallery(&url) => ardia_images(&url).or(r)?,
            r => r?,
        }
    };
    let images = v["images"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| {
            Some(Found {
                url: i["url"].as_str()?.to_string(),
                width: i["w"].as_f64()? as u32,
                height: i["h"].as_f64()? as u32,
                alt: i["alt"].as_str().unwrap_or_default().to_string(),
            })
        })
        .collect();
    let text = |k: &str| v[k].as_str().unwrap_or_default().trim().to_string();
    Ok(GalleryPage {
        title: text("title"),
        author: text("author"),
        images,
    })
}

/// Reads the page in a background tab of the user's Ardia browser, which closes when done.
fn ardia_images(url: &str) -> Result<serde_json::Value> {
    let help = || {
        format!(
            "{url} only opens in a normal browser. Open it in the user's own browser, run the script \
             that `uiplace page-script` prints to list its images, then `uiplace add <image links> --url {url}`"
        )
    };
    let home = dirs::home_dir()
        .unwrap_or_default()
        .join(".local/bin/ardia");
    let exe = if home.exists() { home } else { "ardia".into() };
    let dir = tempfile::tempdir()?;
    let out = dir.path().join("images.json");
    let js = format!(
        "return await withTab({}, p => p.evaluate({}))",
        serde_json::to_string(url)?,
        serde_json::to_string(IMAGES)?
    );
    let r = std::process::Command::new(exe)
        .args(["browse", "script", "--close", "--timeout", "60s", "--out"])
        .arg(&out)
        .args(["-e", &js])
        .stdin(std::process::Stdio::null())
        .output()
        .with_context(help)?;
    if !r.status.success() {
        bail!(help());
    }
    let text = std::fs::read_to_string(&out).with_context(help)?;
    serde_json::from_str(&text).with_context(help)
}

/// JavaScript that lists a page's pictures, for agents that drive another browser.
pub fn page_script() -> &'static str {
    IMAGES
}

/// Links to images or videos found by an agent, saved together as one item.
pub fn prepare_links(links: &[String], page: &str, meta: Meta, force: bool) -> Result<Prepared> {
    let first = links.first().context("nothing to save")?;
    let page = capture::check_url(if page.is_empty() { first } else { page })?.to_string();
    let mut pieces = Vec::new();
    let mut warnings = Vec::new();
    for l in links {
        let l = capture::check_url(l)?.to_string();
        if let Some(b) = best_download(&l, &page) {
            pieces.push(Piece::Image(b));
        } else if let Ok(Fetched::Video(p, ext)) = fetch(&l, Some(&page)) {
            pieces.push(Piece::downloaded(p, ext));
        } else {
            warnings.push(format!("not an image or a video: {l}"));
        }
    }
    if pieces.is_empty() {
        bail!("none of the links is an image or a video");
    }
    Ok((item(pieces, page, meta, force)?, warnings))
}

/// These sites keep the original next to the resized copies.
fn larger_versions(url: &str) -> Vec<String> {
    let mut out = Vec::new();
    if url.contains("i.pinimg.com/") {
        let mut p: Vec<&str> = url.split('/').collect();
        if p.len() > 4 {
            p[3] = "originals";
            out.push(p.join("/"));
        }
    }
    if url.contains("pbs.twimg.com/media/") && !url.contains('?') {
        out.push(format!("{url}?name=orig"));
    }
    if url.contains("behance.net/project_modules/") {
        let mut p: Vec<&str> = url.split('/').collect();
        if let Some(i) = p.iter().position(|s| *s == "project_modules")
            && i + 1 < p.len()
        {
            for size in ["source", "max_3840", "fs"] {
                p[i + 1] = size;
                out.push(p.join("/"));
            }
        }
    }
    out.retain(|u| u != url);
    out.push(url.to_string());
    out
}

fn best_download(url: &str, page: &str) -> Option<Vec<u8>> {
    larger_versions(url).iter().find_map(|u| {
        download_image(u, Some(page))
            .ok()
            .flatten()
            .filter(|b| image::guess_format(b).is_ok())
    })
}

/// Adds what a `prepare` function made. Those do the slow part before the library is opened, so
/// nothing waits on the network with it open.
pub fn save((new, warnings): Prepared) -> Result<Saved> {
    Ok(Saved {
        added: Library::open_default()?.add(new)?,
        warnings,
    })
}

pub fn prepare_link(link: &str, mut meta: Meta, opts: Options, force: bool) -> Result<Prepared> {
    let url = capture::check_url(link)?.to_string();
    if let Some(id) = post::id(&url) {
        return prepare_post(&id, meta, force);
    }
    let piece = match fetch(&url, None)? {
        Fetched::Image(b) => match larger_versions(&url).len() {
            1 => Some(Piece::Image(b)),
            _ => Some(Piece::Image(best_download(&url, &url).unwrap_or(b))),
        },
        Fetched::Video(p, ext) => {
            // Its name is all there is to call it by.
            let name = url::Url::parse(&url).ok().and_then(|u| {
                let path = percent_encoding::percent_decode_str(u.path()).decode_utf8_lossy();
                Some(
                    Path::new(path.as_ref())
                        .file_stem()?
                        .to_string_lossy()
                        .to_string(),
                )
            });
            meta.title = meta.title.or(name);
            Some(Piece::downloaded(p, ext))
        }
        Fetched::Other => None,
    };
    if let Some(p) = piece {
        return Ok((item(vec![p], url, meta, force)?, vec![]));
    }

    if is_gallery(&url) {
        let page = page_images(&url)?;
        let single = source_name(&url) == "Pinterest";
        let limit = if single { 1 } else { MAX_GALLERY };
        let list: Vec<&Found> = page.images.iter().take(limit).collect();
        // A few at a time: quick without hammering the site.
        let mut files: Vec<Vec<u8>> = Vec::new();
        for group in list.chunks(4) {
            let got: Vec<Option<Vec<u8>>> = std::thread::scope(|s| {
                let hs: Vec<_> = group
                    .iter()
                    .map(|f| s.spawn(|| best_download(&f.url, &url)))
                    .collect();
                hs.into_iter().map(|h| h.join().ok().flatten()).collect()
            });
            files.extend(got.into_iter().flatten());
        }
        if files.is_empty() {
            bail!(
                "found no picture to download on {url}. Open it in the user's own browser \
                 (it may need their login), then save the image with `uiplace add <file> --url {url}`"
            );
        }
        let mut warnings = missing(list.len() - files.len());
        if !single && page.images.len() > limit {
            warnings.push(format!(
                "the page has {} pictures, saved the first {limit}",
                page.images.len()
            ));
        }
        meta.title = meta.title.or(Some(page.title));
        meta.author = meta.author.or(Some(page.author));
        let new = NewItem {
            kind: "image".into(),
            url,
            assets: AssetInput::images(files),
            meta,
            force,
        };
        return Ok((new, warnings));
    }

    let c = capture::capture(&url, opts)?;
    meta.title = meta.title.or(Some(c.title));
    meta.description = meta.description.or(Some(c.description));
    let new = NewItem {
        kind: "website".into(),
        url: c.url,
        assets: c.assets,
        meta,
        force,
    };
    Ok((new, c.warnings))
}

const IMAGES: &str = include_str!("js/images.js");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_for_the_original_first() {
        let v = larger_versions("https://i.pinimg.com/736x/ab/cd/ef/x.jpg");
        assert_eq!(v[0], "https://i.pinimg.com/originals/ab/cd/ef/x.jpg");
        assert_eq!(
            v.last().unwrap(),
            "https://i.pinimg.com/736x/ab/cd/ef/x.jpg"
        );
        let v = larger_versions("https://mir-s3-cdn-cf.behance.net/project_modules/1400/a.png");
        assert!(v[0].contains("/project_modules/source/a.png"));
        assert_eq!(v.len(), 4);
        assert_eq!(larger_versions("https://x.com/a.png").len(), 1);
        let v = larger_versions("https://pbs.twimg.com/media/a.jpg");
        assert_eq!(v[0], "https://pbs.twimg.com/media/a.jpg?name=orig");
    }

    #[test]
    fn tells_videos_from_the_rest() {
        let k = |u: &str, t: &str| video_kind(u, t).ok().flatten();
        assert_eq!(k("https://a.co/x", "video/mp4; codecs=avc1"), Some("mp4"));
        assert_eq!(
            k("https://a.co/x.MOV?y=1", "binary/octet-stream"),
            Some("mov")
        );
        assert_eq!(k("https://a.co/x.zip", "application/octet-stream"), None);
        assert_eq!(k("https://a.co/x.mp4", "text/html"), None);
        assert!(video_kind("https://a.co/x", "video/webm").is_err());
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn a_video_file_is_saved_with_its_frames_and_only_once() {
        let d = tempfile::tempdir().unwrap();
        let mut lib = Library::open(d.path()).unwrap();
        let clip = PathBuf::from(crate::testing::CLIP);
        let mut add = |force| {
            let page = Some("https://example.com/post");
            let (new, _) = prepare_files(
                std::slice::from_ref(&clip),
                page,
                false,
                Meta::default(),
                force,
            )
            .unwrap();
            lib.add(new).unwrap()
        };
        let first = add(false);
        assert_eq!(add(false), Added::Duplicate(first.id()));
        assert!(matches!(add(true), Added::New(_)));
        let it = lib.get(first.id()).unwrap();
        assert_eq!((it.kind.as_str(), it.title.as_str()), ("video", "clip"));
        let v = it.video().unwrap();
        assert_eq!((v.width, v.height), (320, 240));
        assert_eq!(
            std::fs::read(&v.path).unwrap(),
            std::fs::read(&clip).unwrap()
        );
        // The video first, then its frames. The cover is one of them, so it is not repeated.
        let roles: Vec<_> = it.media().iter().map(|a| a.role.clone()).collect();
        assert_eq!(roles[0], "video");
        assert_eq!(roles.len(), 1 + FRAMES);
        assert!(it.thumb.is_file());
    }
}
