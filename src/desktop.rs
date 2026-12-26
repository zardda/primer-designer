use crate::config::Config;
use crate::registry::GenomeRegistry;
use crate::server::{bind_loopback_server, build_router, AppState};
use crate::thermo::ThermoCalc;
use anyhow::{bail, Context, Result};
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex, RwLock};
use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoopBuilder};
use tao::window::{Icon, WindowBuilder};
use wry::{WebContext, WebViewBuilder};

enum UserEvent {
    Quit,
    #[allow(dead_code)]
    Exec(Box<dyn FnOnce() + Send>),
}

impl std::fmt::Debug for UserEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Quit => f.write_str("Quit"),
            Self::Exec(_) => f.write_str("Exec(<closure>)"),
        }
    }
}

fn make_app_icon() -> Option<Icon> {
    // 32x32 Morandi navy icon with clean DNA/primer accent bars
    let w = 32u32;
    let h = 32u32;
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let idx = ((y * w + x) * 4) as usize;
            // Rounded square corner mask (radius 6)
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
            // Background: #1f3a5f
            let (mut r, mut g, mut b, a) = (0x1fu8, 0x3au8, 0x5fu8, 255u8);
            // Horizontal genome axis line
            if y == 16 && x >= 5 && x <= 26 {
                (r, g, b) = (0x93, 0xa2, 0xac);
            }
            // Target gene block center
            if (13..=19).contains(&y) && (11..=21).contains(&x) {
                (r, g, b) = (0xee, 0xf3, 0xf9);
            }
            // Forward primer bar (top, sage green #4a7f63)
            if (8..=10).contains(&y) && (6..=15).contains(&x) {
                (r, g, b) = (0x6e, 0xc1, 0x93);
            }
            // Reverse primer bar (bottom, terracotta #d4926a)
            if (22..=24).contains(&y) && (17..=26).contains(&x) {
                (r, g, b) = (0xdc, 0x98, 0x6f);
            }
            rgba[idx] = r;
            rgba[idx + 1] = g;
            rgba[idx + 2] = b;
            rgba[idx + 3] = a;
        }
    }
    Icon::from_rgba(rgba, w, h).ok()
}

fn webview_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    let dir = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("primer-designer")
        .join("webview2");

    #[cfg(target_os = "macos")]
    let dir = std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("Library")
        .join("Application Support")
        .join("primer-designer")
        .join("webview");

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let dir = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share"))
        })
        .unwrap_or_else(std::env::temp_dir)
        .join("primer-designer")
        .join("webview");

    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn user_downloads_dir() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    #[cfg(not(target_os = "windows"))]
    let home = std::env::var_os("HOME").map(PathBuf::from);
    home.map(|h| h.join("Downloads")).filter(|d| d.is_dir())
}

pub fn run_desktop_app(
    app_dir: PathBuf,
    cfg: Arc<Config>,
    thermo: Arc<ThermoCalc>,
    reg: GenomeRegistry,
) -> Result<()> {
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let quit_proxy = event_loop.create_proxy();
    let exec_proxy = event_loop.create_proxy();

    let state = AppState {
        app_dir,
        cfg,
        thermo,
        registry: Arc::new(RwLock::new(reg)),
        last_ko: Arc::new(Mutex::new(None)),
        last_mut: Arc::new(Mutex::new(None)),
        quit_hook: Some(Arc::new(move || {
            let _ = quit_proxy.send_event(UserEvent::Quit);
        })),
        main_thread_exec: Some(Arc::new(move |task| {
            let _ = exec_proxy.send_event(UserEvent::Exec(task));
        })),
    };

    let (tx, rx) = mpsc::sync_channel::<Result<String>>(1);
    std::thread::Builder::new()
        .name("primer-http-server".to_string())
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(r) => r,
                Err(e) => {
                    let _ = tx.send(Err(anyhow::anyhow!("无法初始化后台服务运行时: {}", e)));
                    return;
                }
            };
            rt.block_on(async move {
                let (addr, listener) = match bind_loopback_server("127.0.0.1", 0).await {
                    Ok(pair) => pair,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        return;
                    }
                };
                let url = format!("http://{}/", addr);
                let _ = tx.send(Ok(url));
                let _ = axum::serve(listener, build_router(state)).await;
            });
        })
        .context("无法启动后台服务线程")?;

    let url = match rx.recv() {
        Ok(Ok(u)) => u,
        Ok(Err(e)) => return Err(e),
        Err(_) => bail!("后台服务线程意外退出"),
    };

    let window = WindowBuilder::new()
        .with_title("基因敲除与点突变引物设计工具 v2.0")
        .with_inner_size(LogicalSize::new(1240.0, 860.0))
        .with_min_inner_size(LogicalSize::new(900.0, 620.0))
        .with_window_icon(make_app_icon())
        .build(&event_loop)
        .context("无法创建主窗口")?;

    let mut web_context = WebContext::new(Some(webview_data_dir()));
    let _webview = WebViewBuilder::new_with_web_context(&mut web_context)
        .with_url(&url)
        .with_initialization_script("window.__DESKTOP_APP__ = true;")
        .with_new_window_req_handler(|req_url, _features| {
            let _ = open::that(&req_url);
            wry::NewWindowResponse::Deny
        })
        .with_download_started_handler(|_dl_url, path| {
            if let Some(dl_dir) = user_downloads_dir() {
                if let Some(fname) = path.file_name().map(|s| s.to_os_string()) {
                    *path = dl_dir.join(fname);
                }
            }
            true
        })
        .with_devtools(cfg!(debug_assertions))
        .build(&window)
        .context("无法初始化桌面视图组件（Windows 需 Microsoft Edge WebView2 Runtime；macOS 使用系统内置 WKWebView）")?;

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(UserEvent::Quit) => {
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::Exec(task)) => {
                task();
            }
            Event::LoopDestroyed => {
                std::process::exit(0);
            }
            _ => {}
        }
    });
}
