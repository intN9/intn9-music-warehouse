//! 私人音乐库 Tauri 2 壳：Rust 后端（pml-host，含网易云/Discogs 插件与
//! SQLite 标注库）跑本地服务，系统 WebView2 只负责渲染现有界面。
//! 内存控制：标注不进 JS 全量、封面磁盘缓存上限 64MB、列表 content-visibility。
use tauri::{utils::config::Color, WebviewUrl, WebviewWindowBuilder};

/// Windows 真圆角：SetWindowRgn 把窗口物理裁成 18px 圆角矩形。
/// 只靠 WebView 透明 + 前端 border-radius 在真机上仍露黑色方角
/// （WebView2 合成层/贴边背景层任一不透就成假圆角），区域裁切
/// 与渲染无关，外角必然透出桌面。最大化/全屏时清除区域恢复直角。
#[cfg(windows)]
mod win_round {
    use std::ffi::c_void;
    use tauri::{WebviewWindow, WindowEvent};

    type Hwnd = *mut c_void;
    type Hrgn = *mut c_void;
    extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: Hwnd,
            attr: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
        fn CreateRoundRectRgn(
            left: i32,
            top: i32,
            right: i32,
            bottom: i32,
            ellipse_width: i32,
            ellipse_height: i32,
        ) -> Hrgn;
        fn SetWindowRgn(hwnd: Hwnd, hrgn: Hrgn, redraw: i32) -> i32;
    }

    fn apply(win: &WebviewWindow) {
        let Ok(hwnd) = win.hwnd() else { return };
        let hwnd = hwnd.0 as Hwnd;
        let maximized = win.is_maximized().unwrap_or(false);
        let fullscreen = win.is_fullscreen().unwrap_or(false);
        unsafe {
            // tauri-130：圆角只由前端一层负责（18px）。DWM ROUND 是
            // 系统小圆角(~8px)且 DWM 默认边框在外圈画暗弧，与前端
            // 18px 弧叠出黑带/毛刺（截图左上角）。改 ROUND=2 物理圆角（tauri-120，用户要真边框+平滑）
            // 并把边框色设 NONE，系统不再画弧/边；区域裁切只作
            // DWM 属性不可用（Win10）时的兜底。
            // DWMWA_WINDOW_CORNER_PREFERENCE=33，ROUND=2；
            // DWMWA_BORDER_COLOR=34，DWMWA_COLOR_NONE=0xFFFFFFFE。
            let border_none: u32 = 0xFFFF_FFFE;
            DwmSetWindowAttribute(
                hwnd,
                34,
                &border_none as *const u32 as *const c_void,
                4,
            );
            let pref: u32 = 2; // tauri-120 ROUND=2 物理圆角，系统 AA 平滑
            let hr = DwmSetWindowAttribute(
                hwnd,
                33,
                &pref as *const u32 as *const c_void,
                4,
            );
            if hr >= 0 {
                SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
                return;
            }
            if maximized || fullscreen {
                SetWindowRgn(hwnd, std::ptr::null_mut(), 1);
                return;
            }
            let Ok(size) = win.inner_size() else { return };
            let scale = win.scale_factor().unwrap_or(1.0);
            let d = (36.0 * scale).round() as i32; // 18px 半径的椭圆直径
            let rgn = CreateRoundRectRgn(
                0,
                0,
                size.width as i32 + 1,
                size.height as i32 + 1,
                d,
                d,
            );
            if !rgn.is_null() {
                // SetWindowRgn 成功后系统接管 region 所有权，不可再删
                SetWindowRgn(hwnd, rgn, 1);
            }
        }
    }

    pub fn install(win: &WebviewWindow) {
        apply(win);
        let w = win.clone();
        win.on_window_event(move |event| match event {
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => apply(&w),
            _ => {}
        });
    }
}

pub fn run() {
    std::env::set_var("PML_BUILD", "tauri-125");
    let (tx, rx) = std::sync::mpsc::channel::<u16>();
    std::thread::spawn(move || {
        pml_host::serve(Some(Box::new(move |port| { let _ = tx.send(port); })));
    });
    let port = rx.recv().unwrap_or(8734);
    tauri::Builder::default()
        .setup(move |app| {
            let url = format!("http://127.0.0.1:{port}");
            let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url.parse().unwrap()))
                .title("私人音乐库")
                .decorations(false)
                // 非全屏苹果圆角：窗口透明 + 前端圆角裁切 + Windows
                // 原生区域裁切（win_round）三重保证外角透桌面；
                // 最大化/全屏直角。shadow 关（Windows 上开 shadow 会给
                // 无边框窗口加方形 DWM 边框/影子，毁圆角）。
                .transparent(true)
                // WebView 背景 alpha=0，否则圆角外露出默认黑色方角。
                .background_color(Color(0, 0, 0, 0))
                .shadow(false)
                .inner_size(1280.0, 840.0)
                .min_inner_size(1180.0, 760.0)
                // 固定区间：横向不能拉特别长，宽高比不失控，UI 不乱
                .max_inner_size(2560.0, 1600.0);
            // additional_browser_args 是 Windows/WebView2 专属 API，macOS 上不存在，必须 cfg 隔离
            #[cfg(windows)]
            let builder = builder
                // WebView2 封面/资源磁盘缓存上限，避免无限涨
                .additional_browser_args("--disk-cache-size=67108864 --media-cache-size=33554432");
            let win = builder.build()?;
            #[cfg(windows)]
            win_round::install(&win);
            #[cfg(not(windows))]
            let _ = &win;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("私人音乐库启动失败");
}
