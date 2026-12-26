use anyhow::{bail, Context, Result};
use egui::{FontData, FontDefinitions, FontFamily};
use resvg::tiny_skia::{Color, Pixmap, Transform};
use resvg::usvg::{fontdb, Options, Tree};
use std::sync::{Arc, OnceLock};

fn cjk_font_candidates() -> &'static [&'static str] {
    #[cfg(target_os = "windows")]
    {
        &[
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\Deng.ttf",
            r"C:\Windows\Fonts\simhei.ttf",
            r"C:\Windows\Fonts\simsun.ttc",
        ]
    }
    #[cfg(target_os = "macos")]
    {
        &[
            "/System/Library/Fonts/PingFang.ttc",
            "/System/Library/Fonts/STHeiti Medium.ttc",
            "/Library/Fonts/Arial Unicode.ttf",
        ]
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        &[
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        ]
    }
}

pub fn install_cjk_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let mut loaded: Option<Vec<u8>> = None;

    for path in cjk_font_candidates() {
        if let Ok(bytes) = std::fs::read(path) {
            if !bytes.is_empty() {
                loaded = Some(bytes);
                break;
            }
        }
    }

    if let Some(bytes) = loaded {
        let key = "system_cjk".to_string();
        fonts
            .font_data
            .insert(key.clone(), Arc::new(FontData::from_owned(bytes)));

        // Use CJK font first for proportional UI text so Chinese and punctuation render cleanly.
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, key.clone());

        // Keep default monospace first so ASCII/DNA columns stay strictly aligned;
        // CJK characters fall back to the loaded font.
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .push(key);
    }

    ctx.set_fonts(fonts);
}

fn shared_fontdb() -> Arc<fontdb::Database> {
    static DB: OnceLock<Arc<fontdb::Database>> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();

        #[cfg(target_os = "windows")]
        db.set_sans_serif_family("Microsoft YaHei");
        #[cfg(target_os = "macos")]
        db.set_sans_serif_family("PingFang SC");
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        db.set_sans_serif_family("Noto Sans CJK SC");

        Arc::new(db)
    })
    .clone()
}

fn render_svg_pixmap(svg: &str, scale: f32) -> Result<Pixmap> {
    let scale = if scale.is_finite() && scale > 0.0 {
        scale
    } else {
        1.0
    };
    let mut opt = Options::default();
    opt.fontdb = shared_fontdb();
    #[cfg(target_os = "windows")]
    {
        opt.font_family = "Microsoft YaHei".to_string();
    }
    #[cfg(target_os = "macos")]
    {
        opt.font_family = "PingFang SC".to_string();
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        opt.font_family = "Noto Sans CJK SC".to_string();
    }

    let tree = Tree::from_str(svg, &opt).context("解析 SVG 失败")?;
    let size = tree.size();
    let w = (size.width() * scale).round().max(1.0) as u32;
    let h = (size.height() * scale).round().max(1.0) as u32;
    let Some(mut pixmap) = Pixmap::new(w, h) else {
        bail!("无法分配位图缓冲区 ({}x{})", w, h);
    };
    pixmap.fill(Color::WHITE);
    resvg::render(
        &tree,
        Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

/// Renders an SVG string to premultiplied RGBA bytes suitable for `egui::ColorImage`.
pub fn render_svg_to_rgba(svg: &str, scale: f32) -> Result<(u32, u32, Vec<u8>)> {
    let pixmap = render_svg_pixmap(svg, scale)?;
    Ok((pixmap.width(), pixmap.height(), pixmap.data().to_vec()))
}

/// Renders an SVG string to PNG bytes (use `scale = 3.0` for high-DPI export).
pub fn render_svg_to_png(svg: &str, scale: f32) -> Result<Vec<u8>> {
    let pixmap = render_svg_pixmap(svg, scale)?;
    pixmap.encode_png().context("PNG 编码失败")
}
