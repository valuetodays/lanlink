//! Device observations, explicit text reception and local drafts.
#![forbid(unsafe_code)]
use eframe::egui;
use lanlink_core::ipc::ErrorCode;
use live_devices::LiveDevices;
use status::{Status, StatusPanel};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

mod about;
mod device_list;
mod devices;
mod dialogs;
mod draft;
mod inbox;
mod live_devices;
mod preferences;
mod shell;
mod status;
mod text_status;
mod toast;
mod watch;

struct Desktop {
    // Finish an explicit save before releasing the shell instance lock.
    preferences: preferences::Session,
    shell: shell::Shell,
    panel: StatusPanel,
    devices: LiveDevices,
    status_dialog: dialogs::StatusDialog,
    exit_dialog: dialogs::ExitDialog,
    smoke: Option<Arc<AtomicBool>>,
    frames: u32,
}

fn draw_workspace(
    ui: &mut egui::Ui,
    preferences: &mut preferences::Session,
    devices: &mut LiveDevices,
) {
    preferences.draw(ui, devices.message_alerts());
    if !preferences.editing() {
        devices.draw(ui);
    }
    // Consume after any visible chat has marked its rows read. The settings
    // dialog hides chats but must not defer attention or its reset.
    devices.update_alerts(ui.ctx());
}

impl Desktop {
    fn draw(&mut self, ctx: &egui::Context) {
        self.exit_dialog.intercept_close(ctx);
        self.shell.update(ctx, &mut self.exit_dialog);
        if self.exit_dialog.pending() {
            self.status_dialog.dismiss();
            egui::Popup::close_all(ctx);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            let blocked = self.exit_dialog.pending() || self.preferences.editing();
            if blocked || self.status_dialog.is_open() {
                ui.disable();
            }
            ui.heading("LanLink");
            if self.shell.tray_unavailable() {
                ui.small("Tray unavailable. Use the taskbar or launch LanLink again to restore.");
            }
            ui.separator();
            ui.label(self.panel.reading.status.label());
            if self.panel.reading.log_failed {
                ui.label("File logging unavailable");
            }
            if ui
                .add_enabled(!self.panel.busy(), egui::Button::new("Refresh status"))
                .clicked()
            {
                self.panel.refresh();
            }
            if ui.button("Status details").clicked() {
                self.status_dialog.open();
                // The modal is drawn after the workspace. Suspend the chat
                // on this release frame too, before it can mark rows read.
                ui.disable();
            }
            ui.separator();
            draw_workspace(ui, &mut self.preferences, &mut self.devices);
        });
        if self.exit_dialog.pending() {
            self.exit_dialog.draw(ctx);
        } else if self.preferences.editing() {
            self.preferences
                .dialog(ctx, self.devices.discovery_status());
        } else {
            if !self.status_dialog.is_open() && !egui::Popup::is_any_open(ctx) {
                self.devices.draw_toast(ctx);
            }
            self.status_dialog.draw(ctx, self.panel.reading);
        }
    }
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.panel.poll();
        if self.devices.poll() {
            self.panel.invalidate();
        }
        self.draw(ctx);
        // Poll the bounded mailbox while the window is idle; no IPC here.
        ctx.request_repaint_after(Duration::from_millis(100));
        if self.panel.busy() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        if let Some(done) = &self.smoke {
            self.frames = self.frames.saturating_add(1);
            if self.frames >= 3
                && !self.panel.busy()
                && !self.panel.reading.log_failed
                && self.panel.reading.status == Status::Running
                && self.devices.ready_disabled()
            {
                done.store(true, Ordering::Relaxed);
                self.exit_dialog.approve_smoke_exit(ctx);
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
    }
}

fn native(smoke: bool) -> Result<(), String> {
    let Some(mut shell) = shell::Shell::launch(smoke)? else {
        return Ok(());
    };
    let preferences = preferences::Session::open(shell.state_directory());
    let done = smoke.then(|| Arc::new(AtomicBool::new(false)));
    let app_done = done.clone();
    eframe::run_native(
        "LanLink",
        eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([680.0, 540.0]),
            ..Default::default()
        },
        Box::new(move |cc| {
            shell.connect(&cc.egui_ctx)?;
            let mut panel = StatusPanel::with_output(preferences.output());
            panel.refresh();
            let mut devices = LiveDevices::start(preferences.output());
            preferences.apply(&cc.egui_ctx, devices.message_alerts());
            Ok(Box::new(Desktop {
                preferences,
                shell,
                panel,
                devices,
                status_dialog: dialogs::StatusDialog::default(),
                exit_dialog: dialogs::ExitDialog::default(),
                smoke: app_done,
                frames: 0,
            }))
        }),
    )
    .map_err(|_| "Desktop window failed".to_owned())?;
    if let Some(done) = done {
        if !done.load(Ordering::Relaxed) {
            return Err("Native desktop smoke incomplete".to_owned());
        }
        println!("[PASS] desktop native window and real status, subscription and devices queries");
    }
    Ok(())
}

// CI entry: same status worker as the GUI; no synthetic result.
fn probe() -> std::process::ExitCode {
    let mut panel = StatusPanel::default();
    panel.refresh();
    let deadline = Instant::now() + Duration::from_secs(15);
    while panel.busy() {
        panel.poll();
        if Instant::now() >= deadline {
            eprintln!("Status probe deadline exceeded");
            return std::process::ExitCode::FAILURE;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    if panel.reading.log_failed {
        eprintln!("File logging unavailable");
        return std::process::ExitCode::FAILURE;
    }
    match panel.reading.status {
        Status::Running => {
            println!("RUNNING");
            std::process::ExitCode::SUCCESS
        }
        Status::Failed(ErrorCode::NotRunning) => {
            println!("NOT_RUNNING");
            std::process::ExitCode::from(3)
        }
        _ => {
            eprintln!("{}", panel.reading.status.label());
            std::process::ExitCode::FAILURE
        }
    }
}

fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [] => native(false),
        [arg] if arg == "--build-info" => {
            println!("{}", about::report());
            Ok(())
        }
        [arg] if arg == "--window-smoke" => native(true),
        [arg] if arg == "--watch-probe" => watch::probe(),
        [arg] if arg == "--live-probe" => live_devices::probe(),
        [arg] if arg == "--status-probe" => return probe(),
        [arg] if arg == "--devices-probe" => return devices::probe(),
        _ => Err("Unsupported desktop arguments".to_owned()),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}
