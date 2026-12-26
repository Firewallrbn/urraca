<div align="center">
<img src="assets/icon.svg" width="72" height="72" alt="">

# UI Place

**A native macOS library for the interfaces you want to remember. Your AI agent saves and describes them; you find them with "neon with analytics".**

Rust · GPUI · SQLite · no account, no server, no AI key

![The library: saved websites and a video, with filters by type, style and color](docs/img/library.png)
</div>

Bookmarks forget what a page looked like, and screenshots cannot be searched. UI Place keeps both: tell Claude Code or Codex "save this UI: \<link>" and it captures the site, looks at it, and adds a title, style and tags. Later, the same agent can use what you saved as reference for something new.

![A video saved from X, playing next to its description, tags and colors](docs/img/video.png)

![A saved website: the full page next to its tags, colors, fonts and notes](docs/img/website.png)

<sub>In the pictures: a [design by Sean Galt](https://x.com/seanaiux/status/2136189668915818570), [PrecioReal](https://precioreal.com), [Blood](https://blood-lang.org) and [Dapta](https://dapta.ai), which belong to their authors. Pulse, in the last one, is invented: it is a page of [`docs/demo`](docs/demo).</sub>

## The interesting parts

- **Capturing a page as a person sees it.** A small Chrome DevTools client scrolls one screen at a time, closes pop-ups, waits until the pixels stop changing, and joins the pieces without repeating the menus that follow the scroll. ([`cdp.rs`](crates/place-core/src/cdp.rs), [`capture.rs`](crates/place-core/src/capture.rs))
- **Sync without a server.** Macs share a plain folder in Google Drive, never the database. Every field and tag carries the time it last changed, so changes made on two Macs are all kept in whatever order Drive brings them, even if it replaces a file with the other version. ([`sync.rs`](crates/place-core/src/sync.rs))
- **Video inside GPUI.** AVFoundation decodes, and each frame reaches the screen without being copied. ([`player.rs`](crates/place-app/src/player.rs))
- **Made for agents and people.** One command with JSON output, errors that say what to do next, and a [skill](skill/SKILL.md) that teaches the workflow.

```mermaid
graph LR
  agent(["Claude Code, Codex…"]) --> cli["place-cli<br/>uiplace"] --> core
  person(["You"]) --> app["place-app<br/>GPUI"] --> core
  core["place-core<br/>capture, search, sync"] --> db[("SQLite + files")]
  core <--> drive[("Synced folder")]
```

`place-core` knows nothing about the interface, so it is tested without opening a window. With 5,000 items, a search takes about 10 ms on an M-series Mac, and a test fails if it goes over 150.

## Install

You need macOS 13 or later, [Rust](https://rustup.rs) (stable), the Command Line Tools (`xcode-select --install`), and Chrome, Chromium, Brave or Edge to save websites and posts on X.

```sh
git clone https://github.com/Firewallrbn/ui-place.git
cd ui-place
scripts/bundle-macos.sh
open "dist/UI Place.app"
```

The script also puts `uiplace` in `~/.local/bin` and adds the skill to the agents it finds (`~/.claude`, `~/.codex`, `~/.agents`). Use `--app-only` to skip both.

## Use

```sh
uiplace add https://www.rust-lang.org       # screenshots, HTML, CSS, fonts, colors, spacing
uiplace add <post on x, pinterest, behance or dribbble link>   # the original images or video
uiplace add demo.mp4 --url https://…        # files you already have: images, MP4, MOV, M4V
uiplace tag 1 --style minimal --type "landing page"
uiplace search neon analytics --mode dark
uiplace show 1 --json                       # everything about it, with the paths of its files
```

In the app, ⌘V pastes a link or an image, and files can be dropped on the window.

| Saved from a website | |
|---|---|
| `main.png`, `full.png`, `section*.png` | First screen at 2x, the full page, and up to 8 sections |
| `design.json` | Fonts, type scale, colors, radii, shadows, spacing, CSS variables |
| `page.html`, `styles.css` | The page as drawn, without scripts |
| `offline.mhtml` | A copy that opens in Chrome without internet |

From a video it keeps the file, in the best quality offered, and eight frames at even steps. The frames are how an agent, which cannot watch a video, learns what moves in it.

## Sync

Turn it on in Settings, or with `uiplace sync on [folder]`. It works with Google Drive for desktop or any other synced folder (iCloud Drive, Dropbox). There is one folder per item, so the images also open from Drive on a phone.

If the same field changed on two Macs, the newest change stays. Deleting an item in the app deletes it everywhere. Deleting its folder in Drive does not: it is copied back after an hour.

## Privacy and limits

- The library stays in `~/Library/Application Support/UI Place`, and in your synced folder if you turn sync on. There is no telemetry.
- Websites open in a private browser with none of your logins. Pinterest, Behance and Dribbble pages that do not load there open for a moment in a background tab of your own browser, only if you use the Ardia browser; Behance always does.
- Posts on X are read through X's own public embed, without an account. Private posts, and the ones X does not allow to embed, cannot be saved.
- Some sites block automated browsers. The command then says how to save the page from your own.
- It is for personal reference. What you save still belongs to its authors.
- macOS only. The app is signed locally, not notarized, so it has to be built from source.

## Development

```sh
cargo test --workspace --locked
UIPLACE_HOME=$(mktemp -d) cargo run -p place-app    # an empty library, apart from yours
scripts/demo.sh                                     # makes the last picture above again
scripts/package.sh                                  # makes the disk image of a release
```

One test captures [a page made to be difficult](crates/place-core/tests/page.html) in a real Chrome, with a sticky menu, a late pop-up and sections that only appear on scroll, and checks every row of the result.

To release, change the version in `Cargo.toml` and push a tag like `v0.1.0`. GitHub builds the app and leaves a draft release to review.

The code uses parts of GPUI and Lucide: see [THIRD-PARTY.md](THIRD-PARTY.md).
