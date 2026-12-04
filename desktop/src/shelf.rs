//! 书架页：网格展示书籍卡片（书名、进度、删除），点击卡片进入阅读。

use eframe::egui;

use crate::app::ReaderApp;

const COVER_COLORS: &[(egui::Color32, egui::Color32)] = &[
    (egui::Color32::from_rgb(0xe8, 0xf5, 0xe9), egui::Color32::from_rgb(0x2e, 0x7d, 0x32)),
    (egui::Color32::from_rgb(0xff, 0xf8, 0xe1), egui::Color32::from_rgb(0xb0, 0x7d, 0x10)),
    (egui::Color32::from_rgb(0xe3, 0xf2, 0xfd), egui::Color32::from_rgb(0x15, 0x65, 0xc0)),
    (egui::Color32::from_rgb(0xfc, 0xe4, 0xec), egui::Color32::from_rgb(0xc2, 0x18, 0x5b)),
    (egui::Color32::from_rgb(0xed, 0xe7, 0xf6), egui::Color32::from_rgb(0x5e, 0x35, 0xb1)),
];

pub fn show(app: &mut ReaderApp, ui: &mut egui::Ui) {
    if app.books.is_empty() {
        ui.add_space(80.0);
        ui.vertical_centered(|ui| {
            ui.label("书架还是空的，点右上角「＋ 导入书籍」开始吧");
        });
        return;
    }

    let mut open = None;
    let mut delete = None;

    egui::ScrollArea::vertical().show(ui, |ui| {
        let card_w = 150.0;
        let cols = ((ui.available_width() / card_w).floor() as usize).max(1);
        egui::Grid::new("shelf_grid").spacing([18.0, 18.0]).show(ui, |ui| {
            for (i, b) in app.books.iter().enumerate() {
                if i % cols == 0 {
                    ui.end_row();
                }
                let (bg, fg) = COVER_COLORS[(b.book.id as usize) % COVER_COLORS.len()];
                ui.vertical(|ui| {
                    ui.set_width(card_w - 20.0);
                    let cover = egui::Frame::new()
                        .fill(bg)
                        .corner_radius(6.0)
                        .inner_margin(10.0)
                        .show(ui, |ui| {
                            ui.set_min_size(egui::vec2(card_w - 40.0, 120.0));
                            ui.centered_and_justified(|ui| {
                                ui.colored_label(fg, egui::RichText::new(&b.book.title).strong());
                            });
                        });
                    // 点击封面打开书籍
                    if cover.response.interact(egui::Sense::click()).clicked() {
                        open = Some(b.book.id);
                    }

                    ui.add_space(4.0);
                    ui.label(egui::RichText::new(&b.book.title).small());
                    let prog = match b.percent() {
                        Some(p) => format!("读至 {p}%"),
                        None => "未开始".to_string(),
                    };
                    ui.label(egui::RichText::new(prog).small().weak());
                    let fraction = b.percent().unwrap_or(0) as f32 / 100.0;
                    ui.add(egui::ProgressBar::new(fraction).desired_height(4.0));
                    if ui.small_button("删除").clicked() {
                        delete = Some(b.book.id);
                    }
                });
            }
        });
    });

    if let Some(id) = open {
        app.open_book(id);
    }
    if let Some(id) = delete {
        app.delete_book(id);
    }
}
