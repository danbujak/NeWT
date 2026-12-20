//! Money, rates and ownership are exact decimals, never floating point
//! (AGENTS.md, spec 001). This test fails if any Rust source in the workspace
//! names a floating-point type, or any migration declares a floating-point
//! column, so CI catches one before it lands.

use std::fs;
use std::path::{Path, PathBuf};

/// The repository root (two levels above this crate).
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

fn files_under(dir: &Path, extension: &str, found: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name();
            if name != "target" && name != "node_modules" {
                files_under(&path, extension, found);
            }
        } else if path.extension().is_some_and(|e| e == extension) {
            found.push(path);
        }
    }
}

/// The words of `text`: runs of letters, digits and underscores.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|w| !w.is_empty())
}

#[test]
fn no_floating_point_types_in_rust_sources() {
    // Built from pieces so this file doesn't trip its own check.
    let banned = [format!("f{}", 32), format!("f{}", 64)];
    let mut sources = Vec::new();
    files_under(&root().join("crates"), "rs", &mut sources);
    files_under(
        &root().join("app").join("src-tauri").join("src"),
        "rs",
        &mut sources,
    );
    assert!(
        sources.len() > 5,
        "found too few sources: is the path right?"
    );
    let mut offenders = Vec::new();
    for path in sources {
        let text = fs::read_to_string(&path).unwrap_or_default();
        for (n, line) in text.lines().enumerate() {
            if words(line).any(|w| banned.iter().any(|b| b == w)) {
                offenders.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "floating point found; use rust_decimal::Decimal instead:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn no_floating_point_columns_in_migrations() {
    let banned = ["REAL", "FLOAT", "DOUBLE", "NUMERIC", "DECIMAL"];
    let mut migrations = Vec::new();
    files_under(
        &root().join("crates").join("newt-core").join("migrations"),
        "sql",
        &mut migrations,
    );
    assert!(!migrations.is_empty(), "no migrations found");
    let mut offenders = Vec::new();
    for path in migrations {
        let text = fs::read_to_string(&path).unwrap_or_default();
        for (n, line) in text.lines().enumerate() {
            let code = line.split("--").next().unwrap_or("");
            if words(code).any(|w| banned.contains(&w.to_ascii_uppercase().as_str())) {
                offenders.push(format!("{}:{}: {}", path.display(), n + 1, line.trim()));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "floating-point or numeric column found; store decimals as TEXT:\n{}",
        offenders.join("\n")
    );
}
