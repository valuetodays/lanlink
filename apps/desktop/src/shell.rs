//! Desktop-only lifetime. Never controls the daemon or network authorization.
mod geometry;
mod instance;
mod tray;

use crate::dialogs::ExitDialog;
use eframe::egui::{self, ViewportCommand};
use geometry::Geometry;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::thread;
use std::time::Duration;

const MINIMIZE: u8 = 1;
const SHOW: u8 = 2;
const EXIT: u8 = 4;

#[derive(Clone, Default)]
struct Actions(Arc<AtomicU8>);

impl Actions {
    fn post(&self, ctx: &egui::Context, action: u8) {
        if self.0.fetch_or(action, Ordering::Relaxed) == 0 {
            ctx.request_repaint();
        }
    }

    fn apply(&self, ctx: &egui::Context, exit: &mut ExitDialog) {
        let actions = self.0.swap(0, Ordering::Relaxed);
        if actions & (SHOW | EXIT) != 0 {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(ViewportCommand::Focus);
            if actions & EXIT != 0 {
                exit.request();
            }
        } else if actions & MINIMIZE != 0 && !exit.pending() {
            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }
    }
}

struct Watcher {
    stop: SyncSender<()>,
    worker: thread::JoinHandle<()>,
}

pub struct Shell {
    tray: Option<tray_icon::TrayIcon>,
    owner: Option<instance::Owner>,
    restore: Option<Geometry>,
    normal: Option<Geometry>,
    watcher: Option<Watcher>,
    actions: Actions,
}

impl Shell {
    pub fn launch(smoke: bool) -> Result<Option<Self>, String> {
        let owner = if smoke {
            None
        } else {
            let result = instance::launch().map_err(|_| "Desktop instance check failed")?;
            let Some(owner) = result else {
                return Ok(None);
            };
            Some(owner)
        };
        let restore = owner.as_ref().and_then(|o| Geometry::load(&o.directory));
        Ok(Some(Self {
            tray: None,
            owner,
            restore,
            normal: None,
            watcher: None,
            actions: Actions::default(),
        }))
    }

    pub fn connect(&mut self, ctx: &egui::Context) -> std::io::Result<()> {
        if let Some(owner) = &self.owner {
            let path = owner.directory.clone();
            let wake = ctx.clone();
            let actions = self.actions.clone();
            let (stop, rx) = sync_channel(1);
            let worker = thread::Builder::new()
                .name("desktop-restore".to_owned())
                .spawn(move || {
                    use std::sync::mpsc::RecvTimeoutError;
                    let period = Duration::from_millis(250);
                    while let Err(RecvTimeoutError::Timeout) = rx.recv_timeout(period) {
                        if instance::take_restore(&path).unwrap_or(false) {
                            actions.post(&wake, SHOW);
                        }
                    }
                })?;
            self.watcher = Some(Watcher { stop, worker });
            self.tray = tray::install(ctx, &self.actions);
        }
        Ok(())
    }

    pub fn state_directory(&self) -> Option<&std::path::Path> {
        self.owner.as_ref().map(|owner| owner.directory.as_path())
    }

    pub fn tray_unavailable(&self) -> bool {
        self.owner.is_some() && self.tray.is_none()
    }

    pub fn update(&mut self, ctx: &egui::Context, exit: &mut ExitDialog) {
        if let Some(view) = self.restore.take() {
            view.restore(ctx);
        } else if let Some(view) = ctx.input(|i| Geometry::observe(i.viewport())) {
            self.normal = Some(view);
        }
        self.actions.apply(ctx, exit);
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        if let Some(watcher) = self.watcher.take() {
            let _ = watcher.stop.try_send(());
            let _ = watcher.worker.join();
        }
        if let (Some(owner), Some(view)) = (&self.owner, self.normal)
            && view.save(&owner.directory).is_err()
        {
            eprintln!("Desktop window settings could not be saved");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn show_beats_minimize_and_exit_only_requests_confirmation() {
        let ctx = egui::Context::default();
        let mut exit = ExitDialog::default();
        let actions = Actions::default();
        let mut frame = |flags: &[u8]| {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                for flag in flags {
                    actions.post(ctx, *flag);
                }
                actions.apply(ctx, &mut exit);
            });
            let mut minimized = Vec::new();
            for command in &output.viewport_output[&egui::ViewportId::ROOT].commands {
                match command {
                    ViewportCommand::Minimized(value) => minimized.push(*value),
                    ViewportCommand::Close | ViewportCommand::Visible(false) => {
                        panic!("unexpected close or hide")
                    }
                    _ => {}
                }
            }
            (minimized, exit.pending())
        };
        assert_eq!(frame(&[MINIMIZE]), (vec![true], false));
        assert_eq!(frame(&[SHOW, MINIMIZE, SHOW]), (vec![false], false));
        assert_eq!(frame(&[]), (vec![], false));
        assert_eq!(frame(&[MINIMIZE, EXIT, EXIT]), (vec![false], true));
        assert_eq!(frame(&[MINIMIZE]), (vec![], true));
    }
}
