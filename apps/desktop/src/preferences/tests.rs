use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

mod alerts;

pub(super) struct Sandbox(PathBuf);

impl Sandbox {
    pub(super) fn new() -> Self {
        static ID: AtomicU64 = AtomicU64::new(0);
        let id = ID.fetch_add(1, Ordering::Relaxed);
        let name = format!("lanlink-prefs-{}-{id}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }

    pub(super) fn path(&self) -> PathBuf {
        self.0.join("preferences")
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn wait(session: &mut Session, ctx: &egui::Context, alerts: &mut bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while session.work.is_some() {
        assert!(Instant::now() < end);
        session.poll(ctx, alerts);
        thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn unsupported_version_is_preserved_until_explicit_reload_after_repair() {
    let root = Sandbox::new();
    let ctx = egui::Context::default();
    let mut alerts = true;
    Document::default().save(&root.path()).unwrap();
    let file = root.path().join("settings.json");
    let newer = br#"{"version":9,"message_alerts":true}"#;
    fs::write(&file, newer).unwrap();
    let mut session = Session::open(Some(&root.0));
    session.apply(&ctx, &mut alerts);
    assert!(!alerts);
    assert_eq!(session.error, Some(Failure::Version));
    session.start(false, false);
    assert!(session.work.is_none());
    assert_eq!(fs::read(&file).unwrap(), newer);
    fs::write(&file, br#"{"version":1,"message_alerts":true}"#).unwrap();
    session.start(true, false);
    wait(&mut session, &ctx, &mut alerts);
    assert!(alerts && session.error.is_none());
}

#[test]
fn only_the_explicit_save_button_persists_alerts() {
    let root = Sandbox::new();
    let ctx = egui::Context::default();
    let mut session = Session::open(Some(&root.0));
    let mut alerts = false;
    session.apply(&ctx, &mut alerts);
    let mut frame = |events| {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| session.draw(ui, &mut alerts));
        })
    };
    let output = frame(vec![]);
    crate::inbox::tests::click(&output, "New message alerts (no preview)", |events| {
        let _ = frame(events);
    });
    let output = frame(vec![]);
    assert!(!root.path().exists());
    crate::inbox::tests::click(&output, "Save preferences", |events| {
        let _ = frame(events);
    });
    wait(&mut session, &ctx, &mut alerts);
    assert!(alerts && session.saved);
    let restored = Session::open(Some(&root.0));
    let mut other = false;
    restored.apply(&ctx, &mut other);
    assert!(other);
}

#[test]
fn read_only_probe_and_concurrent_requests_do_not_publish_another_save() {
    let mut probe = Session::open(None);
    probe.start(false, true);
    assert!(probe.work.is_none());
    let root = Sandbox::new();
    let mut session = Session::open(Some(&root.0));
    session.start(false, true);
    session.start(false, false);
    drop(session);
    assert!(Document::load(&root.path()).unwrap().value.message_alerts);
}

mod settings {
    use super::*;
    use crate::inbox::tests::click;
    use model::Theme;

    struct Window {
        session: Session,
        ctx: egui::Context,
        alerts: bool,
        root: Sandbox,
    }

    impl Window {
        fn new() -> Self {
            let root = Sandbox::new();
            let session = Session::open(Some(&root.0));
            let ctx = egui::Context::default();
            let mut alerts = false;
            session.apply(&ctx, &mut alerts);
            Self {
                session,
                ctx,
                alerts,
                root,
            }
        }

        fn frame(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(680.0, 540.0),
                )),
                events,
                ..Default::default()
            };
            self.ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    if self.session.editing() {
                        ui.disable();
                    }
                    self.session.draw(ui, &mut self.alerts);
                });
                self.session.dialog(ctx, "Discovery disabled".to_owned());
            })
        }

        fn press(&mut self, label: &str) {
            // Allow the modal to measure and center the current page.
            self.frame(vec![]);
            self.frame(vec![]);
            let output = self.frame(vec![]);
            let visible = output.shapes.iter().any(
                |shape| matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == label),
            );
            assert!(visible, "missing settings control {label}");
            click(&output, label, |events| {
                self.frame(events);
            });
        }

        fn draft(&mut self) -> &mut Preferences {
            &mut self.session.editor.as_mut().unwrap().draft
        }

        fn finish(&mut self) {
            wait(&mut self.session, &self.ctx, &mut self.alerts);
        }
    }

    #[test]
    fn about_copies_only_build_fields_without_saving_drafts() {
        let mut window = Window::new();
        window.press("Settings");
        window.draft().nickname = "private-nickname".into();
        window.press("About");
        let output = window.frame(vec![]);
        for command in &output.platform_output.commands {
            assert!(!matches!(command, egui::OutputCommand::CopyText(_)));
        }
        let mut copied = Vec::new();
        click(&output, "Copy build info", |events| {
            for command in window.frame(events).platform_output.commands {
                if let egui::OutputCommand::CopyText(text) = command {
                    copied.push(text);
                }
            }
        });
        assert_eq!(copied, vec![crate::about::report()]);
        window.press("Profile");
        assert_eq!(window.draft().nickname, "private-nickname");
        window.press("Cancel");
        assert!(!window.root.path().exists());
    }

    #[test]
    fn pages_commit_together_only_after_save_and_survive_restart() {
        let mut window = Window::new();
        window.press("Settings");
        window.draft().nickname = "示例昵称".into();
        window.draft().device_alias = "测试终端".into();
        window.press("Appearance");
        window.press("Dark");
        window.press("Custom size");
        window.press("Notifications");
        window.press("Show new message alerts");
        assert!(!window.alerts && !window.ctx.style().visuals.dark_mode);
        assert!(!window.root.path().exists());
        window.press("Save settings");
        window.finish();
        assert!(window.session.saved && !window.session.editing());
        assert!(window.alerts && window.ctx.style().visuals.dark_mode);
        let body = window.ctx.style().text_styles[&egui::TextStyle::Body].size;
        assert!((body - 16.0).abs() < 0.001);
        let restored = Session::open(Some(&window.root.0));
        let value = &restored.current.value;
        assert_eq!(value.nickname, "示例昵称");
        assert_eq!(value.device_alias, "测试终端");
        assert!(value.message_alerts && value.theme == Theme::Dark);
        assert_eq!(value.font_size, Some(16));
    }

    #[test]
    fn cancel_and_escape_preserve_temporary_alerts_without_writing() {
        let mut window = Window::new();
        window.alerts = true;
        window.press("Settings");
        assert!(window.draft().message_alerts);
        window.draft().nickname = "temporary".into();
        window.press("Notifications");
        window.press("Show new message alerts");
        assert!(!window.draft().message_alerts);
        window.press("Cancel");
        assert!(!window.session.editing() && window.alerts);
        window.press("Settings");
        assert!(window.draft().nickname.is_empty());
        window.press("Appearance");
        window.press("System");
        assert!(window.draft().theme == Theme::System);
        window.frame(vec![egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!(!window.session.editing() && window.alerts);
        assert!(window.session.current.value.theme == Theme::Light);
        assert!(!window.root.path().exists());
    }

    #[test]
    fn invalid_profile_blocks_other_pages_until_corrected() {
        let mut window = Window::new();
        window.press("Settings");
        window.draft().device_alias = "字".repeat(65);
        window.press("Appearance");
        window.press("Save settings");
        assert!(window.session.editing() && window.session.work.is_none());
        assert!(!window.root.path().exists());
        window.press("Profile");
        window.draft().device_alias.pop();
        window.press("Save settings");
        window.finish();
        assert!(window.session.saved);
        assert_eq!(window.session.current.value.device_alias, "字".repeat(64));
    }

    #[test]
    fn logging_tab_rejects_relative_paths_and_saves_only_on_request() {
        let mut window = Window::new();
        let path = window.root.0.join("logs");
        window.press("Settings");
        window.press("Logging");
        window.press("Off");
        window.draft().log_directory = Some("relative".into());
        window.press("Profile");
        window.press("Save settings");
        assert!(window.session.editing() && window.session.work.is_none());
        assert!(!window.root.path().exists());
        window.press("Logging");
        window.draft().log_directory = Some(path.to_str().unwrap().to_owned());
        window.press("Save settings");
        window.finish();
        assert!(window.session.saved && !path.exists());
        let restored = Session::open(Some(&window.root.0));
        let value = &restored.current.value;
        assert!(value.log_level == Some(model::LogLevel::Off));
        assert_eq!(value.log_directory.as_deref(), path.to_str());
        window.press("Settings");
        window.press("Logging");
        window.press("Default (Info)");
        assert!(window.draft().log_level.is_none());
        window.press("Cancel");
        assert!(window.session.current.value == *value);
    }

    #[test]
    fn conflict_keeps_draft_until_explicit_reload() {
        let mut window = Window::new();
        window.press("Settings");
        window.draft().nickname = "local".into();
        let mut external = Document::default();
        external.value.nickname = "external".into();
        external.value.message_alerts = true;
        let directory = window.root.path();
        external.save(&directory).unwrap();
        window.press("Save settings");
        window.finish();
        assert_eq!(window.session.error, Some(Failure::Changed));
        assert_eq!(window.draft().nickname, "local");
        assert!(!window.alerts && window.session.current.value.nickname.is_empty());
        let output = window.frame(vec![]);
        assert!(!output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == "Save settings")
        }));
        window.session.start(false, true);
        assert!(window.session.work.is_none());
        assert!(window.session.editing(), "conflict closed the editor");
        assert_eq!(window.draft().nickname, "local");
        assert_eq!(
            Document::load(&directory).unwrap().value.nickname,
            "external"
        );
        window.press("Reload from disk");
        window.finish();
        assert!(window.alerts && !window.session.editing());
        assert_eq!(window.session.current.value.nickname, "external");
    }

    #[test]
    fn failed_reloads_keep_edits_and_cancel_preserves_live_values() {
        let mut window = Window::new();
        window.press("Settings");
        window.draft().nickname = "saved".into();
        window.press("Save settings");
        window.finish();
        window.alerts = true;
        window.press("Settings");
        window.draft().nickname = "pending".into();
        window.draft().theme = Theme::Dark;
        let file = window.root.path().join("settings.json");
        let broken = br#"{"version":1,"nickname":"#;
        fs::write(&file, broken).unwrap();
        window.press("Save settings");
        window.finish();
        assert_eq!(window.session.error, Some(Failure::Changed));
        window.press("Reload from disk");
        window.finish();
        assert_eq!(window.session.error, Some(Failure::Invalid));
        assert_eq!(fs::read(&file).unwrap(), broken);
        assert_eq!(window.draft().nickname, "pending");

        let future = br#"{"extra":true,"version":2,"message_alerts":false}"#;
        fs::write(&file, future).unwrap();
        window.press("Reload from disk");
        window.finish();
        assert_eq!(window.session.error, Some(Failure::Version));
        assert_eq!(window.draft().nickname, "pending");
        assert!(window.draft().theme == Theme::Dark);
        window.press("Cancel");
        assert!(window.alerts && !window.ctx.style().visuals.dark_mode);
        assert_eq!(window.session.current.value.nickname, "saved");
        window.session.start(false, false);
        assert!(window.session.work.is_none());
        assert_eq!(fs::read(&file).unwrap(), future);

        let fixed = br#"{"version":1,"nickname":"repaired","theme":"dark"}"#;
        fs::write(&file, fixed).unwrap();
        window.press("Reload preferences from disk");
        window.finish();
        assert!(window.session.error.is_none() && !window.alerts);
        assert!(window.ctx.style().visuals.dark_mode);
        assert_eq!(window.session.current.value.nickname, "repaired");
        let reopened = Session::open(Some(&window.root.0));
        assert!(reopened.error.is_none());
        assert!(reopened.current.value == window.session.current.value);
        assert_eq!(fs::read(&file).unwrap(), fixed);
    }

    #[test]
    fn reload_warns_only_when_alert_choice_is_unsaved() {
        let mut window = Window::new();
        window.session.error = Some(Failure::Access);
        let warning = |output: egui::FullOutput| {
            output.shapes.iter().any(|shape| {
                let label = "Reload will replace your unsaved alert choice.";
                matches!(&shape.shape, egui::Shape::Text(t) if t.galley.text() == label)
            })
        };
        assert!(!warning(window.frame(vec![])));
        window.press("New message alerts (no preview)");
        assert!(warning(window.frame(vec![])));
        window.press("New message alerts (no preview)");
        assert!(!warning(window.frame(vec![])));
        assert!(!window.root.path().exists());
    }
}
