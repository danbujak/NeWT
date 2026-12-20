//! NeWT's core library.
//!
//! Every rule in NeWT lives in this crate. The desktop app (`app/src-tauri`)
//! and the command-line tool (`newt-cli`) only call into it.

/// The version of NeWT, shared by every crate in the workspace.
///
/// It comes from `[workspace.package] version` in the top-level `Cargo.toml`.
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_is_the_workspace_version() {
        assert_eq!(version(), "0.1.0");
    }
}
