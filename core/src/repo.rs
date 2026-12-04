//! 数据访问层：书籍、章节、阅读进度的增删改查。
//! 界面层只调用这里的函数，不直接写 SQL。

use rusqlite::{params, Connection};

use crate::Result;

#[derive(Debug, Clone, PartialEq)]
pub struct Book {
    pub id: i64,
    pub title: String,
    pub author: String,
    pub file_path: String,
    pub added_at: String,
}

/// 书架用：书籍 + 章节总数 + 进度（可能还没读过）。
#[derive(Debug, Clone, PartialEq)]
pub struct BookSummary {
    pub book: Book,
    pub chapter_count: i64,
    pub progress_chapter_seq: Option<i64>,
    pub progress_scroll_pos: Option<i64>,
}

impl BookSummary {
    /// 书架上的「读至 xx%」，未开始返回 None。
    pub fn percent(&self) -> Option<i64> {
        match (self.progress_chapter_seq, self.chapter_count) {
            (Some(seq), total) if total > 0 => Some(((seq + 1) * 100 / total).min(100)),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChapterMeta {
    pub seq: i64,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub seq: i64,
    pub title: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    pub chapter_seq: i64,
    pub scroll_pos: i64,
    pub updated_at: String,
}

// ---------- 书籍 ----------

pub fn add_book(conn: &Connection, title: &str, author: &str, file_path: &str) -> Result<i64> {
    conn.execute(
        "INSERT INTO books (title, author, file_path, added_at)
         VALUES (?, ?, ?, datetime('now', 'localtime'))",
        params![title, author, file_path],
    )?;
    Ok(conn.last_insert_rowid())
}

fn row_to_book(row: &rusqlite::Row) -> rusqlite::Result<Book> {
    Ok(Book {
        id: row.get("id")?,
        title: row.get("title")?,
        author: row.get("author")?,
        file_path: row.get("file_path")?,
        added_at: row.get("added_at")?,
    })
}

pub fn get_book(conn: &Connection, book_id: i64) -> Result<Option<Book>> {
    let mut stmt =
        conn.prepare("SELECT id, title, author, file_path, added_at FROM books WHERE id = ?")?;
    let mut rows = stmt.query_map(params![book_id], row_to_book)?;
    Ok(rows.next().transpose()?)
}

pub fn list_books(conn: &Connection) -> Result<Vec<BookSummary>> {
    let mut stmt = conn.prepare(
        "SELECT b.id, b.title, b.author, b.file_path, b.added_at,
                (SELECT COUNT(*) FROM chapters c WHERE c.book_id = b.id) AS chapter_count,
                p.chapter_seq AS progress_chapter_seq,
                p.scroll_pos  AS progress_scroll_pos
         FROM books b
         LEFT JOIN progress p ON p.book_id = b.id
         ORDER BY b.added_at DESC, b.id DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(BookSummary {
            book: row_to_book(row)?,
            chapter_count: row.get("chapter_count")?,
            progress_chapter_seq: row.get("progress_chapter_seq")?,
            progress_scroll_pos: row.get("progress_scroll_pos")?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn delete_book(conn: &Connection, book_id: i64) -> Result<()> {
    conn.execute("DELETE FROM chapters WHERE book_id = ?", params![book_id])?;
    conn.execute("DELETE FROM progress WHERE book_id = ?", params![book_id])?;
    conn.execute("DELETE FROM books WHERE id = ?", params![book_id])?;
    Ok(())
}

// ---------- 章节 ----------

/// 批量写入章节，序号从 0 自动编排。用事务保证一批章节要么全进要么不进。
pub fn add_chapters(conn: &mut Connection, book_id: i64, chapters: &[(String, String)]) -> Result<()> {
    let tx = conn.transaction()?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO chapters (book_id, seq, title, content) VALUES (?, ?, ?, ?)",
        )?;
        for (seq, (title, content)) in chapters.iter().enumerate() {
            stmt.execute(params![book_id, seq as i64, title, content])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn list_chapters(conn: &Connection, book_id: i64) -> Result<Vec<ChapterMeta>> {
    let mut stmt =
        conn.prepare("SELECT seq, title FROM chapters WHERE book_id = ? ORDER BY seq")?;
    let rows = stmt.query_map(params![book_id], |row| {
        Ok(ChapterMeta {
            seq: row.get("seq")?,
            title: row.get("title")?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn get_chapter(conn: &Connection, book_id: i64, seq: i64) -> Result<Option<Chapter>> {
    let mut stmt = conn.prepare(
        "SELECT seq, title, content FROM chapters WHERE book_id = ? AND seq = ?",
    )?;
    let mut rows = stmt.query_map(params![book_id, seq], |row| {
        Ok(Chapter {
            seq: row.get("seq")?,
            title: row.get("title")?,
            content: row.get("content")?,
        })
    })?;
    Ok(rows.next().transpose()?)
}

pub fn chapter_count(conn: &Connection, book_id: i64) -> Result<i64> {
    Ok(conn.query_row(
        "SELECT COUNT(*) FROM chapters WHERE book_id = ?",
        params![book_id],
        |r| r.get(0),
    )?)
}

// ---------- 阅读进度 ----------

/// 保存/覆盖阅读进度（每本书只有一条）。
pub fn save_progress(conn: &Connection, book_id: i64, chapter_seq: i64, scroll_pos: i64) -> Result<()> {
    conn.execute(
        "INSERT INTO progress (book_id, chapter_seq, scroll_pos, updated_at)
         VALUES (?, ?, ?, datetime('now', 'localtime'))
         ON CONFLICT(book_id) DO UPDATE SET
             chapter_seq = excluded.chapter_seq,
             scroll_pos  = excluded.scroll_pos,
             updated_at  = excluded.updated_at",
        params![book_id, chapter_seq, scroll_pos],
    )?;
    Ok(())
}

/// 没读过返回 None。
pub fn get_progress(conn: &Connection, book_id: i64) -> Result<Option<Progress>> {
    let mut stmt = conn.prepare(
        "SELECT chapter_seq, scroll_pos, updated_at FROM progress WHERE book_id = ?",
    )?;
    let mut rows = stmt.query_map(params![book_id], |row| {
        Ok(Progress {
            chapter_seq: row.get("chapter_seq")?,
            scroll_pos: row.get("scroll_pos")?,
            updated_at: row.get("updated_at")?,
        })
    })?;
    Ok(rows.next().transpose()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use std::path::Path;

    fn setup() -> (Connection, i64) {
        let mut conn = db::connect(Some(Path::new(":memory:"))).unwrap();
        let bid = add_book(&conn, "测试小说", "作者甲", "/tmp/测试小说.txt").unwrap();
        add_chapters(
            &mut conn,
            bid,
            &[
                ("第一章 开始".to_string(), "内容一".to_string()),
                ("第二章 继续".to_string(), "内容二".to_string()),
            ],
        )
        .unwrap();
        (conn, bid)
    }

    #[test]
    fn add_and_get_book() {
        let conn = db::connect(Some(Path::new(":memory:"))).unwrap();
        let bid = add_book(&conn, "雪中悍刀行", "烽火戏诸侯", "/books/xue.txt").unwrap();
        let book = get_book(&conn, bid).unwrap().unwrap();
        assert_eq!(book.title, "雪中悍刀行");
        assert_eq!(book.author, "烽火戏诸侯");
        assert!(!book.added_at.is_empty());
    }

    #[test]
    fn list_books_with_progress_percent() {
        let (conn, bid) = setup();
        save_progress(&conn, bid, 1, 120).unwrap();
        let books = list_books(&conn).unwrap();
        assert_eq!(books.len(), 1);
        assert_eq!(books[0].chapter_count, 2);
        assert_eq!(books[0].percent(), Some(100)); // 2 章读到第 2 章
    }

    #[test]
    fn list_books_without_progress() {
        let (conn, _bid) = setup();
        let books = list_books(&conn).unwrap();
        assert_eq!(books[0].percent(), None);
    }

    #[test]
    fn delete_book_cascades() {
        let (conn, bid) = setup();
        save_progress(&conn, bid, 0, 0).unwrap();
        delete_book(&conn, bid).unwrap();
        assert!(get_book(&conn, bid).unwrap().is_none());
        assert_eq!(chapter_count(&conn, bid).unwrap(), 0);
        assert!(get_progress(&conn, bid).unwrap().is_none());
    }

    #[test]
    fn chapters_seq_and_content() {
        let (conn, bid) = setup();
        let toc = list_chapters(&conn, bid).unwrap();
        assert_eq!(toc[0], ChapterMeta { seq: 0, title: "第一章 开始".into() });
        let ch = get_chapter(&conn, bid, 1).unwrap().unwrap();
        assert_eq!(ch.content, "内容二");
        assert!(get_chapter(&conn, bid, 99).unwrap().is_none());
    }

    #[test]
    fn progress_save_and_overwrite() {
        let (conn, bid) = setup();
        assert!(get_progress(&conn, bid).unwrap().is_none());
        save_progress(&conn, bid, 0, 0).unwrap();
        save_progress(&conn, bid, 1, 88).unwrap();
        let p = get_progress(&conn, bid).unwrap().unwrap();
        assert_eq!(p.chapter_seq, 1);
        assert_eq!(p.scroll_pos, 88);
    }
}
