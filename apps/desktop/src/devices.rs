//! Read-only, complete device observations via the native typed IPC client.
use crate::device_list::{DeviceList, Filter, Sort};
use crate::status::Status;
use eframe::egui;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::logging::{Event, Level, LogConfig, Logger, Role};
use lanlink_core::peer_snapshot::{PeerSnapshot, SnapshotRow};
use lanlink_core::peer_table::PeerState;
use lanlink_ipc::users::{self, QueryResult};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug, Eq, PartialEq)]
pub enum DeviceView {
    Idle,
    Checking,
    Disabled,
    Snapshot(PeerSnapshot),
    Failed(ErrorCode),
}

impl DeviceView {
    fn from_query(result: Result<QueryResult, ErrorCode>) -> Self {
        match result {
            Ok(QueryResult::Disabled) => Self::Disabled,
            Ok(QueryResult::Snapshot(snapshot)) => Self::Snapshot(snapshot),
            Err(error) => Self::Failed(error),
        }
    }

    fn summary(&self) -> String {
        match self {
            Self::Idle => "Devices not checked".to_owned(),
            Self::Checking => "Checking devices...".to_owned(),
            Self::Disabled => "Discovery disabled".to_owned(),
            Self::Snapshot(snapshot) if snapshot.total() == 0 => {
                "Discovery enabled; no devices observed".to_owned()
            }
            Self::Snapshot(snapshot) => {
                format!("{} device observations (last check)", snapshot.total())
            }
            Self::Failed(error) => {
                format!("Device query failed: {}", Status::Failed(*error).label())
            }
        }
    }
}

fn row_text(row: &SnapshotRow) -> String {
    let state = match row.peer.state {
        PeerState::Online => "Online",
        PeerState::Stale => "Stale",
        PeerState::Offline => "Offline",
    };
    format!(
        "{} | {} | {} | scope {} | {}",
        state,
        row.display_name(),
        row.key.endpoint,
        row.key.interface_scope,
        row.display_host()
    )
}

pub struct Reading {
    pub view: DeviceView,
    pub log_failed: bool,
}

fn read_devices() -> Reading {
    let start = Instant::now();
    let id = format!("desktop-{}-users", std::process::id());
    let view = DeviceView::from_query(users::query(&id));
    let failed = matches!(&view, DeviceView::Failed(_));
    let log_failed = LogConfig::from_env()
        .and_then(|config| Logger::new(config, Role::Desktop))
        .and_then(|logger| {
            logger.record(Event {
                level: if failed { Level::Warn } else { Level::Info },
                component: "ipc",
                name: "devices_checked",
                request_id: None,
                result: Some(if failed { 1 } else { 0 }),
                elapsed: Some(start.elapsed()),
            })
        })
        .is_err();
    Reading { view, log_failed }
}

pub struct DevicesPanel {
    pub reading: Reading,
    pending: Option<Receiver<Reading>>,
    discard_pending: bool,
    list: DeviceList,
}

impl Default for DevicesPanel {
    fn default() -> Self {
        Self {
            reading: Reading {
                view: DeviceView::Idle,
                log_failed: false,
            },
            pending: None,
            discard_pending: false,
            list: DeviceList::default(),
        }
    }
}

impl DevicesPanel {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn refresh(&mut self) -> bool {
        self.refresh_with(read_devices)
    }

    fn refresh_with(&mut self, query: impl FnOnce() -> Reading + Send + 'static) -> bool {
        if self.busy() {
            return false;
        }
        // Drop the old snapshot before the new query; never present stale
        // observations as current during checking, disconnect or failure.
        self.reading.view = DeviceView::Checking;
        self.list.clear_rows();
        self.discard_pending = false;
        let (tx, rx) = sync_channel(1);
        match thread::Builder::new()
            .name("desktop-users".to_owned())
            .spawn(move || {
                let _ = tx.send(query());
            }) {
            Ok(_) => {
                self.pending = Some(rx);
                true
            }
            Err(_) => {
                self.reading.view = DeviceView::Failed(ErrorCode::Internal);
                false
            }
        }
    }

    pub fn invalidate(&mut self) {
        self.reading.view = DeviceView::Idle;
        self.list.clear_rows();
        self.discard_pending = self.pending.is_some();
    }

    pub fn poll(&mut self) {
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(reading) => {
                if !self.discard_pending {
                    self.reading = reading;
                    self.rebuild_list();
                }
                self.pending = None;
                self.discard_pending = false;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                if !self.discard_pending {
                    self.reading.view = DeviceView::Failed(ErrorCode::Internal);
                    self.list.clear_rows();
                }
                self.pending = None;
                self.discard_pending = false;
            }
        }
    }

    fn rebuild_list(&mut self) {
        match &self.reading.view {
            DeviceView::Snapshot(snapshot) => self.list.rebuild(snapshot.rows()),
            _ => self.list.clear_rows(),
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        ui.label(self.reading.view.summary());
        if self.reading.log_failed {
            ui.label("Device query file logging unavailable");
        }
        if matches!(&self.reading.view, DeviceView::Snapshot(_)) {
            let previous_filter = self.list.filter;
            let previous_sort = self.list.sort;
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut self.list.query)
                            .hint_text("Search name, host, IP")
                            .char_limit(256),
                    )
                    .changed();
                if ui
                    .add_enabled(!self.list.query.is_empty(), egui::Button::new("Clear"))
                    .clicked()
                {
                    self.list.query.clear();
                    changed = true;
                }
                egui::ComboBox::from_id_salt("device_state_filter")
                    .selected_text(self.list.filter.label())
                    .show_ui(ui, |ui| {
                        for filter in Filter::ALL {
                            ui.selectable_value(&mut self.list.filter, filter, filter.label());
                        }
                    });
                ui.label("Sort by");
                egui::ComboBox::from_id_salt("device_sort")
                    .selected_text(self.list.sort.label())
                    .show_ui(ui, |ui| {
                        for sort in Sort::ALL {
                            ui.selectable_value(&mut self.list.sort, sort, sort.label());
                        }
                    });
            });
            if changed || self.list.filter != previous_filter || self.list.sort != previous_sort {
                self.rebuild_list();
            }
        }
        if let DeviceView::Snapshot(snapshot) = &self.reading.view {
            ui.label("Unauthenticated observations; not verified identities.");
            ui.label(format!(
                "Showing {} of {}",
                self.list.indices().len(),
                snapshot.total()
            ));
            if snapshot.total() > 0 && self.list.indices().is_empty() {
                ui.label("No devices match the current search and filter.");
            }
            ui.label("State | Name | Endpoint | Interface | Host");
            let row_height = ui.text_style_height(&egui::TextStyle::Body);
            let indices = self.list.indices();
            egui::ScrollArea::vertical().show_rows(ui, row_height, indices.len(), |ui, range| {
                for index in range {
                    let text = row_text(&snapshot.rows()[indices[index]]);
                    ui.add(egui::Label::new(text.clone()).truncate())
                        .on_hover_text(text);
                }
            });
        }
    }
}

// Same worker, fixed count/status only; never emit peer names or addresses.
pub fn probe() -> std::process::ExitCode {
    let mut panel = DevicesPanel::default();
    panel.refresh();
    let deadline = Instant::now() + Duration::from_secs(32);
    while panel.busy() {
        panel.poll();
        if Instant::now() >= deadline {
            eprintln!("Device probe deadline exceeded");
            return std::process::ExitCode::FAILURE;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if panel.reading.log_failed {
        eprintln!("File logging unavailable");
        return std::process::ExitCode::FAILURE;
    }
    match panel.reading.view {
        DeviceView::Disabled => {
            println!("DISABLED");
            std::process::ExitCode::SUCCESS
        }
        DeviceView::Snapshot(snapshot) => {
            println!("ENABLED count={}", snapshot.total());
            std::process::ExitCode::SUCCESS
        }
        DeviceView::Failed(ErrorCode::NotRunning) => {
            println!("NOT_RUNNING");
            std::process::ExitCode::from(3)
        }
        _ => {
            eprintln!("Device query failed");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::peer_snapshot::{SnapshotCollector, SnapshotPage};
    use lanlink_core::peer_table::{Peer, PeerKey};
    use std::net::{Ipv4Addr, SocketAddrV4};

    fn snapshot(states: &[PeerState]) -> PeerSnapshot {
        let rows = states
            .iter()
            .enumerate()
            .map(|(index, state)| SnapshotRow {
                key: PeerKey {
                    interface_scope: 1,
                    endpoint: SocketAddrV4::new(Ipv4Addr::new(192, 0, 2, index as u8 + 1), 2425),
                    sender_name: b"demo\xff".to_vec(),
                    sender_host: b"host".to_vec(),
                },
                peer: Peer {
                    state: *state,
                    last_packet: 1,
                    last_observed: Duration::ZERO,
                    options: 0,
                },
            })
            .collect();
        let page = SnapshotPage::new(1, states.len(), 0, rows).unwrap();
        let mut collector = SnapshotCollector::default();
        collector.push(page).unwrap();
        collector.finish().unwrap()
    }

    #[test]
    fn disabled_empty_and_failure_are_distinct() {
        let disabled = DeviceView::from_query(Ok(QueryResult::Disabled));
        let empty = DeviceView::from_query(Ok(QueryResult::Snapshot(snapshot(&[]))));
        let absent = DeviceView::from_query(Err(ErrorCode::NotRunning));
        assert_ne!(disabled.summary(), empty.summary());
        assert_ne!(empty.summary(), absent.summary());
        assert_ne!(disabled.summary(), absent.summary());
    }

    #[test]
    fn row_labels_include_states_scope_and_safe_escaped_name() {
        let snapshot = snapshot(&[PeerState::Online, PeerState::Stale, PeerState::Offline]);
        for (row, label) in snapshot.rows().iter().zip(["Online", "Stale", "Offline"]) {
            let text = row_text(row);
            assert!(text.starts_with(label));
            assert!(text.contains("scope 1"));
            assert!(text.contains("demo\\xff"));
            assert!(text.contains("host"));
        }
    }

    #[test]
    fn refresh_clears_previous_rows_and_prevents_duplicate_queries() {
        let mut panel = DevicesPanel::default();
        panel.reading.view = DeviceView::Snapshot(snapshot(&[PeerState::Online]));
        let (tx, rx) = sync_channel(1);
        assert!(panel.refresh_with(move || {
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
            Reading {
                view: DeviceView::Failed(ErrorCode::Timeout),
                log_failed: true,
            }
        }));
        assert_eq!(panel.reading.view, DeviceView::Checking);
        panel.poll();
        assert!(panel.busy());
        assert!(!panel.refresh_with(|| panic!("duplicate query")));
        tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while panel.busy() {
            panel.poll();
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(panel.reading.view, DeviceView::Failed(ErrorCode::Timeout));
        assert!(panel.reading.log_failed);
    }

    #[test]
    fn invalidation_discards_late_result_and_keeps_single_worker() {
        let mut panel = DevicesPanel::default();
        let (tx, rx) = sync_channel(1);
        panel.pending = Some(rx);
        panel.reading.view = DeviceView::Checking;
        panel.invalidate();
        assert!(panel.busy());
        assert!(!panel.refresh_with(|| panic!("duplicate query")));
        tx.send(Reading {
            view: DeviceView::Snapshot(snapshot(&[PeerState::Online])),
            log_failed: false,
        })
        .unwrap();
        panel.poll();
        assert!(!panel.busy());
        assert_eq!(panel.reading.view, DeviceView::Idle);
        assert!(!panel.discard_pending);
    }

    #[test]
    fn projection_tracks_accepted_snapshots_and_clears_on_invalidation() {
        let mut panel = DevicesPanel::default();
        panel.list.filter = Filter::Online;
        let (tx, rx) = sync_channel(1);
        panel.pending = Some(rx);
        tx.send(Reading {
            view: DeviceView::Snapshot(snapshot(&[PeerState::Offline, PeerState::Online])),
            log_failed: false,
        })
        .unwrap();
        panel.poll();
        assert_eq!(panel.list.indices(), &[1]);
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.draw(ui);
            });
        });
        assert!(!output.shapes.is_empty());
        panel.invalidate();
        assert!(panel.list.indices().is_empty());
        assert_eq!(panel.list.filter, Filter::Online);
        let (tx, rx) = sync_channel(1);
        panel.pending = Some(rx);
        tx.send(Reading {
            view: DeviceView::Snapshot(snapshot(&[PeerState::Online])),
            log_failed: false,
        })
        .unwrap();
        panel.poll();
        assert_eq!(panel.list.indices(), &[0]);
    }

    #[test]
    fn disconnected_worker_clears_pending() {
        let mut panel = DevicesPanel::default();
        let (tx, rx) = sync_channel(1);
        panel.pending = Some(rx);
        drop(tx);
        panel.poll();
        assert!(!panel.busy());
        assert_eq!(panel.reading.view, DeviceView::Failed(ErrorCode::Internal));
    }
}
