//! What can be learned from the pixels alone: palette, light or dark, fingerprint, thumbnail.

use image::{DynamicImage, GenericImageView, RgbImage, imageops::FilterType};

pub struct Analysis {
    pub palette: Vec<String>,
    pub color_names: Vec<String>,
    pub dark: bool,
    pub dhash: u64,
}

pub fn analyze(img: &DynamicImage) -> Analysis {
    let small = flatten(&img.resize_exact(96, 96, FilterType::Triangle));
    let palette = palette(&small);
    let lum: f32 = small.pixels().map(|p| luminance(p.0)).sum::<f32>() / (96.0 * 96.0);
    let mut color_names: Vec<String> = Vec::new();
    for (rgb, share) in &palette {
        // A vivid accent matters even when it covers little of the screen.
        let (_, s, _) = hsl(*rgb);
        if *share >= 0.08 || (s > 0.45 && *share >= 0.004) {
            let n = color_name(*rgb).to_string();
            if !color_names.contains(&n) {
                color_names.push(n);
            }
        }
    }
    Analysis {
        palette: palette
            .iter()
            .map(|(c, _)| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]))
            .collect(),
        color_names,
        dark: lum < 0.42,
        dhash: dhash(img),
    }
}

/// Transparent areas count as white.
fn flatten(img: &DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = p[3] as u32;
        let m = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        image::Rgb([m(p[0]), m(p[1]), m(p[2])])
    })
}

fn luminance(p: [u8; 3]) -> f32 {
    (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0
}

fn hsl(p: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = p.map(|c| c as f32 / 255.0);
    let (max, min) = (r.max(g).max(b), r.min(g).min(b));
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-4 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-4);
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s.min(1.0), l)
}

pub fn color_name(p: [u8; 3]) -> &'static str {
    let (h, s, l) = hsl(p);
    let chroma = (p.iter().max().unwrap() - p.iter().min().unwrap()) as f32 / 255.0;
    if l < 0.10 || (l < 0.16 && chroma < 0.08) {
        return "black";
    }
    if l > 0.93 && chroma < 0.08 {
        return "white";
    }
    if s < 0.12 || chroma < 0.07 {
        return "gray";
    }
    match h {
        h if !(14.0..345.0).contains(&h) => "red",
        h if h < 42.0 => {
            if l < 0.38 {
                "brown"
            } else {
                "orange"
            }
        }
        h if h < 68.0 => "yellow",
        h if h < 160.0 => "green",
        h if h < 195.0 => "teal",
        h if h < 250.0 => "blue",
        h if h < 292.0 => "purple",
        _ => "pink",
    }
}

/// Up to six distinct colors with the share of the image each one covers.
fn palette(img: &RgbImage) -> Vec<([u8; 3], f32)> {
    use std::collections::HashMap;
    let mut buckets: HashMap<[u8; 3], (u32, [u64; 3])> = HashMap::new();
    for p in img.pixels() {
        let e = buckets.entry(p.0.map(|c| c >> 4)).or_default();
        e.0 += 1;
        for i in 0..3 {
            e.1[i] += p.0[i] as u64;
        }
    }
    let total = (img.width() * img.height()) as f32;
    let mut all: Vec<([u8; 3], f32)> = buckets
        .into_values()
        .map(|(n, sum)| (sum.map(|s| (s / n as u64) as u8), n as f32 / total))
        .collect();
    let score = |c: &([u8; 3], f32)| {
        let chroma = (c.0.iter().max().unwrap() - c.0.iter().min().unwrap()) as f32 / 255.0;
        c.1.sqrt() * (1.0 + 2.5 * chroma)
    };
    all.sort_by(|a, b| score(b).total_cmp(&score(a)).then(a.0.cmp(&b.0)));
    let mut out: Vec<([u8; 3], f32)> = Vec::new();
    for (c, share) in all {
        let near = out.iter().position(|(o, _)| {
            let d: i32 = (0..3).map(|i| (o[i] as i32 - c[i] as i32).pow(2)).sum();
            d < 52 * 52
        });
        match near {
            Some(i) => out[i].1 += share,
            None if out.len() < 6 && share >= 0.002 => out.push((c, share)),
            None => {}
        }
    }
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// 64-bit difference hash: close numbers mean images that look the same.
pub fn dhash(img: &DynamicImage) -> u64 {
    let g = img.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            h = (h << 1) | (g.get_pixel(x, y)[0] > g.get_pixel(x + 1, y)[0]) as u64;
        }
    }
    h
}

pub const THUMB_W: u32 = 560;
/// Tall pages are cut in the grid so one capture does not fill a whole column.
pub const MAX_THUMB_RATIO: f32 = 1.5;

pub fn thumbnail(img: &DynamicImage) -> RgbImage {
    let (w, h) = img.dimensions();
    let keep = ((w as f32 * MAX_THUMB_RATIO) as u32).clamp(1, h);
    let top = img.crop_imm(0, 0, w, keep);
    let tw = THUMB_W.min(w).max(1);
    let th = ((keep as f32 * tw as f32 / w as f32).round() as u32).max(1);
    flatten(&top.resize_exact(tw, th, FilterType::CatmullRom))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_common_colors() {
        for (c, n) in [
            ([8, 8, 10], "black"),
            ([255, 255, 255], "white"),
            ([128, 128, 128], "gray"),
            ([230, 30, 30], "red"),
            ([245, 130, 30], "orange"),
            ([40, 200, 90], "green"),
            ([50, 110, 240], "blue"),
            ([150, 80, 240], "purple"),
            ([240, 70, 170], "pink"),
        ] {
            assert_eq!(color_name(c), n, "{c:?}");
        }
    }

    #[test]
    fn small_vivid_accent_on_dark_is_found() {
        let img = RgbImage::from_fn(400, 300, |x, y| {
            if x < 60 && y < 60 {
                image::Rgb([60, 255, 120])
            } else {
                image::Rgb([10, 10, 14])
            }
        });
        let a = analyze(&DynamicImage::ImageRgb8(img));
        assert!(a.dark);
        assert_eq!(a.color_names, ["black", "green"]);
    }

    #[test]
    fn resized_copy_has_a_close_hash() {
        let img = DynamicImage::ImageRgb8(RgbImage::from_fn(800, 600, |x, y| {
            let v = ((x / 90 + y / 70) % 3 * 100) as u8;
            image::Rgb([v, (x / 4) as u8, v])
        }));
        let copy = img.resize_exact(500, 375, FilterType::Lanczos3);
        assert!((dhash(&img) ^ dhash(&copy)).count_ones() <= 4);
    }

    #[test]
    fn tall_pages_are_cut() {
        let t = thumbnail(&DynamicImage::new_rgb8(1000, 9000));
        assert_eq!(t.dimensions(), (THUMB_W, 840));
    }
}
