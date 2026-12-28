//! A single explicit subscription attempt. No reconnect or downgrade.
use super::{Incoming, Update};
use lanlink_core::ipc::ErrorCode;
use lanlink_core::ipc::text::TextAvailability;
use lanlink_core::ipc::text::events::TextEventData;
use lanlink_ipc::subscription::ReceiveError;
use lanlink_ipc::text_subscription::TextSubscription;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::time::SystemTime;

pub(super) fn epoch(
    observed: TextAvailability,
    candidate: impl FnOnce() -> Result<u64, ErrorCode>,
) -> Result<u64, ErrorCode> {
    match observed {
        TextAvailability::Pending => candidate(),
        TextAvailability::Active(value) if value != 0 => Ok(value),
        _ => Err(ErrorCode::AccessDenied),
    }
}

pub(super) fn post(tx: &SyncSender<Update>, item: Update) -> Result<(), ReceiveError> {
    #[cfg(all(test, target_os = "linux"))]
    super::timing::posting(&item);
    #[cfg(all(test, target_os = "linux"))]
    let source = super::timing::wake::classify(&item);
    let result = tx.try_send(item).map_err(|error| match error {
        TrySendError::Full(_) => ErrorCode::SubscriptionOverflow.into(),
        TrySendError::Disconnected(_) => ReceiveError::Cancelled,
    });
    #[cfg(all(test, target_os = "linux"))]
    super::timing::wake::delivered(source, result.is_ok());
    result
}

pub(super) fn forward(tx: &SyncSender<Update>, data: TextEventData) -> Result<(), ReceiveError> {
    match data {
        TextEventData::Received(message) => {
            let item = Incoming {
                message,
                received: SystemTime::now(),
            };
            post(tx, Update::Message(item))
        }
        TextEventData::SendStatus(event) => post(tx, Update::Status(event)),
    }
}

pub(super) fn listen(
    observed: TextAvailability,
    stop: &AtomicBool,
    tx: &SyncSender<Update>,
) -> Result<(), ReceiveError> {
    if stop.load(Ordering::Relaxed) {
        return Err(ReceiveError::Cancelled);
    }
    let session = epoch(observed, || {
        lanlink_ipc::text::candidate("desktop-candidate")
    })?;
    let mut stream = TextSubscription::connect("desktop-receive", session, stop)?;
    // The first handshake can precede activation. It is not a send grant.
    post(tx, Update::Accepted(stream.session()))?;
    loop {
        let event = stream.receive_next(None, stop)?;
        forward(tx, event.data)?;
    }
}
