//! 阶段 2 spike：验证 egui 渲染超长章节（约 30 万字）的流畅度。
//! 连续渲染 3 秒，统计每帧耗时，打印平均值与最大值后自动退出。

use std::time::Instant;

use eframe::egui;

const TARGET_CHARS: usize = 300_000;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([800.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "egui 长文本 spike",
        options,
        Box::new(|_cc| Ok(Box::new(Spike::new()))),
    )
}

struct Spike {
    text: String,
    frame_times: Vec<f32>,
    start: Instant,
    printed: bool,
}

impl Spike {
    fn new() -> Self {
        let para = "清晨的雾气还没有散尽，小镇的石板路上已经响起了脚步声。他背着旧布包，\
                    站在渡口边，望着江面上来往的船只。风很大，吹得衣角猎猎作响。\n";
        let mut text = String::with_capacity(TARGET_CHARS + para.len());
        while text.chars().count() < TARGET_CHARS {
            text.push_str(para);
        }
        Self {
            text,
            frame_times: Vec::new(),
            start: Instant::now(),
            printed: false,
        }
    }
}

impl eframe::App for Spike {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let t = Instant::now();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.label(format!("长文本 spike：{} 字", self.text.chars().count()));
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.label(&self.text);
            });
        });
        self.frame_times.push(t.elapsed().as_secs_f32() * 1000.0);

        if self.start.elapsed().as_secs() >= 3 && !self.printed {
            self.printed = true;
            let frames = &self.frame_times[1..]; // 跳过首帧（含字体加载等冷启动）
            let avg = frames.iter().sum::<f32>() / frames.len().max(1) as f32;
            let max = frames.iter().copied().fold(0.0f32, f32::max);
            let p95 = {
                let mut v = frames.to_vec();
                v.sort_by(|a, b| a.partial_cmp(b).unwrap());
                v[(v.len() as f32 * 0.95) as usize]
            };
            println!(
                "SPIKE 结果: 帧数={} 平均={avg:.1}ms p95={p95:.1}ms 最大={max:.1}ms",
                frames.len()
            );
            println!("SPIKE 结论: {}", if p95 < 50.0 { "流畅，可以直接整章渲染" } else { "偏卡，需要切段懒加载" });
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ctx.request_repaint();
    }
}
