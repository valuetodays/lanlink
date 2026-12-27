//! Build identity for this executable. Never consult runtime state or IPC.
use eframe::egui;
use lanlink_core::{BUILD_COMMIT, BUILD_PROFILE, BUILD_TAG, BUILD_TARGET};

const PRODUCT: &str = env!("CARGO_PKG_NAME");
const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn report() -> String {
    lanlink_core::build_info_for_version(PRODUCT, VERSION)
}

fn display(value: &str) -> &str {
    match value {
        "unknown" => "Unknown (not supplied at build time)",
        "none" => "None (untagged build)",
        other => other,
    }
}

#[derive(Default)]
pub struct About {
    requested: bool,
}

impl About {
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        ui.heading("LanLink Desktop");
        ui.label(format!("{PRODUCT}  {VERSION}"));
        ui.small(format!("License: {}", env!("CARGO_PKG_LICENSE")));
        ui.separator();
        for (label, value) in [
            ("Git commit", display(BUILD_COMMIT)),
            ("Git tag", display(BUILD_TAG)),
            ("Target", BUILD_TARGET),
            ("Profile", BUILD_PROFILE),
        ] {
            ui.strong(label);
            ui.add(egui::Label::new(egui::RichText::new(value).monospace()).wrap());
        }
        ui.separator();
        ui.small("Build information identifies this executable. It does not verify a signature.");
        if ui.button("Copy build info").clicked() {
            ui.ctx().copy_text(report());
            self.requested = true;
        }
        if self.requested {
            ui.small("Copy requested.");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_metadata_is_distinct_from_an_untagged_build() {
        assert_ne!(display("unknown"), display("none"));
        assert!(display("unknown").contains("not supplied"));
        assert!(display("none").contains("untagged"));
        assert_eq!(display("v-trial-fixture"), "v-trial-fixture");
    }

    #[test]
    fn desktop_reports_only_its_six_build_fields() {
        let expected = [
            "product=lanlink-desktop".to_owned(),
            format!("version={VERSION}"),
            format!("git_commit={BUILD_COMMIT}"),
            format!("git_tag={BUILD_TAG}"),
            format!("target={BUILD_TARGET}"),
            format!("profile={BUILD_PROFILE}"),
        ];
        assert_eq!(report(), expected.join("\n"));
    }
}
