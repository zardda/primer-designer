use crate::config::Config;
use crate::registry::GenomeRegistry;
use crate::thermo::ThermoCalc;
use crate::ui::PrimerApp;
use anyhow::Result;
use std::path::PathBuf;
use std::sync::Arc;

fn make_app_icon_data() -> egui::IconData {
    // 32x32 Morandi navy icon with clean DNA/primer accent bars
    let w = 32u32;
    let h = 32u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            let dx = if x < 6 {
                6 - x
            } else if x >= w - 6 {
                x - (w - 7)
            } else {
                0
            };
            let dy = if y < 6 {
                6 - y
            } else if y >= h - 6 {
                y - (h - 7)
            } else {
                0
            };
            if dx * dx + dy * dy > 36 {
                rgba[idx + 3] = 0;
                continue;
            }
            let (mut r, mut g, mut b, a) = (0x1fu8, 0x3au8, 0x5fu8, 255u8);
            if y == 16 && (5..=26).contains(&x) {
                (r, g, b) = (0x93, 0xa2, 0xac);
            }
            if (13..=19).contains(&y) && (11..=21).contains(&x) {
                (r, g, b) = (0xee, 0xf3, 0xf9);
            }
            if (8..=10).contains(&y) && (6..=15).contains(&x) {
                (r, g, b) = (0x6e, 0xc1, 0x93);
            }
            if (22..=24).contains(&y) && (17..=26).contains(&x) {
                (r, g, b) = (0xdc, 0x98, 0x6f);
            }
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = a;
        }
    }
    egui::IconData {
        rgba,
        width: w,
        height: h,
    }
}

pub fn run_desktop_app(
    _app_dir: PathBuf,
    cfg: Arc<Config>,
    thermo: Arc<ThermoCalc>,
    reg: GenomeRegistry,
) -> Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("基因敲除与点突变引物设计工具 v3.0")
            .with_inner_size([1260.0, 860.0])
            .with_min_inner_size([920.0, 640.0])
            .with_icon(Arc::new(make_app_icon_data())),
        ..Default::default()
    };

    eframe::run_native(
        "基因敲除与点突变引物设计工具 v3.0",
        options,
        Box::new(move |cc| Ok(Box::new(PrimerApp::new(cc, cfg, thermo, reg)))),
    )
    .map_err(|e| anyhow::anyhow!("启动 egui 桌面窗口失败: {}", e))
}
