//! The NeWT desktop app: a thin Tauri shell around `newt-core`.
//!
//! Each Tauri command here only calls the core and returns its result. No
//! rules live in this crate (see AGENTS.md).

use std::path::{Path, PathBuf};

use specta_typescript::Typescript;
use tauri_specta::{Builder, collect_commands};

/// Returns NeWT's version, as reported by the core.
#[tauri::command]
fn app_version() -> String {
    newt_core::version().to_string()
}

/// The list of commands the UI can call. Adding a command means adding it here.
fn specta_builder() -> Builder<tauri::Wry> {
    Builder::<tauri::Wry>::new().commands(collect_commands![app_version])
}

/// Where the generated TypeScript bindings live: `app/src/lib/bindings.ts`.
pub fn bindings_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("src")
        .join("lib")
        .join("bindings.ts")
}

/// Writes the TypeScript bindings for every command to `path`.
pub fn export_bindings(path: &Path) -> Result<(), specta_typescript::Error> {
    specta_builder().export(Typescript::default(), path)
}

/// Starts the desktop app.
#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = specta_builder();

    // While developing, keep the bindings in step with the commands.
    #[cfg(debug_assertions)]
    if let Err(error) = export_bindings(&bindings_path()) {
        eprintln!("Could not write TypeScript bindings: {error}");
    }

    let result = tauri::Builder::default()
        .invoke_handler(builder.invoke_handler())
        .run(tauri::generate_context!());
    if let Err(error) = result {
        eprintln!("NeWT stopped with an error: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_version_comes_from_the_core() {
        assert_eq!(app_version(), newt_core::version());
    }

    /// Fails when a command changed but `bindings.ts` was not regenerated.
    #[test]
    fn bindings_are_current() {
        let fresh = std::env::temp_dir().join(format!("newt-bindings-{}.ts", std::process::id()));
        export_bindings(&fresh).expect("bindings export");
        let generated = std::fs::read_to_string(&fresh).expect("read generated bindings");
        let _ = std::fs::remove_file(&fresh);
        let committed = std::fs::read_to_string(bindings_path()).unwrap_or_default();
        assert!(
            generated.replace("\r\n", "\n") == committed.replace("\r\n", "\n"),
            "app/src/lib/bindings.ts is out of date. Regenerate it with:\n  \
             cargo test -p newt-app -- --ignored write_bindings"
        );
    }

    /// Regenerates `bindings.ts`. Ignored by default; run it on purpose.
    #[test]
    #[ignore = "writes app/src/lib/bindings.ts; run on purpose to regenerate it"]
    fn write_bindings() {
        export_bindings(&bindings_path()).expect("bindings export");
    }
}
