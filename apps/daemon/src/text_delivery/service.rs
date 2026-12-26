//! Single-owner native loop. No startup flag or authorizing IPC method.
use super::connection::Endpoint;
use super::*;
use crate::platform::Instance;
use std::time::Instant;

enum Stage {
    Fresh,
    Started,
    Revoked,
}

pub struct TextService {
    owner: TextOwner,
    instance: Instance,
    start: Instant,
    stage: Stage,
}

impl TextService {
    /// Acquire the local endpoint before preparing any Network resources.
    /// The caller must supply an independently authorized pending source.
    pub fn acquire(
        namespace: &str,
        prepare: impl FnOnce() -> io::Result<DiscoverySession>,
    ) -> io::Result<Self> {
        let instance = Instance::acquire(namespace)?;
        let source = prepare()?;
        Self::from_pending(instance, source)
    }

    // Keep the same IPC guard across journal recovery, bind and service life.
    pub(crate) fn from_pending(
        mut instance: Instance,
        source: DiscoverySession,
    ) -> io::Result<Self> {
        let owner = TextOwner::pending(source, instance.take_hub())?;
        Ok(Self {
            owner,
            instance,
            start: Instant::now(),
            stage: Stage::Fresh,
        })
    }

    /// True once on terminal revocation. Retain local control, never retry
    /// or switch to an ordinary endpoint. A platform error ends the loop.
    pub fn poll(&mut self) -> io::Result<bool> {
        let owner = &mut self.owner;
        let stage = &mut self.stage;
        let was_revoked = matches!(stage, Stage::Revoked);
        let start = self.start;
        let result = self.instance.poll_bound(move || {
            if !matches!(stage, Stage::Revoked) {
                let valid = match owner.poll(start.elapsed()) {
                    Ok(changes) if owner.peers().is_some() => owner.with_hub(|hub| {
                        changes
                            .iter()
                            .all(|change| hub.publish_peer(change).is_ok())
                    })?,
                    _ => false,
                };
                if valid {
                    *stage = Stage::Started;
                } else {
                    owner.abort();
                    owner.with_hub(Hub::invalidate_subscriptions)?;
                    *stage = Stage::Revoked;
                }
            }
            Ok(Endpoint::Bound(owner, start.elapsed()))
        });
        if let Err(error) = result {
            self.owner.abort();
            self.stage = Stage::Revoked;
            return Err(error);
        }
        Ok(!was_revoked && matches!(self.stage, Stage::Revoked))
    }

    pub fn stop(mut self) -> io::Result<()> {
        match self.stage {
            Stage::Started => self.owner.stop(self.start.elapsed()),
            Stage::Fresh | Stage::Revoked => {
                self.owner.abort();
                Ok(())
            }
        }
    }
}

// Exercise native transport and real delivery bookkeeping without UDP.
// A fixture cannot queue a send or authorize an actual peer.
#[cfg(test)]
pub(crate) fn run_fixture(
    mut instance: Instance,
    mut next_batch: impl FnMut() -> Vec<TextEventData>,
) -> io::Result<()> {
    use lanlink_core::text_send::SendStatus;

    let shared = Arc::new(Mutex::new(State::pending(instance.take_hub())));
    let end = Instant::now() + Duration::from_secs(40);
    crate::run_until(&crate::STOP, || {
        assert!(Instant::now() < end, "text fixture deadline");
        instance.poll_bound(|| {
            let batch = next_batch();
            let mut state = shared.lock().unwrap();
            if state.availability == TextAvailability::Pending && state.observe_ready(Some(7))? {
                let id = MessageId {
                    session: 7,
                    sequence: 1,
                };
                state.complete(TextBatch {
                    received: Vec::new(),
                    completed: vec![(id, SendStatus::AckMatched)],
                })?;
            }
            for event in batch {
                assert!(state.publish(event), "lost all text consumers");
            }
            Ok(Endpoint::Fixture(&shared))
        })
    })
}

#[cfg(test)]
#[test]
fn service_excludes_duplicate_before_prepare_and_releases_on_failure() {
    let namespace = format!("test-users-{}-text-bind", std::process::id());
    let held = Instance::acquire(&namespace).unwrap();
    assert!(TextService::acquire(&namespace, || panic!("duplicate prepared")).is_err());
    drop(held);
    let failed = TextService::acquire(&namespace, || Err(io::ErrorKind::InvalidInput.into()));
    assert_eq!(failed.err().unwrap().kind(), io::ErrorKind::InvalidInput);
    let _again = Instance::acquire(&namespace).unwrap();
}
