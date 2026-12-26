//! Saving new items and finding the ones already there.

use std::{collections::HashMap, path::Path};

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, params};
use sha2::{Digest, Sha256};

use super::{
    Added, AssetRow, Content, Library, NewItem,
    edit::{apply_meta, reindex},
    now_ms, source_name,
};
use crate::analyze;

/// GPUI draws an image as one Metal texture, which cannot be larger than this.
const MAX_TEXTURE: u32 = 16_000;

impl Library {
    pub fn add(&mut self, new: NewItem) -> Result<Added> {
        let cover = new.assets.first().context("nothing to save")?;
        let Content::Image(bytes) = &cover.content else {
            bail!("the cover must be an image");
        };
        let img = image::load_from_memory(bytes).context(
            "could not read the file (supported: PNG, JPEG, WebP, GIF, BMP and TIFF images, \
                 and MP4, MOV and M4V videos)",
        )?;
        // A video is known by its own bytes: its cover is a frame picked by us.
        let video = new.assets.iter().find_map(|a| match &a.content {
            Content::Video(v) => Some(v),
            _ => None,
        });
        let sha = match video {
            Some(v) => sha256_of_file(&v.path)?,
            None => format!("{:x}", Sha256::digest(bytes)),
        };
        let a = analyze::analyze(&img);
        let thumb = analyze::thumbnail(&img);
        if !new.force
            && let Some(id) = self.find_duplicate(&new, &sha, a.dhash, &img, &thumb)?
        {
            return Ok(Added::Duplicate(id));
        }

        let dir = uuid::Uuid::now_v7().to_string();
        let abs = self.root.join("items").join(&dir);
        let result = self.write_item(&new, &dir, &abs, &img, &sha, &a, &thumb);
        if result.is_err() {
            // Only this item's own, just created folder.
            let _ = std::fs::remove_dir_all(&abs);
        }
        result.map(Added::New)
    }

    #[allow(clippy::too_many_arguments)]
    fn write_item(
        &mut self,
        new: &NewItem,
        dir: &str,
        abs: &Path,
        cover: &image::DynamicImage,
        sha: &str,
        a: &analyze::Analysis,
        thumb: &image::RgbImage,
    ) -> Result<i64> {
        std::fs::create_dir_all(abs)?;
        let mut f = std::io::BufWriter::new(std::fs::File::create(abs.join("thumb.jpg"))?);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 86).encode_image(thumb)?;
        std::io::Write::flush(&mut f)?;

        let mut rows = Vec::new();
        let mut used: HashMap<&str, usize> = HashMap::new();
        for (i, asset) in new.assets.iter().enumerate() {
            let n = used.entry(asset.role).or_default();
            *n += 1;
            let stem = if *n == 1 {
                asset.role.to_string()
            } else {
                format!("{}-{n}", asset.role)
            };
            let mut row = AssetRow {
                role: asset.role.into(),
                ..Default::default()
            };
            match &asset.content {
                Content::File(bytes, ext) => {
                    row.file = format!("{stem}.{ext}");
                    std::fs::write(abs.join(&row.file), bytes)?;
                }
                Content::Video(v) => {
                    row.file = format!("{stem}.{}", v.ext);
                    (row.width, row.height) = (v.width, v.height);
                    row.duration_ms = v.duration_ms.max(1);
                    std::fs::copy(&v.path, abs.join(&row.file))
                        .with_context(|| format!("could not copy {}", v.path.display()))?;
                }
                Content::Image(bytes) => {
                    let format = image::guess_format(bytes).context("not an image")?;
                    let ext = format.extensions_str().first().copied().unwrap_or("png");
                    (row.width, row.height) = if i == 0 {
                        (cover.width(), cover.height())
                    } else {
                        image::ImageReader::with_format(std::io::Cursor::new(bytes), format)
                            .into_dimensions()?
                    };
                    row.file = format!("{stem}.{ext}");
                    std::fs::write(abs.join(&row.file), bytes)?;
                    if row.width.max(row.height) > MAX_TEXTURE {
                        let decoded;
                        let img = if i == 0 {
                            cover
                        } else {
                            decoded = image::load_from_memory(bytes)?;
                            &decoded
                        };
                        let p = format!("{stem}.preview.png");
                        img.resize(
                            MAX_TEXTURE,
                            MAX_TEXTURE,
                            image::imageops::FilterType::Triangle,
                        )
                        .save(abs.join(&p))?;
                        row.preview = Some(p);
                    }
                }
            }
            rows.push(row);
        }

        let mode = if a.dark { "dark" } else { "light" };
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO items(dir,kind,source,url,mode,created_at,palette,sha256,dhash,width,height,thumb_ratio,updated_at)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?6)",
            params![
                dir,
                new.kind,
                source_name(&new.url),
                new.url,
                mode,
                now_ms(),
                serde_json::to_string(&a.palette)?,
                sha,
                a.dhash as i64,
                cover.width(),
                cover.height(),
                thumb.height() as f64 / thumb.width() as f64,
            ],
        )?;
        let id = tx.last_insert_rowid();
        for r in &rows {
            insert_asset(&tx, id, r)?;
        }
        for c in &a.color_names {
            tx.execute(
                "INSERT OR IGNORE INTO facets VALUES(?,'color',?)",
                params![id, c],
            )?;
        }
        apply_meta(&tx, id, &new.meta, false)?;
        reindex(&tx, id)?;
        tx.commit()?;
        Ok(id)
    }

    fn find_duplicate(
        &self,
        new: &NewItem,
        sha: &str,
        dhash: u64,
        img: &image::DynamicImage,
        thumb: &image::RgbImage,
    ) -> Result<Option<i64>> {
        let exact = self
            .db
            .query_row(
                "SELECT id FROM items WHERE sha256=?1 OR (?2='website' AND ?3<>'' AND kind='website' AND url=?3)",
                params![sha, new.kind, new.url],
                |r| r.get(0),
            )
            .optional()?;
        if exact.is_some() || new.kind != "image" {
            return Ok(exact);
        }
        // The same picture in another size or format: close hash, then compare the pixels.
        let ratio = img.height() as f64 / img.width() as f64;
        let mut st = self
            .db
            .prepare("SELECT id,dir,dhash,width,height FROM items WHERE kind='image'")?;
        let rows = st.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)? as u64,
                r.get::<_, u32>(4)? as f64 / r.get::<_, u32>(3)? as f64,
            ))
        })?;
        for row in rows {
            let (id, dir, h, r) = row?;
            if (h ^ dhash).count_ones() > 6 || (r / ratio - 1.0).abs() > 0.02 {
                continue;
            }
            let path = self.root.join("items").join(dir).join("thumb.jpg");
            if let Ok(old) = image::open(path)
                && looks_same(&old.to_rgb8(), thumb)
            {
                return Ok(Some(id));
            }
        }
        Ok(None)
    }
}

fn sha256_of_file(path: &Path) -> Result<String> {
    let mut h = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut h)?;
    Ok(format!("{:x}", h.finalize()))
}

fn looks_same(a: &image::RgbImage, b: &image::RgbImage) -> bool {
    use image::imageops::{FilterType, resize};
    let s = |i| resize(i, 32, 32, FilterType::Triangle);
    let (a, b) = (s(a), s(b));
    let (mut sum, mut max) = (0u64, 0u8);
    for (x, y) in a.as_raw().iter().zip(b.as_raw()) {
        let d = x.abs_diff(*y);
        sum += d as u64;
        max = max.max(d);
    }
    sum as f64 / (a.as_raw().len() as f64) < 4.0 && max < 40
}

pub(crate) fn insert_asset(db: &Connection, item: i64, a: &AssetRow) -> Result<()> {
    db.execute(
        "INSERT INTO assets(item_id,role,file,preview,width,height,duration_ms) VALUES(?,?,?,?,?,?,?)",
        params![item, a.role, a.file, a.preview, a.width, a.height, a.duration_ms],
    )?;
    Ok(())
}
