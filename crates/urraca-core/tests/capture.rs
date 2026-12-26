//! Captures a page made to be difficult, in a real browser.

use std::{
    io::{Read, Write},
    net::TcpListener,
};

use image::RgbImage;
use urraca_core::{
    capture::{Options, capture},
    cdp::find_browser,
    store::Content,
};

const PAGE: &str = include_str!("page.html");

/// Serves the same page to whoever asks, until the test ends.
fn serve() -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut c in server.incoming().flatten() {
            let _ = c.read(&mut [0; 4096]);
            let _ = write!(
                c,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{PAGE}",
                PAGE.len()
            );
        }
    });
    url
}

/// The rows where most of the width has this color.
fn rows(img: &RgbImage, color: [u8; 3]) -> Vec<u32> {
    let is = |x: u32, y: u32| {
        let p = img.get_pixel(x, y).0;
        (0..3).all(|i| p[i].abs_diff(color[i]) < 12)
    };
    let xs: Vec<u32> = (0..img.width()).step_by(60).collect();
    (0..img.height())
        .filter(|y| xs.iter().filter(|x| is(**x, *y)).count() * 2 > xs.len())
        .collect()
}

#[test]
fn a_page_with_a_menu_a_pop_up_and_late_sections_comes_out_whole() {
    if find_browser().is_none() {
        eprintln!("skipped: there is no Chrome here");
        return;
    }
    let c = capture(&serve(), Options::default()).unwrap();
    assert_eq!(c.warnings, Vec::<String>::new());
    assert_eq!(
        (c.title.as_str(), c.description.as_str()),
        ("Difficult", "A page to test with")
    );
    let image = |role: &str| {
        let a = c.assets.iter().find(|a| a.role == role).unwrap();
        let Content::Image(bytes) = &a.content else {
            panic!("{role} is not a picture")
        };
        image::load_from_memory(bytes).unwrap().to_rgb8()
    };
    let main = image("main");
    assert_eq!(main.dimensions(), (2880, 1800));
    let full = image("full");
    assert_eq!(full.dimensions(), (1440, 4000));

    // The menu follows the scroll, and still appears once.
    assert_eq!(rows(&full, [255, 0, 255]), (0..80).collect::<Vec<_>>());
    // Every section is where it goes, also the ones that only appear when scrolling to them.
    for (i, color) in [[0, 90, 200], [0, 150, 70], [200, 120, 0], [120, 60, 190]]
        .into_iter()
        .enumerate()
    {
        let start = i as u32 * 1000;
        let found = rows(&full, color);
        let first = if i == 0 { 80 } else { start };
        assert_eq!(
            found,
            (first..start + 1000).collect::<Vec<_>>(),
            "section {i}"
        );
    }
    // Nothing is left of the pop-up, which opens after the page has loaded.
    for img in [&main, &full] {
        assert!(!img.pixels().any(|p| p.0 == [255, 255, 0]));
    }
    let has = |role: &str| c.assets.iter().any(|a| a.role == role);
    assert!(has("design") && has("page") && has("styles") && has("offline"));
}
