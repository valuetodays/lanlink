use super::*;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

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
