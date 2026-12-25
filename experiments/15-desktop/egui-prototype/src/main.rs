//! EXP-15 01B: standalone synthetic desktop prototype, no IPC or network.
use eframe::egui;
use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Vec2};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};
use std::time::Duration;

type AppResult<T> = Result<T, String>;

struct Device {
    id: &'static str,
    name: &'static str,
    state: &'static str,
}

const DEVICES: [Device; 3] = [
    Device {
        id: "windows-demo",
        name: "Windows Demo",
        state: "online",
    },
    Device {
        id: "ubuntu-demo",
        name: "Ubuntu Demo",
        state: "stale",
    },
    Device {
        id: "offline-demo",
        name: "Offline Demo",
        state: "offline",
    },
];

#[derive(Default)]
struct Controls {
    filter: Option<Rect>,
    ubuntu: Option<Rect>,
    composer: Option<Rect>,
    open_confirm: Option<Rect>,
    cancel: Option<Rect>,
    accept: Option<Rect>,
    theme: Option<Rect>,
    close: Option<Rect>,
    rendered_devices: usize,
    online: usize,
    stale: usize,
    offline: usize,
}

#[derive(Default)]
struct Prototype {
    filter: String,
    selected: Option<&'static str>,
    composer: String,
    dialog: bool,
    confirmed: bool,
    dark: bool,
    closed: bool,
}

impl Prototype {
    fn draw(&mut self, ctx: &Context) -> Controls {
        let mut controls = Controls::default();
        if ctx.style().visuals.dark_mode != self.dark {
            let visuals = if self.dark {
                egui::Visuals::dark()
            } else {
                egui::Visuals::light()
            };
            ctx.set_visuals(visuals);
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("LanLink");
            ui.label("Desktop experiment · synthetic devices · no network");
            ui.separator();
            ui.add_enabled_ui(!self.dialog, |ui| {
                ui.horizontal(|ui| {
                    ui.label("Devices");
                    if self.dark {
                        ui.label("Dark");
                    } else {
                        ui.label("Light");
                    }
                    let response = ui.button("Switch theme");
                    controls.theme = Some(response.rect);
                    if response.clicked() {
                        self.dark = !self.dark;
                    }
                });
                controls.filter = Some(
                    ui.add(
                        egui::TextEdit::singleline(&mut self.filter).hint_text("Search devices"),
                    )
                    .rect,
                );

                let filter = self.filter.to_lowercase();
                for device in &DEVICES {
                    if !device.name.to_lowercase().contains(&filter) {
                        continue;
                    }
                    controls.rendered_devices += 1;
                    match device.state {
                        "online" => controls.online += 1,
                        "stale" => controls.stale += 1,
                        "offline" => controls.offline += 1,
                        _ => {}
                    }
                    let response = ui.selectable_label(
                        self.selected == Some(device.id),
                        format!("{}   ({})", device.name, device.state),
                    );
                    if device.id == "ubuntu-demo" {
                        controls.ubuntu = Some(response.rect);
                    }
                    if response.clicked() {
                        self.selected = Some(device.id);
                        self.confirmed = false;
                    }
                }

                ui.separator();
                if let Some(id) = self.selected {
                    ui.label(format!("Selected: {id}"));
                } else {
                    ui.label("No device selected");
                }
                controls.composer = Some(
                    ui.add(
                        egui::TextEdit::multiline(&mut self.composer)
                            .desired_rows(3)
                            .hint_text("Compose a demo message"),
                    )
                    .rect,
                );
                let response = ui.add_enabled(
                    self.selected.is_some() && !self.composer.trim().is_empty(),
                    egui::Button::new("Preview message"),
                );
                controls.open_confirm = Some(response.rect);
                if response.clicked() {
                    self.dialog = true;
                }
                if self.confirmed {
                    ui.label("Preview confirmed locally; not sent.");
                }
                let response = ui.button("Close preview");
                controls.close = Some(response.rect);
                if response.clicked() {
                    self.closed = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            if self.dialog {
                ui.separator();
                ui.group(|ui| {
                    ui.heading("Confirm preview");
                    ui.label("No message will be sent. This is a local experiment.");
                    ui.horizontal(|ui| {
                        let response = ui.button("Cancel");
                        controls.cancel = Some(response.rect);
                        if response.clicked() {
                            self.confirmed = false;
                            self.dialog = false;
                        }
                        let response = ui.button("Confirm");
                        controls.accept = Some(response.rect);
                        if response.clicked() {
                            self.confirmed = true;
                            self.dialog = false;
                        }
                    });
                });
            }
        });
        controls
    }

    fn dialog_state(&self) -> String {
        if self.dialog {
            "dialog:open".to_owned()
        } else {
            format!("dialog:closed;confirmed:{}", self.confirmed)
        }
    }
}

struct Headless {
    ctx: Context,
    app: Prototype,
    controls: Controls,
    clock: f64,
    close_requested: bool,
}

impl Headless {
    fn new() -> Self {
        let ctx = Context::default();
        ctx.set_visuals(egui::Visuals::light());
        Self {
            ctx,
            app: Prototype::default(),
            controls: Controls::default(),
            clock: 0.0,
            close_requested: false,
        }
    }

    fn frame(&mut self, events: Vec<Event>) {
        self.clock += 0.1;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(680.0, 540.0))),
            time: Some(self.clock),
            focused: true,
            events,
            ..Default::default()
        };
        let output = self.ctx.run(input, |ctx| {
            self.controls = self.app.draw(ctx);
        });
        self.close_requested |= output.viewport_output.values().any(|viewport| {
            viewport
                .commands
                .iter()
                .any(|command| matches!(command, egui::ViewportCommand::Close))
        });
    }

    fn click(&mut self, rect: Option<Rect>) -> AppResult<()> {
        let pos = rect.ok_or("control not rendered")?.center();
        self.frame(vec![Event::PointerMoved(pos)]);
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: true,
            modifiers: Modifiers::NONE,
        }]);
        self.frame(vec![Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }]);
        self.frame(Vec::new());
        Ok(())
    }

    fn text(&mut self, text: &str) {
        self.frame(vec![Event::Text(text.to_owned())]);
        self.frame(Vec::new());
    }

    fn step(&self, action: &str, observed: String) -> Value {
        json!({"action": action, "observed": observed})
    }
}

fn fixture_text<'a>(fixture: &'a Value, key: &str) -> AppResult<&'a str> {
    fixture
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("missing fixture field {key}"))
}

fn self_test() -> AppResult<Value> {
    let fixture: Value = serde_json::from_str(include_str!("../../scenario.json"))
        .map_err(|_| "invalid experiment fixture".to_owned())?;
    let mut h = Headless::new();
    let mut steps = Vec::new();
    h.frame(Vec::new());
    h.frame(Vec::new());
    steps.push(h.step(
        "render_initial",
        format!(
            "devices:{};online:{};stale:{};offline:{}",
            h.controls.rendered_devices, h.controls.online, h.controls.stale, h.controls.offline
        ),
    ));
    h.click(h.controls.filter)?;
    h.text(fixture_text(&fixture, "filter_query")?);
    steps.push(h.step(
        "filter_ubuntu",
        format!(
            "devices:{};selected:{}",
            h.controls.rendered_devices,
            h.app.selected.unwrap_or("none")
        ),
    ));
    h.click(h.controls.ubuntu)?;
    steps.push(h.step(
        "select_ubuntu",
        format!("selected:{}", h.app.selected.unwrap_or("none")),
    ));
    h.click(h.controls.composer)?;
    h.text(fixture_text(&fixture, "composer_text")?);
    steps.push(h.step("edit_composer", h.app.composer.clone()));
    h.click(h.controls.open_confirm)?;
    steps.push(h.step("open_confirm", h.app.dialog_state()));
    h.click(h.controls.cancel)?;
    steps.push(h.step("cancel_confirm", h.app.dialog_state()));
    h.click(h.controls.open_confirm)?;
    steps.push(h.step("open_confirm", h.app.dialog_state()));
    h.click(h.controls.accept)?;
    steps.push(h.step("accept_confirm", h.app.dialog_state()));
    h.click(h.controls.theme)?;
    steps.push(h.step(
        "toggle_theme",
        if h.ctx.style().visuals.dark_mode {
            "theme:dark".to_owned()
        } else {
            "theme:light".to_owned()
        },
    ));
    h.click(h.controls.close)?;
    if !h.app.closed || !h.close_requested {
        return Err("close control did not request viewport termination".to_owned());
    }
    steps.push(h.step("close_window", "closed".to_owned()));

    // Compare actual observations to the independent fixture. Never derive
    // observations from expected values.
    let expected = fixture
        .get("steps")
        .and_then(Value::as_array)
        .ok_or("missing expected steps")?;
    if steps.len() != expected.len()
        || steps.iter().zip(expected).any(|(actual, target)| {
            actual["action"] != target["action"] || actual["observed"] != target["expected"]
        })
    {
        return Err(format!("unexpected GUI observations: {steps:?}"));
    }
    Ok(json!({"schema": 1, "scenario": "desktop-prototype-v1",
        "candidate": "egui", "mode": "headless", "steps": steps}))
}

struct NativeApp {
    prototype: Prototype,
    smoke_frames: Option<Arc<AtomicU32>>,
}

impl eframe::App for NativeApp {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.prototype.draw(ctx);
        if let Some(frames) = &self.smoke_frames {
            if frames.fetch_add(1, Ordering::Relaxed) >= 2 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            } else {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
        }
    }
}

fn native(smoke: bool) -> AppResult<()> {
    let frames = smoke.then(|| Arc::new(AtomicU32::new(0)));
    let app_frames = frames.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([680.0, 540.0]),
        ..Default::default()
    };
    eframe::run_native(
        "LanLink desktop experiment",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::light());
            Ok(Box::new(NativeApp {
                prototype: Prototype::default(),
                smoke_frames: app_frames,
            }))
        }),
    )
    .map_err(|error| format!("native window failed: {error}"))?;
    if let Some(frames) = frames {
        if frames.load(Ordering::Relaxed) < 3 {
            return Err("native smoke lost its window before three frames".to_owned());
        }
        println!("[PASS] native window event loop, three frames and normal close");
    }
    Ok(())
}

fn run() -> AppResult<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [] => native(false),
        [arg] if arg == "--window-smoke" => native(true),
        [command, flag, mode] if command == "--prototype-self-test" && flag == "--mode" && mode == "headless" => {
            println!("{}", self_test()?);
            Ok(())
        }
        _ => Err("unsupported arguments; use no arguments, --window-smoke, or --prototype-self-test --mode headless".to_owned()),
    }
}

fn main() -> std::process::ExitCode {
    match run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actual_headless_widget_trace() {
        let report = self_test().expect("real egui widget trace");
        assert_eq!(report["steps"].as_array().expect("steps").len(), 10);
    }

    #[test]
    fn preview_requires_selected_device_and_nonempty_text() {
        let mut h = Headless::new();
        h.frame(Vec::new());
        h.click(h.controls.open_confirm)
            .expect("disabled control is rendered");
        assert!(!h.app.dialog);
    }
}
