//! Platform-independent shared LanLink functionality.
#![forbid(unsafe_code)]

pub mod discovery_policy;
pub mod ipc;
pub mod ipmsg_discovery;
pub mod ipmsg_text;
pub mod logging;
pub mod packet_journal;
pub mod packet_numbers;
pub mod peer_snapshot;
pub mod peer_table;
pub mod subscriptions;
pub mod text_policy;
pub mod text_receive;
pub mod text_send;
pub mod udp_transport;

/// Product command name shared by applications.
pub const PRODUCT_NAME: &str = "lanlink";

/// Current development version inherited from the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub const BUILD_COMMIT: &str = env!("LANLINK_BUILD_COMMIT");
pub const BUILD_TAG: &str = env!("LANLINK_BUILD_TAG");
pub const BUILD_TARGET: &str = env!("LANLINK_BUILD_TARGET");
pub const BUILD_PROFILE: &str = env!("LANLINK_BUILD_PROFILE");

/// Compile-time provenance; local builds may explicitly report unknown.
pub fn build_info() -> String {
    build_info_for(PRODUCT_NAME)
}

/// Same fixed provenance fields for each independently executed binary.
pub fn build_info_for(product: &str) -> String {
    build_info_for_version(product, VERSION)
}

/// Use the application's own version for independently versioned packages.
pub fn build_info_for_version(product: &str, version: &str) -> String {
    format!(
        "product={product}\nversion={version}\ngit_commit={BUILD_COMMIT}\ngit_tag={BUILD_TAG}\ntarget={BUILD_TARGET}\nprofile={BUILD_PROFILE}"
    )
}

/// Stable, single-line product and version identity.
pub fn version_line() -> String {
    format!("{PRODUCT_NAME} {VERSION}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_info_has_fixed_fields() {
        let info = build_info();
        assert_eq!(info.lines().count(), 6);
        assert!(info.contains(&format!("git_commit={BUILD_COMMIT}")));
        assert!(info.contains(&format!("git_tag={BUILD_TAG}")));
        assert!(info.contains(&format!("target={BUILD_TARGET}")));
        assert!(info.contains(&format!("profile={BUILD_PROFILE}")));
    }

    #[test]
    fn independent_package_version_preserves_the_provenance_contract() {
        let report = build_info_for_version("fixture", "2.3.4");
        assert_eq!(
            report,
            format!(
                "product=fixture\nversion=2.3.4\ngit_commit={BUILD_COMMIT}\ngit_tag={BUILD_TAG}\ntarget={BUILD_TARGET}\nprofile={BUILD_PROFILE}"
            )
        );
        assert_eq!(build_info_for(PRODUCT_NAME), build_info());
    }

    #[test]
    fn version_line_uses_workspace_version() {
        assert_eq!(
            version_line(),
            format!("lanlink {}", env!("CARGO_PKG_VERSION"))
        );
        assert!(!version_line().contains('\n'));
    }
}
