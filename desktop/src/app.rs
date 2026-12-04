//! 应用顶层状态：页面切换、导入、进度保存、主题切换。
//! 界面状态逻辑尽量做成纯函数，方便测试（见文件底部 tests）。

use eframe::egui;
use yueduqi_core::parser;
use yueduqi_core::repo::{self, BookSummary, ChapterMeta};
use yueduqi_core::Connection;

use crate::reader_view;
use crate::shelf;

pub const FONT_MIN: f32 = 12.0;
pub const FONT_MAX: f32 = 28.0;
pub const FONT_DEFAULT: f32 = 17.0;

#[derive(PartialEq)]
pub enum View {
    Shelf,
    Reader,
}

/// 一本书打开时的阅读状态。
pub struct ReaderState {
    pub book_id: i64,
    pub book_title: String,
    pub toc: Vec<ChapterMeta>,
    pub seq: usize,
    pub content: String,
    pub show_toc: bool,
    /// 打开书籍时要恢复的滚动位置（应用一次后清空）。
    pub restore_scroll: Option<f32>,
    /// 每帧记录的当前滚动位置，供保存进度用。
    pub last_scroll: f32,
}

/// 章节跳转的边界钳制：越界则留在原地。
pub fn clamp_seq(target: isize, total: usize) -> Option<usize> {
    if total == 0 || target < 0 || target as usize >= total {
        None
    } else {
        Some(target as usize)
    }
}

pub struct ReaderApp {
    pub conn: Connection,
    pub view: View,
    pub books: Vec<BookSummary>,
    pub reader: Option<ReaderState>,
    pub night: bool,
    pub font_size: f32,
    /// 顶部状态栏的一次性提示信息。
    pub status: Option<String>,
}

impl ReaderApp {
    pub fn new(conn: Connection) -> Self {
        let mut app = Self {
            conn,
            view: View::Shelf,
            books: Vec::new(),
            reader: None,
            night: false,
            font_size: FONT_DEFAULT,
            status: None,
        };
        app.refresh_books();
        app
    }

    pub fn refresh_books(&mut self) {
        match repo::list_books(&self.conn) {
            Ok(books) => self.books = books,
            Err(e) => self.status = Some(format!("读取书架失败：{e}")),
        }
    }

    /// 弹文件选择框导入 TXT/EPUB，单个文件失败不拖垮整批。
    pub fn import_books(&mut self) {
        let Some(paths) = rfd::FileDialog::new()
            .add_filter("电子书", &["txt", "epub"])
            .pick_files()
        else {
            return;
        };
        let mut ok = 0;
        let mut failed = Vec::new();
        for path in paths {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let result = parser::parse_file(&path).and_then(|(title, chapters)| {
                let bid = repo::add_book(&self.conn, &title, "", &path.to_string_lossy())?;
                repo::add_chapters(&mut self.conn, bid, &chapters)
            });
            match result {
                Ok(()) => ok += 1,
                Err(e) => failed.push(format!("{name}：{e}")),
            }
        }
        self.refresh_books();
        self.status = Some(if failed.is_empty() {
            format!("成功导入 {ok} 本书")
        } else {
            format!("成功 {ok} 本，失败 {} 本：{}", failed.len(), failed.join("；"))
        });
    }

    pub fn delete_book(&mut self, book_id: i64) {
        if let Err(e) = repo::delete_book(&self.conn, book_id) {
            self.status = Some(format!("删除失败：{e}"));
        }
        self.refresh_books();
    }

    pub fn open_book(&mut self, book_id: i64) {
        let book = match repo::get_book(&self.conn, book_id) {
            Ok(Some(b)) => b,
            _ => return,
        };
        let toc = repo::list_chapters(&self.conn, book_id).unwrap_or_default();
        if toc.is_empty() {
            self.status = Some("这本书没有章节内容".to_string());
            return;
        }
        let progress = repo::get_progress(&self.conn, book_id).ok().flatten();
        let seq = progress
            .as_ref()
            .map(|p| clamp_seq(p.chapter_seq as isize, toc.len()).unwrap_or(0))
            .unwrap_or(0);
        let restore_scroll = progress.map(|p| p.scroll_pos as f32);

        let content = repo::get_chapter(&self.conn, book_id, seq as i64)
            .ok()
            .flatten()
            .map(|c| c.content)
            .unwrap_or_default();

        self.reader = Some(ReaderState {
            book_id,
            book_title: book.title,
            toc,
            seq,
            content,
            show_toc: false,
            restore_scroll,
            last_scroll: 0.0,
        });
        self.view = View::Reader;
    }

    /// 切换章节：先保存当前进度，再加载新章节。
    pub fn go_chapter(&mut self, target: isize) {
        let new_seq = match &self.reader {
            Some(r) => clamp_seq(target, r.toc.len()).filter(|&s| s != r.seq),
            None => None,
        };
        let Some(new_seq) = new_seq else { return };
        self.save_reading_progress();
        let book_id = self.reader.as_ref().unwrap().book_id;
        let content = repo::get_chapter(&self.conn, book_id, new_seq as i64)
            .ok()
            .flatten()
            .map(|c| c.content)
            .unwrap_or_default();
        let r = self.reader.as_mut().unwrap();
        r.seq = new_seq;
        r.content = content;
        r.last_scroll = 0.0;
    }

    pub fn back_to_shelf(&mut self) {
        self.save_reading_progress();
        self.reader = None;
        self.view = View::Shelf;
        self.refresh_books();
    }

    pub fn save_reading_progress(&mut self) {
        if let Some(r) = &self.reader {
            let _ = repo::save_progress(&self.conn, r.book_id, r.seq as i64, r.last_scroll as i64);
        }
    }

    pub fn change_font(&mut self, delta: f32) {
        self.font_size = (self.font_size + delta).clamp(FONT_MIN, FONT_MAX);
    }

    pub fn toggle_night(&mut self, ctx: &egui::Context) {
        self.night = !self.night;
        ctx.set_visuals(if self.night {
            egui::Visuals::dark()
        } else {
            egui::Visuals::light()
        });
    }
}

impl eframe::App for ReaderApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 字号：全局正文字体大小
        let font_size = self.font_size;
        ctx.style_mut(|style| {
            style.text_styles.insert(
                egui::TextStyle::Body,
                egui::FontId::new(font_size, egui::FontFamily::Proportional),
            );
        });

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let in_reader = self.view == View::Reader;
                if in_reader && ui.button("‹ 书架").clicked() {
                    self.back_to_shelf();
                }
                let title = match &self.reader {
                    Some(r) if in_reader => {
                        format!("阅读器 — {} · {}", r.book_title, r.toc[r.seq].title)
                    }
                    _ => "阅读器".to_string(),
                };
                ui.heading(title);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !in_reader && ui.button("＋ 导入书籍").clicked() {
                        self.import_books();
                    }
                    if ui.button(if self.night { "日间" } else { "夜间" }).clicked() {
                        self.toggle_night(ctx);
                    }
                    if in_reader {
                        if ui.button("A＋").clicked() {
                            self.change_font(1.0);
                        }
                        if ui.button("A−").clicked() {
                            self.change_font(-1.0);
                        }
                        if ui.button("目录").clicked() {
                            if let Some(r) = &mut self.reader {
                                r.show_toc = !r.show_toc;
                            }
                        }
                    }
                });
            });
            if self.status.is_some() {
                let mut clear = false;
                ui.horizontal(|ui| {
                    ui.small(self.status.as_deref().unwrap_or_default());
                    if ui.small_button("×").clicked() {
                        clear = true;
                    }
                });
                if clear {
                    self.status = None;
                }
            }
        });

        if self.view == View::Reader {
            let show_toc = self.reader.as_ref().map(|r| r.show_toc).unwrap_or(false);
            if show_toc {
                let mut jump = None;
                egui::SidePanel::left("toc").default_width(220.0).show(ctx, |ui| {
                    ui.label("章节目录");
                    ui.separator();
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        if let Some(r) = &self.reader {
                            for ch in &r.toc {
                                let selected = ch.seq as usize == r.seq;
                                if ui.selectable_label(selected, &ch.title).clicked() {
                                    jump = Some(ch.seq as isize);
                                }
                            }
                        }
                    });
                });
                if let Some(target) = jump {
                    self.go_chapter(target);
                }
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| match self.view {
            View::Shelf => shelf::show(self, ui),
            View::Reader => reader_view::show(self, ui),
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_reading_progress();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clamp_seq_bounds() {
        assert_eq!(clamp_seq(0, 3), Some(0));
        assert_eq!(clamp_seq(2, 3), Some(2));
        assert_eq!(clamp_seq(3, 3), None);   // 越界
        assert_eq!(clamp_seq(-1, 3), None);  // 负值
        assert_eq!(clamp_seq(0, 0), None);   // 空书
    }

    #[test]
    fn font_size_clamped() {
        // change_font 的边界逻辑等价于 clamp
        assert_eq!((FONT_MIN - 1.0f32).clamp(FONT_MIN, FONT_MAX), FONT_MIN);
        assert_eq!((FONT_MAX + 1.0f32).clamp(FONT_MIN, FONT_MAX), FONT_MAX);
    }
}
