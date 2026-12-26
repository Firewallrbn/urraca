//! Changing items and collections.

use anyhow::{Context, Result, bail};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};

use super::{Collection, Facet, Library, Meta, now_ms};

impl Library {
    /// With `replace`, the lists given take the place of the old ones instead of adding to them.
    pub fn update_meta(&mut self, id: i64, meta: &Meta, replace: bool) -> Result<()> {
        self.change(id, |tx| apply_meta(tx, id, meta, replace))
    }

    pub fn set_favorite(&mut self, id: i64, on: bool) -> Result<()> {
        self.change(id, |tx| {
            tx.execute("UPDATE items SET favorite=? WHERE id=?", params![on, id])?;
            Ok(())
        })
    }

    pub fn remove_facet(&mut self, id: i64, facet: Facet, value: &str) -> Result<()> {
        self.change(id, |tx| {
            tx.execute(
                "DELETE FROM facets WHERE item_id=? AND facet=? AND value=?",
                params![id, facet.key(), value],
            )?;
            Ok(())
        })
    }

    pub fn set_in_collection(&mut self, id: i64, name: &str, on: bool) -> Result<()> {
        self.change(id, |tx| {
            if on {
                add_to_collection(tx, id, name)
            } else {
                tx.execute(
                    "DELETE FROM collection_items WHERE item_id=?1 AND collection_id IN
                     (SELECT id FROM collections WHERE name=?2)",
                    params![id, name],
                )?;
                Ok(())
            }
        })
    }

    fn change(&mut self, id: i64, f: impl FnOnce(&Connection) -> Result<()>) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let there = tx
            .query_row("SELECT 1 FROM items WHERE id=?", [id], |_| Ok(()))
            .optional()?;
        if there.is_none() {
            bail!("there is no item {id}");
        }
        f(&tx)?;
        tx.execute(
            "UPDATE items SET updated_at=MAX(?, updated_at + 1) WHERE id=?",
            params![now_ms(), id],
        )?;
        reindex(&tx, id)?;
        tx.commit()?;
        Ok(())
    }

    pub fn delete(&mut self, id: i64) -> Result<()> {
        let dir: Option<String> = self
            .db
            .query_row("SELECT dir FROM items WHERE id=?", [id], |r| r.get(0))
            .optional()?;
        let dir = dir.with_context(|| format!("there is no item {id}"))?;
        self.delete_where(&dir, None)?;
        Ok(())
    }

    /// Deletes an item only if nobody changed it since `updated_at`. Returns whether it did.
    pub(crate) fn delete_unchanged(&mut self, dir: &str, updated_at: i64) -> Result<bool> {
        self.delete_where(dir, Some(updated_at))
    }

    fn delete_where(&mut self, dir: &str, updated_at: Option<i64>) -> Result<bool> {
        // The folder name is always one we made; anything else must not reach remove_dir_all.
        uuid::Uuid::parse_str(dir).context("unexpected folder name")?;
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let id: Option<i64> = tx
            .query_row(
                "SELECT id FROM items WHERE dir=?1 AND updated_at=COALESCE(?2, updated_at)",
                params![dir, updated_at],
                |r| r.get(0),
            )
            .optional()?;
        let Some(id) = id else { return Ok(false) };
        tx.execute("DELETE FROM items_fts WHERE rowid=?", [id])?;
        tx.execute("DELETE FROM items WHERE id=?", [id])?;
        tx.commit()?;
        let _ = std::fs::remove_dir_all(self.root.join("items").join(dir));
        Ok(true)
    }

    pub fn collections(&self) -> Result<Vec<Collection>> {
        let mut st = self.db.prepare(
            "SELECT c.id, c.name, COUNT(ci.item_id) FROM collections c
             LEFT JOIN collection_items ci ON ci.collection_id=c.id
             GROUP BY c.id ORDER BY c.name COLLATE NOCASE",
        )?;
        let rows = st.query_map([], |r| {
            Ok(Collection {
                id: r.get(0)?,
                name: r.get(1)?,
                count: r.get(2)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn create_collection(&mut self, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("a collection needs a name");
        }
        self.db
            .execute("INSERT OR IGNORE INTO collections(name) VALUES(?)", [name])?;
        Ok(())
    }

    /// Removes the collection. Its items stay in the library.
    pub fn delete_collection(&mut self, name: &str) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let inside: Vec<i64> = tx
            .prepare(
                "SELECT ci.item_id FROM collection_items ci JOIN collections c ON c.id=ci.collection_id
                 WHERE c.name=?",
            )?
            .query_map([name], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        tx.execute("DELETE FROM collections WHERE name=?", [name])?;
        for id in inside {
            tx.execute(
                "UPDATE items SET updated_at=MAX(?, updated_at + 1) WHERE id=?",
                params![now_ms(), id],
            )?;
            reindex(&tx, id)?;
        }
        tx.commit()?;
        Ok(())
    }
}

pub(crate) fn clean(values: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for v in values {
        let v = v.trim().to_lowercase();
        if !v.is_empty() && !out.contains(&v) {
            out.push(v);
        }
    }
    out
}

pub(super) fn apply_meta(db: &Connection, id: i64, m: &Meta, replace: bool) -> Result<()> {
    if let Some(mode) = &m.mode
        && mode != "dark"
        && mode != "light"
    {
        bail!("mode must be dark or light");
    }
    for (col, v) in [
        ("title", &m.title),
        ("description", &m.description),
        ("author", &m.author),
        ("notes", &m.notes),
        ("mode", &m.mode),
    ] {
        if let Some(v) = v {
            db.execute(
                &format!("UPDATE items SET {col}=? WHERE id=?"),
                params![v.trim(), id],
            )?;
        }
    }
    for (facet, values) in [
        (Facet::Style, &m.style),
        (Facet::Type, &m.types),
        (Facet::Component, &m.component),
        (Facet::Tag, &m.tag),
    ] {
        let values = clean(values);
        if replace && !values.is_empty() {
            db.execute(
                "DELETE FROM facets WHERE item_id=? AND facet=?",
                params![id, facet.key()],
            )?;
        }
        for v in values {
            db.execute(
                "INSERT OR IGNORE INTO facets VALUES(?,?,?)",
                params![id, facet.key(), v],
            )?;
        }
    }
    for c in &m.collections {
        add_to_collection(db, id, c)?;
    }
    Ok(())
}

pub(crate) fn add_to_collection(db: &Connection, id: i64, name: &str) -> Result<()> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(());
    }
    db.execute("INSERT OR IGNORE INTO collections(name) VALUES(?)", [name])?;
    db.execute(
        "INSERT OR IGNORE INTO collection_items SELECT id, ? FROM collections WHERE name=?",
        params![id, name],
    )?;
    Ok(())
}

pub(crate) fn reindex(db: &Connection, id: i64) -> Result<()> {
    db.execute("DELETE FROM items_fts WHERE rowid=?", [id])?;
    db.execute(
        "INSERT INTO items_fts(rowid,title,tags,description,other)
         SELECT id, title,
           mode || ' ' || COALESCE((SELECT group_concat(value,' ') FROM facets WHERE item_id=items.id),''),
           description,
           notes || ' ' || author || ' ' || source || ' ' || url || ' ' || kind || ' ' ||
           COALESCE((SELECT group_concat(c.name,' ') FROM collection_items ci
                     JOIN collections c ON c.id=ci.collection_id WHERE ci.item_id=items.id),'')
         FROM items WHERE id=?",
        [id],
    )?;
    Ok(())
}
