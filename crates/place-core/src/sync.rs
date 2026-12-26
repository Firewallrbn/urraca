//! Keeps the library equal on several computers through a folder that something else copies
//! between them: Google Drive, iCloud Drive, Dropbox...
//!
//! The database never goes there, because two computers writing one SQLite file break it.
//! The folder has one folder per item, with its files and an `item.json`:
//!
//! ```text
//! UI Place/library.json          says that this is a library
//! UI Place/items/<title> <uid>/  item.json, main.png, full.png...
//! UI Place/deleted/<uid>         this item was deleted
//! ```
//!
//! Whatever copies the folder keeps one version of a file when two computers write it at once, so
//! no computer may count on its own `item.json` surviving. Each field and each tag carries the time
//! it last changed, also when it was removed. The newest one wins, and a computer that finds
//! something older than what it knows writes the file again. The order in which versions arrive
//! does not matter: both sides end up equal and with every change.
//!
//! A missing folder never deletes anything: Drive may only be late. Only a note in `deleted` does.

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, TransactionBehavior, params};
use serde::{Deserialize, Serialize};

use crate::{
    capture::check_url,
    store::{AssetRow, Facet, Library, add_to_collection, clean, insert_asset, now_ms, reindex},
};

const MARKER: &str = "library.json";
/// Far more than the text about one item takes.
const MAX_JSON: u64 = 4 * 1024 * 1024;
/// The year 3000, so arithmetic with a time from the folder cannot overflow.
const MAX_TIME: i64 = 32_503_680_000_000;
/// Name of the collections among the facts of an item.
const COLLECTION: &str = "collection";
/// How long an item can be missing from the folder before it is copied there again.
const PATIENCE_MS: i64 = 60 * 60 * 1000;

// ------------------------------------------------------------ settings

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub on: bool,
    pub folder: PathBuf,
}

impl Config {
    fn file(root: &Path) -> PathBuf {
        root.join("sync.json")
    }

    pub fn load(root: &Path) -> Self {
        fs::read(Self::file(root))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save(&self, root: &Path) -> Result<()> {
        write_whole(&Self::file(root), &serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }
}

/// The "My Drive" folder of every Google account on this Mac.
pub fn google_drives() -> Vec<PathBuf> {
    dirs::home_dir()
        .map(|h| drives_in(&h.join("Library/CloudStorage")))
        .unwrap_or_default()
}

fn drives_in(cloud: &Path) -> Vec<PathBuf> {
    // Its name follows the language of the account.
    const MY_DRIVE: [&str; 6] = [
        "My Drive",
        "Mi unidad",
        "Meu Drive",
        "O meu disco",
        "Mon Drive",
        "Meine Ablage",
    ];
    let mut out: Vec<PathBuf> = fs::read_dir(cloud)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("GoogleDrive-"))
        .filter_map(|e| {
            MY_DRIVE
                .iter()
                .map(|n| e.path().join(n))
                .find(|p| p.is_dir())
        })
        .collect();
    out.sort();
    out
}

/// Turns sync on in `place`, or in a "UI Place" folder inside it.
pub fn turn_on(lib: &mut Library, place: &Path) -> Result<Config> {
    if !place.is_dir() {
        bail!("there is no folder {}", place.display());
    }
    let itself = place.join(MARKER).is_file() || place.file_name().is_some_and(|n| n == "UI Place");
    let folder = if itself {
        place.to_path_buf()
    } else {
        place.join("UI Place")
    };
    // The folder may not exist yet, but the place does.
    let mut real = place.canonicalize()?;
    if !itself {
        real.push("UI Place");
    }
    let root = lib.root.canonicalize()?;
    if real.starts_with(&root) || root.starts_with(&real) {
        bail!("choose a folder outside the library");
    }
    let _lock = lock(lib, true)?;
    let old = Config::load(&lib.root);
    let fresh = !folder.join(MARKER).is_file();
    fs::create_dir_all(folder.join("items"))
        .with_context(|| format!("could not write in {}", place.display()))?;
    fs::create_dir_all(folder.join("deleted"))?;
    if fresh {
        fs::write(
            folder.join(MARKER),
            "{\"app\": \"UI Place\", \"version\": 1}\n",
        )?;
    }
    if fresh || old.folder != folder {
        // What was equal to another folder says nothing about this one.
        lib.db.execute("DELETE FROM sync", [])?;
    }
    let c = Config { on: true, folder };
    c.save(&lib.root)?;
    Ok(c)
}

/// Stops syncing. Both copies stay as they are.
pub fn turn_off(lib: &Library) -> Result<()> {
    let mut c = Config::load(&lib.root);
    c.on = false;
    c.save(&lib.root)
}

// ------------------------------------------------------------ what is shared

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Shared {
    uid: String,
    title: String,
    description: String,
    url: String,
    source: String,
    kind: String,
    author: String,
    notes: String,
    mode: String,
    favorite: bool,
    style: BTreeSet<String>,
    #[serde(rename = "type")]
    types: BTreeSet<String>,
    component: BTreeSet<String>,
    tag: BTreeSet<String>,
    color: BTreeSet<String>,
    collections: BTreeSet<String>,
    created_at: i64,
    updated_at: i64,
    /// When each of its `facts` last changed. The ones never touched since it was saved are not
    /// here, and the removed ones stay.
    changed: BTreeMap<String, i64>,
    palette: Vec<String>,
    width: u32,
    height: u32,
    thumb_ratio: f64,
    sha256: String,
    dhash: i64,
    assets: Vec<AssetRow>,
    /// Every file with its size, to know when all of it has arrived.
    files: BTreeMap<String, u64>,
}

/// `fact` tells texts like `title` from members of a list like `style:neon`, which are only there
/// or not. Collection names ignore case in the library, so "Work" and "work" are the same.
fn same_fact(fact: &str, a: Option<&String>, b: Option<&String>) -> bool {
    if fact.contains(':') {
        a.is_some() == b.is_some()
    } else {
        a == b
    }
}

impl Shared {
    fn set(&self, facet: Facet) -> &BTreeSet<String> {
        match facet {
            Facet::Style => &self.style,
            Facet::Type => &self.types,
            Facet::Component => &self.component,
            Facet::Tag => &self.tag,
            Facet::Color => &self.color,
        }
    }
    fn set_mut(&mut self, facet: Facet) -> &mut BTreeSet<String> {
        match facet {
            Facet::Style => &mut self.style,
            Facet::Type => &mut self.types,
            Facet::Component => &mut self.component,
            Facet::Tag => &mut self.tag,
            Facet::Color => &mut self.color,
        }
    }

    /// Everything a person can change, split into what changes on its own. Empty texts are left
    /// out. The files of an item never change.
    fn facts(&self) -> BTreeMap<String, String> {
        let texts = [
            ("title", &self.title),
            ("description", &self.description),
            ("author", &self.author),
            ("notes", &self.notes),
            ("mode", &self.mode),
        ];
        let mut out: BTreeMap<String, String> = texts
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| (k.into(), v.clone()))
            .collect();
        if self.favorite {
            out.insert("favorite".into(), "yes".into());
        }
        let lists = Facet::ALL.map(|f| (f.key(), self.set(f)));
        for (list, values) in lists.into_iter().chain([(COLLECTION, &self.collections)]) {
            for v in values {
                out.insert(format!("{list}:{}", v.to_lowercase()), v.clone());
            }
        }
        out
    }

    fn set_facts(&mut self, facts: &BTreeMap<String, String>) {
        let text = |k: &str| facts.get(k).cloned().unwrap_or_default();
        self.title = text("title");
        self.description = text("description");
        self.author = text("author");
        self.notes = text("notes");
        self.mode = text("mode");
        self.favorite = facts.contains_key("favorite");
        let list = |name: &str| {
            let of_it = |k: &String| k.split_once(':').is_some_and(|(l, _)| l == name);
            facts
                .iter()
                .filter(|(k, _)| of_it(k))
                .map(|(_, v)| v.clone())
                .collect::<BTreeSet<String>>()
        };
        for f in Facet::ALL {
            *self.set_mut(f) = list(f.key());
        }
        self.collections = list(COLLECTION);
    }

    /// The facts that are not the same in both.
    fn differences(&self, o: &Shared) -> Vec<String> {
        let (a, b) = (self.facts(), o.facts());
        let all: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
        all.into_iter()
            .filter(|k| !same_fact(k, a.get(*k), b.get(*k)))
            .cloned()
            .collect()
    }

    fn same(&self, o: &Shared) -> bool {
        self.differences(o).is_empty()
    }

    /// Dates what changed in the library since the last pass, when it was like `base`.
    fn date_changes(&mut self, base: &Shared) {
        self.changed = base.changed.clone();
        for fact in self.differences(base) {
            // Later than what it replaces, even if the clock went back.
            let at = self.changed.entry(fact).or_default();
            *at = self.updated_at.max(*at + 1);
        }
    }

    /// The same without knowing how it was, so nothing can be taken as removed.
    fn date_all(&mut self, there: &Shared) {
        let mine = self.facts();
        for fact in self.differences(there) {
            if mine.contains_key(&fact) {
                self.changed.insert(fact, self.updated_at);
            }
        }
    }

    /// This comes from a shared folder, so nothing in it may point outside the item's own folder.
    fn check(&self, uid: &str) -> Result<()> {
        let safe = |n: &String| {
            !n.is_empty()
                && !n.starts_with('.')
                && !n.contains(['/', '\\', '\0'])
                && n != "item.json"
        };
        let known = |n: &String| safe(n) && self.files.contains_key(n);
        let ok = self.uid == uid
            && self.files.keys().all(safe)
            && self.files.contains_key("thumb.jpg")
            && !self.assets.is_empty()
            && self.assets.iter().all(|a| {
                known(&a.file)
                    && a.preview.as_ref().is_none_or(known)
                    && (a.width > 0) == (a.height > 0)
                    && (a.duration_ms == 0 || a.width > 0)
                    // The app opens this one in a browser, where any other kind could run scripts.
                    && (a.role != "offline" || a.file.ends_with(".mhtml"))
            })
            && matches!(self.kind.as_str(), "website" | "image" | "video")
            && (self.url.is_empty() || check_url(&self.url).is_ok())
            && (0.0001..=10.0).contains(&self.thumb_ratio)
            && [&self.created_at, &self.updated_at]
                .into_iter()
                .chain(self.changed.values())
                .all(|t| (0..MAX_TIME).contains(t));
        if !ok {
            bail!("item.json of \"{}\" is not valid", self.title);
        }
        Ok(())
    }
}

/// Takes the newest of each fact. The result is the same in any order and as many times as wanted.
fn merge(a: &Shared, b: &Shared) -> Shared {
    let (fa, fb) = (a.facts(), b.facts());
    let all: BTreeSet<&String> = [&a.changed, &b.changed]
        .into_iter()
        .flat_map(BTreeMap::keys)
        .chain(fa.keys())
        .chain(fb.keys())
        .collect();
    let mut facts = BTreeMap::new();
    let mut changed = BTreeMap::new();
    for k in all {
        let of = |s: &Shared| s.changed.get(k).copied().unwrap_or(0);
        // At the same time, something wins over nothing, and both computers choose the same.
        let (at, value) = (of(a), fa.get(k)).max((of(b), fb.get(k)));
        if at > 0 {
            changed.insert(k.clone(), at);
        }
        if let Some(v) = value {
            facts.insert(k.clone(), v.clone());
        }
    }
    let mut m = b.clone();
    m.set_facts(&facts);
    m.changed = changed;
    m.updated_at = a.updated_at.max(b.updated_at);
    m
}

// ------------------------------------------------------------ the library side

fn read_local(lib: &Library) -> Result<HashMap<String, Shared>> {
    // One moment for every query, or a change made in between would leave an item half new.
    let db = lib.db.unchecked_transaction()?;
    let mut by_id: HashMap<i64, Shared> = HashMap::new();
    let mut st = db.prepare(
        "SELECT id,dir,title,description,url,source,kind,author,notes,mode,favorite,created_at,
                updated_at,palette,width,height,thumb_ratio,sha256,dhash FROM items",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        by_id.insert(
            r.get(0)?,
            Shared {
                uid: r.get(1)?,
                title: r.get(2)?,
                description: r.get(3)?,
                url: r.get(4)?,
                source: r.get(5)?,
                kind: r.get(6)?,
                author: r.get(7)?,
                notes: r.get(8)?,
                mode: r.get(9)?,
                favorite: r.get(10)?,
                created_at: r.get(11)?,
                updated_at: r.get(12)?,
                palette: serde_json::from_str(&r.get::<_, String>(13)?).unwrap_or_default(),
                width: r.get(14)?,
                height: r.get(15)?,
                thumb_ratio: r.get(16)?,
                sha256: r.get(17)?,
                dhash: r.get(18)?,
                ..Default::default()
            },
        );
    }
    let mut st = db.prepare("SELECT item_id,facet,value FROM facets")?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        let facet = Facet::parse(r.get_ref(1)?.as_str()?);
        if let (Some(i), Some(f)) = (by_id.get_mut(&r.get(0)?), facet) {
            i.set_mut(f).insert(r.get(2)?);
        }
    }
    let mut st = db.prepare(
        "SELECT ci.item_id,c.name FROM collection_items ci JOIN collections c ON c.id=ci.collection_id",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        if let Some(i) = by_id.get_mut(&r.get(0)?) {
            i.collections.insert(r.get(1)?);
        }
    }
    let mut st = db.prepare(
        "SELECT item_id,role,file,preview,width,height,duration_ms FROM assets ORDER BY id",
    )?;
    let mut rows = st.query([])?;
    while let Some(r) = rows.next()? {
        if let Some(i) = by_id.get_mut(&r.get(0)?) {
            i.assets.push(AssetRow {
                role: r.get(1)?,
                file: r.get(2)?,
                preview: r.get(3)?,
                width: r.get(4)?,
                height: r.get(5)?,
                duration_ms: r.get(6)?,
            });
        }
    }
    Ok(by_id.into_values().map(|s| (s.uid.clone(), s)).collect())
}

fn write_facets(db: &Connection, id: i64, s: &Shared) -> Result<()> {
    db.execute("DELETE FROM facets WHERE item_id=?", [id])?;
    for f in Facet::ALL {
        for v in clean(&s.set(f).iter().cloned().collect::<Vec<_>>()) {
            db.execute(
                "INSERT OR IGNORE INTO facets VALUES(?,?,?)",
                params![id, f.key(), v],
            )?;
        }
    }
    Ok(())
}

/// Puts `new` in place of `old`. Does nothing if someone changed the item in the meantime.
fn apply_local(lib: &mut Library, old: &Shared, new: &Shared) -> Result<bool> {
    let tx = lib
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let unchanged: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM items WHERE dir=? AND updated_at=?)",
        params![old.uid, old.updated_at],
        |r| r.get(0),
    )?;
    if !unchanged {
        return Ok(false);
    }
    let id: i64 = tx.query_row("SELECT id FROM items WHERE dir=?", [&old.uid], |r| r.get(0))?;
    let mode = if new.mode == "light" { "light" } else { "dark" };
    tx.execute(
        "UPDATE items SET title=?,description=?,author=?,notes=?,mode=?,favorite=?,updated_at=? WHERE id=?",
        params![new.title, new.description, new.author, new.notes, mode, new.favorite, new.updated_at, id],
    )?;
    write_facets(&tx, id, new)?;
    let keys =
        |s: &BTreeSet<String>| -> BTreeSet<String> { s.iter().map(|v| v.to_lowercase()).collect() };
    let (had, has) = (keys(&old.collections), keys(&new.collections));
    for c in old
        .collections
        .iter()
        .filter(|c| !has.contains(&c.to_lowercase()))
    {
        tx.execute(
            "DELETE FROM collection_items WHERE item_id=?1 AND collection_id IN
             (SELECT id FROM collections WHERE name=?2)",
            params![id, c],
        )?;
        // Emptied from the other computer, so it is gone there too.
        tx.execute(
            "DELETE FROM collections WHERE name=? AND id NOT IN (SELECT collection_id FROM collection_items)",
            [c],
        )?;
    }
    for c in new
        .collections
        .iter()
        .filter(|c| !had.contains(&c.to_lowercase()))
    {
        add_to_collection(&tx, id, c)?;
    }
    reindex(&tx, id)?;
    tx.commit()?;
    Ok(true)
}

/// Copies an item that is not here yet.
fn import(lib: &mut Library, from: &Path, s: &Shared) -> Result<()> {
    let to = lib.root.join("items").join(&s.uid);
    let part = lib.root.join("items").join(format!(".{}.part", s.uid));
    // Both names are made from a checked uid, and no item uses them.
    let _ = fs::remove_dir_all(&part);
    let _ = fs::remove_dir_all(&to);
    let result = (|| {
        fs::create_dir_all(&part)?;
        for (name, size) in &s.files {
            copy(&from.join(name), &part.join(name), *size)?;
        }
        fs::rename(&part, &to)?;
        let tx = lib.db.transaction()?;
        let mode = if s.mode == "light" { "light" } else { "dark" };
        tx.execute(
            "INSERT INTO items(dir,kind,title,description,source,url,author,notes,mode,favorite,created_at,
               updated_at,palette,sha256,dhash,width,height,thumb_ratio)
             VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)",
            params![
                s.uid, s.kind, s.title, s.description, s.source, s.url, s.author, s.notes, mode,
                s.favorite, s.created_at, s.updated_at, serde_json::to_string(&s.palette)?,
                s.sha256, s.dhash, s.width, s.height, s.thumb_ratio
            ],
        )?;
        let id = tx.last_insert_rowid();
        for a in &s.assets {
            insert_asset(&tx, id, a)?;
        }
        write_facets(&tx, id, s)?;
        for c in &s.collections {
            add_to_collection(&tx, id, c)?;
        }
        reindex(&tx, id)?;
        tx.commit()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&part);
        let _ = fs::remove_dir_all(&to);
    }
    result
}

/// The size of a regular file. Links are never followed: in a shared folder they could point to
/// any file of this computer.
fn size_of(file: &Path) -> Option<u64> {
    fs::symlink_metadata(file)
        .ok()
        .filter(|m| m.is_file())
        .map(|m| m.len())
}

/// Writes all of a file or nothing, so nobody ever reads half of it. Returns its stamp.
fn write_whole(file: &Path, bytes: &[u8]) -> Result<String> {
    let dir = file.parent().context("a file needs a folder")?;
    let mut new = tempfile::Builder::new().prefix(".new-").tempfile_in(dir)?;
    new.write_all(bytes)?;
    // Of what was written here. Something else may replace the file right after.
    let written = stamp(new.path()).unwrap_or_default();
    new.persist(file)?;
    Ok(written)
}

fn copy(from: &Path, to: &Path, size: u64) -> Result<()> {
    if size_of(from).is_none() {
        bail!("{} is not a normal file", from.display());
    }
    if fs::symlink_metadata(to).is_ok_and(|m| !m.is_file()) {
        bail!("{} is not a normal file", to.display());
    }
    let n = fs::copy(from, to).with_context(|| format!("could not copy {}", from.display()))?;
    if n != size {
        bail!("{} is not complete yet", from.display());
    }
    Ok(())
}

// ------------------------------------------------------------ the folder side

/// "Dapta AI sales agents 01a2aa07-…": readable in Drive, and still unique.
fn folder_name(s: &Shared) -> String {
    let title = if s.title.is_empty() {
        &s.source
    } else {
        &s.title
    };
    let plain: String = title
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || "-_.".contains(c) {
                c
            } else {
                ' '
            }
        })
        .collect();
    let words: Vec<&str> = plain.split_whitespace().collect();
    let short: String = words.join(" ").chars().take(60).collect();
    format!("{} {}", short.trim_matches(['.', ' ']), s.uid)
        .trim()
        .into()
}

fn uid_of(folder: &str) -> Option<String> {
    let uid = folder.get(folder.len().checked_sub(36)?..)?;
    uuid::Uuid::parse_str(uid).ok()?;
    Some(uid.into())
}

fn stamp(json: &Path) -> Option<String> {
    let m = fs::metadata(json).ok()?;
    let t = m.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(format!("{}-{}", t.as_nanos(), m.len()))
}

fn write_json(dir: &Path, s: &Shared) -> Result<String> {
    write_whole(&dir.join("item.json"), &serde_json::to_vec_pretty(s)?)
}

/// Copies an item to the folder and returns the stamp of its `item.json`, which goes last:
/// without it the item does not exist there.
fn export(lib: &Library, items: &Path, there: Option<&Path>, s: &mut Shared) -> Result<String> {
    let from = lib.root.join("items").join(&s.uid);
    let to = there.map_or_else(|| items.join(folder_name(s)), Path::to_path_buf);
    fs::create_dir_all(&to)?;
    let names = s
        .assets
        .iter()
        .flat_map(|a| [Some(a.file.clone()), a.preview.clone()])
        .flatten()
        .chain(["thumb.jpg".to_string()]);
    s.files.clear();
    for n in names {
        let size = fs::metadata(from.join(&n))
            .with_context(|| format!("a file of \"{}\" is missing: {n}", s.title))?
            .len();
        // Left from a copy that was interrupted.
        if size_of(&to.join(&n)) != Some(size) {
            copy(&from.join(&n), &to.join(&n), size)?;
        }
        s.files.insert(n, size);
    }
    write_json(&to, s)
}

/// Deletes an item's folder. Drive keeps it in its trash for some days.
fn remove_there(dir: &Path) -> Result<()> {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    uid_of(&name).context("unexpected folder name")?;
    fs::remove_dir_all(dir).with_context(|| format!("could not delete {}", dir.display()))
}

// ------------------------------------------------------------ one pass

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Report {
    /// Items copied or changed in the folder.
    pub sent: usize,
    /// Items copied or changed here.
    pub received: usize,
    pub deleted: usize,
    /// Items that Drive is still bringing.
    pub waiting: usize,
    /// What went wrong. The other items were synced.
    pub errors: Vec<String>,
    /// Another process was already syncing, so this one did nothing.
    pub busy: bool,
}

/// What this library knew of an item after its last pass.
struct Base {
    item: Shared,
    stamp: String,
    missing_since: i64,
}

fn lock(lib: &Library, wait: bool) -> Result<Option<fs::File>> {
    let f = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lib.root.join("sync.lock"))?;
    if wait {
        f.lock()?;
        return Ok(Some(f));
    }
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn set_base(db: &Connection, s: &Shared, stamp: &str) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO sync(uid,base,stamp) VALUES(?,?,?)",
        params![s.uid, serde_json::to_string(s)?, stamp],
    )?;
    Ok(())
}

fn drop_base(db: &Connection, uid: &str) -> Result<()> {
    db.execute("DELETE FROM sync WHERE uid=?", [uid])?;
    Ok(())
}

/// Makes both sides equal once. With `wait`, lets another process that is syncing finish first.
pub fn run(lib: &mut Library, wait: bool) -> Result<Report> {
    let config = Config::load(&lib.root);
    if !config.on {
        bail!("sync is off");
    }
    let folder = config.folder;
    if !folder.join(MARKER).is_file() || !folder.join("items").is_dir() {
        bail!(
            "the sync folder is not there: {}. Is Google Drive open? If you moved or deleted it, turn sync off and on",
            folder.display()
        );
    }
    let mut report = Report::default();
    let Some(_lock) = lock(lib, wait)? else {
        report.busy = true;
        return Ok(report);
    };

    let mut remote: BTreeMap<String, PathBuf> = BTreeMap::new();
    for e in fs::read_dir(folder.join("items"))? {
        let e = e?;
        if !e.file_type()?.is_dir() {
            continue;
        }
        if let Some(uid) = uid_of(&e.file_name().to_string_lossy()) {
            remote.insert(uid, e.path());
        }
    }
    let deleted: BTreeSet<String> = fs::read_dir(folder.join("deleted"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| uid_of(&e.file_name().to_string_lossy()))
        .collect();
    let mut bases: HashMap<String, Base> = HashMap::new();
    {
        let mut st = lib
            .db
            .prepare("SELECT uid,base,stamp,missing_since FROM sync")?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            if let Ok(item) = serde_json::from_str(&r.get::<_, String>(1)?) {
                bases.insert(
                    r.get(0)?,
                    Base {
                        item,
                        stamp: r.get(2)?,
                        missing_since: r.get(3)?,
                    },
                );
            }
        }
    }
    let mut local = read_local(lib)?;
    let all: BTreeSet<String> = remote
        .keys()
        .chain(local.keys())
        .chain(bases.keys())
        .cloned()
        .collect();
    for uid in all {
        let one = One {
            here: local.remove(&uid),
            base: bases.remove(&uid),
            there: remote.get(&uid).cloned(),
            deleted: deleted.contains(&uid),
            uid,
        };
        let title = one
            .here
            .as_ref()
            .or(one.base.as_ref().map(|b| &b.item))
            .map(|s| s.title.clone())
            .unwrap_or_default();
        if let Err(e) = one.sync(lib, &folder, &mut report) {
            report.errors.push(format!("{title}: {e:#}"));
        }
    }
    Ok(report)
}

struct One {
    uid: String,
    here: Option<Shared>,
    base: Option<Base>,
    there: Option<PathBuf>,
    deleted: bool,
}

impl One {
    fn sync(self, lib: &mut Library, folder: &Path, report: &mut Report) -> Result<()> {
        let One {
            uid,
            mut here,
            base,
            there,
            deleted,
        } = self;
        let items = folder.join("items");
        let note = folder.join("deleted").join(&uid);
        if let (Some(l), Some(b)) = (&mut here, &base) {
            l.date_changes(&b.item);
        }

        if deleted {
            let Some(mut l) = here else {
                return drop_base(&lib.db, &uid);
            };
            let shared = base.as_ref().is_some_and(|b| b.item.same(&l));
            if shared && l.updated_at <= deleted_at(&note) {
                if lib.delete_unchanged(&uid, l.updated_at)? {
                    drop_base(&lib.db, &uid)?;
                    report.deleted += 1;
                }
                return Ok(());
            }
            // It changed here after that, so it is still wanted.
            let written = export(lib, &items, there.as_deref(), &mut l)?;
            fs::remove_file(&note)?;
            report.sent += 1;
            return set_base(&lib.db, &l, &written);
        }

        let json = there.as_ref().map(|d| d.join("item.json"));
        let (Some(dir), Some(json)) = (there.clone(), json.filter(|j| j.is_file())) else {
            // Not in the folder.
            return match (here, base) {
                (Some(mut l), None) => {
                    let written = export(lib, &items, there.as_deref(), &mut l)?;
                    report.sent += 1;
                    set_base(&lib.db, &l, &written)
                }
                (Some(mut l), Some(b)) => {
                    // Drive may be late, or a deletion may be arriving in pieces.
                    if b.missing_since == 0 {
                        lib.db.execute(
                            "UPDATE sync SET missing_since=? WHERE uid=?",
                            params![now_ms(), uid],
                        )?;
                    }
                    if b.missing_since == 0 || now_ms() - b.missing_since < PATIENCE_MS {
                        report.waiting += 1;
                        return Ok(());
                    }
                    let written = export(lib, &items, there.as_deref(), &mut l)?;
                    report.sent += 1;
                    set_base(&lib.db, &l, &written)
                }
                (None, Some(b)) => {
                    write_note(&note, b.item.updated_at)?;
                    report.deleted += 1;
                    drop_base(&lib.db, &uid)
                }
                (None, None) => {
                    report.waiting += 1;
                    Ok(())
                }
            };
        };

        // Before reading it: if it is replaced meanwhile, the next pass reads it again.
        let now = stamp(&json).unwrap_or_default();
        let r = match &base {
            Some(b) if !now.is_empty() && now == b.stamp => b.item.clone(),
            _ if size_of(&json).is_none_or(|n| n > MAX_JSON) => {
                bail!("{} is not valid", json.display())
            }
            _ => match serde_json::from_slice::<Shared>(&fs::read(&json)?) {
                Ok(r) => r,
                // Half written.
                Err(_) => {
                    report.waiting += 1;
                    return Ok(());
                }
            },
        };
        r.check(&uid)?;

        let Some(mut l) = here else {
            let known = base.map(|b| b.item);
            let m = known.as_ref().map_or_else(|| r.clone(), |b| merge(b, &r));
            if known.is_some_and(|b| b.same(&m)) {
                // Deleted here. The note goes first, so nobody copies it back.
                write_note(&note, m.updated_at)?;
                drop_base(&lib.db, &uid)?;
                report.deleted += 1;
                return remove_there(&dir);
            }
            let ready = r
                .files
                .iter()
                .all(|(n, size)| size_of(&dir.join(n)) == Some(*size));
            if !ready {
                report.waiting += 1;
                return Ok(());
            }
            import(lib, &dir, &m)?;
            report.received += 1;
            // Without a stamp the next pass reads the file again and completes it.
            let same = m.changed == r.changed;
            return set_base(&lib.db, &m, if same { &now } else { "" });
        };

        if base.is_none() {
            l.date_all(&r);
        }
        let m = merge(&l, &r);
        if !m.same(&l) {
            if !apply_local(lib, &l, &m)? {
                return Ok(());
            }
            report.received += 1;
        }
        let mut written = now;
        if !m.same(&r) || m.changed != r.changed {
            written = write_json(&dir, &m)?;
            report.sent += 1;
        }
        let known = base.as_ref().is_some_and(|b| {
            b.item.same(&m)
                && b.item.changed == m.changed
                && b.missing_since == 0
                && b.stamp == written
        });
        if known {
            return Ok(());
        }
        set_base(&lib.db, &m, &written)
    }
}

/// `known` is the last change seen of the item. The deletion is later, even if the clocks disagree.
fn write_note(note: &Path, known: i64) -> Result<()> {
    if let Some(p) = note.parent() {
        fs::create_dir_all(p)?;
    }
    let at = now_ms().max(known);
    write_whole(note, format!("{{\"deleted_at\": {at}}}\n").as_bytes())?;
    Ok(())
}

fn deleted_at(note: &Path) -> i64 {
    size_of(note)
        .filter(|n| *n <= MAX_JSON)
        .and_then(|_| fs::read(note).ok())
        .and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok())
        .and_then(|v| v["deleted_at"].as_i64())
        .unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Added, AssetInput, Filter, Item, Meta, NewItem};

    struct Two {
        _dir: tempfile::TempDir,
        folder: PathBuf,
        a: Library,
        b: Library,
    }

    fn two() -> Two {
        let d = tempfile::tempdir().unwrap();
        let drive = d.path().join("drive");
        fs::create_dir(&drive).unwrap();
        let mut a = Library::open(&d.path().join("a")).unwrap();
        let mut b = Library::open(&d.path().join("b")).unwrap();
        let folder = turn_on(&mut a, &drive).unwrap().folder;
        assert_eq!(turn_on(&mut b, &drive).unwrap().folder, folder);
        Two {
            folder,
            a,
            b,
            _dir: d,
        }
    }

    fn sync(l: &mut Library) -> Report {
        let r = run(l, true).unwrap();
        assert_eq!(r.errors, Vec::<String>::new());
        r
    }

    fn add(l: &mut Library, seed: u8, title: &str) -> i64 {
        let img = image::RgbImage::from_fn(300, 200, |x, y| {
            image::Rgb([seed.wrapping_mul(40), (x / 2) as u8, y as u8])
        });
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let new = NewItem {
            kind: "website".into(),
            url: format!("https://example.com/{seed}"),
            assets: vec![
                AssetInput::image("main", png.into_inner()),
                AssetInput::file("page", "html", b"<p>hi".to_vec()),
            ],
            meta: Meta {
                title: Some(title.into()),
                style: vec!["neon".into()],
                collections: vec!["Work".into()],
                ..Default::default()
            },
            force: false,
        };
        match l.add(new).unwrap() {
            Added::New(id) => id,
            Added::Duplicate(_) => panic!("duplicate"),
        }
    }

    fn all(l: &Library) -> Vec<Item> {
        l.search(&Filter::default()).unwrap().items
    }

    fn there(t: &Two) -> usize {
        fs::read_dir(t.folder.join("items")).unwrap().count()
    }

    #[test]
    fn an_item_arrives_complete_and_can_be_searched() {
        let mut t = two();
        add(&mut t.a, 1, "Panel: crypto/trading");
        assert_eq!(sync(&mut t.a).sent, 1);
        assert_eq!(sync(&mut t.b).received, 1);
        let (x, y) = (&all(&t.a)[0], &all(&t.b)[0]);
        assert_eq!(
            (&x.title, &x.style, &x.color),
            (&y.title, &y.style, &y.color)
        );
        assert_eq!(y.collections, ["Work"]);
        assert_eq!(x.created_at, y.created_at);
        for (p, q) in x.assets.iter().zip(&y.assets) {
            assert_eq!(fs::read(&p.path).unwrap(), fs::read(&q.path).unwrap());
        }
        assert!(y.thumb.is_file());
        let f = Filter {
            text: "neon crypto".into(),
            ..Default::default()
        };
        assert_eq!(t.b.search(&f).unwrap().items.len(), 1);
        // Nothing left to do, so nothing is written.
        for l in [&mut t.a, &mut t.b] {
            sync(l);
            let before = l.db.total_changes();
            assert_eq!(sync(l), Report::default());
            assert_eq!(l.db.total_changes(), before);
        }
    }

    #[test]
    fn changes_on_both_sides_are_all_kept() {
        let mut t = two();
        let a = add(&mut t.a, 1, "One");
        sync(&mut t.a);
        sync(&mut t.b);
        let b = all(&t.b)[0].id;
        t.a.set_favorite(a, true).unwrap();
        t.a.remove_facet(a, Facet::Style, "neon").unwrap();
        t.a.set_in_collection(a, "Work", false).unwrap();
        let m = Meta {
            notes: Some("nice glow".into()),
            style: vec!["glass".into()],
            ..Default::default()
        };
        t.b.update_meta(b, &m, false).unwrap();
        sync(&mut t.a);
        sync(&mut t.b);
        sync(&mut t.a);
        for l in [&t.a, &t.b] {
            let i = &all(l)[0];
            assert!(i.favorite);
            assert_eq!(
                (i.notes.as_str(), &i.style[..]),
                ("nice glow", &["glass".to_string()][..])
            );
            assert!(i.collections.is_empty());
        }
        // The same field in both: the newest one stays, on both sides.
        let title = |s: &str| Meta {
            title: Some(s.into()),
            ..Default::default()
        };
        t.a.update_meta(a, &title("older"), false).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        t.b.update_meta(b, &title("newer"), false).unwrap();
        sync(&mut t.b);
        sync(&mut t.a);
        sync(&mut t.b);
        assert_eq!(all(&t.a)[0].title, "newer");
        assert_eq!(all(&t.b)[0].title, "newer");
    }

    /// Like Drive does: each library has its own copy of the folder, and when both changed a file
    /// only one version stays. Copies everything of `from` over `to`.
    fn arrive(from: &Path, to: &Path) {
        let _ = fs::remove_dir_all(to);
        let ok = std::process::Command::new("cp")
            .args([Path::new("-Rp"), from, to])
            .status()
            .unwrap();
        assert!(ok.success());
    }

    #[test]
    fn a_change_whose_file_was_replaced_is_written_again() {
        for b_wins in [true, false] {
            let mut t = two();
            let a = add(&mut t.a, 1, "One");
            sync(&mut t.a);
            let (mine, other) = (t.folder.clone(), t.folder.with_file_name("other"));
            arrive(&mine, &other);
            Config {
                on: true,
                folder: other.clone(),
            }
            .save(&t.b.root)
            .unwrap();
            sync(&mut t.b);
            let b = all(&t.b)[0].id;

            // Both change it, and both write their copy before seeing the other one.
            t.a.set_favorite(a, true).unwrap();
            t.a.remove_facet(a, Facet::Style, "neon").unwrap();
            sync(&mut t.a);
            let m = Meta {
                notes: Some("nice glow".into()),
                tag: vec!["fintech".into()],
                ..Default::default()
            };
            t.b.update_meta(b, &m, false).unwrap();
            sync(&mut t.b);

            // One version replaces the other everywhere, and then they take turns.
            let (won, lost) = if b_wins {
                (&other, &mine)
            } else {
                (&mine, &other)
            };
            arrive(won, lost);
            for _ in 0..2 {
                sync(&mut t.a);
                arrive(&mine, &other);
                sync(&mut t.b);
                arrive(&other, &mine);
            }
            for l in [&t.a, &t.b] {
                let i = &all(l)[0];
                assert!(i.favorite, "b_wins={b_wins}");
                assert_eq!(i.notes, "nice glow");
                assert!(i.style.is_empty());
                assert_eq!(i.tag, ["fintech"]);
            }
            for l in [&mut t.a, &mut t.b] {
                assert_eq!(sync(l), Report::default());
            }
        }
    }

    #[test]
    fn a_change_made_after_a_deletion_brings_the_item_back() {
        let mut t = two();
        let a = add(&mut t.a, 1, "One");
        sync(&mut t.a);
        sync(&mut t.b);
        let (mine, other) = (t.folder.clone(), t.folder.with_file_name("other"));
        arrive(&mine, &other);
        t.a.delete(a).unwrap();
        sync(&mut t.a);
        // It was already synced to B's copy when the deletion arrived.
        std::thread::sleep(std::time::Duration::from_millis(5));
        let c = |folder: &Path| Config {
            on: true,
            folder: folder.into(),
        };
        c(&other).save(&t.b.root).unwrap();
        let b = all(&t.b)[0].id;
        t.b.set_favorite(b, true).unwrap();
        sync(&mut t.b);
        c(&mine).save(&t.b.root).unwrap();
        assert_eq!(sync(&mut t.b).sent, 1);
        assert_eq!(sync(&mut t.a).received, 1);
        assert!(all(&t.a)[0].favorite);
    }

    #[test]
    fn joining_gives_the_same_in_any_order() {
        let version = |notes: &str, at: i64, tag: Option<&str>, tagged: i64| {
            let mut s = Shared {
                notes: notes.into(),
                tag: tag.into_iter().map(String::from).collect(),
                ..Default::default()
            };
            s.changed.insert("notes".into(), at);
            s.changed.insert("tag:ai".into(), tagged);
            s
        };
        let all = [
            version("a", 5, Some("ai"), 1),
            version("b", 7, None, 4),
            version("c", 7, Some("ai"), 3),
        ];
        let text = |s: &Shared| serde_json::to_string(s).unwrap();
        let [a, b, c] = &all;
        let m = merge(&merge(a, b), c);
        assert_eq!(text(&m), text(&merge(a, &merge(c, b))));
        assert_eq!(text(&m), text(&merge(&m, a)));
        assert_eq!((m.notes.as_str(), m.tag.len()), ("c", 0));
    }

    #[test]
    fn deleting_reaches_the_other_side_but_never_loses_a_later_change() {
        let mut t = two();
        let one = add(&mut t.a, 1, "One");
        let two_ = add(&mut t.a, 2, "Two");
        sync(&mut t.a);
        sync(&mut t.b);
        t.a.delete(one).unwrap();
        t.a.delete(two_).unwrap();
        let b = all(&t.b).iter().find(|i| i.title == "Two").unwrap().id;
        t.b.set_favorite(b, true).unwrap();
        assert_eq!(sync(&mut t.a).deleted, 2);
        assert_eq!(there(&t), 0);
        let r = sync(&mut t.b);
        assert_eq!((r.deleted, r.sent), (1, 1));
        assert_eq!(sync(&mut t.a).received, 1);
        for l in [&t.a, &t.b] {
            assert_eq!(all(l).len(), 1);
            assert_eq!(all(l)[0].title, "Two");
        }
    }

    #[test]
    fn a_missing_or_empty_folder_deletes_nothing() {
        let mut t = two();
        add(&mut t.a, 1, "One");
        sync(&mut t.a);
        // Drive has not listed the item yet.
        let dir = fs::read_dir(t.folder.join("items"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let aside = t.folder.join("aside");
        fs::rename(&dir, &aside).unwrap();
        assert_eq!(sync(&mut t.a).waiting, 1);
        assert_eq!((all(&t.a).len(), there(&t)), (1, 0));
        fs::rename(&aside, &dir).unwrap();
        assert_eq!(sync(&mut t.a), Report::default());
        // Gone for long: it goes back.
        fs::remove_dir_all(&dir).unwrap();
        sync(&mut t.a);
        t.a.db
            .execute("UPDATE sync SET missing_since=1", [])
            .unwrap();
        assert_eq!(sync(&mut t.a).sent, 1);
        assert_eq!(there(&t), 1);
        // Drive is closed.
        fs::rename(&t.folder, t.folder.with_extension("x")).unwrap();
        assert!(run(&mut t.a, true).is_err());
        assert_eq!(all(&t.a).len(), 1);
    }

    #[test]
    fn half_arrived_items_wait_and_bad_ones_stay_out() {
        let mut t = two();
        add(&mut t.a, 1, "One");
        sync(&mut t.a);
        let dir = fs::read_dir(t.folder.join("items"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let json = fs::read(dir.join("item.json")).unwrap();
        let main = fs::read(dir.join("main.png")).unwrap();
        fs::write(dir.join("main.png"), &main[..50]).unwrap();
        assert_eq!(sync(&mut t.b).waiting, 1);
        fs::write(dir.join("main.png"), &main).unwrap();
        fs::write(dir.join("item.json"), &json[..80]).unwrap();
        assert_eq!(sync(&mut t.b).waiting, 1);
        let evil = String::from_utf8(json.clone())
            .unwrap()
            .replace("page.html", "../../x.html");
        fs::write(dir.join("item.json"), evil).unwrap();
        assert_eq!(run(&mut t.b, true).unwrap().errors.len(), 1);
        assert!(all(&t.b).is_empty());
        fs::write(dir.join("item.json"), json).unwrap();
        assert_eq!(sync(&mut t.b).received, 1);
    }

    fn only_item(t: &Two) -> PathBuf {
        let mut all = fs::read_dir(t.folder.join("items")).unwrap();
        all.next().unwrap().unwrap().path()
    }

    #[test]
    fn links_in_the_folder_are_never_followed() {
        let mut t = two();
        let id = add(&mut t.a, 1, "One");
        sync(&mut t.a);
        let dir = only_item(&t);
        let private = t.folder.with_file_name("private.txt");
        fs::write(&private, "secret").unwrap();

        // Out: a listed file that is really a link to something private.
        let json = fs::read_to_string(dir.join("item.json")).unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v["files"]["leak.txt"] = 6.into();
        fs::write(dir.join("item.json"), v.to_string()).unwrap();
        std::os::unix::fs::symlink(&private, dir.join("leak.txt")).unwrap();
        assert_eq!(run(&mut t.b, true).unwrap().received, 0);
        assert!(all(&t.b).is_empty());

        // In: writing the item must not reach the file behind the link.
        fs::remove_file(dir.join("item.json")).unwrap();
        std::os::unix::fs::symlink(&private, dir.join("item.json")).unwrap();
        t.a.set_favorite(id, true).unwrap();
        let _ = run(&mut t.a, true);
        assert_eq!(fs::read_to_string(&private).unwrap(), "secret");
    }

    #[test]
    fn unsafe_values_from_the_folder_stay_out() {
        let mut t = two();
        add(&mut t.a, 1, "One");
        sync(&mut t.a);
        let json = only_item(&t).join("item.json");
        let good: serde_json::Value = serde_json::from_slice(&fs::read(&json).unwrap()).unwrap();
        let bad: [fn(&mut serde_json::Value); 5] = [
            |v| v["changed"]["title"] = i64::MAX.into(),
            |v| v["url"] = "file:///etc/passwd".into(),
            |v| v["thumb_ratio"] = 1e30.into(),
            |v| v["assets"][1]["role"] = "offline".into(),
            |v| v["assets"][1]["duration_ms"] = 1000.into(),
        ];
        for change in bad {
            let mut v = good.clone();
            change(&mut v);
            fs::write(&json, v.to_string()).unwrap();
            assert_eq!(run(&mut t.b, true).unwrap().errors.len(), 1);
        }
        assert!(all(&t.b).is_empty());
        fs::write(&json, good.to_string()).unwrap();
        assert_eq!(sync(&mut t.b).received, 1);
    }

    #[test]
    fn an_item_changed_during_a_pass_is_left_for_the_next_one() {
        let mut t = two();
        let id = add(&mut t.a, 1, "One");
        let seen = read_local(&t.a).unwrap().into_values().next().unwrap();
        t.a.set_favorite(id, true).unwrap();
        let mut new = seen.clone();
        new.title = "Other".into();
        assert!(!apply_local(&mut t.a, &seen, &new).unwrap());
        assert!(!t.a.delete_unchanged(&seen.uid, seen.updated_at).unwrap());
        assert_eq!(all(&t.a)[0].title, "One");
        assert!(all(&t.a)[0].favorite);
    }

    #[test]
    fn the_library_cannot_sync_with_itself() {
        let d = tempfile::tempdir().unwrap();
        let root = d.path().join("UI Place");
        let mut l = Library::open(&root).unwrap();
        for place in [d.path(), &root, &root.join("items")] {
            assert!(turn_on(&mut l, place).is_err(), "{}", place.display());
        }
        assert!(!Config::load(&root).on);
    }

    #[test]
    fn collection_names_that_differ_in_case_do_not_go_back_and_forth() {
        let mut t = two();
        t.b.create_collection("WORK").unwrap();
        add(&mut t.a, 1, "One");
        sync(&mut t.a);
        sync(&mut t.b);
        sync(&mut t.a);
        assert_eq!(sync(&mut t.b), Report::default());
        assert_eq!(all(&t.b)[0].collections, ["WORK"]);
    }

    #[test]
    fn turning_it_off_and_on_joins_both_libraries() {
        let mut t = two();
        let a = add(&mut t.a, 1, "One");
        sync(&mut t.a);
        turn_off(&t.a).unwrap();
        assert!(run(&mut t.a, true).is_err());
        t.a.set_favorite(a, true).unwrap();
        add(&mut t.b, 2, "Two");
        sync(&mut t.b);
        let folder = t.folder.clone();
        assert_eq!(turn_on(&mut t.a, &folder).unwrap().folder, folder);
        sync(&mut t.a);
        sync(&mut t.b);
        assert_eq!((all(&t.a).len(), all(&t.b).len()), (2, 2));
        assert!(all(&t.b).iter().any(|i| i.favorite));
        let inside = t.a.root.join("items");
        assert!(turn_on(&mut t.a, &inside).is_err());
    }

    #[test]
    fn an_older_library_is_upgraded() {
        let d = tempfile::tempdir().unwrap();
        let mut l = Library::open(d.path()).unwrap();
        add(&mut l, 1, "Old");
        l.db.execute_batch(
            "DROP TABLE sync; ALTER TABLE items DROP COLUMN updated_at;
             ALTER TABLE assets DROP COLUMN duration_ms; PRAGMA user_version=1;",
        )
        .unwrap();
        drop(l);
        let l = Library::open(d.path()).unwrap();
        assert_eq!(all(&l)[0].title, "Old");
        let same: bool =
            l.db.query_row("SELECT updated_at=created_at FROM items", [], |r| r.get(0))
                .unwrap();
        assert!(same);
    }

    #[test]
    fn finds_google_drive() {
        let d = tempfile::tempdir().unwrap();
        let drive = d.path().join("GoogleDrive-x@example.com");
        fs::create_dir_all(drive.join("Mi unidad")).unwrap();
        fs::create_dir_all(drive.join("Otros ordenadores")).unwrap();
        fs::create_dir_all(d.path().join("Dropbox/My Drive")).unwrap();
        assert_eq!(drives_in(d.path()), [drive.join("Mi unidad")]);
    }
}
