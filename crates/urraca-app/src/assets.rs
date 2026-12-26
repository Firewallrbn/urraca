//! SVG icons inside the binary (Lucide, see `assets/icons/LICENSE`).

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../assets/", $name)) as &[u8])),*]
    };
}

static ICONS: &[(&str, &[u8])] = icons!(
    "icons/arrow-left.svg",
    "icons/check.svg",
    "icons/chevron-down.svg",
    "icons/chevron-left.svg",
    "icons/chevron-right.svg",
    "icons/copy.svg",
    "icons/folder.svg",
    "icons/hard-drive.svg",
    "icons/house.svg",
    "icons/info.svg",
    "icons/panel-left.svg",
    "icons/plus.svg",
    "icons/search.svg",
    "icons/settings.svg",
    "icons/sparkles.svg",
    "icons/trash.svg",
    "icons/upload.svg",
    "icons/x.svg",
    "icons/heart.svg",
    "icons/link.svg",
    "icons/image.svg",
    "icons/globe.svg",
    "icons/play.svg",
    "icons/pause.svg",
    "icons/volume-2.svg",
    "icons/volume-x.svg",
);

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(p, _)| *p == path)
            .map(|(_, b)| Cow::Borrowed(*b)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(p, _)| p.starts_with(path))
            .map(|(p, _)| SharedString::from(*p))
            .collect())
    }
}
