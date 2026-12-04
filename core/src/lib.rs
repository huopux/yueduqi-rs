//! 阅读器核心库：数据库（db）、数据访问（repo）、TXT/EPUB 解析（parser）。
//!
//! 与 Python 版同一铁律：界面层（desktop / web）只调本库的公开函数，
//! 不写 SQL、不解析文件。

pub mod db;
pub mod error;
pub mod parser;
pub mod repo;

pub use error::CoreError;

pub type Result<T> = std::result::Result<T, CoreError>;
