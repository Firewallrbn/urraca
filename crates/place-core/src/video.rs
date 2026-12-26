//! Reads videos with the system's own decoder: size, duration and still pictures. An agent cannot
//! watch a video, so the stills are how it sees what moves.

use std::path::Path;

use anyhow::Result;

pub struct Stills {
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    /// JPEG pictures taken at even steps, in order. Never empty.
    pub frames: Vec<Vec<u8>>,
}

impl Stills {
    /// The frame with the most in it: videos often begin and end on an empty screen.
    pub fn cover(&self) -> &[u8] {
        // More detail takes more bytes at the same size and quality.
        self.frames
            .iter()
            .max_by_key(|f| f.len())
            .map(Vec::as_slice)
            .unwrap_or_default()
    }
}

/// The extension to save it with, if it is a kind of video that can be played here.
pub fn extension(path: &Path) -> Option<&'static str> {
    let ext = path.extension()?.to_str()?.to_lowercase();
    ["mp4", "mov", "m4v"].into_iter().find(|e| *e == ext)
}

#[cfg(not(target_os = "macos"))]
pub fn stills(_: &Path, _: usize) -> Result<Stills> {
    anyhow::bail!("videos can only be read on macOS")
}

#[cfg(target_os = "macos")]
pub fn stills(path: &Path, count: usize) -> Result<Stills> {
    // The system leaves temporary objects behind, and background threads never clean them.
    objc2::rc::autoreleasepool(|_| mac::stills(path, count))
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::Path;

    use anyhow::{Context, Result, anyhow, ensure};
    use objc2::AnyThread;
    use objc2_av_foundation::{AVAssetImageGenerator, AVURLAsset};
    use objc2_core_foundation::{CFMutableData, CFString, CGSize};
    use objc2_core_graphics::CGImage;
    use objc2_core_media::CMTime;
    use objc2_foundation::{NSString, NSURL};
    use objc2_image_io::CGImageDestination;

    use super::Stills;

    /// Enough to read small text, without saving eight 4K pictures.
    const MAX_FRAME: f64 = 1920.0;
    const TIMESCALE: i32 = 1000;

    pub fn stills(path: &Path, count: usize) -> Result<Stills> {
        const UNREADABLE: &str = "could not read the video (supported: MP4, MOV and M4V)";
        let path = path.to_str().context("the file name is not valid text")?;
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        // SAFETY: plain calls on objects owned here, and `actualTime` may be null.
        unsafe {
            let asset = AVURLAsset::URLAssetWithURL_options(&url, None);
            #[allow(deprecated)] // The replacement only answers through a callback.
            let seconds = asset.duration().seconds();
            ensure!(seconds.is_finite() && seconds > 0.0, UNREADABLE);
            let count = count.max(1);

            let generator =
                AVAssetImageGenerator::initWithAsset(AVAssetImageGenerator::alloc(), &asset);
            generator.setAppliesPreferredTrackTransform(true);
            // Close enough is much faster than exact, which decodes from the last key frame.
            let slack = CMTime::with_seconds(seconds / count as f64 / 4.0, TIMESCALE);
            generator.setRequestedTimeToleranceBefore(slack);
            generator.setRequestedTimeToleranceAfter(slack);
            let at = |part: f64| {
                #[allow(deprecated)]
                generator
                    .copyCGImageAtTime_actualTime_error(
                        CMTime::with_seconds(seconds * part, TIMESCALE),
                        std::ptr::null_mut(),
                    )
                    .map_err(|e| anyhow!("{UNREADABLE}: {}", e.localizedDescription()))
            };

            let full = at(0.5)?;
            let size = (CGImage::width(Some(&full)), CGImage::height(Some(&full)));
            generator.setMaximumSize(CGSize::new(MAX_FRAME, MAX_FRAME));
            let frames = (0..count)
                .map(|i| jpeg(&*at((i as f64 + 0.5) / count as f64)?))
                .collect::<Result<_>>()?;
            Ok(Stills {
                width: size.0 as u32,
                height: size.1 as u32,
                duration_ms: (seconds * 1000.0).round() as u32,
                frames,
            })
        }
    }

    fn jpeg(image: &CGImage) -> Result<Vec<u8>> {
        let failed = "could not save a frame of the video";
        let data = CFMutableData::new(None, 0).context(failed)?;
        // SAFETY: no options are given, so there is no dictionary that could hold a wrong type.
        let done = unsafe {
            let to = CGImageDestination::with_data(
                &data,
                &CFString::from_static_str("public.jpeg"),
                1,
                None,
            )
            .context(failed)?;
            to.add_image(image, None);
            to.finalize()
        };
        ensure!(done, failed);
        Ok(data.to_vec())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_videos_by_their_extension() {
        assert_eq!(extension(Path::new("/a/Demo.MP4")), Some("mp4"));
        assert_eq!(extension(Path::new("/a/b.webm")), None);
        assert_eq!(extension(Path::new("mp4")), None);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn takes_stills_in_order() {
        let s = stills(Path::new(crate::testing::CLIP), 4).unwrap();
        assert_eq!((s.width, s.height), (320, 240));
        assert!((1900..=2100).contains(&s.duration_ms), "{}", s.duration_ms);
        // The clip goes from black to white.
        let light: Vec<u8> = s
            .frames
            .iter()
            .map(|f| {
                let i = image::load_from_memory(f).unwrap().to_luma8();
                i.get_pixel(20, 20)[0]
            })
            .collect();
        assert!(light.is_sorted() && light[3] > light[0] + 100, "{light:?}");
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn says_so_when_it_is_not_a_video() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("x.mp4");
        std::fs::write(&p, b"nope").unwrap();
        let e = stills(&p, 4).err().unwrap().to_string();
        assert!(e.contains("could not read the video"), "{e}");
    }
}
