//! Interface layer, desktop part: opens the window and passes commands to the app.
//!
//! Boundary: no rules and no data. Everything happens in `bridge` and the layers below it.

// A release build must not open a console window behind the app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use bridge::App;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager, State};

/// File name of the PDF library on this platform.
const PDF_LIBRARY: &str = if cfg!(windows) { "pdfium.dll" } else { "libpdfium.so" };
/// Name of the only window.
const MAIN_WINDOW: &str = "main";

/// The app, shared by all commands. One command runs at a time.
struct SharedApp(Mutex<App>);

/// Runs one screen command outside the window's own thread, so the window never freezes.
///
/// # Errors
/// Returns the refusal's code, which the screen turns into a sentence.
#[tauri::command(async)]
fn run_command(app: State<'_, SharedApp>, command: &str, arguments: Value) -> Result<Value, Value> {
    // A panic in an earlier command never leaves half a change behind, because changes are
    // made on a copy. So the app may go on after one.
    let mut app = app.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    app.run(command, &arguments).map_err(|error| json!({ "code": error.code, "hint": error.hint }))
}

/// Finds the PDF library: next to the installed app, or in `vendor` while developing.
fn find_pdf_library(handle: &AppHandle) -> PathBuf {
    let installed = handle.path().resource_dir().unwrap_or_default().join("pdfium").join(PDF_LIBRARY);
    if installed.exists() { installed } else { PathBuf::from("vendor/pdfium").join(PDF_LIBRARY) }
}

/// Starts the app.
fn main() {
    tauri::Builder::default()
        // Two windows writing the same profile would overwrite each other's changes.
        .plugin(tauri_plugin_single_instance::init(|handle, _, _| {
            if let Some(window) = handle.get_webview_window(MAIN_WINDOW) {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let data_folder = app.path().app_local_data_dir()?;
            let library = find_pdf_library(app.handle());
            app.manage(SharedApp(Mutex::new(App::new(data_folder, &library))));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![run_command])
        .run(tauri::generate_context!())
        .expect("the window can be opened");
}
