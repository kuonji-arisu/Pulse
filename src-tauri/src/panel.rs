use std::{
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    time::Duration,
};

#[derive(Default)]
struct PanelState {
    generation: AtomicU64,
    pinned: AtomicBool,
}

#[tauri::command]
pub fn hide(app: AppHandle) -> Result<(), String> {
    let Some(window) = app.get_webview_window("main") else {
        return Ok(());
    };
    window.hide().map_err(|e| e.to_string())?;
    let generation = app
        .state::<PanelState>()
        .generation
        .fetch_add(1, Ordering::Relaxed)
        + 1;
    // A short grace period keeps repeated tray clicks fast. Reopening cancels
    // this eviction, even when the panel is hidden again before the timer fires.
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(30)).await;
        let handle = app.clone();
        let _ = app.run_on_main_thread(move || {
            let state = handle.state::<PanelState>();
            if state.generation.load(Ordering::Relaxed) != generation {
                return;
            }
            if let Some(w) = handle.get_webview_window("main") {
                if matches!(w.is_visible(), Ok(false)) {
                    state
                        .pinned
                        .store(w.is_always_on_top().unwrap_or(false), Ordering::Relaxed);
                    let _ = w.destroy();
                }
            }
        });
    });
    Ok(())
}
use tauri::{
    menu::Menu,
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};
// WebView2 may expose native Win32 scrollbars even when CSS overflow is hidden.
// On an Acrylic surface their shared corner flashes during navigation.
#[cfg(windows)]
pub fn hide_native_scrollbars(parent: *mut std::ffi::c_void) {
    use std::ffi::c_void;
    type Hwnd = *mut c_void;
    #[link(name = "user32")]
    extern "system" {
        fn EnumChildWindows(
            parent: Hwnd,
            callback: extern "system" fn(Hwnd, isize) -> i32,
            param: isize,
        ) -> i32;
        fn GetClassNameW(hwnd: Hwnd, buffer: *mut u16, size: i32) -> i32;
        fn ShowScrollBar(hwnd: Hwnd, bar: i32, show: i32) -> i32;
    }
    extern "system" fn visit(hwnd: Hwnd, _: isize) -> i32 {
        let mut name = [0u16; 64];
        // SAFETY: Windows supplies the child handle and the buffer length is in UTF-16 units.
        let n = unsafe { GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32) };
        if name[..n as usize]
            .iter()
            .copied()
            .eq("Chrome_RenderWidgetHostHWND".encode_utf16())
        {
            const SB_BOTH: i32 = 3;
            // SAFETY: only affect the renderer inside this panel.
            unsafe {
                ShowScrollBar(hwnd, SB_BOTH, 0);
            }
        }
        1
    }
    {
        // SAFETY: synchronous enumeration, no borrowed callback state.
        unsafe {
            EnumChildWindows(parent, visit, 0);
        }
    }
}
pub fn show(app: &AppHandle) -> tauri::Result<()> {
    let state = app.state::<PanelState>();
    state.generation.fetch_add(1, Ordering::Relaxed);
    let w = match app.get_webview_window("main") {
        Some(window) => window,
        None => tauri::WebviewWindowBuilder::from_config(app, &app.config().app.windows[0])?
            .always_on_top(state.pinned.load(Ordering::Relaxed))
            .build()?,
    };

    position(&w)?;
    w.show()?;
    w.set_focus()?;
    w.emit("opened", ())?;
    Ok(())
}
pub fn setup(app: &mut tauri::App) -> tauri::Result<()> {
    app.manage(PanelState::default());
    let menu = Menu::with_items(
        app,
        &[
            &tauri::menu::MenuItem::with_id(app, "open", "打开 Pulse", true, None::<&str>)?,
            &tauri::menu::MenuItem::with_id(app, "exit", "退出 Pulse", true, None::<&str>)?,
        ],
    )?;
    TrayIconBuilder::with_id("pulse")
        .icon(app.default_window_icon().unwrap().clone())
        .tooltip("Pulse")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|a, e| match e.id.as_ref() {
            "exit" => a.exit(0),
            "open" => {
                let _ = show(a);
            }
            _ => {}
        })
        .on_tray_icon_event(|t, e| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = e
            {
                let app = t.app_handle();
                if app
                    .get_webview_window("main")
                    .is_some_and(|w| w.is_visible().unwrap_or(false))
                {
                    let _ = hide(app.clone());
                } else {
                    let _ = show(app);
                }
            }
        })
        .build(app)?;
    show(app.handle())
}

fn position(w: &tauri::WebviewWindow) -> tauri::Result<()> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER};
    let Some(m) = w.primary_monitor()? else {
        return Ok(());
    };
    let area = m.work_area();
    let scale = m.scale_factor();
    let margin = (12. * scale).round() as i32;
    let logical = w.app_handle().config().app.windows[0].height;
    let height = ((logical * scale).ceil() as u32)
        .min(area.size.height.saturating_sub(2 * margin as u32).max(1));
    let frame = w.outer_position()?;
    let outer = w.outer_size()?;
    let content = w.inner_position()?;
    let inner = w.inner_size()?;
    let x = area.position.x + area.size.width as i32
        - inner.width as i32
        - margin
        - (content.x - frame.x);
    let y =
        area.position.y + area.size.height as i32 - height as i32 - margin - (content.y - frame.y);
    let hwnd = w.hwnd()?.0;
    if frame.x != x || frame.y != y || inner.height != height {
        // SAFETY: the HWND belongs to this WebView. Preserve its non-client borders and z-order.
        let ok = unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                x,
                y,
                outer.width as i32,
                (outer.height - inner.height + height) as i32,
                SWP_NOACTIVATE | SWP_NOZORDER,
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    hide_native_scrollbars(hwnd);
    Ok(())
}
