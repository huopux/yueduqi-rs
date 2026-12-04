//! 统一错误类型：core 库公开函数都返回 Result<T, CoreError>，不 panic、不 unwrap。

use thiserror::Error;

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("数据库错误: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),

    #[error("zip 解析错误: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("EPUB 结构不完整: {0}")]
    BadEpub(String),

    #[error("EPUB 中没有可读取的正文内容")]
    EmptyEpub,
}
