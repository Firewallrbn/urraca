//! The library behind UI Place: storage, search, image analysis and page capture.
//! Knows nothing about the interface, so the app and the `uiplace` command share it.

pub mod analyze;
pub mod capture;
pub mod cdp;
pub mod grab;
mod post;
pub mod skill;
pub mod store;
pub mod sync;
mod synonyms;
pub mod video;

pub use store::{
    Added, Asset, AssetInput, Card, Collection, Facet, Filter, Item, Library, Meta, NewItem,
    SearchResult,
};

#[cfg(test)]
mod testing {
    /// Two seconds from black to white, made with ffmpeg.
    pub const CLIP: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/clip.mp4");
}
