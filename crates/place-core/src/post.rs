//! Posts on X. The site only opens for people who are signed in, but any post can be embedded in
//! other pages, so this opens the official embed and reads what it receives.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::cdp::Browser;

#[derive(Debug, PartialEq)]
pub enum Media {
    Photo(String),
    Video(String),
}

#[derive(Debug)]
pub struct Post {
    pub url: String,
    pub title: String,
    pub text: String,
    pub author: String,
    pub media: Vec<Media>,
}

/// The number of a post, from any of the forms its link takes.
pub fn id(url: &str) -> Option<String> {
    let url = url::Url::parse(url).ok()?;
    let host = url.host_str()?;
    if !["x.com", "twitter.com"]
        .iter()
        .any(|d| host == *d || host.strip_suffix(d).is_some_and(|h| h.ends_with('.')))
    {
        return None;
    }
    let mut parts = url.path_segments()?;
    parts.find(|p| *p == "status")?;
    let id = parts.next()?;
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_string())
}

pub fn read(id: &str) -> Result<Post> {
    let mut b = Browser::launch()?;
    b.call("Network.enable", json!({}))?;
    b.call(
        "Page.navigate",
        json!({"url": format!("https://platform.twitter.com/embed/Tweet.html?id={id}&dnt=true")}),
    )?;
    let mut answer: Option<(String, i64)> = None;
    let done = b.pump(Duration::from_secs(25), |e| {
        let p = &e["params"];
        if e["method"] == "Network.responseReceived"
            && p["response"]["url"]
                .as_str()
                .is_some_and(|u| u.contains("/tweet-result?"))
        {
            answer = Some((
                p["requestId"].as_str().unwrap_or_default().into(),
                p["response"]["status"].as_i64().unwrap_or(0),
            ));
        }
        e["method"] == "Network.loadingFinished"
            && answer.as_ref().is_some_and(|a| p["requestId"] == a.0)
    })?;
    let Some((request, status)) = answer.filter(|_| done) else {
        bail!("X did not answer. Try again in a moment");
    };
    match status {
        200 => {}
        404 => bail!("this post does not exist, or its account is private"),
        s => bail!("X did not show this post (status {s}). Try again in a moment"),
    }
    let body = b.call("Network.getResponseBody", json!({"requestId": request}))?;
    let v = serde_json::from_str(body["body"].as_str().unwrap_or_default())
        .context("X answered with something unexpected")?;
    parse(id, &v)
}

fn parse(id: &str, v: &Value) -> Result<Post> {
    if v["__typename"] != "Tweet" {
        bail!("X does not show this post outside its own site");
    }
    // Someone commenting on another post usually means the UI is in that one.
    let media = [v, &v["quoted_tweet"]]
        .into_iter()
        .map(media)
        .find(|m| !m.is_empty())
        .context("this post has no images or video")?;
    let user = |k: &str| v["user"][k].as_str().unwrap_or_default();
    let text = v["text"]
        .as_str()
        .unwrap_or_default()
        .lines()
        .map(|l| {
            l.split(' ')
                .filter(|w| !w.starts_with("https://t.co/") && !w.starts_with("http://t.co/"))
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
        .trim()
        .to_string();
    let title = match text.lines().next().unwrap_or_default().trim() {
        "" => format!("Post by {}", user("name")),
        t => shorten(t, 80),
    };
    Ok(Post {
        url: format!("https://x.com/{}/status/{id}", user("screen_name")),
        title,
        text,
        author: format!("{} (@{})", user("name"), user("screen_name")),
        media,
    })
}

fn media(post: &Value) -> Vec<Media> {
    let list = post["mediaDetails"].as_array().into_iter().flatten();
    list.filter_map(|m| {
        if m["type"] == "photo" {
            return Some(Media::Photo(m["media_url_https"].as_str()?.into()));
        }
        let best = m["video_info"]["variants"]
            .as_array()?
            .iter()
            .filter(|v| v["content_type"] == "video/mp4")
            .max_by_key(|v| v["bitrate"].as_i64())?;
        Some(Media::Video(best["url"].as_str()?.into()))
    })
    .collect()
}

/// Cuts at the end of a word.
fn shorten(s: &str, max: usize) -> String {
    let Some((cut, _)) = s.char_indices().nth(max) else {
        return s.into();
    };
    let head = &s[..cut];
    let end = head.rfind(' ').unwrap_or(cut);
    format!("{}…", head[..end].trim_end_matches([',', '.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_post_in_a_link() {
        for l in [
            "https://x.com/someone/status/123?s=20",
            "https://twitter.com/someone/status/123/video/1",
            "https://mobile.twitter.com/i/web/status/123",
        ] {
            assert_eq!(id(l).as_deref(), Some("123"), "{l}");
        }
        for l in [
            "https://x.com/someone",
            "https://x.com/someone/status/abc",
            "https://netflix.com/someone/status/123",
        ] {
            assert_eq!(id(l), None, "{l}");
        }
    }

    fn post() -> Value {
        json!({
            "__typename": "Tweet",
            "text": "Menus &amp; glass http://t.co/old\nhttps://t.co/abc",
            "user": {"name": "Ana", "screen_name": "ana"},
            "mediaDetails": [
                {"type": "video", "video_info": {"variants": [
                    {"content_type": "application/x-mpegURL", "url": "https://v/list.m3u8"},
                    {"content_type": "video/mp4", "bitrate": 10, "url": "https://v/small.mp4"},
                    {"content_type": "video/mp4", "bitrate": 90, "url": "https://v/large.mp4"},
                    {"content_type": "video/mp4", "bitrate": 50, "url": "https://v/medium.mp4"},
                ]}},
                {"type": "photo", "media_url_https": "https://p/a.jpg"},
            ],
        })
    }

    #[test]
    fn reads_text_author_and_the_best_video() {
        let p = parse("7", &post()).unwrap();
        assert_eq!(p.url, "https://x.com/ana/status/7");
        assert_eq!(
            (p.title.as_str(), p.author.as_str()),
            ("Menus & glass", "Ana (@ana)")
        );
        assert_eq!(
            p.media,
            [
                Media::Video("https://v/large.mp4".into()),
                Media::Photo("https://p/a.jpg".into())
            ]
        );
    }

    #[test]
    fn uses_the_quoted_post_when_it_has_the_media() {
        let mut v = json!({"__typename": "Tweet", "text": "", "user": {"name": "Leo", "screen_name": "leo"}});
        assert!(parse("8", &v).is_err());
        v["quoted_tweet"] = post();
        let p = parse("8", &v).unwrap();
        assert_eq!((p.title.as_str(), p.media.len()), ("Post by Leo", 2));
        assert!(parse("9", &json!({"__typename": "TweetTombstone"})).is_err());
    }

    #[test]
    fn long_titles_end_at_a_word() {
        assert_eq!(shorten("one two three", 9), "one two…");
        assert_eq!(shorten("ñandú", 80), "ñandú");
    }
}
