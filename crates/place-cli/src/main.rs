//! `uiplace`: how any agent saves to the library, describes what it saved and searches it.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};
use clap::{Args, Parser, Subcommand};
use place_core::{Added, Facet, Filter, Item, Library, Meta, capture, grab, store, sync};
use serde_json::json;

#[derive(Parser)]
#[command(
    name = "uiplace",
    version,
    about = "Save, describe and search interesting UI"
)]
struct Cli {
    /// Print JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Save a website, a post on X, a Pinterest/Behance/Dribbble page, or images and videos
    Add {
        /// One link, or several files or links of images and videos. The first is the cover, unless there is a video
        #[arg(required = true)]
        what: Vec<String>,
        /// The page the images came from
        #[arg(long)]
        url: Option<String>,
        /// The files are screenshots of a live website
        #[arg(long)]
        website: bool,
        /// Ask a website for its dark version
        #[arg(long)]
        dark: bool,
        /// Save it even if it is already in the library
        #[arg(long)]
        force: bool,
        #[command(flatten)]
        meta: MetaArgs,
    },
    /// Describe a saved item (adds to what it has)
    Tag {
        id: i64,
        /// Replace the lists given instead of adding to them
        #[arg(long)]
        replace: bool,
        #[command(flatten)]
        meta: MetaArgs,
    },
    /// Find items, for example: uiplace search neon analytics --mode dark
    Search {
        words: Vec<String>,
        #[command(flatten)]
        filter: FilterArgs,
    },
    /// Newest items
    List {
        #[command(flatten)]
        filter: FilterArgs,
    },
    /// Everything about one item, with the paths of its files
    Show { id: i64 },
    /// Styles, types, components and tags already in use
    Tags,
    /// Large pictures on a page, without saving
    Images { url: String },
    /// Print JavaScript that lists a page's images, to run in any browser you control
    PageScript,
    /// Collections and how many items each has
    Collections,
    /// Mark or unmark as favorite
    Favorite {
        id: i64,
        #[arg(long)]
        off: bool,
    },
    /// Delete an item and its files
    Delete {
        id: i64,
        /// Needed, because it cannot be undone
        #[arg(long)]
        yes: bool,
    },
    /// Teach Claude Code, Codex and other agents how to use this library
    InstallSkill,
    /// Keep the library equal on several computers through Google Drive or another synced folder
    Sync {
        #[command(subcommand)]
        what: Option<SyncCmd>,
    },
    /// Print the library folder
    Path,
}

#[derive(Subcommand)]
enum SyncCmd {
    /// Start syncing with Google Drive, or with the folder given
    On { folder: Option<PathBuf> },
    /// Stop syncing (both copies stay)
    Off,
    /// Whether it is on, and with which folder
    Status,
}

#[derive(Args, Default)]
struct MetaArgs {
    #[arg(long)]
    title: Option<String>,
    #[arg(long)]
    description: Option<String>,
    /// neon, glass, minimal... (separate with commas)
    #[arg(long, value_delimiter = ',')]
    style: Vec<String>,
    /// dashboard, landing page, login...
    #[arg(long = "type", value_delimiter = ',')]
    types: Vec<String>,
    /// charts, sidebar, pricing table...
    #[arg(long, value_delimiter = ',')]
    component: Vec<String>,
    /// Anything else worth searching for
    #[arg(long, value_delimiter = ',')]
    tag: Vec<String>,
    /// dark or light (found automatically)
    #[arg(long, value_parser = ["dark", "light"])]
    mode: Option<String>,
    #[arg(long)]
    author: Option<String>,
    #[arg(long)]
    notes: Option<String>,
    /// Put it in this collection (created if missing)
    #[arg(long)]
    collection: Vec<String>,
}

impl MetaArgs {
    fn into_meta(self) -> Meta {
        Meta {
            title: self.title,
            description: self.description,
            author: self.author,
            notes: self.notes,
            mode: self.mode,
            style: self.style,
            types: self.types,
            component: self.component,
            tag: self.tag,
            collections: self.collection,
        }
    }
}

#[derive(Args)]
struct FilterArgs {
    #[arg(long, value_delimiter = ',')]
    style: Vec<String>,
    #[arg(long = "type", value_delimiter = ',')]
    types: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    component: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    tag: Vec<String>,
    #[arg(long, value_delimiter = ',')]
    color: Vec<String>,
    #[arg(long, value_parser = ["dark", "light"])]
    mode: Option<String>,
    /// Behance, Pinterest, linear.app...
    #[arg(long)]
    source: Option<String>,
    #[arg(long)]
    collection: Option<String>,
    #[arg(long)]
    favorite: bool,
    /// Only items nobody has described yet
    #[arg(long)]
    untagged: bool,
    #[arg(long, default_value_t = 20)]
    limit: usize,
}

impl FilterArgs {
    fn into_filter(self, text: String) -> Filter {
        let mut facets = Vec::new();
        for (f, vs) in [
            (Facet::Style, self.style),
            (Facet::Type, self.types),
            (Facet::Component, self.component),
            (Facet::Tag, self.tag),
            (Facet::Color, self.color),
        ] {
            facets.extend(vs.into_iter().map(|v| (f, v)));
        }
        Filter {
            text,
            facets,
            mode: self.mode,
            source: self.source,
            collection: self.collection,
            favorite: self.favorite,
            untagged: self.untagged,
            limit: Some(self.limit),
        }
    }
}

fn main() {
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> Result<()> {
    let json = cli.json;
    match cli.cmd {
        Cmd::Add {
            what,
            url,
            website,
            dark,
            force,
            meta,
        } => add(what, url, website, dark, force, meta.into_meta(), json),
        Cmd::Tag { id, replace, meta } => {
            let mut lib = Library::open_default()?;
            lib.update_meta(id, &meta.into_meta(), replace)?;
            sync_later();
            show(&lib.get(id)?, json)
        }
        Cmd::Search { words, filter } => list(filter.into_filter(words.join(" ")), json),
        Cmd::List { filter } => list(filter.into_filter(String::new()), json),
        Cmd::Show { id } => show(&Library::open_default()?.get(id)?, json),
        Cmd::Tags => {
            let lib = Library::open_default()?;
            let mut out = serde_json::Map::new();
            for f in Facet::ALL {
                let counts = lib.facet_counts(f)?;
                if json {
                    let m: serde_json::Map<_, _> =
                        counts.into_iter().map(|(k, n)| (k, n.into())).collect();
                    out.insert(f.key().into(), m.into());
                } else {
                    let v: Vec<_> = counts.iter().map(|(k, n)| format!("{k} ({n})")).collect();
                    println!("{}: {}", f.key(), v.join(", "));
                }
            }
            if json {
                println!("{}", serde_json::to_string_pretty(&out)?);
            }
            Ok(())
        }
        Cmd::Images { url } => {
            let page = grab::page_images(&url)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&page.images)?);
            } else {
                for i in page.images {
                    println!("{}x{}  {}  {}", i.width, i.height, i.url, i.alt);
                }
            }
            Ok(())
        }
        Cmd::PageScript => {
            println!("{}", grab::page_script());
            Ok(())
        }
        Cmd::Collections => {
            let c = Library::open_default()?.collections()?;
            if json {
                println!("{}", serde_json::to_string_pretty(&c)?);
            } else {
                for c in c {
                    println!("{} ({})", c.name, c.count);
                }
            }
            Ok(())
        }
        Cmd::Favorite { id, off } => {
            Library::open_default()?.set_favorite(id, !off)?;
            sync_later();
            say(json, json!({"id": id, "favorite": !off}), || {
                let done = if off { "is no longer" } else { "is now" };
                format!("#{id} {done} a favorite")
            })
        }
        Cmd::Sync { what } => sync_cmd(what, json),
        Cmd::Delete { id, yes } => {
            let mut lib = Library::open_default()?;
            let it = lib.get(id)?;
            if !yes {
                bail!(
                    "this deletes #{id} \"{}\" for good. Repeat with --yes",
                    it.title
                );
            }
            lib.delete(id)?;
            sync_later();
            say(json, json!({"deleted": id}), || {
                format!("Deleted #{id} {}", it.title)
            })
        }
        Cmd::InstallSkill => {
            let files = place_core::skill::install()?;
            say(json, json!(files), || {
                let all: Vec<_> = files.iter().map(|f| f.display().to_string()).collect();
                all.join("\n")
            })
        }
        Cmd::Path => {
            let root = store::default_root();
            say(json, json!({"path": root}), || root.display().to_string())
        }
    }
}

/// One answer, for a program or for a person.
fn say(json: bool, data: serde_json::Value, text: impl FnOnce() -> String) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(&data)?);
    } else {
        println!("{}", text());
    }
    Ok(())
}

/// The app may be closed, so a change made from here syncs by itself, without making anyone wait.
fn sync_later() {
    use std::{os::unix::process::CommandExt, process::Stdio};
    if !sync::Config::load(&store::default_root()).on {
        return;
    }
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe)
            .arg("sync")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
    }
}

fn sync_cmd(what: Option<SyncCmd>, json: bool) -> Result<()> {
    let mut lib = Library::open_default()?;
    match what {
        Some(SyncCmd::Off) => {
            sync::turn_off(&lib)?;
            return say(json, json!({"on": false}), || {
                "Sync is off. Both copies stay as they are.".into()
            });
        }
        Some(SyncCmd::Status) => {
            let c = sync::Config::load(lib.root());
            if json {
                println!("{}", serde_json::to_string_pretty(&c)?);
            } else if c.on {
                println!("On: {}", c.folder.display());
            } else {
                println!("Off");
            }
            return Ok(());
        }
        Some(SyncCmd::On { folder }) => {
            let place = match folder {
                Some(f) => std::path::absolute(f)?,
                None => match &sync::google_drives()[..] {
                    [one] => one.clone(),
                    [] => bail!("Google Drive is not on this Mac. Install it, or give a folder"),
                    many => bail!(
                        "there are several Google Drives, give one of these:\n{}",
                        many.iter()
                            .map(|p| format!("  {}", p.display()))
                            .collect::<Vec<_>>()
                            .join("\n")
                    ),
                },
            };
            let c = sync::turn_on(&mut lib, &place)?;
            if !json {
                println!("Syncing with {}", c.folder.display());
            }
        }
        None => {}
    }
    let r = sync::run(&mut lib, true)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&r)?);
    } else {
        println!(
            "Sent {}, received {}, deleted {}, still arriving {}",
            r.sent, r.received, r.deleted, r.waiting
        );
    }
    if !r.errors.is_empty() {
        bail!("{}", r.errors.join("\n"));
    }
    Ok(())
}

fn add(
    what: Vec<String>,
    url: Option<String>,
    website: bool,
    dark: bool,
    force: bool,
    meta: Meta,
    json: bool,
) -> Result<()> {
    let files: Vec<PathBuf> = what.iter().map(PathBuf::from).collect();
    let (new, warnings) = if files.iter().all(|f| f.is_file()) {
        grab::prepare_files(&files, url.as_deref(), website, meta, force)?
    } else if let Some(f) = what.iter().find(|w| is_file_name(w)) {
        if Path::new(f).is_file() {
            bail!("give only files or only links");
        }
        bail!("there is no file {f}");
    } else if what.len() > 1 || url.is_some() {
        grab::prepare_links(&what, url.as_deref().unwrap_or_default(), meta, force)?
    } else {
        let link = &what[0];
        grab::prepare_link(link, meta, capture::Options { dark }, force)?
    };
    let mut lib = Library::open_default()?;
    let added = lib.add(new)?;
    sync_later();
    let item = lib.get(added.id())?;
    for w in &warnings {
        eprintln!("note: {w}");
    }
    let is_new = matches!(added, Added::New(_));
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(&serde_json::json!({"new": is_new, "item": item}))?
        );
        return Ok(());
    }
    if is_new {
        println!("Saved.");
    } else {
        println!("Already in the library, nothing was added (--force saves it anyway).");
    }
    show(&item, false)?;
    if !item.tagged {
        println!(
            "\nNot described yet. Look at the image above, then run:\n  uiplace tag {} --title \"…\" --description \"…\" --style … --type … --component …",
            item.id
        );
    }
    Ok(())
}

/// `shot.png` is a file that may be missing, not the website https://shot.png.
fn is_file_name(arg: &str) -> bool {
    !arg.contains("://")
        && (arg.starts_with(['/', '.', '~'])
            || (!arg.contains('/') && grab::is_media(arg.as_ref())))
}

fn list(f: Filter, json: bool) -> Result<()> {
    let r = Library::open_default()?.search(&f)?;
    if json {
        println!(
            "{}",
            serde_json::to_string_pretty(
                &serde_json::json!({"partial": r.partial, "items": r.items})
            )?
        );
        return Ok(());
    }
    if r.items.is_empty() {
        println!("Nothing found.");
    }
    if r.partial {
        println!("Nothing matches every word. These match some:");
    }
    for i in &r.items {
        let tags = [&i.types, &i.style, &i.component]
            .into_iter()
            .flatten()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        println!(
            "#{}  {}  [{} · {}]  {}",
            i.id, i.title, i.source, i.mode, tags
        );
        if let Some(a) = i.assets.first() {
            println!("     {}", a.path.display());
        }
    }
    Ok(())
}

fn show(i: &Item, json: bool) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(i)?);
        return Ok(());
    }
    println!("#{}  {}", i.id, i.title);
    let line = |k: &str, v: &str| {
        if !v.is_empty() {
            println!("  {k:<12} {v}");
        }
    };
    line("description", &i.description);
    line("source", &i.source);
    line("link", &i.url);
    line("author", &i.author);
    line("mode", &i.mode);
    for f in Facet::ALL {
        line(f.key(), &i.facet(f).join(", "));
    }
    line("palette", &i.palette.join(" "));
    line("collections", &i.collections.join(", "));
    line("notes", &i.notes);
    for a in &i.assets {
        let size = if a.is_video() {
            let seconds = a.duration_ms as f32 / 1000.0;
            format!("  ({}x{}, {seconds:.1} s)", a.width, a.height)
        } else if a.is_image() {
            format!("  ({}x{})", a.width, a.height)
        } else {
            String::new()
        };
        line(&a.role, &format!("{}{size}", a.path.display()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_commands_are_well_formed() {
        Cli::command().debug_assert();
    }

    #[test]
    fn a_missing_file_is_not_taken_for_a_website() {
        for f in ["shot.png", "./shot", "/tmp/a.mp4", "~/x", "Demo.MOV"] {
            assert!(is_file_name(f), "{f}");
        }
        for l in [
            "linear.app",
            "https://a.co/x.png",
            "a.co/x.png",
            "x.com/a/status/1",
        ] {
            assert!(!is_file_name(l), "{l}");
        }
    }
}
