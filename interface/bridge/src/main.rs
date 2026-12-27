//! Developer tool: runs the app without a window.
//!
//! Every input line is `{"command": "...", "arguments": {...}}`, every output line is
//! `{"ok": ...}` or `{"error": "code"}`. Used for automated screen tests, never shipped.

use bridge::App;
use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

/// Answers commands from standard input until it closes.
fn main() {
    let arguments: Vec<String> = std::env::args().collect();
    let [_, data_folder, pdf_library] = arguments.as_slice() else {
        eprintln!("usage: pb3-bridge <data folder> <pdfium library>");
        std::process::exit(2);
    };
    let mut app = App::new(PathBuf::from(data_folder), Path::new(pdf_library));
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let request: Value = serde_json::from_str(&line).unwrap_or_default();
        let answer = match app.run(request["command"].as_str().unwrap_or_default(), &request["arguments"]) {
            Ok(result) => json!({ "ok": result }),
            Err(error) => json!({ "error": error.code, "hint": error.hint }),
        };
        println!("{answer}");
        let _ = std::io::stdout().flush();
    }
}
