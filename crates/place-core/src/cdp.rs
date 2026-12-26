//! Just enough of the Chrome DevTools Protocol to open one page in a private, headless browser.

use std::{
    net::TcpStream,
    path::PathBuf,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

pub fn find_browser() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("UIPLACE_BROWSER") {
        return Some(p.into());
    }
    [
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "/usr/bin/google-chrome",
        "/usr/bin/chromium",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|p| p.exists())
}

pub struct Browser {
    child: Child,
    ws: WebSocket<TcpStream>,
    session: String,
    next_id: u64,
    /// See `keep`.
    pub events: Vec<Value>,
    // Last, so the browser is already gone when its profile is removed.
    _profile: tempfile::TempDir,
}

impl Drop for Browser {
    fn drop(&mut self) {
        let _ = self.ws.send(Message::text(
            json!({"id": 0, "method": "Browser.close"}).to_string(),
        ));
        let end = Instant::now() + Duration::from_secs(2);
        while Instant::now() < end {
            if matches!(self.child.try_wait(), Ok(Some(_))) {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Browser {
    /// Starts with an empty profile: none of the user's logins or cookies are in it.
    pub fn launch() -> Result<Self> {
        let exe = find_browser().context(
            "no Chrome, Chromium, Brave or Edge found (set UIPLACE_BROWSER to its executable)",
        )?;
        let profile = tempfile::Builder::new().prefix("uiplace-").tempdir()?;
        let mut child = Command::new(&exe)
            .args([
                "--headless=new",
                "--remote-debugging-port=0",
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-extensions",
                "--disable-sync",
                "--mute-audio",
                "--hide-scrollbars",
                "--window-size=1440,900",
            ])
            .arg(format!("--user-data-dir={}", profile.path().display()))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .with_context(|| format!("could not start {}", exe.display()))?;
        match Self::attach(&profile, &mut child) {
            Ok((ws, session, next_id)) => Ok(Self {
                child,
                ws,
                session,
                next_id,
                events: Vec::new(),
                _profile: profile,
            }),
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                Err(e)
            }
        }
    }

    fn attach(
        profile: &tempfile::TempDir,
        child: &mut Child,
    ) -> Result<(WebSocket<TcpStream>, String, u64)> {
        let port_file = profile.path().join("DevToolsActivePort");
        let end = Instant::now() + Duration::from_secs(20);
        let (port, path) = loop {
            if let Ok(s) = std::fs::read_to_string(&port_file)
                && let Some((a, b)) = s.trim().split_once('\n')
                && let Ok(p) = a.parse::<u16>()
            {
                break (p, b.to_string());
            }
            if let Some(status) = child.try_wait()? {
                bail!("the browser closed as soon as it started ({status})");
            }
            if Instant::now() > end {
                bail!("the browser did not start in time");
            }
            std::thread::sleep(Duration::from_millis(30));
        };
        let stream = TcpStream::connect(("127.0.0.1", port))?;
        let config = tungstenite::protocol::WebSocketConfig::default()
            .max_message_size(None)
            .max_frame_size(None);
        let (ws, _) = tungstenite::client::client_with_config(
            format!("ws://127.0.0.1:{port}{path}"),
            stream,
            Some(config),
        )
        .map_err(|e| anyhow::anyhow!("could not talk to the browser: {e}"))?;
        let mut boot = Boot { ws, next_id: 1 };
        let target = boot.call("Target.createTarget", json!({"url": "about:blank"}))?;
        let session = boot.call(
            "Target.attachToTarget",
            json!({"targetId": target["targetId"], "flatten": true}),
        )?;
        let s = session["sessionId"].as_str().context("no session")?.into();
        Ok((boot.ws, s, boot.next_id))
    }

    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.call_within(method, params, Duration::from_secs(45))
    }

    pub fn call_within(&mut self, method: &str, params: Value, limit: Duration) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        self.ws.send(Message::text(
            json!({"id": id, "method": method, "params": params, "sessionId": self.session})
                .to_string(),
        ))?;
        let end = Instant::now() + limit;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Some(v) = self.read(left)? else {
                bail!("{method} took too long");
            };
            if v["id"] == id {
                if let Some(e) = v.get("error") {
                    bail!("{method}: {}", e["message"].as_str().unwrap_or("failed"));
                }
                return Ok(v["result"].clone());
            }
            self.keep(v);
        }
    }

    /// Collects events for `t`, or until `stop` says so.
    pub fn pump(&mut self, t: Duration, mut stop: impl FnMut(&Value) -> bool) -> Result<bool> {
        let end = Instant::now() + t;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Some(v) = self.read(left)? else {
                return Ok(false);
            };
            let done = stop(&v);
            self.keep(v);
            if done {
                return Ok(true);
            }
        }
    }

    /// Pages send thousands of events; only these are ever looked at again.
    fn keep(&mut self, v: Value) {
        if matches!(
            v["method"].as_str(),
            Some("Page.loadEventFired" | "Network.responseReceived" | "CSS.styleSheetAdded")
        ) {
            self.events.push(v);
        }
    }

    fn read(&mut self, left: Duration) -> Result<Option<Value>> {
        if left.is_zero() {
            return Ok(None);
        }
        // tungstenite keeps what it has read of a message, so a timeout here loses nothing.
        self.ws.get_ref().set_read_timeout(Some(left))?;
        match self.ws.read() {
            Ok(Message::Text(t)) => Ok(Some(serde_json::from_str(&t)?)),
            Ok(Message::Close(_)) => bail!("the browser closed"),
            Ok(_) => Ok(Some(Value::Null)),
            Err(tungstenite::Error::Io(e))
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }

    /// Runs JavaScript in the page and returns its value.
    pub fn eval(&mut self, js: &str) -> Result<Value> {
        let r = self.call(
            "Runtime.evaluate",
            json!({"expression": js, "awaitPromise": true, "returnByValue": true}),
        )?;
        if let Some(e) = r.get("exceptionDetails") {
            bail!(
                "page script failed: {}",
                e["exception"]["description"].as_str().unwrap_or("unknown")
            );
        }
        Ok(r["result"]["value"].clone())
    }
}

struct Boot {
    ws: WebSocket<TcpStream>,
    next_id: u64,
}

impl Boot {
    fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        self.next_id += 1;
        let id = self.next_id;
        self.ws
            .get_ref()
            .set_read_timeout(Some(Duration::from_secs(15)))?;
        self.ws.send(Message::text(
            json!({"id": id, "method": method, "params": params}).to_string(),
        ))?;
        loop {
            if let Message::Text(t) = self.ws.read()? {
                let v: Value = serde_json::from_str(&t)?;
                if v["id"] == id {
                    return Ok(v["result"].clone());
                }
            }
        }
    }
}
