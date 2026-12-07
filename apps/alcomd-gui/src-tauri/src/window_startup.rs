use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use tauri::{AppHandle, Manager, State, WebviewWindow, window::Color};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

const STARTUP_TIMEOUT: Duration = Duration::from_secs(15);
const STARTUP_ERROR: &str = "The application window could not be displayed. Close this message and try opening the application again.";

#[derive(Default)]
pub(crate) struct WindowStartup {
    handled: AtomicBool,
}

impl WindowStartup {
    fn take(&self) -> bool {
        !self.handled.swap(true, Ordering::Relaxed)
    }
}

pub(crate) fn watch(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(STARTUP_TIMEOUT);
        if app.state::<WindowStartup>().take() {
            show_startup_error(&app);
        }
    });
}

fn show_startup_error(app: &AppHandle) {
    let title = app
        .config()
        .product_name
        .as_deref()
        .unwrap_or(&app.package_info().name);
    let exit_app = app.clone();
    app.dialog()
        .message(STARTUP_ERROR)
        .title(title)
        .kind(MessageDialogKind::Error)
        .show(move |_| exit_app.exit(1));
}

#[tauri::command]
pub(crate) async fn gui_reveal_main_window(
    window: WebviewWindow,
    startup: State<'_, WindowStartup>,
    background: Option<[u8; 3]>,
) -> Result<(), &'static str> {
    if window.label() != "main" {
        return Err("Only the main window can complete startup.");
    }
    if startup.take() {
        if let Some([red, green, blue]) = background {
            let _ = window.set_background_color(Some(Color(red, green, blue, 255)));
        }
        if window.show().is_err() {
            show_startup_error(window.app_handle());
            return Err(STARTUP_ERROR);
        }
        let _ = window.set_focus();
    }
    Ok(())
}
