//! Saving things: links, pasted pictures and files.

use super::*;

impl Workspace {
    /// Runs `work` in the background with its own connection to the library.
    pub(super) fn save_in_background(
        &mut self,
        label: String,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Vec<anyhow::Result<grab::Saved>> + Send + 'static,
    ) {
        self.next_job += 1;
        let id = self.next_job;
        self.jobs.push((id, label.into()));
        cx.notify();
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let results = task.await;
            let _ = this.update(cx, |this, cx| {
                this.jobs.retain(|j| j.0 != id);
                let (text, bad) = summary(&results);
                this.show_toast(text, bad, cx);
                this.reload(cx);
            });
        })
        .detach();
    }

    pub(super) fn meta_for_new(&self) -> Meta {
        Meta {
            collections: self.filter.collection.iter().cloned().collect(),
            ..Default::default()
        }
    }

    pub(super) fn save_links(&mut self, links: &[&str], cx: &mut Context<Self>) {
        let urls: Result<Vec<_>, _> = links.iter().map(|l| capture::check_url(l)).collect();
        let urls = match urls {
            Ok(u) => u,
            Err(e) => return self.show_toast(format!("{e:#}"), true, cx),
        };
        let label = match &urls[..] {
            [one] => format!("Saving {}", one.host_str().unwrap_or_default()),
            many => format!("Saving {} links", many.len()),
        };
        let meta = self.meta_for_new();
        // One by one, because each may need a browser of its own.
        self.save_in_background(label, cx, move || {
            urls.into_iter()
                .map(|u| {
                    let options = capture::Options::default();
                    grab::prepare_link(u.as_str(), meta.clone(), options, false)
                        .and_then(grab::save)
                })
                .collect()
        });
    }

    pub(super) fn save_pasted(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        let mut meta = self.meta_for_new();
        meta.title = Some("Pasted image".into());
        self.save_in_background("Saving image".into(), cx, move || {
            let new = NewItem {
                kind: "image".into(),
                url: String::new(),
                assets: AssetInput::images([bytes]),
                meta,
                force: false,
            };
            vec![grab::save((new, vec![]))]
        });
    }

    pub(super) fn save_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        let files = media_files(paths);
        if files.is_empty() {
            return self.show_toast("No images or videos there", true, cx);
        }
        let label = match &files[..] {
            [one] => {
                let name = one.file_stem().unwrap_or_default().to_string_lossy();
                format!("Saving {name}")
            }
            many => format!("Saving {} files", many.len()),
        };
        let meta = self.meta_for_new();
        // One by one: a folder can have hundreds. They show up as they are saved.
        self.save_in_background(label, cx, move || {
            let save = |f: PathBuf| {
                grab::prepare_files(&[f], None, false, meta.clone(), false).and_then(grab::save)
            };
            files.into_iter().map(save).collect()
        });
    }

    pub(super) fn submit_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.link.read(cx).text().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.link.update(cx, |i, cx| i.clear(cx));
        self.dialog = None;
        window.focus(&self.focus);
        self.save_links(&[&text], cx);
    }

    pub(super) fn paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        let Some(clip) = cx.read_from_clipboard() else {
            return;
        };
        if let Some(b) = clip.entries().iter().find_map(|e| match e {
            ClipboardEntry::Image(i) => Some(i.bytes.clone()),
            _ => None,
        }) {
            return self.save_pasted(b, cx);
        }
        let text = clip.text().unwrap_or_default();
        let links: Vec<&str> = text
            .split_whitespace()
            .filter(|w| w.starts_with("http://") || w.starts_with("https://"))
            .take(10)
            .collect();
        if links.is_empty() {
            return self.show_toast("Copy an image or a link first", true, cx);
        }
        self.save_links(&links, cx);
    }

    pub(super) fn choose_files(
        &mut self,
        _: &ChooseFiles,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.dialog = None;
        window.focus(&self.focus);
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some("Add".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| this.save_paths(&paths, cx));
            }
        })
        .detach();
    }
}

/// What to tell about everything one job saved, and whether something went wrong.
fn summary(results: &[anyhow::Result<grab::Saved>]) -> (String, bool) {
    let (mut saved, mut known, mut failed) = (0, 0, 0);
    let (mut note, mut error) = (None, None);
    for r in results {
        match r {
            Ok(s) => {
                match s.added {
                    Added::New(_) => saved += 1,
                    Added::Duplicate(_) => known += 1,
                }
                note = note.or(s.warnings.first());
            }
            Err(e) => {
                failed += 1;
                error.get_or_insert(e);
            }
        }
    }
    if let [_] = results {
        return match (error, known, note) {
            (Some(e), ..) => (friendly(e), true),
            (_, 1, _) => ("Already in your library".into(), false),
            (_, _, Some(n)) => (format!("Saved. {n}"), false),
            _ => ("Saved".into(), false),
        };
    }
    let mut text = format!("Saved {saved}");
    if known > 0 {
        text += &format!(", {known} already in your library");
    }
    if let Some(e) = error {
        text += &format!(", {failed} failed: {}", friendly(e));
    }
    (text, failed > 0)
}

/// Errors written for agents mention commands; say it for a person.
fn friendly(e: &anyhow::Error) -> String {
    let s = format!("{e:#}");
    if s.contains("uiplace add") {
        "This site blocks automatic saving. Ask your agent to save it with your browser, or paste a screenshot."
            .into()
    } else {
        s
    }
}

/// The images and videos among `paths`, looking one level inside folders.
fn media_files(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut inside: Vec<_> = std::fs::read_dir(p)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.is_file() && grab::is_media(p))
                .collect();
            inside.sort();
            out.extend(inside);
        } else if grab::is_media(p) {
            out.push(p.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_images_and_videos_in_folders_and_ignores_the_rest() {
        let d = std::env::temp_dir().join(format!("uiplace-test-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for f in ["b.PNG", "a.webp", "notes.txt", "d.mp4"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        std::fs::create_dir_all(d.join("folder.png")).unwrap();
        let found = media_files(&[
            d.clone(),
            PathBuf::from("/x/c.jpg"),
            PathBuf::from("/x/d.pdf"),
        ]);
        let names: Vec<_> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
            .collect();
        std::fs::remove_dir_all(&d).unwrap();
        assert_eq!(names, ["a.webp", "b.PNG", "d.mp4", "c.jpg"]);
    }
}
