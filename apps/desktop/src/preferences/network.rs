//! Volatile IPv4 review and a separate explicit discovery action.
mod launch;

use eframe::egui;
use lanlink_core::discovery_policy::{DISCOVERY_PORT, InterfaceSelection, Subnet};
use lanlink_network::desktop_review::valid_alias;
use lanlink_network::{AdapterAddress, authorization::is_candidate, snapshot};
use launch::{Manager, Request};
use std::io;
use std::thread::{self, JoinHandle};

struct Catalog {
    rows: Vec<AdapterAddress>,
    eligible: Vec<bool>,
}

impl Catalog {
    fn new(rows: Vec<AdapterAddress>) -> Self {
        let eligible = rows
            .iter()
            .map(|row| is_candidate(&rows, row.interface.selection))
            .collect();
        Self { rows, eligible }
    }

    fn allows(&self, selection: InterfaceSelection) -> bool {
        self.rows
            .iter()
            .zip(&self.eligible)
            .any(|(row, ok)| *ok && row.interface.selection == selection)
    }
}

#[derive(Default)]
struct Review {
    catalog: Option<Catalog>,
    selected: Option<InterfaceSelection>,
    notice: &'static str,
    verified: bool,
}

impl Review {
    fn replace(&mut self, result: io::Result<Catalog>) {
        let Ok(next) = result else {
            *self = Self::default();
            self.notice = "Cannot read interfaces. List them again.";
            return;
        };
        self.notice = "";
        self.verified = false;
        if let Some(selected) = self.selected {
            let unchanged = self
                .catalog
                .as_ref()
                .is_some_and(|old| old.rows == next.rows);
            if unchanged && next.allows(selected) {
                self.verified = true;
                self.notice = "Snapshot unchanged at last check. No permission granted.";
            } else {
                self.selected = None;
                self.notice = "Network changed. Select again.";
            }
        }
        self.catalog = Some(next);
    }

    fn choices(&mut self, ui: &mut egui::Ui) {
        let Some(catalog) = &self.catalog else {
            return;
        };
        if !catalog.eligible.contains(&true) {
            ui.label("No eligible IPv4 interface.");
        }
        for (row, eligible) in catalog.rows.iter().zip(&catalog.eligible) {
            let choice = row.interface.selection;
            let label = format!(
                "Index {}   {}/{}",
                choice.index, choice.address, choice.prefix
            );
            let radio = egui::RadioButton::new(self.selected == Some(choice), label);
            if ui.add_enabled(*eligible, radio).clicked() {
                self.selected = Some(choice);
                self.verified = false;
                self.notice = "";
            }
        }
    }
}

#[derive(Default)]
struct Consent {
    name: String,
    host: String,
    accepted: bool,
}

impl Consent {
    fn valid(&self) -> bool {
        valid_alias(&self.name) && valid_alias(&self.host)
    }

    fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        ui.separator();
        ui.label("Discovery only. No text messaging.");
        ui.label("Public aliases appear in plaintext and on the process command line.");
        ui.small("1-64 ASCII letters, digits, dot, underscore or hyphen. No secrets.");
        let name = ui.add(
            egui::TextEdit::singleline(&mut self.name)
                .hint_text("Public name")
                .char_limit(65),
        );
        let host = ui.add(
            egui::TextEdit::singleline(&mut self.host)
                .hint_text("Public host alias")
                .char_limit(65),
        );
        if name.changed() || host.changed() {
            self.accepted = false;
        }
        ui.label("Runs after Desktop exits. Stop here before exit or use lanlink stop.");
        ui.add_enabled(
            self.valid(),
            egui::Checkbox::new(
                &mut self.accepted,
                "I am authorized on this subnet and accept unauthenticated plaintext.",
            ),
        );
        ui.add_enabled(
            self.valid() && self.accepted,
            egui::Button::new("Start discovery Daemon"),
        )
        .clicked()
    }
}

struct Pending {
    handle: JoinHandle<io::Result<Catalog>>,
    discard: bool,
}

#[derive(Default)]
pub(super) struct Network {
    review: Review,
    consent: Consent,
    manager: Manager,
    pending: Option<Pending>,
    pub(super) daemon: String,
}

impl Network {
    pub(super) fn progress(&mut self, ui: &mut egui::Ui) {
        self.manager.poll();
        if !self.manager.notice.is_empty() {
            ui.label(self.manager.notice);
        }
    }

    pub(super) fn clear(&mut self) {
        self.consent = Consent::default();
        self.review = Review::default();
        if let Some(job) = &mut self.pending {
            job.discard = true;
        }
        self.poll();
    }

    fn start(
        &mut self,
        recheck: bool,
        read: impl FnOnce() -> io::Result<Vec<AdapterAddress>> + Send + 'static,
    ) {
        if self.pending.is_some() || (recheck && self.review.selected.is_none()) {
            return;
        }
        self.consent = Consent::default();
        self.review.verified = false;
        if !recheck {
            self.review = Review::default();
        }
        let task = thread::Builder::new()
            .name("desktop-ipv4".to_owned())
            .spawn(move || read().map(Catalog::new));
        match task {
            Ok(handle) => {
                self.pending = Some(Pending {
                    handle,
                    discard: false,
                });
            }
            Err(error) => self.review.replace(Err(error)),
        }
    }

    fn poll(&mut self) {
        if self
            .pending
            .as_ref()
            .is_none_or(|p| !p.handle.is_finished())
        {
            return;
        }
        if let Some(job) = self.pending.take() {
            let result = job.handle.join();
            if !job.discard {
                let read = result.unwrap_or_else(|_| Err(io::Error::other("worker stopped")));
                self.review.replace(read);
            }
        }
    }

    fn take_request(&mut self) -> Option<Request> {
        if self.pending.is_some()
            || self.manager.busy()
            || !self.review.verified
            || !self.consent.valid()
            || !self.consent.accepted
        {
            return None;
        }
        let choice = self.review.selected?;
        let catalog = self.review.catalog.take()?;
        self.review = Review::default();
        let consent = std::mem::take(&mut self.consent);
        if !catalog.allows(choice) {
            return None;
        }
        Some(Request {
            choice,
            rows: catalog.rows,
            name: consent.name,
            host: consent.host,
        })
    }

    pub(super) fn draw(&mut self, ui: &mut egui::Ui) {
        self.poll();
        ui.label(format!("Daemon (last check): {}", self.daemon));
        self.progress(ui);
        if self.manager.busy() {
            if self.manager.can_stop && ui.button("Stop this discovery Daemon").clicked() {
                self.manager.stop();
            }
            return;
        }
        ui.small("Saving settings never stores this selection or enables discovery.");
        if self.pending.is_some() {
            ui.label("Reading local IPv4 interfaces...");
            return;
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("List interfaces").clicked() {
                self.start(false, snapshot);
            }
            if self.review.selected.is_some() && ui.button("Recheck selection").clicked() {
                self.start(true, snapshot);
            }
        });
        if self.pending.is_some() {
            return;
        }
        if !self.review.notice.is_empty() {
            ui.label(self.review.notice);
        }
        if let Some(choice) = self.review.selected
            && let Ok(subnet) = Subnet::new(choice.address, choice.prefix)
        {
            ui.label(format!(
                "Selected index {}   {}/{}",
                choice.index, choice.address, choice.prefix
            ));
            ui.label(format!(
                "Subnet {}/{}   Broadcast {}:{}",
                subnet.network(),
                choice.prefix,
                subnet.broadcast(),
                DISCOVERY_PORT
            ));
        }
        if self.review.verified {
            if self.consent.draw(ui)
                && let Some(request) = self.take_request()
            {
                self.manager.start(request);
            }
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt("local_interfaces")
            .max_height(145.0)
            .show(ui, |ui| self.review.choices(ui));
    }
}

#[cfg(test)]
mod tests;
