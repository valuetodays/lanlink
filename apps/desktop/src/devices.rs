//! Read-only, complete device observations via the native typed IPC client.
mod conversations;
mod search;

use crate::device_list::{DeviceList, Filter, Sort};
use crate::draft::Draft;
use crate::inbox::Inbox;
use crate::preferences::Output;
use crate::status::Status;
use crate::toast::{Toast, ToastKind};
use eframe::egui;
use lanlink_core::ipc::ErrorCode;
use lanlink_core::logging::{Event, Level};
use lanlink_core::peer_snapshot::{PeerSnapshot, SnapshotRow};
use lanlink_core::peer_table::{PeerKey, PeerState};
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

    pub(crate) fn summary(&self) -> String {
        match self {
            Self::Idle => "Devices not checked".to_owned(),
            Self::Checking => "Checking devices...".to_owned(),
            Self::Disabled => "Discovery disabled. Review discovery settings.".to_owned(),
            Self::Snapshot(snapshot) if snapshot.total() == 0 => {
                "Discovery enabled; no devices observed".to_owned()
            }
            Self::Snapshot(snapshot) => {
                format!("{} device observations (last check)", snapshot.total())
            }
            Self::Failed(ErrorCode::ResourceLimit) => {
                "Device query reached a resource limit. Use Refresh devices to retry.".to_owned()
            }
            Self::Failed(ErrorCode::AccessDenied) => {
                "Device query denied. Check local access to the daemon.".to_owned()
            }
            Self::Failed(error) => {
                format!("Device query failed: {}", Status::Failed(*error).label())
            }
        }
    }
}

fn state_label(state: PeerState) -> &'static str {
    match state {
        PeerState::Online => "Online",
        PeerState::Stale => "Stale",
        PeerState::Offline => "Offline",
    }
}

fn row_text(row: &SnapshotRow) -> String {
    let state = state_label(row.peer.state);
    format!(
        "{} | {} | {} | scope {} | {}",
        state,
        row.display_name(),
        row.key.endpoint,
        row.key.interface_scope,
        row.display_host()
    )
}

fn detail_fields(row: &SnapshotRow) -> [String; 8] {
    [
        format!("Name: {}", row.display_name()),
        format!("Host: {}", row.display_host()),
        format!("Endpoint: {}", row.key.endpoint),
        format!("Interface scope: {}", row.key.interface_scope),
        format!("State: {}", state_label(row.peer.state)),
        format!("Last packet number: {}", row.peer.last_packet),
        format!(
            "Last observation (session elapsed): {} ms",
            row.peer.last_observed.as_millis()
        ),
        format!("Discovery options (raw): 0x{:08x}", row.peer.options),
    ]
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RowAction {
    Details,
    Conversation,
    CopyIp,
    CopyEndpoint,
}

impl RowAction {
    fn copy_buttons(ui: &mut egui::Ui, action: &mut Option<Self>) {
        if ui.button("Copy IP address").clicked() {
            *action = Some(Self::CopyIp);
        }
        if ui.button("Copy endpoint").clicked() {
            *action = Some(Self::CopyEndpoint);
        }
    }

    fn toast(self) -> Option<ToastKind> {
        match self {
            Self::CopyIp => Some(ToastKind::IpCopyRequested),
            Self::CopyEndpoint => Some(ToastKind::EndpointCopyRequested),
            Self::Details | Self::Conversation => None,
        }
    }
}

fn apply_row_action(
    action: RowAction,
    row: &SnapshotRow,
    selected: &mut Option<PeerKey>,
    conversation: &mut Option<PeerKey>,
    ctx: &egui::Context,
) {
    match action {
        RowAction::Details => *selected = Some(row.key.clone()),
        RowAction::Conversation => {
            *conversation = Some(row.key.clone());
            *selected = None;
        }
        RowAction::CopyIp => ctx.copy_text(row.key.endpoint.ip().to_string()),
        RowAction::CopyEndpoint => ctx.copy_text(row.key.endpoint.to_string()),
    }
}

struct PendingClick {
    key: PeerKey,
    deadline: f64,
}

#[derive(Default)]
struct RowClicks {
    pending: Option<PendingClick>,
}

impl RowClicks {
    fn click(&mut self, key: &PeerKey, double: bool, now: f64, delay: f64) -> bool {
        if double
            && self
                .pending
                .as_ref()
                .is_some_and(|pending| pending.key == *key && now <= pending.deadline)
        {
            self.pending = None;
            return true;
        }
        self.pending = Some(PendingClick {
            key: key.clone(),
            deadline: now + delay,
        });
        false
    }

    fn due(&mut self, now: f64) -> Option<PeerKey> {
        if self
            .pending
            .as_ref()
            .is_some_and(|pending| now >= pending.deadline)
        {
            return self.pending.take().map(|pending| pending.key);
        }
        None
    }

    fn matches(&self, key: &PeerKey) -> bool {
        self.pending
            .as_ref()
            .is_some_and(|pending| pending.key == *key)
    }

    fn cancel(&mut self) {
        self.pending = None;
    }
}

struct MenuTarget {
    key: PeerKey,
    popup: egui::Id,
}

#[derive(Default)]
struct DeviceMenu {
    target: Option<MenuTarget>,
    invalidated: bool,
}

impl DeviceMenu {
    // The query/controller does not own an egui context. Invalidate the
    // action immediately and defer closing framework popup memory to draw.
    fn invalidate(&mut self) {
        self.invalidated = true;
    }

    fn dismiss(&mut self, ctx: &egui::Context) {
        if let Some(target) = self.target.take() {
            egui::Popup::close_id(ctx, target.popup);
        }
        self.invalidated = false;
    }

    fn begin_draw(&mut self, ctx: &egui::Context) {
        if self.invalidated {
            self.dismiss(ctx);
        }
    }

    fn matches(&self, key: &PeerKey, popup: egui::Id) -> bool {
        !self.invalidated
            && self
                .target
                .as_ref()
                .is_some_and(|target| target.key == *key && target.popup == popup)
    }

    fn open_for(&mut self, key: &PeerKey, popup: egui::Id, ctx: &egui::Context) {
        self.dismiss(ctx);
        self.target = Some(MenuTarget {
            key: key.clone(),
            popup,
        });
    }

    fn show(&mut self, response: &egui::Response, row: &SnapshotRow) -> Option<RowAction> {
        if self.invalidated {
            return None;
        }
        let popup = egui::Popup::default_response_id(response);
        if response.secondary_clicked() {
            self.open_for(&row.key, popup, &response.ctx);
        }
        if !self.matches(&row.key, popup) {
            return None;
        }

        let mut action = None;
        let _ = response.context_menu(|ui| {
            if ui.button("Open conversation").clicked() {
                action = Some(RowAction::Conversation);
            }
            if ui.button("Device details").clicked() {
                action = Some(RowAction::Details);
            }
            RowAction::copy_buttons(ui, &mut action);
            if action.is_some() {
                ui.close();
            }
        });
        if !egui::Popup::is_id_open(&response.ctx, popup) {
            self.target = None;
        }
        action
    }
}

pub struct Reading {
    pub view: DeviceView,
    pub log_failed: bool,
}

fn read_devices(output: &Output) -> Reading {
    let start = Instant::now();
    let id = format!("desktop-{}-users", std::process::id());
    let view = DeviceView::from_query(users::query(&id));
    let failed = matches!(&view, DeviceView::Failed(_));
    let log_failed = output
        .logger()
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
    output: Output,
    pub reading: Reading,
    pending: Option<Receiver<Reading>>,
    discard_pending: bool,
    list: DeviceList,
    navigation: search::Navigation,
    // One volatile observation key, never a sorted/filtered row index.
    selected: Option<PeerKey>,
    // A refresh can start and finish between the press and release frames.
    detail_epoch: u64,
    menu: DeviceMenu,
    clicks: RowClicks,
    conversation: Option<PeerKey>,
    chat_missing: bool,
    recent: Vec<PeerKey>,
    draft: Draft,
    pub inbox: Inbox,
    toast: Toast,
}

impl Default for DevicesPanel {
    fn default() -> Self {
        Self {
            output: Output::default(),
            reading: Reading {
                view: DeviceView::Idle,
                log_failed: false,
            },
            pending: None,
            discard_pending: false,
            list: DeviceList::default(),
            navigation: search::Navigation::default(),
            selected: None,
            detail_epoch: 0,
            menu: DeviceMenu::default(),
            clicks: RowClicks::default(),
            conversation: None,
            chat_missing: false,
            recent: Vec::new(),
            draft: Draft::default(),
            inbox: Inbox::default(),
            toast: Toast::default(),
        }
    }
}

impl DevicesPanel {
    pub fn with_output(output: Output) -> Self {
        Self {
            output,
            ..Self::default()
        }
    }

    pub fn notify(&mut self, kind: ToastKind) {
        self.toast.show(kind, Instant::now());
    }

    pub fn update_alerts(&mut self, ctx: &egui::Context) {
        let alert = self.inbox.take_alert();
        self.toast.message(ctx, alert, Instant::now());
    }

    pub fn draw_toast(&mut self, ctx: &egui::Context) {
        self.toast.draw(ctx, Instant::now());
    }

    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }

    pub fn refresh(&mut self) -> bool {
        let output = self.output.clone();
        self.refresh_with(move || read_devices(&output))
    }

    // A queued refresh can wait for the next slot. Hide the observation now,
    // keeping the exact bindings until a complete result resolves them.
    pub(super) fn begin_refresh(&mut self) {
        self.navigation.target = None;
        self.detail_epoch = self.detail_epoch.wrapping_add(1);
        self.menu.invalidate();
        self.clicks.cancel();
        self.reading.view = DeviceView::Checking;
        self.list.clear_rows();
    }

    fn refresh_with(&mut self, query: impl FnOnce() -> Reading + Send + 'static) -> bool {
        if self.busy() {
            return false;
        }
        self.begin_refresh();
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
                self.selected = None;
                self.draft.clear_all();
                self.close_conversation();
                false
            }
        }
    }

    pub fn invalidate(&mut self) {
        self.navigation.target = None;
        self.detail_epoch = self.detail_epoch.wrapping_add(1);
        self.inbox.reset();
        self.draft.clear_all();
        self.menu.invalidate();
        self.clicks.cancel();
        self.chat_missing = false;
        self.reading.view = DeviceView::Idle;
        self.list.clear_rows();
        self.selected = None;
        self.close_conversation();
        self.discard_pending = self.pending.is_some();
    }

    pub fn poll(&mut self) {
        let Some(rx) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(reading) => {
                if !self.discard_pending {
                    self.menu.invalidate();
                    self.clicks.cancel();
                    self.reading = reading;
                    self.rebuild_list();
                    if let DeviceView::Snapshot(snapshot) = &self.reading.view {
                        let rows = snapshot.rows();
                        self.recent
                            .retain(|key| rows.binary_search_by(|row| row.key.cmp(key)).is_ok());
                        self.draft.retain_saved(|key| {
                            rows.binary_search_by(|row| row.key.cmp(key)).is_ok()
                        });
                    } else if self.reading.view == DeviceView::Failed(ErrorCode::ResourceLimit) {
                        // Hide all observations until a fresh snapshot validates the keys.
                        self.draft.park();
                    } else {
                        self.draft.clear_all();
                    }
                    // Retain only an exact key in the newly accepted snapshot.
                    if self.selected_row().is_none() {
                        self.selected = None;
                    }
                    if self.conversation_row().is_none() {
                        if self.conversation.is_some() {
                            let view = &self.reading.view;
                            self.chat_missing = matches!(view, DeviceView::Snapshot(_));
                        }
                        self.close_conversation();
                    }
                }
                self.pending = None;
                self.discard_pending = false;
            }
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => {
                if !self.discard_pending {
                    self.menu.invalidate();
                    self.clicks.cancel();
                    self.reading.view = DeviceView::Failed(ErrorCode::Internal);
                    self.list.clear_rows();
                    self.selected = None;
                    self.draft.clear_all();
                    self.close_conversation();
                }
                self.pending = None;
                self.discard_pending = false;
            }
        }
    }

    fn rebuild_list(&mut self) {
        self.navigation.target = None;
        match &self.reading.view {
            DeviceView::Snapshot(snapshot) => self.list.rebuild(snapshot.rows()),
            _ => self.list.clear_rows(),
        }
    }

    fn selected_row(&self) -> Option<&SnapshotRow> {
        self.row_for(self.selected.as_ref()?)
    }

    fn conversation_row(&self) -> Option<&SnapshotRow> {
        self.row_for(self.conversation.as_ref()?)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn native_select(&mut self, key: &PeerKey) -> bool {
        if self.row_for(key).is_none() {
            return false;
        }
        self.conversation = Some(key.clone());
        true
    }

    fn row_for(&self, key: &PeerKey) -> Option<&SnapshotRow> {
        let DeviceView::Snapshot(snapshot) = &self.reading.view else {
            return None;
        };
        // Complete snapshots have strictly ordered, unique keys. Search the
        // authoritative rows, not the presentation projection.
        let index = snapshot
            .rows()
            .binary_search_by(|row| row.key.cmp(key))
            .ok()?;
        snapshot.rows().get(index)
    }

    fn draw_details(&mut self, ctx: &egui::Context) {
        if self.selected.is_none() {
            return;
        }
        let mut open = true;
        let mut action = None;
        let _ = egui::Window::new("Device details")
            .id(egui::Id::new("device_details"))
            .open(&mut open)
            .collapsible(false)
            .default_width(380.0)
            .show(ctx, |ui| {
                if let Some(row) = self.selected_row() {
                    ui.label("Unauthenticated observation; not a verified identity.");
                    // A held click must not transfer to a different observation.
                    let key = &row.key;
                    let id = (
                        self.detail_epoch,
                        key.interface_scope,
                        key.endpoint,
                        &key.sender_name,
                        &key.sender_host,
                    );
                    ui.push_id(id, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.button("Open conversation").clicked() {
                                action = Some(RowAction::Conversation);
                            }
                            RowAction::copy_buttons(ui, &mut action);
                        });
                    });
                    ui.separator();
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for field in detail_fields(row) {
                                ui.label(field);
                            }
                        });
                } else {
                    // During a normal refresh, do not render the old peer data.
                    ui.label("Refreshing device details...");
                }
            });
        if !open {
            self.selected = None;
        } else if let Some(action) = action {
            let Some(row) = self.selected_row().cloned() else {
                return;
            };
            self.clicks.cancel();
            self.menu.dismiss(ctx);
            apply_row_action(
                action,
                &row,
                &mut self.selected,
                &mut self.conversation,
                ctx,
            );
            if let Some(kind) = action.toast() {
                self.notify(kind);
            }
        }
    }

    fn close_conversation(&mut self) {
        self.recent.clear();
        self.conversation = None;
        self.draft.discard();
    }

    fn draw_conversation(&mut self, ctx: &egui::Context) {
        self.draft.bind(ctx, self.conversation.as_ref());
        if self.conversation.is_none() {
            return;
        }
        self.chat_missing = false;
        let mut open = true;
        let _ = egui::Window::new("Conversation")
            .id(egui::Id::new("device_conversation"))
            .open(&mut open)
            .collapsible(false)
            .default_width(640.0)
            .show(ctx, |ui| {
                self.draw_threads(ui);
            });
        if !open {
            self.close_conversation();
            self.draft.bind(ctx, None);
        }
    }

    fn controls_changed(&mut self, ctx: &egui::Context) {
        self.menu.dismiss(ctx);
        self.clicks.cancel();
        self.rebuild_list();
    }

    fn draw_results(&mut self, ui: &mut egui::Ui) {
        let DeviceView::Snapshot(snapshot) = &self.reading.view else {
            return;
        };
        let total = snapshot.total();
        if self.chat_missing {
            ui.label("Chat closed. The device left the list and its draft was cleared.");
            ui.small("If it returns, verify the device and open the chat again.");
        }
        ui.label("Unauthenticated observations; not verified identities.");
        ui.horizontal_wrapped(|ui| {
            if self.list.indices().len() < total && ui.button("Show all").clicked() {
                self.list.query.clear();
                self.list.filter = Filter::All;
                self.controls_changed(ui.ctx());
            }
            let shown = self.list.indices().len();
            ui.label(format!("Showing {shown} of {total}"));
            if shown < total {
                let (unread, drafts) = self.hidden_activity();
                if unread > 0 || drafts > 0 {
                    ui.label(format!("Hidden unread: {unread} · Hidden drafts: {drafts}"));
                }
            }
        });
        if total > 0 && self.list.indices().is_empty() {
            ui.label("No devices match the current search and filter.");
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) {
        if self.inbox.take_clear_drafts() {
            self.draft.clear_all();
        }
        // Context-owned windows don't inherit the central panel's disabled
        // state. Suspend before drawing them, including the first close frame.
        if !ui.is_enabled() || ui.input(|i| i.viewport().minimized == Some(true)) {
            self.menu.dismiss(ui.ctx());
            self.clicks.cancel();
            self.navigation = search::Navigation::default();
            self.draft.suspend(ui.ctx());
            return;
        }
        self.menu.begin_draw(ui.ctx());
        ui.label(self.reading.view.summary());
        if self.reading.log_failed {
            ui.label("Device query file logging unavailable");
        }
        let mut reveal = None;
        // Local controls can stay focused without exposing any old rows.
        if matches!(
            &self.reading.view,
            DeviceView::Snapshot(_)
                | DeviceView::Checking
                | DeviceView::Failed(ErrorCode::ResourceLimit)
        ) {
            let editor = egui::Id::new("device-search");
            let command = self.navigation.input(ui, editor);
            let previous_filter = self.list.filter;
            let previous_sort = self.list.sort;
            let mut changed = false;
            ui.horizontal_wrapped(|ui| {
                changed |= ui
                    .add(
                        egui::TextEdit::singleline(&mut self.list.query)
                            .id(editor)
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
                self.controls_changed(ui.ctx());
            } else if !ui.memory(|m| m.has_focus(editor)) {
                self.navigation = search::Navigation::default();
            } else if let Some(command) = command {
                reveal = self.navigate(command);
            }
        } else {
            self.navigation = search::Navigation::default();
        }
        self.draw_results(ui);
        let mut menu_drawn = false;
        let mut click_drawn = false;
        let now = ui.ctx().input(|input| input.time);
        let delay = ui
            .ctx()
            .options(|options| options.input_options.max_double_click_delay);
        if let DeviceView::Snapshot(snapshot) = &self.reading.view {
            if !self.list.indices().is_empty() {
                ui.label("Click: details; double-click: conversation; right-click: actions.");
                ui.small("In search: Up/Down to select a device, Enter for details.");
            }
            ui.label("State | Name | Endpoint | Interface | Host");
            let row_height = ui.text_style_height(&egui::TextStyle::Body);
            let indices = self.list.indices();
            let mut list = egui::ScrollArea::vertical();
            if let Some(index) = reveal {
                let stride = row_height + ui.spacing().item_spacing.y;
                let offset = (index as f32 + 0.5) * stride - ui.available_height() * 0.5;
                list = list.vertical_scroll_offset(offset.max(0.0));
            }
            list.show_rows(ui, row_height, indices.len(), |ui, range| {
                for index in range {
                    let row = &snapshot.rows()[indices[index]];
                    let mut text = row_text(row);
                    if self.draft.has_text(&row.key) {
                        text = format!("[draft] {text}");
                    }
                    let received = self.inbox.count(&row.key);
                    let unread = self.inbox.unread(&row.key);
                    if unread > 0 {
                        text = format!("[{unread} unread] {text}");
                    } else if received > 0 {
                        text = format!("[{received} received] {text}");
                    }
                    let mut label = egui::RichText::new(text.clone());
                    if self.navigation.target.as_ref() == Some(&row.key) {
                        label = label.background_color(ui.visuals().selection.bg_fill);
                    }
                    // Stable widget identity across filter/sort/refresh, including
                    // peers sharing an endpoint or display name.
                    let response = ui
                        .push_id(
                            (
                                row.key.interface_scope,
                                row.key.endpoint,
                                &row.key.sender_name,
                                &row.key.sender_host,
                            ),
                            |ui| {
                                ui.add(
                                    egui::Label::new(label)
                                        .truncate()
                                        .sense(egui::Sense::click()),
                                )
                                .on_hover_text(text)
                            },
                        )
                        .inner;
                    if response.clicked()
                        && self
                            .clicks
                            .click(&row.key, response.double_clicked(), now, delay)
                    {
                        apply_row_action(
                            RowAction::Conversation,
                            row,
                            &mut self.selected,
                            &mut self.conversation,
                            ui.ctx(),
                        );
                    }
                    if response.secondary_clicked() {
                        self.clicks.cancel();
                    }
                    if let Some(action) = self.menu.show(&response, row) {
                        self.clicks.cancel();
                        apply_row_action(
                            action,
                            row,
                            &mut self.selected,
                            &mut self.conversation,
                            ui.ctx(),
                        );
                        if let Some(kind) = action.toast() {
                            self.toast.show(kind, Instant::now());
                        }
                    }
                    click_drawn |= self.clicks.matches(&row.key);
                    menu_drawn |= self
                        .menu
                        .matches(&row.key, egui::Popup::default_response_id(&response));
                }
            });
        }
        // A virtualized row that is no longer visible cannot retain an
        // actionable popup. Never let it reopen by scrolling back later.
        if !menu_drawn {
            self.menu.dismiss(ui.ctx());
        }
        if !click_drawn {
            self.clicks.cancel();
        }
        if let Some(key) = self.clicks.due(now) {
            self.selected = Some(key);
        }
        self.draw_details(ui.ctx());
        self.draw_conversation(ui.ctx());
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

#[cfg(all(test, target_os = "linux"))]
pub(crate) mod draft_ipc;

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::peer_snapshot::{SnapshotCollector, SnapshotPage};
    use lanlink_core::peer_table::Peer;
    use std::net::{Ipv4Addr, SocketAddrV4};

    mod details_chat;
    mod details_copy;
    mod exit;
    mod filters;
    mod recipients;
    mod search_keys;
    mod status_details;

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
        snapshot_rows(rows)
    }

    fn snapshot_rows(mut rows: Vec<SnapshotRow>) -> PeerSnapshot {
        rows.sort_by(|left, right| left.key.cmp(&right.key));
        let page = SnapshotPage::new(1, rows.len(), 0, rows).unwrap();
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
    fn search_keeps_focus_and_edits_across_refresh_and_busy_refusal() {
        let mut panel = DevicesPanel::default();
        panel.list.filter = Filter::Online;
        panel.list.sort = Sort::Endpoint;
        let initial = snapshot(&[PeerState::Online]);
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        let ctx = egui::Context::default();
        let editor = egui::Id::new("device-search");
        let frame = |panel: &mut DevicesPanel, text: &str| {
            let mut input = egui::RawInput::default();
            if !text.is_empty() {
                input.events.push(egui::Event::Text(text.to_owned()));
            }
            let _ = ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| panel.draw(ui));
            });
        };
        frame(&mut panel, "");
        ctx.memory_mut(|m| m.request_focus(editor));
        frame(&mut panel, "192");
        assert_eq!(panel.list.indices(), &[0]);

        let (tx, rx) = sync_channel(1);
        assert!(panel.refresh_with(move || {
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
            Reading {
                view: DeviceView::Failed(ErrorCode::ResourceLimit),
                log_failed: false,
            }
        }));
        frame(&mut panel, ".0");
        frame(&mut panel, ".2");
        assert!(panel.busy());
        assert_eq!(panel.list.query, "192.0.2");
        assert!(panel.list.indices().is_empty());
        tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while panel.busy() {
            panel.poll();
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        frame(&mut panel, ".2");
        assert_eq!(panel.list.query, "192.0.2.2");
        assert!(panel.list.indices().is_empty());
        assert!(!panel.busy());

        let fresh = snapshot(&[PeerState::Online, PeerState::Online]);
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        frame(&mut panel, "");
        assert!(ctx.memory(|m| m.has_focus(editor)));
        assert_eq!(panel.list.filter, Filter::Online);
        assert_eq!(panel.list.sort, Sort::Endpoint);
        assert_eq!(panel.list.indices(), &[1]);
        assert!(!panel.busy());
    }

    impl DevicesPanel {
        pub(crate) fn queue_online_reply(&mut self) {
            let (tx, rx) = sync_channel(1);
            self.pending = Some(rx);
            tx.send(Reading {
                view: DeviceView::Snapshot(snapshot(&[PeerState::Online])),
                log_failed: false,
            })
            .unwrap();
        }

        pub(crate) fn assert_refresh_hidden(&self) {
            assert_eq!(self.reading.view, DeviceView::Checking);
            assert!(self.list.indices().is_empty());
            assert!(self.conversation_row().is_none());
            assert!(self.selected_row().is_none());
        }
    }

    fn accept_view(panel: &mut DevicesPanel, view: DeviceView) {
        let (tx, rx) = sync_channel(1);
        panel.pending = Some(rx);
        tx.send(Reading {
            view,
            log_failed: false,
        })
        .unwrap();
        panel.poll();
    }

    #[test]
    fn details_follow_exact_key_not_filtered_or_reordered_index() {
        let mut panel = DevicesPanel::default();
        let initial = snapshot(&[PeerState::Online, PeerState::Offline]);
        let mut selected = initial.rows()[1].clone();
        panel.selected = Some(selected.key.clone());
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        panel.list.filter = Filter::Online;
        panel.rebuild_list();
        assert_eq!(panel.list.indices(), &[0]);
        assert_eq!(panel.selected_row(), Some(&selected));

        // The selected observation moves to authoritative index zero, and its
        // state is fresher. Other observations must not replace it.
        selected.peer.state = PeerState::Stale;
        selected.peer.last_packet = 2;
        let replacement = snapshot_rows(vec![selected.clone()]);
        accept_view(&mut panel, DeviceView::Snapshot(replacement));
        assert_eq!(panel.selected_row(), Some(&selected));
        assert!(panel.list.indices().is_empty());
    }

    #[test]
    fn details_reject_different_complete_key_even_with_same_endpoint() {
        let original = snapshot(&[PeerState::Online]).rows()[0].clone();
        let mut scope = original.clone();
        scope.key.interface_scope += 1;
        let mut name = original.clone();
        name.key.sender_name = b"other".to_vec();
        let mut host = original.clone();
        host.key.sender_host = b"other".to_vec();
        let mut port = original.clone();
        port.key.endpoint.set_port(2426);
        for replacement in [scope, name, host, port] {
            let mut panel = DevicesPanel {
                selected: Some(original.key.clone()),
                ..DevicesPanel::default()
            };
            accept_view(
                &mut panel,
                DeviceView::Snapshot(snapshot_rows(vec![replacement])),
            );
            assert!(panel.selected.is_none());
        }
    }

    #[test]
    fn details_hide_during_refresh_and_close_on_failure() {
        let mut panel = DevicesPanel::default();
        let initial = snapshot(&[PeerState::Online]);
        let key = initial.rows()[0].key.clone();
        panel.selected = Some(key.clone());
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        let (tx, rx) = sync_channel(1);
        assert!(panel.refresh_with(move || {
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
            Reading {
                view: DeviceView::Failed(ErrorCode::Timeout),
                log_failed: false,
            }
        }));
        assert_eq!(panel.selected.as_ref(), Some(&key));
        assert!(panel.selected_row().is_none());
        tx.send(()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while panel.busy() {
            panel.poll();
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        assert!(panel.selected.is_none());
    }

    #[test]
    fn details_close_on_missing_disabled_and_connection_epoch() {
        for view in [
            DeviceView::Snapshot(snapshot(&[])),
            DeviceView::Disabled,
            DeviceView::Failed(ErrorCode::NotRunning),
        ] {
            let initial = snapshot(&[PeerState::Online]);
            let key = initial.rows()[0].key.clone();
            let mut panel = DevicesPanel {
                selected: Some(key),
                ..DevicesPanel::default()
            };
            accept_view(&mut panel, DeviceView::Snapshot(initial));
            accept_view(&mut panel, view);
            assert!(panel.selected.is_none());
        }

        let mut panel = DevicesPanel::default();
        let initial = snapshot(&[PeerState::Online]);
        panel.selected = Some(initial.rows()[0].key.clone());
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        let (tx, rx) = sync_channel(1);
        panel.pending = Some(rx);
        panel.invalidate();
        tx.send(Reading {
            view: DeviceView::Snapshot(snapshot(&[PeerState::Online])),
            log_failed: false,
        })
        .unwrap();
        panel.poll();
        assert!(panel.selected.is_none());
        assert_eq!(panel.reading.view, DeviceView::Idle);
        accept_view(
            &mut panel,
            DeviceView::Snapshot(snapshot(&[PeerState::Online])),
        );
        assert!(panel.selected.is_none());
    }

    #[test]
    fn details_fields_use_escaped_bytes_and_explicit_session_time() {
        let mut row = snapshot(&[PeerState::Stale]).rows()[0].clone();
        row.key.sender_host = b"host\\\xff".to_vec();
        row.peer.last_observed = Duration::from_millis(1234);
        row.peer.last_packet = 42;
        row.peer.options = 0x100;
        assert_eq!(
            detail_fields(&row),
            [
                "Name: demo\\xff",
                "Host: host\\x5c\\xff",
                "Endpoint: 192.0.2.1:2425",
                "Interface scope: 1",
                "State: Stale",
                "Last packet number: 42",
                "Last observation (session elapsed): 1234 ms",
                "Discovery options (raw): 0x00000100",
            ]
            .map(str::to_owned)
        );
    }

    #[test]
    fn details_window_renders_synthetic_observation_headlessly() {
        let mut panel = DevicesPanel::default();
        let initial = snapshot(&[PeerState::Online]);
        panel.selected = Some(initial.rows()[0].key.clone());
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                panel.draw(ui);
            });
        });
        assert!(!output.shapes.is_empty());
        assert!(panel.selected_row().is_some());
    }

    #[test]
    fn menu_requires_exact_key_and_popup_and_dismisses_invalidated_target() {
        let ctx = egui::Context::default();
        let original = snapshot(&[PeerState::Online]).rows()[0].clone();
        let mut other = original.key.clone();
        other.interface_scope += 1;
        let popup = egui::Id::new("test-menu");
        let mut menu = DeviceMenu::default();
        menu.open_for(&original.key, popup, &ctx);
        egui::Popup::open_id(&ctx, popup);
        assert!(menu.matches(&original.key, popup));
        assert!(!menu.matches(&other, popup));
        assert!(!menu.matches(&original.key, popup.with("other")));
        menu.invalidate();
        assert!(!menu.matches(&original.key, popup));
        menu.begin_draw(&ctx);
        assert!(menu.target.is_none());
        assert!(!egui::Popup::is_id_open(&ctx, popup));
    }

    #[test]
    fn menu_loses_target_on_refresh_replacement_and_disconnect() {
        let ctx = egui::Context::default();
        let popup = egui::Id::new("test-panel-menu");
        let mut panel = DevicesPanel::default();
        let initial = snapshot(&[PeerState::Online]);
        let key = initial.rows()[0].key.clone();
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        panel.menu.begin_draw(&ctx);
        panel.menu.open_for(&key, popup, &ctx);
        egui::Popup::open_id(&ctx, popup);
        assert!(panel.refresh_with(|| Reading {
            view: DeviceView::Snapshot(snapshot(&[PeerState::Stale])),
            log_failed: false,
        }));
        assert!(!panel.menu.matches(&key, popup));
        panel.menu.begin_draw(&ctx);
        assert!(!egui::Popup::is_id_open(&ctx, popup));
        let deadline = Instant::now() + Duration::from_secs(2);
        while panel.busy() {
            panel.poll();
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(5));
        }
        panel.menu.begin_draw(&ctx);
        assert!(panel.menu.target.is_none());
        panel.menu.open_for(&key, popup, &ctx);
        egui::Popup::open_id(&ctx, popup);
        panel.invalidate();
        assert!(!panel.menu.matches(&key, popup));
        panel.menu.begin_draw(&ctx);
        assert!(!egui::Popup::is_id_open(&ctx, popup));
        assert!(panel.menu.target.is_none());
    }

    #[test]
    fn only_copy_actions_request_copy_feedback() {
        assert_eq!(RowAction::CopyIp.toast(), Some(ToastKind::IpCopyRequested));
        assert_eq!(
            RowAction::CopyEndpoint.toast(),
            Some(ToastKind::EndpointCopyRequested)
        );
        assert!(RowAction::Details.toast().is_none());
        assert!(RowAction::Conversation.toast().is_none());
    }

    #[test]
    fn row_actions_request_only_explicit_numeric_clipboard_values() {
        let ctx = egui::Context::default();
        let row = snapshot(&[PeerState::Online]).rows()[0].clone();
        let mut selected = None;
        let mut conversation = None;
        let details = ctx.run(egui::RawInput::default(), |ctx| {
            apply_row_action(
                RowAction::Details,
                &row,
                &mut selected,
                &mut conversation,
                ctx,
            );
        });
        assert_eq!(selected.as_ref(), Some(&row.key));
        assert!(
            !details
                .platform_output
                .commands
                .iter()
                .any(|command| matches!(command, egui::OutputCommand::CopyText(_)))
        );
        for (action, expected) in [
            (RowAction::CopyIp, "192.0.2.1"),
            (RowAction::CopyEndpoint, "192.0.2.1:2425"),
        ] {
            let output = ctx.run(egui::RawInput::default(), |ctx| {
                apply_row_action(action, &row, &mut selected, &mut conversation, ctx);
            });
            let copied: Vec<_> = output
                .platform_output
                .commands
                .iter()
                .filter_map(|command| match command {
                    egui::OutputCommand::CopyText(text) => Some(text.as_str()),
                    _ => None,
                })
                .collect();
            assert_eq!(copied, [expected]);
            assert_eq!(selected.as_ref(), Some(&row.key));
        }
    }

    #[test]
    fn secondary_click_opens_menu_and_dismissal_prevents_reopening() {
        fn frame(
            ctx: &egui::Context,
            menu: &mut DeviceMenu,
            row: &SnapshotRow,
            events: Vec<egui::Event>,
        ) -> egui::Rect {
            let mut rect = egui::Rect::NOTHING;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        menu.begin_draw(ctx);
                        let response =
                            ui.add(egui::Label::new(row_text(row)).sense(egui::Sense::click()));
                        rect = response.rect;
                        assert!(menu.show(&response, row).is_none());
                    });
                },
            );
            rect
        }

        let ctx = egui::Context::default();
        let row = snapshot(&[PeerState::Online]).rows()[0].clone();
        let mut menu = DeviceMenu::default();
        let pos = frame(&ctx, &mut menu, &row, vec![]).center();
        for pressed in [true, false] {
            frame(
                &ctx,
                &mut menu,
                &row,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Secondary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
        }
        let popup = menu.target.as_ref().unwrap().popup;
        assert!(menu.matches(&row.key, popup));
        assert!(egui::Popup::is_id_open(&ctx, popup));
        menu.invalidate();
        frame(&ctx, &mut menu, &row, vec![]);
        assert!(menu.target.is_none());
        assert!(!egui::Popup::is_id_open(&ctx, popup));
    }

    #[test]
    fn row_clicks_distinguish_single_double_and_different_keys() {
        let initial = snapshot(&[PeerState::Online, PeerState::Online]);
        let first = &initial.rows()[0].key;
        let second = &initial.rows()[1].key;
        let mut clicks = RowClicks::default();
        assert!(!clicks.click(first, false, 1.0, 0.3));
        assert!(clicks.due(1.29).is_none());
        assert_eq!(clicks.due(1.31).as_ref(), Some(first));
        assert!(!clicks.click(first, false, 2.0, 0.3));
        assert!(clicks.click(first, true, 2.2, 0.3));
        assert!(clicks.due(3.0).is_none());
        assert!(!clicks.click(first, false, 4.0, 0.3));
        assert!(!clicks.click(second, true, 4.1, 0.3));
        assert_eq!(clicks.due(4.5).as_ref(), Some(second));
        assert!(!clicks.click(first, false, 5.0, 0.3));
        clicks.cancel();
        assert!(clicks.due(6.0).is_none());
    }

    #[test]
    fn actual_egui_double_click_opens_conversation_without_single_action() {
        fn frame(
            ctx: &egui::Context,
            clicks: &mut RowClicks,
            key: &PeerKey,
            time: f64,
            events: Vec<egui::Event>,
        ) -> (egui::Rect, bool) {
            let mut rect = egui::Rect::NOTHING;
            let mut opened = false;
            let _ = ctx.run(
                egui::RawInput {
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response =
                            ui.add(egui::Label::new("Device").sense(egui::Sense::click()));
                        rect = response.rect;
                        if response.clicked() {
                            opened = clicks.click(key, response.double_clicked(), time, 0.3);
                        }
                    });
                },
            );
            (rect, opened)
        }

        let ctx = egui::Context::default();
        let sample = snapshot(&[PeerState::Online]);
        let key = &sample.rows()[0].key;
        let mut clicks = RowClicks::default();
        let (rect, _) = frame(&ctx, &mut clicks, key, 0.0, vec![]);
        let pos = rect.center();
        for (time, pressed, expected) in [
            (1.0, true, false),
            (1.05, false, false),
            (1.15, true, false),
            (1.2, false, true),
        ] {
            let (_, opened) = frame(
                &ctx,
                &mut clicks,
                key,
                time,
                vec![
                    egui::Event::PointerMoved(pos),
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
            );
            assert_eq!(opened, expected);
        }
        assert!(clicks.due(2.0).is_none());
    }

    #[test]
    fn conversation_action_uses_full_key_without_copying_or_sending() {
        let initial = snapshot(&[PeerState::Online]);
        let row = &initial.rows()[0];
        let ctx = egui::Context::default();
        let mut selected = Some(row.key.clone());
        let mut conversation = None;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            apply_row_action(
                RowAction::Conversation,
                row,
                &mut selected,
                &mut conversation,
                ctx,
            );
        });
        assert!(selected.is_none());
        assert_eq!(conversation.as_ref(), Some(&row.key));
        assert!(
            !output
                .platform_output
                .commands
                .iter()
                .any(|command| matches!(command, egui::OutputCommand::CopyText(_)))
        );
    }

    #[test]
    fn conversation_resolves_exact_key_and_closes_on_missing_or_disconnect() {
        let initial = snapshot(&[PeerState::Online]);
        let key = initial.rows()[0].key.clone();
        let mut panel = DevicesPanel::default();
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        panel.conversation = Some(key.clone());
        assert!(panel.conversation_row().is_some());
        accept_view(
            &mut panel,
            DeviceView::Snapshot(snapshot(&[PeerState::Stale])),
        );
        assert_eq!(
            panel.conversation_row().unwrap().peer.state,
            PeerState::Stale
        );
        let mut other = snapshot(&[PeerState::Online]).rows()[0].clone();
        other.key.interface_scope += 1;
        accept_view(&mut panel, DeviceView::Snapshot(snapshot_rows(vec![other])));
        assert!(panel.conversation.is_none());
        accept_view(
            &mut panel,
            DeviceView::Snapshot(snapshot(&[PeerState::Online])),
        );
        assert!(panel.conversation.is_none());
        panel.conversation = Some(key);
        panel.invalidate();
        assert!(panel.conversation.is_none());
    }

    #[test]
    fn conversation_window_renders_synthetic_observation_and_refresh_headlessly() {
        let initial = snapshot(&[PeerState::Online]);
        let key = initial.rows()[0].key.clone();
        let mut panel = DevicesPanel::default();
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        panel.conversation = Some(key.clone());
        let ctx = egui::Context::default();
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            panel.draw_conversation(ctx);
        });
        assert!(!output.shapes.is_empty());
        assert_eq!(panel.conversation.as_ref(), Some(&key));
        panel.reading.view = DeviceView::Checking;
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            panel.draw_conversation(ctx);
        });
        assert!(!output.shapes.is_empty());
        assert!(panel.conversation_row().is_none());
        assert_eq!(panel.conversation.as_ref(), Some(&key));
        accept_view(&mut panel, DeviceView::Disabled);
        assert!(panel.conversation.is_none());
    }

    fn limited_panel(ctx: &egui::Context) -> (DevicesPanel, PeerKey, PeerKey) {
        let initial = snapshot(&[PeerState::Online, PeerState::Online]);
        let first = initial.rows()[0].key.clone();
        let second = initial.rows()[1].key.clone();
        let mut panel = DevicesPanel::default();
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        for key in [&first, &second] {
            panel.conversation = Some(key.clone());
            panel.draft.bind(ctx, Some(key));
            assert!(panel.draft.stage_retry(ctx, key, "pending"));
        }
        for _ in 0..2 {
            let limited = DeviceView::from_query(Err(ErrorCode::ResourceLimit));
            accept_view(&mut panel, limited);
            assert!(panel.list.indices().is_empty());
            assert!(panel.conversation.is_none());
            assert!(panel.draft.text_for(&second).is_none());
            assert!(panel.draft.has_text(&first));
            assert!(panel.draft.has_text(&second));
        }
        (panel, first, second)
    }

    #[test]
    fn sidebar_click_restores_parked_retry_despite_device_filter() {
        let ctx = egui::Context::default();
        let (mut panel, first, second) = limited_panel(&ctx);
        assert_eq!(panel.threads().count(), 0);
        let fresh = snapshot(&[PeerState::Online; 2]);
        let name = fresh.rows()[0].display_name();
        let label = format!("[Draft] {name}\n{}", first.endpoint);
        panel.list.query = "no matches".into();
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        assert!(panel.list.indices().is_empty());
        assert!(panel.conversation.is_none());
        panel.conversation = Some(second.clone());
        panel.draft.bind(&ctx, Some(&second));
        panel.remember_current();
        assert_eq!(panel.threads().count(), 2);
        let mut frame = |events| {
            let input = egui::RawInput {
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    panel.sidebar(ui, 320.0);
                });
            })
        };
        let output = frame(vec![]);
        crate::inbox::tests::click(&output, &label, |events| {
            frame(events);
        });
        assert_eq!(panel.conversation.as_ref(), Some(&first));
        assert!(panel.draft.text_for(&first) == Some("pending"));
        assert!(panel.draft.retrying());
        assert!(panel.draft.has_text(&second));
        assert!(panel.draft.text_for(&second).is_none());
    }

    fn unread_frame(
        ctx: &egui::Context,
        panel: &mut DevicesPanel,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.set_width(180.0);
                panel.sidebar(ui, 60.0);
            });
        })
    }

    #[test]
    fn next_unread_wraps_by_exact_key_and_ignores_missing_peers() {
        use crate::inbox::tests::receive_for_sidebar;
        let mut panel = DevicesPanel::default();
        let mut rows = snapshot(&[PeerState::Online; 3]).rows().to_vec();
        rows[1].key.endpoint = rows[0].key.endpoint;
        rows[1].key.sender_host.push(b'x');
        let fresh = snapshot_rows(rows);
        let a = fresh.rows()[0].key.clone();
        let b = fresh.rows()[1].key.clone();
        let c = fresh.rows()[2].key.clone();
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        panel.conversation = Some(a.clone());
        receive_for_sidebar(&mut panel.inbox, &a, 1);
        assert!(panel.next_unread().is_none());
        let mut missing = a.clone();
        missing.sender_name.push(b'y');
        receive_for_sidebar(&mut panel.inbox, &missing, 2);
        assert!(panel.next_unread().is_none());
        receive_for_sidebar(&mut panel.inbox, &c, 3);
        receive_for_sidebar(&mut panel.inbox, &b, 4);
        assert_eq!(panel.next_unread(), Some(&b));
        panel.conversation = Some(b);
        assert_eq!(panel.next_unread(), Some(&c));
        panel.conversation = Some(c);
        assert_eq!(panel.next_unread(), Some(&a));
        panel.reading.view = DeviceView::Checking;
        assert!(panel.next_unread().is_none());
        panel.invalidate();
        assert_eq!(panel.inbox.unread(&a), 0);
    }

    #[test]
    fn next_unread_click_preserves_retry_and_does_not_mark_read() {
        use crate::inbox::tests::{click, receive_for_sidebar};
        let ctx = egui::Context::default();
        let (mut panel, a, b) = limited_panel(&ctx);
        let fresh = snapshot(&[PeerState::Online; 2]);
        panel.list.query = "no matches".into();
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        panel.conversation = Some(a.clone());
        panel.draft.bind(&ctx, Some(&a));
        receive_for_sidebar(&mut panel.inbox, &b, 1);
        let output = unread_frame(&ctx, &mut panel, vec![]);
        click(&output, "Next unread", |events| {
            unread_frame(&ctx, &mut panel, events);
        });
        assert_eq!(panel.conversation.as_ref(), Some(&b));
        assert!(panel.draft.has_text(&a));
        assert!(panel.draft.text_for(&b) == Some("pending"));
        assert!(panel.draft.retrying());
        assert_eq!(panel.inbox.unread(&b), 1);
        assert!(panel.next_unread().is_none());
    }

    #[test]
    fn next_unread_does_not_retarget_a_held_click() {
        use crate::inbox::tests::{click, receive_for_sidebar};
        let ctx = egui::Context::default();
        let mut panel = DevicesPanel::default();
        let fresh = snapshot(&[PeerState::Online; 3]);
        let a = fresh.rows()[0].key.clone();
        let b = fresh.rows()[1].key.clone();
        let c = fresh.rows()[2].key.clone();
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        panel.conversation = Some(a.clone());
        receive_for_sidebar(&mut panel.inbox, &c, 1);
        let output = unread_frame(&ctx, &mut panel, vec![]);
        click(&output, "Next unread", |events| {
            unread_frame(&ctx, &mut panel, events);
            if panel.inbox.unread(&b) == 0 {
                receive_for_sidebar(&mut panel.inbox, &b, 2);
            }
        });
        assert_eq!(panel.conversation.as_ref(), Some(&a));
        assert_eq!(panel.next_unread(), Some(&b));
    }

    #[test]
    fn sidebar_bounds_empty_chats_and_rejects_replaced_keys() {
        let mut panel = DevicesPanel::default();
        let fresh = snapshot(&[PeerState::Online; 17]);
        let mut rows = fresh.rows().to_vec();
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        for row in &rows {
            panel.conversation = Some(row.key.clone());
            panel.remember_current();
        }
        assert_eq!(panel.threads().count(), 16);
        assert!(panel.threads().all(|row| row.key != rows[0].key));
        panel.reading.view = DeviceView::Checking;
        assert_eq!(panel.threads().count(), 0);
        rows[1].key.sender_host.push(b'x');
        let endpoint = rows[1].key.endpoint;
        accept_view(&mut panel, DeviceView::Snapshot(snapshot_rows(rows)));
        assert_eq!(panel.threads().count(), 15);
        assert!(panel.threads().all(|row| row.key.endpoint != endpoint));
        panel.invalidate();
        assert!(panel.recent.is_empty());
        assert_eq!(panel.threads().count(), 0);
    }

    #[test]
    fn resource_limit_parks_drafts_until_exact_keys_are_rechecked() {
        let ctx = egui::Context::default();
        let (mut panel, first, second) = limited_panel(&ctx);
        let fresh = snapshot(&[PeerState::Online, PeerState::Online]);
        let mut rows = fresh.rows().to_vec();
        rows[0].key.sender_host.push(b'x');
        let changed = rows[0].key.clone();
        accept_view(&mut panel, DeviceView::Snapshot(snapshot_rows(rows)));
        assert!(panel.conversation.is_none());
        assert!(!panel.draft.has_text(&first));
        assert!(!panel.draft.has_text(&changed));
        assert!(panel.draft.text_for(&second).is_none());
        panel.conversation = Some(second.clone());
        panel.draft.bind(&ctx, panel.conversation.as_ref());
        assert!(panel.draft.text_for(&second) == Some("pending"));
        assert!(panel.draft.retrying());
    }

    #[test]
    fn parked_drafts_do_not_survive_invalidation_or_other_query_failures() {
        let ctx = egui::Context::default();
        for outcome in [
            Some(DeviceView::Disabled),
            Some(DeviceView::Failed(ErrorCode::InvalidFrame)),
            Some(DeviceView::Failed(ErrorCode::AccessDenied)),
            Some(DeviceView::Failed(ErrorCode::Timeout)),
            None,
        ] {
            let (mut panel, first, second) = limited_panel(&ctx);
            match outcome {
                Some(view) => accept_view(&mut panel, view),
                None => panel.invalidate(),
            }
            assert!(!panel.draft.has_text(&first));
            assert!(!panel.draft.has_text(&second));
        }
    }

    #[test]
    fn presence_changes_rebuild_projection_without_losing_the_bound_retry() {
        use PeerState::{Offline, Online, Stale};
        let mut panel = DevicesPanel::default();
        let ctx = egui::Context::default();
        let first = snapshot(&[Online, Online]);
        let key = first.rows()[0].key.clone();
        panel.list.query = "HOST".into();
        panel.list.sort = Sort::State;
        accept_view(&mut panel, DeviceView::Snapshot(first));
        panel.selected = Some(key.clone());
        panel.conversation = Some(key.clone());
        panel.draft.bind(&ctx, Some(&key));
        assert!(panel.draft.stage_retry(&ctx, &key, "retry"));
        for state in [Stale, Online, Offline, Online] {
            let popup = egui::Id::new("presence");
            panel.menu.open_for(&key, popup, &ctx);
            assert!(!panel.clicks.click(&key, false, 0.0, 1.0));
            panel.begin_refresh();
            panel.assert_refresh_hidden();
            assert!(!panel.menu.matches(&key, popup));
            assert!(panel.clicks.due(2.0).is_none());
            let view = DeviceView::Snapshot(snapshot(&[state, Online]));
            accept_view(&mut panel, view);
            let order = match state {
                Online => [0, 1],
                _ => [1, 0],
            };
            assert_eq!(panel.list.indices(), &order);
            panel.list.filter = Filter::Online;
            panel.rebuild_list();
            assert_eq!(panel.list.indices().contains(&0), state == Online);
            assert_eq!(panel.selected_row().unwrap().peer.state, state);
            assert_eq!(panel.conversation_row().unwrap().peer.state, state);
            assert!(panel.draft.text_for(&key) == Some("retry"));
            assert!(panel.draft.retrying());
            assert!(!panel.chat_missing);
            panel.list.filter = Filter::All;
        }
    }

    #[test]
    fn missing_chat_does_not_transfer_drafts_or_unread_to_a_replacement() {
        use crate::inbox::tests::receive_for_sidebar;
        let ctx = egui::Context::default();
        let mut panel = DevicesPanel::default();
        let initial = snapshot(&[PeerState::Online; 2]);
        let mut rows = initial.rows().to_vec();
        let old = rows[0].key.clone();
        let kept = rows[1].key.clone();
        accept_view(&mut panel, DeviceView::Snapshot(initial));
        for key in [&kept, &old] {
            panel.conversation = Some(key.clone());
            panel.draft.bind(&ctx, Some(key));
            assert!(panel.draft.stage_retry(&ctx, key, "pending"));
        }
        receive_for_sidebar(&mut panel.inbox, &old, 1);
        rows[0].key.sender_host.push(b'x');
        let replacement = rows[0].key.clone();
        accept_view(&mut panel, DeviceView::Snapshot(snapshot_rows(rows)));
        assert!(panel.chat_missing && panel.conversation.is_none());
        assert!(!panel.draft.has_text(&old));
        assert!(!panel.draft.has_text(&replacement));
        assert!(panel.draft.has_text(&kept));
        assert_eq!(panel.inbox.unread(&replacement), 0);
        assert_eq!(panel.inbox.unread(&old), 1);
        assert_eq!(panel.threads().count(), 1);
        let fresh = snapshot(&[PeerState::Online; 2]);
        accept_view(&mut panel, DeviceView::Snapshot(fresh));
        assert!(panel.conversation.is_none());
        assert!(!panel.draft.has_text(&old));
        assert_eq!(panel.inbox.unread(&old), 1);
        panel.invalidate();
        assert!(!panel.chat_missing);
        assert_eq!(panel.inbox.unread(&old), 0);
        assert!(!panel.draft.has_text(&kept));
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
