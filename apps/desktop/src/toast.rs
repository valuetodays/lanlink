//! Single-slot, transient non-interactive desktop feedback.
use eframe::egui;
use std::time::{Duration, Instant};

const LIFETIME: Duration = Duration::from_secs(3);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ToastKind {
    Message,
    DraftBusy,
    IpCopyRequested,
    EndpointCopyRequested,
    UpdatesConnected,
    UpdatesRestored,
    UpdatesDisconnected,
}

impl ToastKind {
    fn label(self) -> &'static str {
        match self {
            Self::Message => "New message",
            Self::DraftBusy => "Retry needs an empty draft and no active composition",
            Self::IpCopyRequested => "IP address copy requested",
            Self::EndpointCopyRequested => "Endpoint copy requested",
            Self::UpdatesConnected => "Device updates connected",
            Self::UpdatesRestored => "Device updates reconnected. Chats and drafts cleared.",
            Self::UpdatesDisconnected => "Device updates disconnected",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Alert {
    Clear,
    Keep,
    New,
}

#[derive(Default)]
pub struct Toast {
    attention: bool,
    active: Option<(ToastKind, Instant)>,
}

impl Toast {
    pub fn message(&mut self, ctx: &egui::Context, alert: Alert, now: Instant) {
        use egui::{UserAttentionType, ViewportCommand::RequestUserAttention};
        let focused = ctx.input(|i| i.focused && i.viewport().minimized != Some(true));
        if self.attention && (focused || alert == Alert::Clear) {
            ctx.send_viewport_cmd(RequestUserAttention(UserAttentionType::Reset));
            self.attention = false;
        }
        if alert == Alert::Clear && matches!(self.active, Some((ToastKind::Message, _))) {
            self.active = None;
        }
        if alert == Alert::New {
            self.show(ToastKind::Message, now);
            if !focused && !self.attention {
                ctx.send_viewport_cmd(RequestUserAttention(UserAttentionType::Informational));
                self.attention = true;
            }
        }
    }

    pub fn show(&mut self, kind: ToastKind, now: Instant) {
        if self
            .active
            .is_some_and(|(current, end)| current == kind && now < end)
        {
            return;
        }
        self.active = Some((kind, now + LIFETIME));
    }

    fn current(&mut self, now: Instant) -> Option<(ToastKind, Duration)> {
        let (kind, end) = self.active?;
        if now >= end {
            self.active = None;
            return None;
        }
        Some((kind, end.duration_since(now)))
    }

    pub fn draw(&mut self, ctx: &egui::Context, now: Instant) {
        let Some((kind, remaining)) = self.current(now) else {
            return;
        };
        ctx.request_repaint_after(remaining);
        let _ = egui::Area::new(egui::Id::new("desktop_toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, [-12.0, -12.0])
            .interactable(false)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.label(kind.label());
                });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_does_not_extend_deadline_and_expires_at_boundary() {
        let now = Instant::now();
        let mut toast = Toast::default();
        toast.show(ToastKind::IpCopyRequested, now);
        toast.show(ToastKind::IpCopyRequested, now + Duration::from_secs(2));
        assert_eq!(
            toast.current(now + Duration::from_secs(2)),
            Some((ToastKind::IpCopyRequested, Duration::from_secs(1)))
        );
        assert!(toast.current(now + LIFETIME).is_none());
        assert!(toast.active.is_none());
    }

    #[test]
    fn latest_distinct_notice_replaces_previous_without_queueing() {
        let now = Instant::now();
        let mut toast = Toast::default();
        toast.show(ToastKind::UpdatesDisconnected, now);
        let next = now + Duration::from_secs(1);
        toast.show(ToastKind::UpdatesConnected, next);
        assert_eq!(
            toast.current(next),
            Some((ToastKind::UpdatesConnected, LIFETIME))
        );
        assert!(toast.current(next + LIFETIME).is_none());
    }

    #[test]
    fn headless_toast_draws_while_active_and_expires() {
        let now = Instant::now();
        let ctx = egui::Context::default();
        let mut toast = Toast::default();
        toast.show(ToastKind::EndpointCopyRequested, now);
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            toast.draw(ctx, now);
        });
        let output = ctx.run(egui::RawInput::default(), |ctx| {
            toast.draw(ctx, now);
        });
        assert!(!output.shapes.is_empty());
        let _ = ctx.run(egui::RawInput::default(), |ctx| {
            toast.draw(ctx, now + LIFETIME);
        });
        assert!(toast.active.is_none());
    }
}

#[cfg(test)]
mod alert_tests {
    use super::*;

    #[test]
    fn background_alert_requests_attention_once_and_clears_without_stealing_focus() {
        let ctx = egui::Context::default();
        let mut toast = Toast::default();
        let mut frame = |focused, alert| {
            let input = egui::RawInput {
                focused,
                ..Default::default()
            };
            let output = ctx.run(input, |ctx| toast.message(ctx, alert, Instant::now()));
            let mut requests = Vec::new();
            for view in output.viewport_output.values() {
                for command in &view.commands {
                    match command {
                        egui::ViewportCommand::RequestUserAttention(kind) => requests.push(*kind),
                        egui::ViewportCommand::Focus => panic!("unexpected focus request"),
                        _ => {}
                    }
                }
            }
            requests
        };
        assert!(frame(false, Alert::Clear).is_empty());
        assert_eq!(
            frame(false, Alert::New),
            [egui::UserAttentionType::Informational]
        );
        assert!(frame(false, Alert::New).is_empty());
        assert_eq!(frame(true, Alert::Keep), [egui::UserAttentionType::Reset]);
        assert!(frame(true, Alert::New).is_empty());
        assert!(frame(true, Alert::Clear).is_empty());
        assert!(toast.active.is_none());
    }
}
