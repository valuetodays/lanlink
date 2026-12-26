//! Opt-in test-only namespace client; never targets the canonical product endpoint.
use crate::subscription::{ReceiveError, Subscription};
use crate::text_subscription::TextSubscription;
use crate::{native, text, users};
use lanlink_core::ipc::text::{
    TextAvailability, TextCommand, TextSendRequest, decode_send_response, decode_status_response,
};
use lanlink_core::ipc::{self, ErrorCode};
use lanlink_core::text_send::MessageId;
use std::io;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

fn validate(namespace: &str) -> Result<(), ErrorCode> {
    if !namespace.starts_with("test-")
        || namespace.len() <= 5
        || namespace.len() > 48
        || !namespace
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    {
        return Err(ErrorCode::InvalidFrame);
    }
    Ok(())
}

/// Same native adapter, owner verification and users collector as the product.
pub fn query(namespace: &str, request_id: &str) -> Result<users::QueryResult, ErrorCode> {
    validate(namespace)?;
    users::query_with_connect(request_id, |deadline| {
        native::fixture_connect(namespace, deadline)
    })
}

/// Same authenticated handshake and typed receive path as the product.
pub fn subscribe(
    namespace: &str,
    request_id: &str,
    stop: &AtomicBool,
) -> Result<Subscription, ReceiveError> {
    validate(namespace)?;
    Subscription::connect_with(request_id, stop, |deadline| {
        native::fixture_connect(namespace, deadline)
    })
}

/// Exercise the product exchange and frame budgets on an isolated endpoint.
pub fn text_status(namespace: &str, id: &str) -> Result<TextAvailability, ErrorCode> {
    validate(namespace)?;
    text::request_with(
        |deadline| native::fixture_connect(namespace, deadline),
        id,
        TextCommand::Status,
        |bytes| decode_status_response(bytes, id),
    )
}

pub fn text_candidate(namespace: &str, id: &str) -> Result<u64, ErrorCode> {
    validate(namespace)?;
    text::candidate_with(id, |deadline| native::fixture_connect(namespace, deadline))
}

pub fn text_send(namespace: &str, id: &str, send: TextSendRequest) -> Result<MessageId, ErrorCode> {
    validate(namespace)?;
    let epoch = send.session;
    text::request_with(
        |deadline| native::fixture_connect(namespace, deadline),
        id,
        TextCommand::Send(send),
        |bytes| decode_send_response(bytes, id, epoch),
    )
}

pub fn text_subscribe(
    namespace: &str,
    id: &str,
    epoch: u64,
    stop: &AtomicBool,
) -> Result<TextSubscription, ReceiveError> {
    validate(namespace)?;
    TextSubscription::connect_with(id, epoch, stop, |deadline| {
        native::fixture_connect(namespace, deadline)
    })
}

/// Raw bounded framing used only to pause a test reader after a specific frame.
pub struct Connection(native::Connection);

impl Connection {
    pub fn connect(namespace: &str) -> Result<Self, ErrorCode> {
        validate(namespace)?;
        native::fixture_connect(namespace, Instant::now() + ipc::CONNECT_BUDGET).map(Self)
    }

    pub fn send(&mut self, request_id: &str, method: &str) -> io::Result<()> {
        let payload = ipc::encode_request(request_id, method)?;
        ipc::write_frame(
            &mut |buffer, write, deadline| self.transfer(buffer, write, deadline),
            &payload,
            Instant::now() + ipc::FRAME_BUDGET,
        )
    }

    pub fn receive(&mut self) -> io::Result<Vec<u8>> {
        ipc::read_frame(
            &mut |buffer, write, deadline| self.transfer(buffer, write, deadline),
            Instant::now() + ipc::FRAME_BUDGET,
        )
    }

    fn transfer(&mut self, buffer: &mut [u8], write: bool, deadline: Instant) -> io::Result<usize> {
        native::subscription_transfer(
            &mut self.0,
            buffer,
            write,
            &AtomicBool::new(false),
            Some(deadline),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn namespace_rejects_production_and_path_injection() {
        for invalid in ["v1", "test-", "test-../v1", "test-\\pipe", "test-a.b"] {
            assert!(matches!(
                Connection::connect(invalid),
                Err(ErrorCode::InvalidFrame)
            ));
        }
    }
}
