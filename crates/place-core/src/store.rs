//! SQLite library plus one folder of files per saved item.

use std::{
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, TransactionBehavior};
use serde::{Deserialize, Serialize};

mod add;
mod edit;
mod read;

pub(crate) use add::insert_asset;
pub(crate) use edit::{add_to_collection, clean, reindex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Facet {
    Style,
    Type,
    Component,
    Tag,
    Color,
}

impl Facet {
    pub const ALL: [Facet; 5] = [
        Facet::Style,
        Facet::Type,
        Facet::Component,
        Facet::Tag,
        Facet::Color,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Facet::Style => "style",
            Facet::Type => "type",
            Facet::Component => "component",
            Facet::Tag => "tag",
            Facet::Color => "color",
        }
    }
    pub(crate) fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.key() == s)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Asset {
    /// main, full, section, image, video, frame, page, styles, design, offline
    pub role: String,
    pub path: PathBuf,
    /// Smaller copy to show on screen when the original is too large for one texture.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<PathBuf>,
    pub width: u32,
    pub height: u32,
    /// Only videos have one.
    #[serde(skip_serializing_if = "is_zero")]
    pub duration_ms: u32,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Asset {
    pub fn is_image(&self) -> bool {
        self.width > 0 && !self.is_video()
    }
    pub fn is_video(&self) -> bool {
        self.duration_ms > 0
    }
    pub fn display_path(&self) -> &Path {
        self.preview.as_deref().unwrap_or(&self.path)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: i64,
    pub title: String,
    pub description: String,
    /// website, image or video
    pub kind: String,
    pub source: String,
    pub url: String,
    pub author: String,
    pub notes: String,
    pub mode: String,
    pub favorite: bool,
    pub tagged: bool,
    pub created_at: i64,
    pub palette: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub thumb: PathBuf,
    #[serde(skip)]
    pub thumb_ratio: f32,
    pub style: Vec<String>,
    #[serde(rename = "type")]
    pub types: Vec<String>,
    pub component: Vec<String>,
    pub tag: Vec<String>,
    pub color: Vec<String>,
    pub collections: Vec<String>,
    pub assets: Vec<Asset>,
}

impl Item {
    pub fn facet(&self, f: Facet) -> &Vec<String> {
        match f {
            Facet::Style => &self.style,
            Facet::Type => &self.types,
            Facet::Component => &self.component,
            Facet::Tag => &self.tag,
            Facet::Color => &self.color,
        }
    }
    fn facet_mut(&mut self, f: Facet) -> &mut Vec<String> {
        match f {
            Facet::Style => &mut self.style,
            Facet::Type => &mut self.types,
            Facet::Component => &mut self.component,
            Facet::Tag => &mut self.tag,
            Facet::Color => &mut self.color,
        }
    }
    pub fn asset(&self, role: &str) -> Option<&Asset> {
        self.assets.iter().find(|a| a.role == role)
    }
    pub fn video(&self) -> Option<&Asset> {
        self.assets.iter().find(|a| a.is_video())
    }
    /// What there is to look at, in order. The cover of a video is one of its frames, so it is
    /// left out.
    pub fn media(&self) -> Vec<&Asset> {
        let covered = self.video().is_some();
        self.assets
            .iter()
            .filter(|a| a.is_video())
            .chain(
                self.assets
                    .iter()
                    .filter(|a| a.is_image() && !(covered && a.role == "main")),
            )
            .collect()
    }
}

/// Descriptive information. `None` and empty lists leave what was there.
#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub title: Option<String>,
    pub description: Option<String>,
    pub author: Option<String>,
    pub notes: Option<String>,
    pub mode: Option<String>,
    pub style: Vec<String>,
    pub types: Vec<String>,
    pub component: Vec<String>,
    pub tag: Vec<String>,
    pub collections: Vec<String>,
}

pub enum Content {
    Image(Vec<u8>),
    /// Bytes and extension of a file that is not a picture.
    File(Vec<u8>, &'static str),
    Video(Video),
}

/// Videos stay on disk: they can be too large to hold in memory.
pub struct Video {
    pub path: PathBuf,
    pub ext: &'static str,
    pub width: u32,
    pub height: u32,
    pub duration_ms: u32,
    /// Removes a downloaded file once it is in the library.
    pub temp: Option<tempfile::TempPath>,
}

pub struct AssetInput {
    pub role: &'static str,
    pub content: Content,
}

impl AssetInput {
    pub fn image(role: &'static str, bytes: Vec<u8>) -> Self {
        Self {
            role,
            content: Content::Image(bytes),
        }
    }
    pub fn file(role: &'static str, ext: &'static str, bytes: Vec<u8>) -> Self {
        Self {
            role,
            content: Content::File(bytes, ext),
        }
    }
    pub fn video(v: Video) -> Self {
        Self {
            role: "video",
            content: Content::Video(v),
        }
    }

    /// The first picture is the cover and the others follow it.
    pub fn images(pictures: impl IntoIterator<Item = Vec<u8>>) -> Vec<Self> {
        pictures
            .into_iter()
            .enumerate()
            .map(|(i, b)| Self::image(if i == 0 { "main" } else { "image" }, b))
            .collect()
    }
}

/// One file of an item as the database keeps it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct AssetRow {
    pub role: String,
    pub file: String,
    pub preview: Option<String>,
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub duration_ms: u32,
}

pub struct NewItem {
    pub kind: String,
    pub url: String,
    /// The first one is the cover, always a picture.
    pub assets: Vec<AssetInput>,
    pub meta: Meta,
    /// Save it even when it looks like something already in the library.
    pub force: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Added {
    New(i64),
    Duplicate(i64),
}

impl Added {
    pub fn id(self) -> i64 {
        match self {
            Added::New(i) | Added::Duplicate(i) => i,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Filter {
    pub text: String,
    pub facets: Vec<(Facet, String)>,
    pub mode: Option<String>,
    pub source: Option<String>,
    pub collection: Option<String>,
    pub favorite: bool,
    pub untagged: bool,
    pub limit: Option<usize>,
}

/// What the grid shows of an item: much less than all of it, so thousands load at once.
#[derive(Debug, Clone)]
pub struct Card {
    pub id: i64,
    pub kind: String,
    pub title: String,
    pub source: String,
    /// The first two.
    pub style: Vec<String>,
    pub favorite: bool,
    pub thumb: PathBuf,
    pub thumb_ratio: f32,
    /// Only videos have one.
    pub duration_ms: u32,
}

pub struct SearchResult<T> {
    pub items: Vec<T>,
    /// Nothing matched every word, so these match only some of them.
    pub partial: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Collection {
    pub id: i64,
    pub name: String,
    pub count: usize,
}

pub struct Library {
    pub(crate) db: Connection,
    pub(crate) root: PathBuf,
}

const SCHEMA: &str = "
CREATE TABLE items(
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  dir TEXT NOT NULL UNIQUE,
  kind TEXT NOT NULL,
  title TEXT NOT NULL DEFAULT '',
  description TEXT NOT NULL DEFAULT '',
  source TEXT NOT NULL DEFAULT '',
  url TEXT NOT NULL DEFAULT '',
  author TEXT NOT NULL DEFAULT '',
  notes TEXT NOT NULL DEFAULT '',
  mode TEXT NOT NULL DEFAULT '',
  favorite INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL,
  palette TEXT NOT NULL DEFAULT '[]',
  sha256 TEXT NOT NULL,
  dhash INTEGER NOT NULL,
  width INTEGER NOT NULL,
  height INTEGER NOT NULL,
  thumb_ratio REAL NOT NULL
);
CREATE INDEX items_sha ON items(sha256);
CREATE TABLE assets(
  id INTEGER PRIMARY KEY,
  item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  role TEXT NOT NULL,
  file TEXT NOT NULL,
  preview TEXT,
  width INTEGER NOT NULL DEFAULT 0,
  height INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX assets_item ON assets(item_id);
CREATE TABLE facets(
  item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  facet TEXT NOT NULL,
  value TEXT NOT NULL,
  PRIMARY KEY(item_id, facet, value)
) WITHOUT ROWID;
CREATE INDEX facets_value ON facets(facet, value);
CREATE TABLE collections(
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL UNIQUE COLLATE NOCASE
);
CREATE TABLE collection_items(
  collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
  item_id INTEGER NOT NULL REFERENCES items(id) ON DELETE CASCADE,
  PRIMARY KEY(collection_id, item_id)
) WITHOUT ROWID;
CREATE VIRTUAL TABLE items_fts USING fts5(
  title, tags, description, other,
  tokenize = 'unicode61 remove_diacritics 2', prefix = '2 3'
);
PRAGMA user_version = 1;
";

/// Sync: when an item last changed, and how it was the last time both sides were equal.
const SCHEMA_2: &str = "
ALTER TABLE items ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
UPDATE items SET updated_at = created_at;
CREATE TABLE sync(
  uid TEXT PRIMARY KEY,
  base TEXT NOT NULL,
  stamp TEXT NOT NULL DEFAULT '',
  missing_since INTEGER NOT NULL DEFAULT 0
) WITHOUT ROWID;
PRAGMA user_version = 2;
";

/// Videos.
const SCHEMA_3: &str = "
ALTER TABLE assets ADD COLUMN duration_ms INTEGER NOT NULL DEFAULT 0;
PRAGMA user_version = 3;
";

/// `~/Library/Application Support/UI Place`, or `$UIPLACE_HOME`.
pub fn default_root() -> PathBuf {
    if let Some(p) = std::env::var_os("UIPLACE_HOME") {
        return PathBuf::from(p);
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("UI Place")
}

pub fn source_name(url: &str) -> String {
    let Some(host) = url::Url::parse(url).ok().and_then(|u| {
        u.host_str()
            .map(|h| h.trim_start_matches("www.").to_string())
    }) else {
        return "Upload".into();
    };
    let is = |d: &str| host == d || host.ends_with(&format!(".{d}"));
    if is("behance.net") {
        "Behance".into()
    } else if is("pinimg.com") || is("pin.it") || is_pinterest(&host) {
        "Pinterest".into()
    } else if is("dribbble.com") {
        "Dribbble".into()
    } else if is("x.com") || is("twitter.com") {
        "X".into()
    } else {
        host
    }
}

/// pinterest.com, co.pinterest.com, pinterest.es, pinterest.com.mx, but not pinterest.other.com.
fn is_pinterest(host: &str) -> bool {
    let mut end = host.split('.').skip_while(|p| *p != "pinterest").skip(1);
    match (end.next(), end.next(), end.next()) {
        (Some(a), None, None) => a == "com" || a.len() == 2,
        (Some(a), Some(b), None) => matches!(a, "com" | "co") && b.len() == 2,
        _ => false,
    }
}

impl Library {
    pub fn open_default() -> Result<Self> {
        Self::open(&default_root())
    }

    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root.join("items"))
            .with_context(|| format!("could not create the library in {}", root.display()))?;
        let mut db = Connection::open(root.join("library.sqlite"))?;
        db.busy_timeout(Duration::from_secs(10))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "foreign_keys", "ON")?;
        // Immediate, so the app and the command cannot both create the tables.
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let v: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if v > 3 {
            bail!("this library was made by a newer version of UI Place");
        }
        if v < 1 {
            tx.execute_batch(SCHEMA)?;
        }
        if v < 2 {
            tx.execute_batch(SCHEMA_2)?;
        }
        if v < 3 {
            tx.execute_batch(SCHEMA_3)?;
        }
        tx.commit()?;
        Ok(Self {
            db,
            root: root.to_path_buf(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Changes whenever another process writes to the library.
    pub fn data_version(&self) -> i64 {
        self.db
            .query_row("PRAGMA data_version", [], |r| r.get(0))
            .unwrap_or(0)
    }

    /// Changes whenever this connection or another one writes to the library.
    pub fn version(&self) -> (i64, u64) {
        (self.data_version(), self.db.total_changes())
    }
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests;
