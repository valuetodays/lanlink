//! Store only the normal viewport, in logical points. No egui memory dump.
use eframe::egui::{self, Pos2, Vec2, ViewportCommand, ViewportInfo};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Geometry {
    size: Vec2,
    position: Option<Pos2>,
}

impl Geometry {
    pub(super) fn observe(view: &ViewportInfo) -> Option<Self> {
        if view.minimized == Some(true)
            || view.maximized == Some(true)
            || view.fullscreen == Some(true)
        {
            return None;
        }
        Self::checked(view.inner_rect?.size(), view.outer_rect.map(|r| r.min))
    }

    fn checked(size: Vec2, position: Option<Pos2>) -> Option<Self> {
        if !size.is_finite() || size.min_elem() < 100.0 || size.max_elem() > 16384.0 {
            return None;
        }
        let position = position.filter(|p| p.is_finite() && p.x >= 0.0 && p.y >= 0.0);
        Some(Self { size, position })
    }

    fn fit(self, monitor: Vec2) -> Option<Self> {
        if !monitor.is_finite() || monitor.min_elem() < 240.0 {
            return None;
        }
        let available = monitor - egui::vec2(32.0, 80.0);
        let size = self.size.max(egui::vec2(420.0, 320.0)).min(available);
        let position = self.position.map(|p| {
            let limit = available - size;
            egui::pos2(p.x.min(limit.x), p.y.min(limit.y))
        });
        Some(Self { size, position })
    }

    pub(super) fn restore(self, ctx: &egui::Context) {
        let Some(screen) = ctx.input(|i| i.viewport().monitor_size) else {
            return;
        };
        if let Some(view) = self.fit(screen) {
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(view.size));
            if let Some(position) = view.position {
                ctx.send_viewport_cmd(ViewportCommand::OuterPosition(position));
            }
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let mut fields = text.split_ascii_whitespace();
        if fields.next()? != "v1" {
            return None;
        }
        let size = egui::vec2(fields.next()?.parse().ok()?, fields.next()?.parse().ok()?);
        let position = match fields.next() {
            None => None,
            Some(x) => Some(egui::pos2(x.parse().ok()?, fields.next()?.parse().ok()?)),
        };
        if fields.next().is_some() {
            return None;
        }
        Self::checked(size, position)
    }

    pub(super) fn load(dir: &Path) -> Option<Self> {
        let path = dir.join("window.v1");
        if !path.symlink_metadata().ok()?.is_file() {
            return None;
        }
        let mut text = String::new();
        File::open(path)
            .ok()?
            .take(129)
            .read_to_string(&mut text)
            .ok()?;
        if text.len() > 128 {
            return None;
        }
        Self::parse(&text)
    }

    pub(super) fn save(self, dir: &Path) -> io::Result<()> {
        let tmp = dir.join("window.tmp");
        match fs::remove_file(&tmp) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        let mut file = File::create_new(&tmp)?;
        write!(file, "v1 {} {}", self.size.x, self.size.y)?;
        if let Some(p) = self.position {
            write!(file, " {} {}", p.x, p.y)?;
        }
        file.sync_all()?;
        drop(file);
        fs::rename(tmp, dir.join("window.v1"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_corrupt_dimensions_and_allow_missing_position() {
        for raw in [
            "",
            "v2 640 480",
            "v1 NaN 480",
            "v1 640 inf",
            "v1 640 -1",
            "v1 640 480 2",
            "v1 640 480 2 3 extra",
        ] {
            assert!(Geometry::parse(raw).is_none());
        }
        for raw in ["v1 640 480", "v1 640 480 -2000 30"] {
            assert!(Geometry::parse(raw).unwrap().position.is_none());
        }
    }

    #[test]
    fn constrain_to_logical_screen_after_dpi_or_display_changes() {
        let old = Geometry::parse("v1 1600 900 3900 700").unwrap();
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let monitor = egui::vec2(1920.0, 1080.0) / scale;
            let view = old.fit(monitor).unwrap();
            let corner = view.position.unwrap() + view.size;
            assert!(corner.x <= monitor.x && corner.y <= monitor.y);
        }
        let old = Geometry::parse("v1 650 440 12 25").unwrap();
        let bounded = Geometry::parse("v1 650 440 12 20").unwrap();
        assert_eq!(old.fit(egui::vec2(960.0, 540.0)), Some(bounded));
        assert_eq!(old.fit(egui::vec2(960.0, 550.0)), Some(old));
    }

    #[test]
    fn only_normal_windows_are_remembered() {
        let mut view = ViewportInfo {
            inner_rect: Some(egui::Rect::from_min_size(
                Pos2::ZERO,
                egui::vec2(600.0, 400.0),
            )),
            ..Default::default()
        };
        let normal = Geometry::observe(&view).unwrap();
        view.minimized = Some(true);
        assert!(Geometry::observe(&view).is_none());
        view.minimized = Some(false);
        view.maximized = Some(true);
        assert!(Geometry::observe(&view).is_none());
        let dir = std::env::temp_dir().join(format!("lanlink-window-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        normal.save(&dir).unwrap();
        let changed = Geometry::parse("v1 620 450 35 55").unwrap();
        changed.save(&dir).unwrap();
        assert_eq!(Geometry::load(&dir), Some(changed));
        fs::remove_dir_all(dir).unwrap();
    }
}
