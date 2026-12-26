use super::*;

use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
use rusqlite::params;

fn picture(seed: u32, w: u32, h: u32) -> DynamicImage {
    DynamicImage::ImageRgb8(RgbImage::from_fn(w, h, |x, y| {
        let (u, v) = (x * 8 / w, y * 8 / h);
        let n = (u * 73 + v * 151 + seed * 97) % 251;
        Rgb([n as u8, (n * 7 % 251) as u8, (n * 13 % 251) as u8])
    }))
}

fn encode(i: &DynamicImage, f: ImageFormat) -> Vec<u8> {
    let mut b = std::io::Cursor::new(Vec::new());
    i.write_to(&mut b, f).unwrap();
    b.into_inner()
}

fn new_item(bytes: Vec<u8>, meta: Meta) -> NewItem {
    NewItem {
        kind: "image".into(),
        url: String::new(),
        assets: vec![AssetInput::image("main", bytes)],
        meta,
        force: false,
    }
}

fn s(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

fn lib() -> (tempfile::TempDir, Library) {
    let d = tempfile::tempdir().unwrap();
    let l = Library::open(d.path()).unwrap();
    (d, l)
}

fn find(l: &Library, text: &str) -> (Vec<i64>, bool) {
    let r = l
        .search(&Filter {
            text: text.into(),
            ..Default::default()
        })
        .unwrap();
    (r.items.iter().map(|i| i.id).collect(), r.partial)
}

#[test]
fn search_by_words_accents_and_both_languages() {
    let (_d, mut l) = lib();
    let neon = l
        .add(new_item(
            encode(&picture(1, 600, 400), ImageFormat::Png),
            Meta {
                title: Some("Crypto trading".into()),
                mode: Some("dark".into()),
                style: s(&["Neon", "glass"]),
                types: s(&["dashboard"]),
                component: s(&["analytics", "charts"]),
                ..Default::default()
            },
        ))
        .unwrap()
        .id();
    let shop = l
        .add(new_item(
            encode(&picture(2, 600, 400), ImageFormat::Png),
            Meta {
                title: Some("Tienda de plantas".into()),
                mode: Some("light".into()),
                types: s(&["landing page"]),
                ..Default::default()
            },
        ))
        .unwrap()
        .id();
    assert_eq!(find(&l, "neon analytics"), (vec![neon], false));
    assert_eq!(find(&l, "neon with analytics"), (vec![neon], false));
    assert_eq!(find(&l, "panel oscuro"), (vec![neon], false));
    assert_eq!(find(&l, "gráficas"), (vec![neon], false));
    assert_eq!(find(&l, "ana"), (vec![neon], false), "prefix while typing");
    assert_eq!(find(&l, "neon calendar"), (vec![neon], true));
    assert_eq!(
        find(&l, "neon\" AND (*"),
        (vec![neon], false),
        "symbols are harmless"
    );
    assert_eq!(find(&l, "shop").0, [shop]);
    assert_eq!(find(&l, "").0.len(), 2);
}

#[test]
fn filters_combine() {
    let (_d, mut l) = lib();
    for (i, style) in ["neon", "neon", "minimal"].iter().enumerate() {
        l.add(new_item(
            encode(&picture(i as u32 * 5 + 1, 600, 400), ImageFormat::Png),
            Meta {
                style: s(&[style]),
                mode: Some(if i == 0 { "dark" } else { "light" }.into()),
                ..Default::default()
            },
        ))
        .unwrap();
    }
    let f = Filter {
        facets: vec![(Facet::Style, "Neon".into())],
        ..Default::default()
    };
    assert_eq!(l.search(&f).unwrap().items.len(), 2);
    let f = Filter {
        mode: Some("dark".into()),
        ..f
    };
    assert_eq!(l.search(&f).unwrap().items.len(), 1);
    assert_eq!(l.facet_counts(Facet::Style).unwrap()[0], ("neon".into(), 2));
}

#[test]
fn same_picture_is_saved_once() {
    let (_d, mut l) = lib();
    let p = picture(3, 1200, 900);
    let png = encode(&p, ImageFormat::Png);
    let first = l.add(new_item(png.clone(), Meta::default())).unwrap();
    assert!(matches!(first, Added::New(_)));
    let dup = Added::Duplicate(first.id());
    assert_eq!(l.add(new_item(png.clone(), Meta::default())).unwrap(), dup);
    let small = p.resize_exact(600, 450, image::imageops::FilterType::Lanczos3);
    let jpg = encode(&small, ImageFormat::Jpeg);
    assert_eq!(l.add(new_item(jpg, Meta::default())).unwrap(), dup);
    let other = encode(&picture(4, 1200, 900), ImageFormat::Png);
    assert!(matches!(
        l.add(new_item(other, Meta::default())).unwrap(),
        Added::New(_)
    ));
    let mut forced = new_item(png, Meta::default());
    forced.force = true;
    assert!(matches!(l.add(forced).unwrap(), Added::New(_)));
}

#[test]
fn untagged_until_described_then_collections_and_delete() {
    let (_d, mut l) = lib();
    let id = l
        .add(new_item(
            encode(&picture(7, 500, 500), ImageFormat::WebP),
            Meta::default(),
        ))
        .unwrap()
        .id();
    assert_eq!(l.totals().unwrap(), (1, 0, 1));
    l.update_meta(
        id,
        &Meta {
            style: s(&["brutalist"]),
            collections: s(&["Portfolio"]),
            ..Default::default()
        },
        false,
    )
    .unwrap();
    l.set_favorite(id, true).unwrap();
    assert_eq!(l.totals().unwrap(), (1, 1, 0));
    assert_eq!(l.collections().unwrap()[0].count, 1);
    assert_eq!(find(&l, "portfolio").0, [id]);
    l.update_meta(
        id,
        &Meta {
            style: s(&["glass"]),
            ..Default::default()
        },
        true,
    )
    .unwrap();
    assert_eq!(l.get(id).unwrap().style, ["glass"]);
    assert_eq!(find(&l, "brutalist").0, [0i64; 0]);
    l.delete_collection("Portfolio").unwrap();
    assert_eq!(find(&l, "portfolio").0, [0i64; 0]);
    let folder = l.get(id).unwrap().thumb.parent().unwrap().to_path_buf();
    assert!(folder.exists());
    l.delete(id).unwrap();
    assert!(!folder.exists());
    assert!(l.get(id).is_err());
    assert_eq!(find(&l, "glass").0, [0i64; 0]);
}

#[test]
fn screenshots_without_a_link_are_different_websites() {
    let (_d, mut l) = lib();
    for seed in [1, 2] {
        let mut n = new_item(
            encode(&picture(seed, 300, 300), ImageFormat::Png),
            Meta::default(),
        );
        n.kind = "website".into();
        assert!(matches!(l.add(n).unwrap(), Added::New(_)));
    }
}

#[test]
fn a_failed_add_leaves_nothing_behind() {
    let (d, mut l) = lib();
    let mut n = new_item(
        encode(&picture(9, 300, 300), ImageFormat::Png),
        Meta::default(),
    );
    n.assets.push(AssetInput::image("image", b"nope".to_vec()));
    assert!(l.add(n).is_err());
    assert_eq!(l.totals().unwrap().0, 0);
    assert_eq!(d.path().join("items").read_dir().unwrap().count(), 0);
}

#[test]
fn another_process_sees_changes() {
    let (d, mut l) = lib();
    let other = Library::open(d.path()).unwrap();
    let before = other.data_version();
    l.add(new_item(
        encode(&picture(1, 300, 300), ImageFormat::Png),
        Meta::default(),
    ))
    .unwrap();
    assert_ne!(other.data_version(), before);
}

#[test]
fn search_stays_fast_with_5000_items() {
    let (_d, mut l) = lib();
    let tx = l.db.transaction().unwrap();
    for i in 0..5000i64 {
        tx.execute(
            "INSERT INTO items(dir,kind,title,description,created_at,sha256,dhash,width,height,thumb_ratio)
             VALUES(?1,'image','Item '||?1,'A dashboard with charts and tables',?1,?1,0,10,10,1)",
            [i],
        )
        .unwrap();
        let id = tx.last_insert_rowid();
        let st = ["neon", "minimal", "glass", "brutalist"][i as usize % 4];
        for (f, v) in [
            ("style", st),
            ("type", "dashboard"),
            ("component", "charts"),
        ] {
            tx.execute("INSERT INTO facets VALUES(?,?,?)", params![id, f, v])
                .unwrap();
        }
        reindex(&tx, id).unwrap();
    }
    tx.commit().unwrap();
    // Shared computers stall now and then, so there only the results count.
    let limit = if std::env::var_os("CI").is_some() {
        u128::MAX
    } else {
        150
    };
    let t = std::time::Instant::now();
    assert_eq!(find(&l, "neon charts").0.len(), 1250);
    let ms = t.elapsed().as_millis();
    eprintln!("search over 5000 items, 1250 results: {ms} ms");
    assert!(ms < limit, "took {ms} ms");
    let t = std::time::Instant::now();
    let cards = l.cards(&Filter::default()).unwrap().items;
    let ms = t.elapsed().as_millis();
    eprintln!("5000 cards: {ms} ms");
    assert_eq!(
        (cards.len(), &cards[0].style[..]),
        (5000, &s(&["brutalist"])[..])
    );
    assert!(ms < limit, "took {ms} ms");
}

#[test]
fn source_names() {
    assert_eq!(source_name("https://www.behance.net/gallery/1"), "Behance");
    assert_eq!(source_name("https://co.pinterest.com/pin/1/"), "Pinterest");
    assert_eq!(source_name("https://i.pinimg.com/a.jpg"), "Pinterest");
    assert_eq!(
        source_name("https://www.pinterest.com.mx/pin/1"),
        "Pinterest"
    );
    // Pages of a gallery may open in the user's own browser, so nobody else can pass as one.
    for h in [
        "pinterest.evil.com",
        "pinterest.com.evil.com",
        "pinterest.zip",
    ] {
        assert_eq!(source_name(&format!("https://{h}/")), h);
    }
    assert_eq!(source_name("https://www.linear.app/x"), "linear.app");
    assert_eq!(source_name("https://x.com/a/status/1"), "X");
    assert_eq!(source_name("https://netflix.com/"), "netflix.com");
    assert_eq!(source_name(""), "Upload");
}
