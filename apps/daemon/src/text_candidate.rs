//! Internal foreground text candidate configuration (test build only).
//! Parsing is not native scope verification, authorization, or a grant.
//! Do not expose this entry until E3 state consumption is ready.
use crate::discovery::{DiscoveryOwner, Source};
use crate::discovery_config::{alias, selection};
use crate::packet_state::{CandidateOwner, recover_candidate};
use lanlink_core::discovery_policy::{InterfaceSelection, Subnet};
use lanlink_core::peer_table::{PeerChange, PeerKey, PeerTable};
use lanlink_core::text_policy::MAX_AUTHORIZED_PEERS;
use lanlink_core::text_send::{MAX_SEND_RECORDS, MessageId, SendStatus};
use lanlink_network::discovery_session::{DiscoverySession, MAX_TEXT_CONSUME_BATCH, TextBatch};
use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io;
use std::net::SocketAddrV4;
use std::time::Duration;

struct TextCandidateConfig {
    selection: InterfaceSelection,
    name: String,
    host: String,
    allowlist: Vec<PeerKey>,
}

impl TextCandidateConfig {
    // Both confirmations describe obligations on the operator, not facts
    // inferred from the IP range or the mere existence of a journal.
    fn parse(args: &[OsString]) -> Option<Self> {
        let [
            mode,
            command,
            index,
            cidr,
            name,
            host,
            ack,
            isolated,
            dedicated,
        ] = args.get(..9)?
        else {
            return None;
        };
        if mode != "--foreground"
            || command != "--text-candidate"
            || ack != "--ack-plaintext"
            || isolated != "--confirm-isolated-network"
            || dedicated != "--confirm-no-legacy-identity"
        {
            return None;
        }
        let selection = selection(index, cidr)?;
        let name = alias(name)?;
        let host = alias(host)?;
        let subnet = Subnet::new(selection.address, selection.prefix).ok()?;
        let (peers, remainder) = args.get(9..)?.as_chunks::<4>();
        if peers.is_empty() || !remainder.is_empty() || peers.len() > MAX_AUTHORIZED_PEERS {
            return None;
        }
        let mut unique = BTreeSet::new();
        let mut allowlist = Vec::new();
        for [flag, endpoint, sender, remote_host] in peers {
            if flag != "--peer" {
                return None;
            }
            let text = endpoint.to_str()?;
            let endpoint = text.parse::<SocketAddrV4>().ok()?;
            if endpoint.to_string() != text
                || endpoint.port() == 0
                || endpoint.ip() == &selection.address
                || !subnet.contains_host(*endpoint.ip())
            {
                return None;
            }
            let key = PeerKey {
                interface_scope: selection.index,
                endpoint,
                sender_name: alias(sender)?.into_bytes(),
                sender_host: alias(remote_host)?.into_bytes(),
            };
            if !unique.insert(key.clone()) {
                return None;
            }
            allowlist.push(key);
        }
        Some(Self {
            selection,
            name,
            host,
            allowlist,
        })
    }
}

// The native test-build path requires an explicit diagnostic consumer before
// activation. No public dispatch until E3's cleanup and process gates pass.
type NativeCandidate = CandidateOwner<DiscoveryOwner<CandidateSource<DiscoverySession>>>;

fn prepare_native(
    config: TextCandidateConfig,
    consumer: DiagnosticConsumer,
) -> io::Result<NativeCandidate> {
    recover_candidate(|numbers| bind_candidate(config, consumer, numbers, None))
}

fn bind_candidate(
    config: TextCandidateConfig,
    consumer: DiagnosticConsumer,
    numbers: lanlink_core::packet_journal::PersistentPacketNumbers,
    on_active: Option<fn() -> io::Result<()>>,
) -> io::Result<DiscoveryOwner<CandidateSource<DiscoverySession>>> {
    let source = bind_source(config, numbers)?;
    let mut candidate = CandidateSource::new(source, Some(consumer));
    candidate.on_active = on_active;
    Ok(DiscoveryOwner::new(Some(candidate)))
}

fn bind_source(
    config: TextCandidateConfig,
    numbers: lanlink_core::packet_journal::PersistentPacketNumbers,
) -> io::Result<DiscoverySession> {
    DiscoverySession::bind_persistent_text(
        config.selection,
        config.name.as_bytes(),
        config.host.as_bytes(),
        numbers,
        &config.allowlist,
    )
}

#[cfg(target_os = "linux")]
pub(super) fn bind_private_ipc(
    args: &[OsString],
    numbers: lanlink_core::packet_journal::PersistentPacketNumbers,
) -> io::Result<DiscoverySession> {
    let config = TextCandidateConfig::parse(args)
        .ok_or_else(|| io::Error::other("invalid private text candidate"))?;
    bind_source(config, numbers)
}

// The Linux test process uses an explicitly provisioned, isolated fixture
// journal, never the current account's canonical production state directory.
#[cfg(target_os = "linux")]
pub(super) fn run_private_fixture(
    instance: crate::platform::Instance,
    directory: &std::path::Path,
    args: &[OsString],
    stop: &std::sync::atomic::AtomicBool,
) -> io::Result<()> {
    let config = TextCandidateConfig::parse(args)
        .ok_or_else(|| io::Error::other("invalid private text candidate"))?;
    let owner = crate::packet_state::recover_candidate_at(instance, directory, |numbers| {
        bind_candidate(
            config,
            DiagnosticConsumer::default(),
            numbers,
            Some(report_private_active),
        )
    })?;
    crate::packet_state::run_candidate_until(owner, stop)
}

#[cfg(target_os = "linux")]
fn report_private_active() -> io::Result<()> {
    use std::io::Write;
    let mut stdout = io::stdout().lock();
    writeln!(stdout, "E3C2A_ACTIVE")?;
    stdout.flush()
}

trait PendingSource: Source {
    fn pending_ready(&mut self) -> io::Result<bool>;
    fn activate(&mut self) -> io::Result<()>;
    fn take_batch(&mut self) -> Option<TextBatch>;
    fn active_grants(&self) -> Option<usize>;
    fn take_closed_results(&mut self) -> Option<Vec<(MessageId, SendStatus)>>;
}

impl PendingSource for DiscoverySession {
    fn pending_ready(&mut self) -> io::Result<bool> {
        self.pending_text_ready()
    }

    fn activate(&mut self) -> io::Result<()> {
        self.activate_text()
    }

    fn take_batch(&mut self) -> Option<TextBatch> {
        self.take_text_batch()
    }

    fn active_grants(&self) -> Option<usize> {
        self.text_authorized_count()
    }

    fn take_closed_results(&mut self) -> Option<Vec<(MessageId, SendStatus)>> {
        self.take_closed_text_results()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    Waiting,
    Active,
    Closed,
}

// This is an explicitly lossy diagnostic sink, not a chat history or user
// delivery interface. Ownership of the batch ends synchronously here. Only
// three fixed-size counters survive; no body, identity, packet or ID is kept.
#[derive(Default)]
struct DiagnosticConsumer {
    received: usize,
    completed: usize,
    ack_matched: usize,
}

impl DiagnosticConsumer {
    fn consume(&mut self, batch: TextBatch) -> io::Result<()> {
        let terminal = batch
            .completed
            .iter()
            .all(|(_, status)| status.is_terminal());
        if batch.received.len() > MAX_TEXT_CONSUME_BATCH
            || batch.completed.len() > MAX_TEXT_CONSUME_BATCH
            || !terminal
        {
            return Err(io::Error::other("invalid text consumption batch"));
        }
        let matched = batch
            .completed
            .iter()
            .filter(|(_, status)| *status == SendStatus::AckMatched)
            .count();
        let add = |previous: usize, count: usize| {
            previous
                .checked_add(count)
                .ok_or_else(|| io::Error::other("text diagnostic counter exhausted"))
        };
        let received = add(self.received, batch.received.len())?;
        let completed = add(self.completed, batch.completed.len())?;
        let ack_matched = add(self.ack_matched, matched)?;
        *self = Self {
            received,
            completed,
            ack_matched,
        };
        Ok(())
    }
}

struct CandidateSource<S> {
    source: S,
    stage: Stage,
    consumer: Option<DiagnosticConsumer>,
    on_active: Option<fn() -> io::Result<()>>,
}

impl<S: PendingSource> CandidateSource<S> {
    fn new(source: S, consumer: Option<DiagnosticConsumer>) -> Self {
        Self {
            source,
            stage: Stage::Waiting,
            consumer,
            on_active: None,
        }
    }

    fn poll_inner(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        if self.stage == Stage::Closed {
            return Err(io::Error::other("text candidate closed"));
        }
        let changes = self.source.poll(now)?;
        if self.source.peers().is_none() {
            return Err(io::Error::other("text candidate lost peer table"));
        }
        // Recheck readiness immediately after a successful poll; never
        // activate on an old observation or if consumption is not prepared.
        let ready = self.stage == Stage::Waiting && self.source.pending_ready()?;
        if ready && self.consumer.is_some() {
            self.source.activate()?;
            self.stage = Stage::Active;
        }
        if self.stage == Stage::Active {
            if self.source.active_grants().unwrap_or(0) == 0 {
                return Err(io::Error::other("text candidate authorization lost"));
            }
            let consumer = self
                .consumer
                .as_mut()
                .ok_or_else(|| io::Error::other("text consumer unavailable"))?;
            let batch = self
                .source
                .take_batch()
                .ok_or_else(|| io::Error::other("active text batch unavailable"))?;
            consumer.consume(batch)?;
            // The fixture may signal readiness only after the grant and its
            // consumer are active, never merely on the discovery response.
            if let Some(on_active) = self.on_active.take() {
                on_active()?;
            }
        }
        Ok(changes)
    }

    // After transport and packet owner are closed, drain only terminal metadata.
    // The original cache is bounded by MAX_SEND_RECORDS; require its empty
    // sentinel, even at full capacity. Never consume a live inbox on exit.
    fn finish_closed(&mut self, was_active: bool) -> io::Result<()> {
        let consumer = self.consumer.take();
        if !was_active {
            return Ok(());
        }
        let mut consumer = consumer.ok_or_else(|| io::Error::other("text consumer unavailable"))?;
        let mut total = 0;
        for _ in 0..=MAX_SEND_RECORDS.div_ceil(MAX_TEXT_CONSUME_BATCH) {
            let completed = self
                .source
                .take_closed_results()
                .ok_or_else(|| io::Error::other("closed text results unavailable"))?;
            if completed.is_empty() {
                return Ok(());
            }
            if completed.len() > MAX_TEXT_CONSUME_BATCH
                || completed.len() > MAX_SEND_RECORDS - total
            {
                return Err(io::Error::other("closed text result limit exceeded"));
            }
            total += completed.len();
            consumer.consume(TextBatch {
                received: Vec::new(),
                completed,
            })?;
        }
        Err(io::Error::other("closed text results not exhausted"))
    }
}

impl<S: PendingSource> Source for CandidateSource<S> {
    fn poll(&mut self, now: Duration) -> io::Result<Vec<PeerChange>> {
        let result = self.poll_inner(now);
        if result.is_err() {
            self.abort();
        }
        result
    }

    fn peers(&self) -> Option<&PeerTable> {
        if self.stage == Stage::Closed {
            return None;
        }
        self.source.peers()
    }

    fn stop(&mut self, now: Duration) -> io::Result<()> {
        if self.stage == Stage::Closed {
            return Ok(());
        }
        let was_active = self.stage == Stage::Active;
        self.stage = Stage::Closed;
        let stopped = self.source.stop(now);
        let drained = self.finish_closed(was_active);
        stopped.and(drained)
    }

    fn abort(&mut self) {
        if self.stage != Stage::Closed {
            let was_active = self.stage == Stage::Active;
            self.stage = Stage::Closed;
            self.source.abort();
            // Preserve the original poll/publication error. Abort is also used
            // by Drop; cleanup failure cannot reactivate or retry the source.
            let _ = self.finish_closed(was_active);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{discovery_config::Startup, packet_state::Action};
    use lanlink_core::discovery_policy::Ingress;
    use lanlink_core::ipmsg_text::{TextEncoding, TextEnvelope, TextPayload};
    use lanlink_core::peer_table::PeerPolicy;
    use lanlink_core::text_receive::{ReceiveDisposition, ReceivePolicy, TextInbox};
    use std::collections::VecDeque;
    use std::net::Ipv4Addr;
    use std::sync::atomic::AtomicBool;

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Failure {
        None,
        Poll,
        Readiness,
        Activation,
        BatchMissing,
        Stop,
    }

    struct Fake {
        table: PeerTable,
        ready: bool,
        failure: Failure,
        polls: usize,
        readiness: usize,
        activations: usize,
        batch_reads: usize,
        batch: Option<TextBatch>,
        grants: usize,
        closed_batches: VecDeque<Vec<(MessageId, SendStatus)>>,
        closed_reads: usize,
        stops: usize,
        aborts: usize,
    }

    impl Fake {
        fn new(ready: bool, failure: Failure) -> Self {
            Self {
                table: PeerTable::new(PeerPolicy::default()).unwrap(),
                ready,
                failure,
                polls: 0,
                readiness: 0,
                activations: 0,
                batch_reads: 0,
                batch: None,
                grants: 1,
                closed_batches: VecDeque::new(),
                closed_reads: 0,
                stops: 0,
                aborts: 0,
            }
        }
    }

    impl Source for Fake {
        fn poll(&mut self, _: Duration) -> io::Result<Vec<PeerChange>> {
            self.polls += 1;
            if self.failure == Failure::Poll {
                return Err(io::Error::other("synthetic poll failure"));
            }
            Ok(Vec::new())
        }

        fn peers(&self) -> Option<&PeerTable> {
            Some(&self.table)
        }

        fn stop(&mut self, _: Duration) -> io::Result<()> {
            self.stops += 1;
            self.batch = None;
            if self.failure == Failure::Stop {
                return Err(io::Error::other("synthetic stop failure"));
            }
            Ok(())
        }

        fn abort(&mut self) {
            self.aborts += 1;
            self.batch = None;
        }
    }

    impl PendingSource for Fake {
        fn pending_ready(&mut self) -> io::Result<bool> {
            self.readiness += 1;
            if self.failure == Failure::Readiness {
                return Err(io::Error::other("synthetic readiness failure"));
            }
            Ok(self.ready)
        }

        fn activate(&mut self) -> io::Result<()> {
            self.activations += 1;
            if self.failure == Failure::Activation {
                return Err(io::Error::other("synthetic activation failure"));
            }
            Ok(())
        }

        fn take_batch(&mut self) -> Option<TextBatch> {
            assert_eq!(self.activations, 1);
            assert!(self.polls > self.batch_reads);
            self.batch_reads += 1;
            if self.failure == Failure::BatchMissing {
                return None;
            }
            Some(self.batch.take().unwrap_or(TextBatch {
                received: Vec::new(),
                completed: Vec::new(),
            }))
        }

        fn active_grants(&self) -> Option<usize> {
            Some(self.grants)
        }

        fn take_closed_results(&mut self) -> Option<Vec<(MessageId, SendStatus)>> {
            assert_eq!(self.activations, 1);
            assert_eq!(self.stops + self.aborts, 1);
            self.closed_reads += 1;
            Some(self.closed_batches.pop_front().unwrap_or_default())
        }
    }

    #[test]
    fn native_candidate_path_is_type_checked_without_binding_or_public_dispatch() {
        let _prepare: fn(TextCandidateConfig, DiagnosticConsumer) -> io::Result<NativeCandidate> =
            prepare_native;
        let _run: fn(NativeCandidate, &AtomicBool) -> io::Result<()> =
            crate::packet_state::run_candidate_until;
        assert!(Startup::parse(&explicit()).is_none());
    }

    #[test]
    fn readiness_without_prepared_consumption_never_activates() {
        let mut candidate = CandidateSource::new(Fake::new(true, Failure::None), None);
        for tick in 0..3 {
            candidate.poll(Duration::from_secs(tick)).unwrap();
        }
        assert_eq!(candidate.source.readiness, 3);
        assert_eq!(candidate.source.activations, 0);
        assert_eq!(candidate.source.batch_reads, 0);
        candidate.stop(Duration::from_secs(3)).unwrap();
        assert!(candidate.peers().is_none());
        assert_eq!(candidate.source.stops, 1);
        assert_eq!(candidate.source.closed_reads, 0);
    }

    #[test]
    fn prepared_candidate_activates_only_once_after_successful_ready_poll() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static ACTIVE: AtomicUsize = AtomicUsize::new(0);
        let source = Fake::new(false, Failure::None);
        let mut candidate = CandidateSource::new(source, Some(DiagnosticConsumer::default()));
        candidate.on_active = Some(|| {
            ACTIVE.fetch_add(1, Ordering::Relaxed);
            Ok(())
        });
        candidate.poll(Duration::ZERO).unwrap();
        assert_eq!(candidate.source.activations, 0);
        assert_eq!(ACTIVE.load(Ordering::Relaxed), 0);
        candidate.source.ready = true;
        candidate.poll(Duration::from_secs(1)).unwrap();
        candidate.poll(Duration::from_secs(2)).unwrap();
        assert_eq!(candidate.source.polls, 3);
        assert_eq!(candidate.source.readiness, 2);
        assert_eq!(candidate.source.activations, 1);
        assert_eq!(candidate.source.batch_reads, 2);
        assert_eq!(ACTIVE.load(Ordering::Relaxed), 1);
        candidate.stop(Duration::from_secs(3)).unwrap();
        candidate.stop(Duration::from_secs(3)).unwrap();
        assert_eq!(candidate.source.stops, 1);
    }

    #[test]
    fn candidate_failures_are_terminal_without_retry_or_fallback() {
        for (failure, readiness, activations) in [
            (Failure::Poll, 0, 0),
            (Failure::Readiness, 1, 0),
            (Failure::Activation, 1, 1),
        ] {
            let source = Fake::new(true, failure);
            let mut candidate = CandidateSource::new(source, Some(DiagnosticConsumer::default()));
            assert!(candidate.poll(Duration::ZERO).is_err());
            assert!(candidate.peers().is_none());
            assert!(candidate.poll(Duration::from_secs(1)).is_err());
            candidate.stop(Duration::from_secs(1)).unwrap();
            candidate.abort();
            assert_eq!(candidate.source.polls, 1);
            assert_eq!(candidate.source.readiness, readiness);
            assert_eq!(candidate.source.activations, activations);
            assert_eq!(candidate.source.batch_reads, 0);
            assert!(candidate.consumer.is_none());
            assert_eq!(candidate.source.aborts, 1);
            assert_eq!(candidate.source.stops, 0);
            assert_eq!(candidate.source.closed_reads, 0);
        }
    }

    fn fixture_batch() -> TextBatch {
        let config = TextCandidateConfig::parse(&explicit()).unwrap();
        let peer = &config.allowlist[0];
        let mut inbox = TextInbox::new(ReceivePolicy::default()).unwrap();
        let ingress = Ingress {
            interface_index: config.selection.index,
            source: peer.endpoint,
            destination: SocketAddrV4::new(config.selection.address, peer.endpoint.port()),
        };
        for number in 1..=2 {
            let bytes = TextEnvelope {
                packet_number: number,
                sender_name: "remote",
                sender_host: "remote-host",
                encoding: TextEncoding::Ascii,
                payload: TextPayload::Message {
                    body: "fixture",
                    request_ack: false,
                },
            }
            .encode()
            .unwrap();
            let result = inbox
                .receive(Duration::ZERO, ingress, Some(peer), &bytes)
                .unwrap();
            assert_eq!(result.disposition, ReceiveDisposition::Accepted);
        }
        TextBatch {
            received: std::iter::from_fn(|| inbox.pop()).collect(),
            completed: vec![
                (message_id(1), SendStatus::AckMatched),
                (message_id(2), SendStatus::SentWithoutAck),
            ],
        }
    }

    fn message_id(sequence: u64) -> MessageId {
        MessageId {
            session: 1,
            sequence,
        }
    }

    #[test]
    fn active_owner_consumes_one_batch_per_poll_without_retaining_text() {
        let mut source = Fake::new(false, Failure::None);
        source.batch = Some(fixture_batch());
        let mut candidate = CandidateSource::new(source, Some(DiagnosticConsumer::default()));
        candidate.poll(Duration::ZERO).unwrap();
        assert_eq!(candidate.source.batch_reads, 0);
        candidate.source.ready = true;
        candidate.poll(Duration::from_secs(1)).unwrap();
        let consumer = candidate.consumer.as_ref().unwrap();
        assert_eq!(consumer.received, 2);
        assert_eq!(consumer.completed, 2);
        assert_eq!(consumer.ack_matched, 1);
        assert!(candidate.source.batch.is_none());
        candidate.poll(Duration::from_secs(2)).unwrap();
        let consumer = candidate.consumer.as_ref().unwrap();
        assert_eq!(consumer.received, 2);
        assert_eq!(consumer.completed, 2);
        assert_eq!(candidate.source.batch_reads, 2);
        candidate.stop(Duration::from_secs(3)).unwrap();
        assert!(candidate.consumer.is_none());
    }

    #[test]
    fn missing_active_batch_is_terminal_without_fallback() {
        let source = Fake::new(true, Failure::BatchMissing);
        let mut candidate = CandidateSource::new(source, Some(DiagnosticConsumer::default()));
        assert!(candidate.poll(Duration::ZERO).is_err());
        assert!(candidate.consumer.is_none());
        assert!(candidate.peers().is_none());
        assert_eq!(candidate.source.activations, 1);
        assert_eq!(candidate.source.batch_reads, 1);
        assert_eq!(candidate.source.aborts, 1);
        assert!(candidate.poll(Duration::from_secs(1)).is_err());
        assert_eq!(candidate.source.batch_reads, 1);
    }

    #[test]
    fn diagnostic_consumer_rejects_invalid_batches_without_partial_counts() {
        let mut consumer = DiagnosticConsumer::default();
        let mut batch = fixture_batch();
        batch.completed = vec![(message_id(1), SendStatus::WaitingForAck)];
        assert!(consumer.consume(batch).is_err());
        let mut batch = fixture_batch();
        let item = (message_id(1), SendStatus::AckMatched);
        batch.completed = vec![item; MAX_TEXT_CONSUME_BATCH + 1];
        assert!(consumer.consume(batch).is_err());
        let mut batch = fixture_batch();
        for _ in 0..MAX_TEXT_CONSUME_BATCH {
            batch.received.extend(fixture_batch().received);
        }
        assert!(consumer.consume(batch).is_err());
        assert_eq!(consumer.received, 0);
        assert_eq!(consumer.completed, 0);
        assert_eq!(consumer.ack_matched, 0);
        consumer.received = usize::MAX;
        assert!(consumer.consume(fixture_batch()).is_err());
        assert_eq!(consumer.received, usize::MAX);
        assert_eq!(consumer.completed, 0);
    }

    #[test]
    fn active_poll_failure_never_reads_another_batch() {
        let source = Fake::new(true, Failure::None);
        let mut candidate = CandidateSource::new(source, Some(DiagnosticConsumer::default()));
        candidate.poll(Duration::ZERO).unwrap();
        candidate.source.batch = Some(fixture_batch());
        candidate.source.failure = Failure::Poll;
        candidate
            .source
            .closed_batches
            .push_back(vec![(message_id(1), SendStatus::OutcomeUnknown)]);
        let error = candidate.poll(Duration::from_secs(1)).unwrap_err();
        assert_eq!(error.to_string(), "synthetic poll failure");
        assert_eq!(candidate.source.closed_reads, 2);
        assert_eq!(candidate.source.batch_reads, 1);
        assert!(candidate.source.batch.is_none());
        assert!(candidate.consumer.is_none());
        assert_eq!(candidate.source.aborts, 1);
        assert!(candidate.peers().is_none());
    }

    #[test]
    fn active_stop_drains_multiple_closed_batches_once() {
        let mut candidate = CandidateSource::new(
            Fake::new(true, Failure::None),
            Some(DiagnosticConsumer::default()),
        );
        candidate.poll(Duration::ZERO).unwrap();
        for chunk in [1..=32, 33..=33] {
            candidate.source.closed_batches.push_back(
                chunk
                    .map(|id| (message_id(id), SendStatus::CancelledUnsent))
                    .collect(),
            );
        }
        candidate.stop(Duration::from_secs(1)).unwrap();
        assert_eq!(candidate.source.closed_reads, 3);
        assert!(candidate.source.closed_batches.is_empty());
        assert!(candidate.consumer.is_none());
        candidate.stop(Duration::from_secs(2)).unwrap();
        candidate.abort();
        assert_eq!(candidate.source.closed_reads, 3);
        assert_eq!(candidate.source.stops, 1);
    }

    #[test]
    fn stop_failure_still_drains_closed_results_and_preserves_error() {
        let mut candidate = CandidateSource::new(
            Fake::new(true, Failure::Stop),
            Some(DiagnosticConsumer::default()),
        );
        candidate.poll(Duration::ZERO).unwrap();
        candidate
            .source
            .closed_batches
            .push_back(vec![(message_id(1), SendStatus::OutcomeUnknown)]);
        let error = candidate.stop(Duration::from_secs(1)).unwrap_err();
        assert_eq!(error.to_string(), "synthetic stop failure");
        assert_eq!(candidate.source.closed_reads, 2);
        assert!(candidate.consumer.is_none());
        assert!(candidate.peers().is_none());
    }

    #[test]
    fn partial_revocation_continues_but_total_revocation_aborts_before_live_read() {
        let mut source = Fake::new(true, Failure::None);
        source.grants = 2;
        let mut candidate = CandidateSource::new(source, Some(DiagnosticConsumer::default()));
        candidate.poll(Duration::ZERO).unwrap();
        candidate.source.grants = 1;
        candidate.poll(Duration::from_secs(1)).unwrap();
        candidate.source.grants = 0;
        candidate.source.batch = Some(fixture_batch());
        candidate
            .source
            .closed_batches
            .push_back(vec![(message_id(1), SendStatus::OutcomeUnknown)]);
        let error = candidate.poll(Duration::from_secs(2)).unwrap_err();
        assert_eq!(error.to_string(), "text candidate authorization lost");
        assert_eq!(candidate.source.batch_reads, 2);
        assert_eq!(candidate.source.closed_reads, 2);
        assert_eq!(candidate.source.aborts, 1);
        assert!(candidate.source.batch.is_none());
        assert!(candidate.consumer.is_none());
        assert!(candidate.peers().is_none());
        assert!(candidate.poll(Duration::from_secs(3)).is_err());
        assert_eq!(candidate.source.activations, 1);
    }

    #[test]
    fn closed_drain_rejects_invalid_status_and_unbounded_results() {
        for batch in [
            vec![(message_id(1), SendStatus::WaitingForAck)],
            vec![(message_id(1), SendStatus::AckMatched); MAX_TEXT_CONSUME_BATCH + 1],
            vec![(message_id(1), SendStatus::AckMatched); MAX_TEXT_CONSUME_BATCH],
        ] {
            let mut source = Fake::new(true, Failure::None);
            let expected_reads = if batch.len() == MAX_TEXT_CONSUME_BATCH {
                MAX_SEND_RECORDS.div_ceil(MAX_TEXT_CONSUME_BATCH) + 1
            } else {
                1
            };
            source.closed_batches = VecDeque::from(vec![batch; expected_reads]);
            let mut candidate = CandidateSource::new(source, Some(DiagnosticConsumer::default()));
            candidate.poll(Duration::ZERO).unwrap();
            assert!(candidate.stop(Duration::from_secs(1)).is_err());
            assert_eq!(candidate.source.closed_reads, expected_reads);
            assert!(candidate.consumer.is_none());
            assert!(candidate.peers().is_none());
            candidate.abort();
            assert_eq!(candidate.source.closed_reads, expected_reads);
        }
    }

    fn args(values: &[&str]) -> Vec<OsString> {
        values.iter().map(|value| OsString::from(*value)).collect()
    }

    fn explicit() -> Vec<OsString> {
        args(&[
            "--foreground",
            "--text-candidate",
            "12",
            "192.0.2.1/24",
            "dedicated-local",
            "local-host",
            "--ack-plaintext",
            "--confirm-isolated-network",
            "--confirm-no-legacy-identity",
            "--peer",
            "192.0.2.2:2425",
            "remote",
            "remote-host",
        ])
    }

    #[test]
    fn explicit_candidate_preserves_exact_keys_but_is_not_a_public_startup() {
        let mut input = explicit();
        input.extend(args(&["--peer", "192.0.2.3:2425", "other", "other-host"]));
        let config = TextCandidateConfig::parse(&input).unwrap();
        assert_eq!(config.selection.index, 12);
        assert_eq!(config.selection.address, Ipv4Addr::new(192, 0, 2, 1));
        assert_eq!(config.selection.prefix, 24);
        assert_eq!(config.name, "dedicated-local");
        assert_eq!(config.host, "local-host");
        assert_eq!(
            config.allowlist,
            vec![
                PeerKey {
                    interface_scope: 12,
                    endpoint: "192.0.2.2:2425".parse().unwrap(),
                    sender_name: b"remote".to_vec(),
                    sender_host: b"remote-host".to_vec(),
                },
                PeerKey {
                    interface_scope: 12,
                    endpoint: "192.0.2.3:2425".parse().unwrap(),
                    sender_name: b"other".to_vec(),
                    sender_host: b"other-host".to_vec(),
                },
            ]
        );
        assert!(Startup::parse(&input).is_none());
        assert!(Action::parse(&input).is_none());
        assert!(TextCandidateConfig::parse(&args(&["--foreground"])).is_none());
    }

    #[test]
    fn rejects_missing_confirmation_background_and_legacy_alias_options() {
        for (position, invalid) in [
            (0, "--background"),
            (1, "--discover"),
            (2, "0"),
            (3, "127.0.0.1/24"),
            (4, "alias with space"),
            (5, "host:bad"),
            (6, "--yes"),
            (7, "--yes"),
            (8, "--confirm-new-namespace"),
            (9, "--allow"),
            (11, "remote:bad"),
            (12, "*"),
        ] {
            let mut input = explicit();
            input[position] = invalid.into();
            assert!(TextCandidateConfig::parse(&input).is_none());
        }
        for length in 0..explicit().len() {
            assert!(TextCandidateConfig::parse(&explicit()[..length]).is_none());
        }
    }

    #[test]
    fn rejects_noncanonical_outside_local_and_broadcast_peers() {
        for invalid in [
            "192.0.2.1:2425",
            "192.0.2.0:2425",
            "192.0.2.255:2425",
            "192.0.3.2:2425",
            "192.0.2.2:0",
            "192.0.2.2:02425",
            "192.0.2.2",
            "[::1]:2425",
        ] {
            let mut input = explicit();
            input[10] = invalid.into();
            assert!(TextCandidateConfig::parse(&input).is_none());
        }
    }

    #[test]
    fn allowlist_is_bounded_and_duplicate_exact_keys_are_rejected() {
        let mut duplicate = explicit();
        duplicate.extend_from_slice(&explicit()[9..]);
        assert!(TextCandidateConfig::parse(&duplicate).is_none());
        let mut input = explicit()[..9].to_vec();
        for index in 0..MAX_AUTHORIZED_PEERS {
            input.extend([
                OsString::from("--peer"),
                OsString::from(format!("192.0.2.{}:2425", index + 2)),
                OsString::from("remote"),
                OsString::from("remote-host"),
            ]);
        }
        assert_eq!(
            TextCandidateConfig::parse(&input).unwrap().allowlist.len(),
            MAX_AUTHORIZED_PEERS
        );
        input.extend(args(&["--peer", "192.0.2.200:2425", "extra", "extra-host"]));
        assert!(TextCandidateConfig::parse(&input).is_none());
    }
}
