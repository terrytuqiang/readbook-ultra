use parking_lot::Mutex;
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BookRow {
    pub id: i64,
    pub path: String,
    pub format: String,
    pub title: String,
    pub author: String,
    pub language: String,
    pub file_size: i64,
    pub added_at: i64,
    pub last_read_at: i64,
    pub progress: f64,
    pub section_index: i64,
    pub page_index: i64,
    pub progress_label: String,
    pub favorite: bool,
    pub tag: String,
    pub has_cover: bool,
    pub cover_url: String,
    pub fixed_layout: bool,
    pub page_count: i64,
    pub bookmark_count: i64,
    pub last_char_offset: i64,
    pub progress_locator: String,
}

#[derive(Debug, Clone)]
pub struct NewBook {
    pub path: String,
    pub format: String,
    pub title: String,
    pub author: String,
    pub language: String,
    pub file_size: i64,
    pub has_cover: bool,
    pub fixed_layout: bool,
    pub page_count: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressInput {
    #[serde(default)]
    pub section_index: i64,
    #[serde(default)]
    pub char_offset: i64,
    #[serde(default)]
    pub page_index: i64,
    #[serde(default)]
    pub percent: f64,
    #[serde(default)]
    pub progress_label: String,
    #[serde(default)]
    pub locator_json: String,
    #[serde(default)]
    pub page_count: Option<i64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationInput {
    pub id: Option<i64>,
    #[serde(default)]
    pub book_id: i64,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub section_index: i64,
    #[serde(default)]
    pub char_offset: i64,
    #[serde(default)]
    pub page_index: i64,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub quote: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub color: String,
    #[serde(default)]
    pub locator_json: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationItem {
    pub id: i64,
    pub book_id: i64,
    pub kind: String,
    pub section_index: i64,
    pub char_offset: i64,
    pub page_index: i64,
    pub label: String,
    pub quote: String,
    pub note: String,
    pub color: String,
    pub locator_json: String,
    pub created_at: i64,
    pub updated_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub book_format: Option<String>,
}

fn now_ts() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

const SELECT_BOOK_COLS: &str = "b.id, b.path, b.format, b.title, b.author, b.language, b.file_size, b.added_at, b.last_read_at, b.progress, b.last_section, b.last_page_index, b.progress_label, b.favorite, b.tag, b.has_cover, b.cover_url, b.fixed_layout, b.page_count, (SELECT COUNT(*) FROM annotations a WHERE a.book_id=b.id AND a.kind='bookmark'), b.last_char_offset, b.progress_locator";
const BOOK_FROM: &str = " FROM books b";
const SELECT_ANN_COLS: &str = "a.id, a.book_id, a.kind, a.section_index, a.char_offset, a.page_index, a.label, a.quote, a.note, a.color, a.locator_json, a.created_at, a.updated_at, b.title, b.format";
const ANN_FROM: &str = " FROM annotations a LEFT JOIN books b ON b.id=a.book_id";

fn normalize_cover_url(s: String) -> String {
    #[cfg(windows)]
    {
        if let Some(rest) = s.strip_prefix("rbres://localhost/") {
            return format!("http://rbres.localhost/{}", rest);
        }
    }
    s
}

fn row_to_book(row: &Row<'_>) -> rusqlite::Result<BookRow> {
    Ok(BookRow {
        id: row.get(0)?,
        path: row.get(1)?,
        format: row.get(2)?,
        title: row.get(3)?,
        author: row.get(4)?,
        language: row.get(5)?,
        file_size: row.get(6)?,
        added_at: row.get(7)?,
        last_read_at: row.get(8)?,
        progress: row.get(9)?,
        section_index: row.get(10)?,
        page_index: row.get(11)?,
        progress_label: row.get(12)?,
        favorite: row.get::<_, i64>(13)? != 0,
        tag: row.get(14)?,
        has_cover: row.get::<_, i64>(15)? != 0,
        cover_url: normalize_cover_url(row.get::<_, String>(16)?),
        fixed_layout: row.get::<_, i64>(17)? != 0,
        page_count: row.get(18)?,
        bookmark_count: row.get(19)?,
        last_char_offset: row.get(20)?,
        progress_locator: row.get(21)?,
    })
}

fn row_to_annotation(row: &Row<'_>) -> rusqlite::Result<AnnotationItem> {
    Ok(AnnotationItem {
        id: row.get(0)?,
        book_id: row.get(1)?,
        kind: row.get(2)?,
        section_index: row.get(3)?,
        char_offset: row.get(4)?,
        page_index: row.get(5)?,
        label: row.get(6)?,
        quote: row.get(7)?,
        note: row.get(8)?,
        color: row.get(9)?,
        locator_json: row.get(10)?,
        created_at: row.get(11)?,
        updated_at: row.get(12)?,
        book_title: row.get(13)?,
        book_format: row.get(14)?,
    })
}

fn get_annotation_row(conn: &Connection, id: i64) -> rusqlite::Result<Option<AnnotationItem>> {
    let sql = format!("SELECT {} {} WHERE a.id=?1", SELECT_ANN_COLS, ANN_FROM);
    conn.query_row(&sql, params![id], row_to_annotation)
        .optional()
}

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS books(
id INTEGER PRIMARY KEY AUTOINCREMENT,
path TEXT NOT NULL UNIQUE,
format TEXT NOT NULL,
title TEXT NOT NULL,
author TEXT NOT NULL DEFAULT '',
language TEXT NOT NULL DEFAULT '',
file_size INTEGER NOT NULL DEFAULT 0,
added_at INTEGER NOT NULL,
last_read_at INTEGER NOT NULL DEFAULT 0,
progress REAL NOT NULL DEFAULT 0,
last_section INTEGER NOT NULL DEFAULT 0,
last_char_offset INTEGER NOT NULL DEFAULT 0,
last_page_index INTEGER NOT NULL DEFAULT 0,
progress_label TEXT NOT NULL DEFAULT '',
progress_locator TEXT NOT NULL DEFAULT '',
favorite INTEGER NOT NULL DEFAULT 0,
tag TEXT NOT NULL DEFAULT '',
has_cover INTEGER NOT NULL DEFAULT 0,
cover_url TEXT NOT NULL DEFAULT '',
fixed_layout INTEGER NOT NULL DEFAULT 0,
page_count INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS annotations(
id INTEGER PRIMARY KEY AUTOINCREMENT,
book_id INTEGER NOT NULL,
kind TEXT NOT NULL,
section_index INTEGER NOT NULL DEFAULT 0,
char_offset INTEGER NOT NULL DEFAULT 0,
page_index INTEGER NOT NULL DEFAULT 0,
label TEXT NOT NULL DEFAULT '',
quote TEXT NOT NULL DEFAULT '',
note TEXT NOT NULL DEFAULT '',
color TEXT NOT NULL DEFAULT 'yellow',
locator_json TEXT NOT NULL DEFAULT '{}',
created_at INTEGER NOT NULL,
updated_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS idx_annotations_book_kind ON annotations(book_id, kind);
CREATE INDEX IF NOT EXISTS idx_annotations_book_pos ON annotations(book_id, section_index, char_offset);
CREATE TABLE IF NOT EXISTS settings(id INTEGER PRIMARY KEY CHECK(id=1), json TEXT NOT NULL, updated_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS page_counts(book_id INTEGER NOT NULL, layout_key TEXT NOT NULL, section_index INTEGER NOT NULL, page_count INTEGER NOT NULL, PRIMARY KEY(book_id, layout_key, section_index));
";

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(db_file: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = db_file.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let conn = Connection::open(db_file)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;",
        )?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    pub fn upsert_book(&self, input: &NewBook) -> rusqlite::Result<BookRow> {
        let mut conn = self.conn.lock();
        let now = now_ts();
        let tx = conn.transaction()?;
        let existing: Option<(i64, String, String)> = tx
            .query_row(
                "SELECT id, title, author FROM books WHERE path=?1",
                params![input.path],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let id = match existing {
            None => {
                let title = if input.title.is_empty() {
                    Path::new(&input.path)
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| input.path.clone())
                } else {
                    input.title.clone()
                };
                tx.execute(
                    "INSERT INTO books(path, format, title, author, language, file_size, added_at, has_cover, fixed_layout, page_count) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                    params![input.path, input.format, title, input.author, input.language, input.file_size, now, input.has_cover, input.fixed_layout, input.page_count],
                )?;
                let id = tx.last_insert_rowid();
                let cover_url = format!("{}/cover/{}?v={}", crate::util::protocol_base("rbres"), id, now);
                tx.execute(
                    "UPDATE books SET cover_url=?1 WHERE id=?2",
                    params![cover_url, id],
                )?;
                id
            }
            Some((id, old_title, old_author)) => {
                tx.execute(
                    "UPDATE books SET format=?1, file_size=?2, language=?3, has_cover=?4, fixed_layout=?5 WHERE id=?6",
                    params![input.format, input.file_size, input.language, input.has_cover, input.fixed_layout, id],
                )?;
                if old_title.is_empty() {
                    tx.execute(
                        "UPDATE books SET title=?1 WHERE id=?2",
                        params![input.title, id],
                    )?;
                }
                if !input.author.is_empty()
                    && (old_author.is_empty() || old_author.eq_ignore_ascii_case("unknown"))
                {
                    tx.execute(
                        "UPDATE books SET author=?1 WHERE id=?2",
                        params![input.author, id],
                    )?;
                }
                id
            }
        };
        tx.commit()?;
        drop(conn);
        self.get_book(id)?
            .ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    pub fn get_book(&self, id: i64) -> rusqlite::Result<Option<BookRow>> {
        let conn = self.conn.lock();
        let sql = format!("SELECT {} {} WHERE b.id=?1", SELECT_BOOK_COLS, BOOK_FROM);
        conn.query_row(&sql, params![id], row_to_book).optional()
    }

    pub fn get_book_by_path(&self, path: &str) -> rusqlite::Result<Option<BookRow>> {
        let conn = self.conn.lock();
        let sql = format!("SELECT {} {} WHERE b.path=?1", SELECT_BOOK_COLS, BOOK_FROM);
        conn.query_row(&sql, params![path], row_to_book).optional()
    }

    pub fn list_books(&self) -> rusqlite::Result<Vec<BookRow>> {
        let conn = self.conn.lock();
        let sql = format!(
            "SELECT {} {} ORDER BY CASE WHEN b.last_read_at>0 THEN 0 ELSE 1 END, b.last_read_at DESC, b.added_at DESC, b.id DESC",
            SELECT_BOOK_COLS, BOOK_FROM
        );
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map([], row_to_book)?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
    }

    pub fn update_book_meta(
        &self,
        id: i64,
        title: Option<&str>,
        author: Option<&str>,
        favorite: Option<bool>,
        tag: Option<&str>,
    ) -> rusqlite::Result<Option<BookRow>> {
        {
            let conn = self.conn.lock();
            if let Some(v) = title {
                conn.execute("UPDATE books SET title=?1 WHERE id=?2", params![v, id])?;
            }
            if let Some(v) = author {
                conn.execute("UPDATE books SET author=?1 WHERE id=?2", params![v, id])?;
            }
            if let Some(v) = favorite {
                conn.execute("UPDATE books SET favorite=?1 WHERE id=?2", params![v, id])?;
            }
            if let Some(v) = tag {
                conn.execute("UPDATE books SET tag=?1 WHERE id=?2", params![v, id])?;
            }
        }
        self.get_book(id)
    }

    pub fn remove_books(&self, ids: &[i64]) -> rusqlite::Result<usize> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        let mut removed = 0usize;
        for id in ids {
            tx.execute("DELETE FROM annotations WHERE book_id=?1", params![id])?;
            tx.execute("DELETE FROM page_counts WHERE book_id=?1", params![id])?;
            removed += tx.execute("DELETE FROM books WHERE id=?1", params![id])?;
        }
        tx.commit()?;
        Ok(removed)
    }

    pub fn save_progress(&self, book_id: i64, p: &ProgressInput) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "UPDATE books SET last_section=?1, last_char_offset=?2, last_page_index=?3, progress=?4, progress_label=?5, progress_locator=?6, last_read_at=?7 WHERE id=?8",
            params![p.section_index, p.char_offset, p.page_index, p.percent.clamp(0.0, 1.0), p.progress_label, p.locator_json, now_ts(), book_id],
        )?;
        if let Some(n) = p.page_count {
            if n > 0 {
                conn.execute(
                    "UPDATE books SET page_count=?1 WHERE id=?2",
                    params![n, book_id],
                )?;
            }
        }
        Ok(())
    }

    pub fn list_annotations(
        &self,
        book_id: Option<i64>,
        kind: Option<&str>,
    ) -> rusqlite::Result<Vec<AnnotationItem>> {
        let conn = self.conn.lock();
        let base = format!("SELECT {} {}", SELECT_ANN_COLS, ANN_FROM);
        match (book_id, kind) {
            (Some(b), Some(k)) => {
                let sql = format!("{} WHERE a.book_id=?1 AND a.kind=?2 ORDER BY a.section_index ASC, a.char_offset ASC, a.page_index ASC, a.id ASC", base);
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt.query_map(params![b, k], row_to_annotation)?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            }
            (Some(b), None) => {
                let sql = format!("{} WHERE a.book_id=?1 ORDER BY a.section_index ASC, a.char_offset ASC, a.page_index ASC, a.id ASC", base);
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt.query_map(params![b], row_to_annotation)?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            }
            (None, Some(k)) => {
                let sql = format!(
                    "{} WHERE a.kind=?1 ORDER BY a.updated_at DESC, a.id DESC",
                    base
                );
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt.query_map(params![k], row_to_annotation)?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            }
            (None, None) => {
                let sql = format!("{} ORDER BY a.updated_at DESC, a.id DESC", base);
                let mut stmt = conn.prepare(&sql)?;
                let rows = stmt.query_map([], row_to_annotation)?;
                rows.collect::<rusqlite::Result<Vec<_>>>()
            }
        }
    }

    pub fn upsert_annotation(&self, input: &AnnotationInput) -> rusqlite::Result<AnnotationItem> {
        let conn = self.conn.lock();
        let now = now_ts();
        let kind = if input.kind.is_empty() {
            "bookmark"
        } else {
            input.kind.as_str()
        };
        let color = if input.color.is_empty() {
            "yellow"
        } else {
            input.color.as_str()
        };
        let locator = if input.locator_json.is_empty() {
            "{}"
        } else {
            input.locator_json.as_str()
        };
        if let Some(id) = input.id {
            let exists = conn
                .query_row("SELECT 1 FROM annotations WHERE id=?1", params![id], |_| {
                    Ok(())
                })
                .optional()?
                .is_some();
            if exists {
                conn.execute(
                    "UPDATE annotations SET book_id=?1, kind=?2, section_index=?3, char_offset=?4, page_index=?5, label=?6, quote=?7, note=?8, color=?9, locator_json=?10, updated_at=?11 WHERE id=?12",
                    params![input.book_id, kind, input.section_index, input.char_offset, input.page_index, input.label, input.quote, input.note, color, locator, now, id],
                )?;
                return get_annotation_row(&conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows);
            }
        }
        conn.execute(
            "INSERT INTO annotations(book_id, kind, section_index, char_offset, page_index, label, quote, note, color, locator_json, created_at, updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?11)",
            params![input.book_id, kind, input.section_index, input.char_offset, input.page_index, input.label, input.quote, input.note, color, locator, now],
        )?;
        let id = conn.last_insert_rowid();
        get_annotation_row(&conn, id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)
    }

    pub fn delete_annotation(&self, id: i64) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute("DELETE FROM annotations WHERE id=?1", params![id])?;
        Ok(())
    }

    pub fn get_settings(&self) -> rusqlite::Result<String> {
        let conn = self.conn.lock();
        let val: Option<String> = conn
            .query_row("SELECT json FROM settings WHERE id=1", [], |r| r.get(0))
            .optional()?;
        Ok(val.unwrap_or_else(|| "{}".to_string()))
    }

    pub fn save_settings(&self, json: &str) -> rusqlite::Result<()> {
        let conn = self.conn.lock();
        conn.execute(
            "INSERT OR REPLACE INTO settings(id,json,updated_at) VALUES(1,?1,?2)",
            params![json, now_ts()],
        )?;
        Ok(())
    }

    pub fn get_page_counts(
        &self,
        book_id: i64,
        layout_key: &str,
    ) -> rusqlite::Result<Vec<(i64, i64)>> {
        let conn = self.conn.lock();
        let mut stmt = conn.prepare("SELECT section_index, page_count FROM page_counts WHERE book_id=?1 AND layout_key=?2 ORDER BY section_index ASC")?;
        let rows = stmt.query_map(params![book_id, layout_key], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
    }

    pub fn save_page_counts(
        &self,
        book_id: i64,
        layout_key: &str,
        counts: &[(i64, i64)],
    ) -> rusqlite::Result<()> {
        let mut conn = self.conn.lock();
        let tx = conn.transaction()?;
        for (section_index, page_count) in counts {
            tx.execute(
                "INSERT OR REPLACE INTO page_counts(book_id, layout_key, section_index, page_count) VALUES(?1,?2,?3,?4)",
                params![book_id, layout_key, section_index, page_count],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample(path: &str, title: &str) -> NewBook {
        NewBook {
            path: path.to_string(),
            format: "epub".into(),
            title: title.into(),
            author: String::new(),
            language: "zh".into(),
            file_size: 100,
            has_cover: false,
            fixed_layout: false,
            page_count: 0,
        }
    }

    fn prog(pct: f64) -> ProgressInput {
        ProgressInput {
            section_index: 3,
            char_offset: 456,
            page_index: 7,
            percent: pct,
            progress_label: "第3章".into(),
            locator_json: "{\"cfi\":1}".into(),
            page_count: Some(200),
        }
    }

    fn ann(book_id: i64) -> AnnotationInput {
        AnnotationInput {
            id: None,
            book_id,
            kind: String::new(),
            section_index: 1,
            char_offset: 20,
            page_index: 0,
            label: String::new(),
            quote: "hello".into(),
            note: "n".into(),
            color: String::new(),
            locator_json: String::new(),
        }
    }

    #[test]
    fn upsert_preserves_meta_and_progress_survives_reopen() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("a.db");
        let db = Db::open(&file).unwrap();
        let b = db.upsert_book(&sample("/tmp/a.epub", "原名")).unwrap();
        assert_eq!(b.title, "原名");
        assert!(b.cover_url.contains(&format!("cover/{}", b.id)));
        db.save_progress(b.id, &prog(1.5)).unwrap();
        let mut nb = sample("/tmp/a.epub", "改名");
        nb.file_size = 500;
        nb.page_count = 300;
        let b2 = db.upsert_book(&nb).unwrap();
        assert_eq!(b2.id, b.id);
        assert_eq!(b2.title, "原名");
        assert_eq!(b2.file_size, 500);
        assert_eq!(b2.page_count, 200);
        assert!((b2.progress - 1.0).abs() < 1e-9);
        drop(db);
        let db = Db::open(&file).unwrap();
        let reopened = db.get_book(b.id).unwrap().unwrap();
        assert_eq!(reopened.section_index, 3);
        assert_eq!(reopened.last_char_offset, 456);
        assert_eq!(reopened.page_index, 7);
        assert_eq!(reopened.progress_label, "第3章");
        assert_eq!(
            db.get_book_by_path("/tmp/a.epub").unwrap().unwrap().id,
            b.id
        );
        assert_eq!(db.list_books().unwrap().len(), 1);
    }

    #[test]
    fn annotation_crud_and_bookmark_count() {
        let dir = tempdir().unwrap();
        let db = Db::open(&dir.path().join("b.db")).unwrap();
        let b = db.upsert_book(&sample("/tmp/b.epub", "B")).unwrap();
        let a1 = db.upsert_annotation(&ann(b.id)).unwrap();
        assert_eq!(a1.kind, "bookmark");
        assert_eq!(a1.color, "yellow");
        assert_eq!(a1.locator_json, "{}");
        assert_eq!(a1.book_title.as_deref(), Some("B"));
        assert_eq!(db.get_book(b.id).unwrap().unwrap().bookmark_count, 1);
        let mut upd = ann(b.id);
        upd.id = Some(a1.id);
        upd.note = "updated".into();
        let a1b = db.upsert_annotation(&upd).unwrap();
        assert_eq!(a1b.id, a1.id);
        assert_eq!(a1b.note, "updated");
        assert_eq!(a1b.created_at, a1.created_at);
        let mut hl = ann(b.id);
        hl.kind = "highlight".into();
        db.upsert_annotation(&hl).unwrap();
        assert_eq!(db.list_annotations(Some(b.id), None).unwrap().len(), 2);
        assert_eq!(
            db.list_annotations(None, Some("bookmark")).unwrap().len(),
            1
        );
        assert_eq!(db.get_book(b.id).unwrap().unwrap().bookmark_count, 1);
        db.delete_annotation(a1.id).unwrap();
        assert_eq!(db.get_book(b.id).unwrap().unwrap().bookmark_count, 0);
        assert_eq!(db.list_annotations(Some(b.id), None).unwrap().len(), 1);
    }

    #[test]
    fn settings_and_page_counts_roundtrip_and_remove() {
        let dir = tempdir().unwrap();
        let db = Db::open(&dir.path().join("c.db")).unwrap();
        assert_eq!(db.get_settings().unwrap(), "{}");
        db.save_settings("{\"fontSize\":18}").unwrap();
        assert_eq!(db.get_settings().unwrap(), "{\"fontSize\":18}");
        let b1 = db.upsert_book(&sample("/tmp/1.epub", "1")).unwrap();
        let b2 = db.upsert_book(&sample("/tmp/2.epub", "2")).unwrap();
        db.save_page_counts(b1.id, "k", &[(0, 10), (1, 20)])
            .unwrap();
        db.save_page_counts(b1.id, "k", &[(0, 15), (1, 20)])
            .unwrap();
        assert_eq!(
            db.get_page_counts(b1.id, "k").unwrap(),
            vec![(0, 15), (1, 20)]
        );
        assert_eq!(
            db.get_page_counts(b1.id, "other").unwrap(),
            Vec::<(i64, i64)>::new()
        );
        db.save_page_counts(b2.id, "k", &[(0, 5)]).unwrap();
        db.upsert_annotation(&ann(b1.id)).unwrap();
        db.upsert_annotation(&ann(b2.id)).unwrap();
        assert_eq!(db.remove_books(&[b1.id]).unwrap(), 1);
        assert!(db.get_book(b1.id).unwrap().is_none());
        assert!(db.get_book(b2.id).unwrap().is_some());
        assert!(db.list_annotations(Some(b1.id), None).unwrap().is_empty());
        assert_eq!(db.get_page_counts(b1.id, "k").unwrap().len(), 0);
        assert_eq!(db.list_annotations(None, None).unwrap().len(), 1);
    }
}
