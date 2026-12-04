//! 数据库连接与建表。
//!
//! 数据库文件默认放 `%LOCALAPPDATA%/yueduqi-rs/reader.db`；
//! 测试用内存库（":memory:"）或临时文件，与真实数据隔离。

use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::Result;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS books (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    title      TEXT NOT NULL,
    author     TEXT DEFAULT '',
    file_path  TEXT NOT NULL,
    added_at   TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS chapters (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    book_id    INTEGER NOT NULL REFERENCES books(id),
    seq        INTEGER NOT NULL,
    title      TEXT NOT NULL,
    content    TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS progress (
    book_id      INTEGER PRIMARY KEY REFERENCES books(id),
    chapter_seq  INTEGER NOT NULL DEFAULT 0,
    scroll_pos   INTEGER NOT NULL DEFAULT 0,
    updated_at   TEXT NOT NULL
);
";

pub const APP_DIR_NAME: &str = "yueduqi-rs";
pub const DB_NAME: &str = "reader.db";

/// 真实运行时的数据库路径（与 Python 版的 `阅读器` 目录并存，互不影响）。
pub fn default_db_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(APP_DIR_NAME)
        .join(DB_NAME)
}

/// 打开（必要时创建）数据库并确保表结构存在。
/// 传 None 用默认路径；测试传 ":memory:" 或临时文件路径。
pub fn connect(path: Option<&Path>) -> Result<Connection> {
    let conn = match path {
        None => {
            let p = default_db_path();
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            Connection::open(p)?
        }
        Some(p) if p == Path::new(":memory:") => Connection::open_in_memory()?,
        Some(p) => {
            if let Some(dir) = p.parent() {
                std::fs::create_dir_all(dir)?;
            }
            Connection::open(p)?
        }
    };
    conn.execute_batch(SCHEMA)?;
    Ok(conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn connect_memory_creates_tables() {
        let conn = connect(Some(Path::new(":memory:"))).unwrap();
        let n: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name IN ('books','chapters','progress')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(n, 3);
    }

    #[test]
    fn connect_file_creates_parent_dirs() {
        let dir = std::env::temp_dir().join("yueduqi-rs-test-connect");
        let db = dir.join("sub/reader.db");
        let _ = std::fs::remove_dir_all(&dir);
        let conn = connect(Some(&db)).unwrap();
        drop(conn);
        assert!(db.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn default_path_under_local_appdata() {
        let p = default_db_path();
        assert!(p.ends_with("yueduqi-rs\\reader.db") || p.ends_with("yueduqi-rs/reader.db"));
    }
}
