//! Platform-independent shared LanLink functionality.
#![forbid(unsafe_code)]

pub mod logging;

/// Product command name shared by applications.
pub const PRODUCT_NAME: &str = "lanlink";

/// Current development version inherited from the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Stable, single-line product and version identity.
pub fn version_line() -> String {
    format!("{PRODUCT_NAME} {VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_line_uses_workspace_version() {
        assert_eq!(
            version_line(),
            format!("lanlink {}", env!("CARGO_PKG_VERSION"))
        );
        assert!(!version_line().contains('\n'));
    }
}
