//! 阅读页：按章显示正文，滚动位置记忆，上一章/下一章。

use eframe::egui;

use crate::app::ReaderApp;

pub fn show(app: &mut ReaderApp, ui: &mut egui::Ui) {
    // 底部导航
    let (seq, total) = match &app.reader {
        Some(r) => (r.seq, r.toc.len()),
        None => return,
    };
    let percent = ((seq + 1) * 100 / total.max(1)).min(100);
    let mut nav = None;
    egui::TopBottomPanel::bottom("reader_nav").show_inside(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.button("‹ 上一章").clicked() {
                nav = Some(seq as isize - 1);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("下一章 ›").clicked() {
                    nav = Some(seq as isize + 1);
                }
                ui.label(format!("第 {} / {} 章 · 全书 {}%", seq + 1, total, percent));
            });
        });
    });
    if let Some(target) = nav {
        app.go_chapter(target);
    }

    // 正文（按段渲染，恢复/记录滚动位置）
    let Some(r) = &mut app.reader else { return };
    let mut area = egui::ScrollArea::vertical().auto_shrink([false, false]);
    if let Some(offset) = r.restore_scroll.take() {
        area = area.scroll_offset(egui::vec2(0.0, offset));
    }
    let title = r.toc[r.seq].title.clone();
    let content_lines: Vec<String> = r
        .content
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| format!("　　{}", l.trim()))
        .collect();
    let out = area.show(ui, |ui| {
        ui.add_space(8.0);
        ui.vertical_centered(|ui| {
            ui.heading(&title);
        });
        ui.add_space(12.0);
        for para in &content_lines {
            ui.label(para);
            ui.add_space(6.0);
        }
        ui.add_space(40.0);
    });
    app.reader.as_mut().unwrap().last_scroll = out.state.offset.y;
}
