//! Searching and loading items.

use std::{collections::HashMap, path::PathBuf};

use anyhow::{Context, Result};

use super::{Asset, Card, Facet, Filter, Item, Library, SearchResult};
use crate::synonyms;

impl Library {
    /// Values in use with how many items have each, most used first.
    pub fn facet_counts(&self, facet: Facet) -> Result<Vec<(String, usize)>> {
        let mut st = self.db.prepare(
            "SELECT value, COUNT(*) n FROM facets WHERE facet=? GROUP BY value ORDER BY n DESC, value",
        )?;
        let rows = st.query_map([facet.key()], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn source_counts(&self) -> Result<Vec<(String, usize)>> {
        let mut st = self.db.prepare(
            "SELECT source, COUNT(*) n FROM items GROUP BY source ORDER BY n DESC, source",
        )?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// (all, favorites, without tags)
    pub fn totals(&self) -> Result<(usize, usize, usize)> {
        Ok(self.db.query_row(
            &format!(
                "SELECT COUNT(*), COALESCE(SUM(favorite),0), COALESCE(SUM(NOT {TAGGED}),0) FROM items i"
            ),
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?)
    }

    pub fn get(&self, id: i64) -> Result<Item> {
        self.load(&[id])?
            .pop()
            .with_context(|| format!("there is no item {id}"))
    }

    pub fn search(&self, f: &Filter) -> Result<SearchResult<Item>> {
        let (ids, partial) = self.find(f)?;
        Ok(SearchResult {
            items: self.load(&ids)?,
            partial,
        })
    }

    /// Like `search`, with only what the grid needs.
    pub fn cards(&self, f: &Filter) -> Result<SearchResult<Card>> {
        let (ids, partial) = self.find(f)?;
        let mut st = self.db.prepare(&format!(
            "SELECT id,dir,kind,title,source,favorite,thumb_ratio,
               CASE kind WHEN 'video' THEN
                 COALESCE((SELECT MAX(duration_ms) FROM assets WHERE item_id=i.id),0) ELSE 0 END,
               (SELECT group_concat(value, char(10)) FROM
                 (SELECT value FROM facets WHERE item_id=i.id AND facet='style' ORDER BY value LIMIT 2))
             FROM items i WHERE id IN ({})",
            id_list(&ids)
        ))?;
        let items = self.root.join("items");
        let mut found: HashMap<i64, Card> = HashMap::with_capacity(ids.len());
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            let mut thumb = items.join(r.get_ref(1)?.as_str()?);
            thumb.push("thumb.jpg");
            let style = match r.get::<_, Option<String>>(8)? {
                Some(s) => s.lines().map(str::to_string).collect(),
                None => vec![],
            };
            found.insert(
                id,
                Card {
                    id,
                    kind: r.get(2)?,
                    title: r.get(3)?,
                    source: r.get(4)?,
                    style,
                    favorite: r.get(5)?,
                    thumb,
                    thumb_ratio: r.get(6)?,
                    duration_ms: r.get(7)?,
                },
            );
        }
        Ok(SearchResult {
            items: ids.iter().filter_map(|i| found.remove(i)).collect(),
            partial,
        })
    }

    /// The items that match, best first, and whether they match only some of the words.
    fn find(&self, f: &Filter) -> Result<(Vec<i64>, bool)> {
        let words = query_words(&f.text);
        let ids = self.search_ids(f, &words, " AND ")?;
        if !ids.is_empty() || words.len() < 2 {
            return Ok((ids, false));
        }
        let ids = self.search_ids(f, &words, " OR ")?;
        let partial = !ids.is_empty();
        Ok((ids, partial))
    }

    fn search_ids(&self, f: &Filter, words: &[String], join: &str) -> Result<Vec<i64>> {
        use rusqlite::types::Value;
        let mut args: Vec<Value> = Vec::new();
        let mut sql = String::from("SELECT i.id FROM items i");
        if !words.is_empty() {
            let q: Vec<String> = words
                .iter()
                .map(|w| {
                    let alts: Vec<String> = synonyms::expand(w)
                        .iter()
                        .enumerate()
                        .map(|(n, s)| format!("\"{s}\"{}", if n == 0 { "*" } else { "" }))
                        .collect();
                    format!("({})", alts.join(" OR "))
                })
                .collect();
            sql += " JOIN items_fts ON items_fts.rowid=i.id AND items_fts MATCH ?";
            args.push(q.join(join).into());
        }
        sql += " WHERE 1";
        for (facet, value) in &f.facets {
            sql += " AND EXISTS(SELECT 1 FROM facets x WHERE x.item_id=i.id AND x.facet=? AND x.value=?)";
            args.push(facet.key().to_string().into());
            args.push(value.trim().to_lowercase().into());
        }
        if let Some(m) = &f.mode {
            sql += " AND i.mode=?";
            args.push(m.to_lowercase().into());
        }
        if let Some(s) = &f.source {
            sql += " AND i.source=? COLLATE NOCASE";
            args.push(s.clone().into());
        }
        if let Some(c) = &f.collection {
            sql += " AND EXISTS(SELECT 1 FROM collection_items ci JOIN collections c ON c.id=ci.collection_id
                     WHERE ci.item_id=i.id AND c.name=?)";
            args.push(c.clone().into());
        }
        if f.favorite {
            sql += " AND i.favorite=1";
        }
        if f.untagged {
            sql += &format!(" AND NOT {TAGGED}");
        }
        sql += if words.is_empty() {
            " ORDER BY i.created_at DESC, i.id DESC"
        } else {
            " ORDER BY bm25(items_fts, 8.0, 6.0, 3.0, 1.0), i.created_at DESC"
        };
        if let Some(n) = f.limit {
            sql += " LIMIT ?";
            args.push((n as i64).into());
        }
        let mut st = self.db.prepare_cached(&sql)?;
        let rows = st.query_map(rusqlite::params_from_iter(args), |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    fn load(&self, ids: &[i64]) -> Result<Vec<Item>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        // One query per table for any size.
        let list = id_list(ids);
        let mut map: HashMap<i64, Item> = HashMap::with_capacity(ids.len());
        let mut dirs: HashMap<i64, PathBuf> = HashMap::with_capacity(ids.len());
        let mut st = self.db.prepare(&format!(
            "SELECT id,dir,kind,title,description,source,url,author,notes,mode,favorite,created_at,
                    palette,width,height,thumb_ratio,{TAGGED} FROM items i WHERE id IN ({list})"
        ))?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let id: i64 = r.get(0)?;
            let dir = self.root.join("items").join(r.get::<_, String>(1)?);
            map.insert(
                id,
                Item {
                    id,
                    kind: r.get(2)?,
                    title: r.get(3)?,
                    description: r.get(4)?,
                    source: r.get(5)?,
                    url: r.get(6)?,
                    author: r.get(7)?,
                    notes: r.get(8)?,
                    mode: r.get(9)?,
                    favorite: r.get(10)?,
                    created_at: r.get(11)?,
                    palette: serde_json::from_str(&r.get::<_, String>(12)?).unwrap_or_default(),
                    width: r.get(13)?,
                    height: r.get(14)?,
                    thumb: dir.join("thumb.jpg"),
                    thumb_ratio: r.get(15)?,
                    tagged: r.get(16)?,
                    style: vec![],
                    types: vec![],
                    component: vec![],
                    tag: vec![],
                    color: vec![],
                    collections: vec![],
                    assets: vec![],
                },
            );
            dirs.insert(id, dir);
        }
        let mut st = self.db.prepare(&format!(
            "SELECT item_id,facet,value FROM facets WHERE item_id IN ({list}) ORDER BY value"
        ))?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            if let (Some(it), Some(f)) = (
                map.get_mut(&r.get(0)?),
                Facet::parse(&r.get::<_, String>(1)?),
            ) {
                it.facet_mut(f).push(r.get(2)?);
            }
        }
        let mut st = self.db.prepare(&format!(
            "SELECT ci.item_id,c.name FROM collection_items ci JOIN collections c ON c.id=ci.collection_id
             WHERE ci.item_id IN ({list}) ORDER BY c.name"
        ))?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            if let Some(it) = map.get_mut(&r.get(0)?) {
                it.collections.push(r.get(1)?);
            }
        }
        let mut st = self.db.prepare(&format!(
            "SELECT item_id,role,file,preview,width,height,duration_ms FROM assets WHERE item_id IN ({list}) ORDER BY id"
        ))?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let id = r.get(0)?;
            if let (Some(it), Some(dir)) = (map.get_mut(&id), dirs.get(&id)) {
                it.assets.push(Asset {
                    role: r.get(1)?,
                    path: dir.join(r.get::<_, String>(2)?),
                    preview: r.get::<_, Option<String>>(3)?.map(|p| dir.join(p)),
                    width: r.get(4)?,
                    height: r.get(5)?,
                    duration_ms: r.get(6)?,
                });
            }
        }
        Ok(ids.iter().filter_map(|i| map.remove(i)).collect())
    }
}

/// Ids are numbers of ours, so they can go in the text of a query.
fn id_list(ids: &[i64]) -> String {
    let all: Vec<String> = ids.iter().map(i64::to_string).collect();
    all.join(",")
}

/// An item counts as tagged once someone described its style, type, parts or gave it a tag.
/// Colors do not count: those are found automatically.
const TAGGED: &str = "EXISTS(SELECT 1 FROM facets f WHERE f.item_id=i.id AND f.facet<>'color')";

/// Splits like the index does and drops the filler of a spoken query ("neon with analytics").
fn query_words(text: &str) -> Vec<String> {
    const FILLER: &[&str] = &[
        "a", "an", "and", "con", "de", "del", "el", "en", "for", "in", "la", "los", "of", "or",
        "para", "the", "ui", "un", "una", "with", "y",
    ];
    let all: Vec<String> = text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(synonyms::fold)
        .collect();
    let useful: Vec<String> = all
        .iter()
        .filter(|w| !FILLER.contains(&w.as_str()))
        .cloned()
        .collect();
    if useful.is_empty() { all } else { useful }
}
