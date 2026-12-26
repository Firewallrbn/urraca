//! When to sync, and what to say about it.

use super::*;

impl Workspace {
    pub(super) fn sync_if_needed(&mut self, cx: &mut Context<Self>) {
        // The command can turn it on and off too.
        let config = sync::Config::load(self.lib.root());
        if config != self.sync.config {
            self.sync.config = config;
            self.sync.error = None;
            cx.notify();
        }
        let s = &self.sync;
        let due = s
            .last
            .is_none_or(|t| t.elapsed() >= SYNC_EVERY.max(s.took * 20));
        // After a failure, wait for the next turn instead of trying again at once.
        let changed = s.error.is_none() && s.version != self.lib.version();
        if s.config.on && !s.running && (due || changed) {
            self.sync_now(cx);
        }
    }

    pub(super) fn sync_now(&mut self, cx: &mut Context<Self>) {
        if self.sync.running {
            return;
        }
        self.sync.running = true;
        self.sync.version = self.lib.version();
        let start = Instant::now();
        let root = self.lib.root().to_path_buf();
        // Its own connection: Drive can take long to bring a file.
        let task = cx
            .background_executor()
            .spawn(async move { sync::run(&mut Library::open(&root)?, false) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| {
                let error = match r {
                    Ok(r) => {
                        this.sync.waiting = r.waiting;
                        r.errors.into_iter().next()
                    }
                    Err(e) => Some(format!("{e:#}")),
                };
                let s = &mut this.sync;
                s.running = false;
                s.last = Some(Instant::now());
                s.took = start.elapsed();
                let is_new = error.is_some() && s.error.is_none();
                s.error = error.map(Into::into);
                if let Some(e) = s.error.clone().filter(|_| is_new && s.config.on) {
                    this.show_toast(format!("Sync: {e}"), true, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn turn_sync(&mut self, on: bool, cx: &mut Context<Self>) {
        if !on {
            match sync::turn_off(&self.lib) {
                Ok(()) => self.sync.config.on = false,
                Err(e) => self.show_toast(format!("{e:#}"), true, cx),
            }
            return cx.notify();
        }
        let before = &self.sync.config.folder;
        if before.is_dir() {
            return self.start_sync(before.clone(), cx);
        }
        match &sync::google_drives()[..] {
            [one] => self.start_sync(one.clone(), cx),
            _ => self.choose_sync_folder(cx),
        }
    }

    pub(super) fn start_sync(&mut self, place: PathBuf, cx: &mut Context<Self>) {
        // In the background, because it waits for a pass that is running.
        let root = self.lib.root().to_path_buf();
        let task = cx
            .background_executor()
            .spawn(async move { sync::turn_on(&mut Library::open(&root)?, &place) });
        cx.spawn(async move |this, cx| {
            let r = task.await;
            let _ = this.update(cx, |this, cx| match r {
                Ok(config) => {
                    this.sync.config = config;
                    this.sync.error = None;
                    this.sync.last = None;
                    this.sync_now(cx);
                }
                Err(e) => this.show_toast(format!("{e:#}"), true, cx),
            });
        })
        .detach();
    }

    pub(super) fn choose_sync_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Sync here".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(p) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.start_sync(p, cx));
            }
        })
        .detach();
    }

    pub(super) fn sync_status(&self) -> String {
        let s = &self.sync;
        if !s.config.on {
            return "Your library in Drive, equal on every computer with UI Place.".into();
        }
        if let Some(e) = &s.error {
            return e.to_string();
        }
        match (s.waiting, s.last) {
            (_, None) => "Syncing…".into(),
            (0, _) => "Everything is synced.".into(),
            (1, _) => "1 item is still arriving.".into(),
            (n, _) => format!("{n} items are still arriving."),
        }
    }
}
