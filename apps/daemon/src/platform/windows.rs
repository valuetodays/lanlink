use crate::STOP;
use crate::discovery::{DiscoveryOwner, Source};
#[cfg(test)]
use crate::session::PeerFixture;
use crate::session::{Progress, Session, Transport, UsersOwner};
use crate::text_delivery::connection::Endpoint;
use lanlink_core::peer_table::PeerTable;
use lanlink_core::subscriptions::Hub;
use lanlink_ipc::windows::PipeServer;
use std::io;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
}

extern "system" fn stop_handler(event: u32) -> i32 {
    // CTRL_C_EVENT / CTRL_BREAK_EVENT. Other console events retain default
    // OS processing; forced close is recovered by kernel handle release.
    if event == 0 || event == 1 {
        STOP.store(true, Ordering::Relaxed);
        return 1;
    }
    0
}

pub fn prepare(background: bool) -> io::Result<()> {
    // CLI launches background mode with DETACHED_PROCESS; cancellation is IPC.
    if background {
        return Ok(());
    }
    // SAFETY: static callback has the documented ABI and writes only an atomic.
    if unsafe { SetConsoleCtrlHandler(stop_handler, 1) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

const MAX_CONNECTIONS: usize = 32;

impl Transport for PipeServer {
    const DRAIN: bool = true;

    fn poll_read(&mut self, buffer: &mut [u8]) -> io::Result<Option<usize>> {
        PipeServer::poll_read(self, buffer)
    }

    fn poll_write(&mut self, buffer: &[u8]) -> io::Result<Option<usize>> {
        PipeServer::poll_write(self, buffer)
    }
}

enum Slot {
    Accept(PipeServer),
    Connected(Session<PipeServer>),
}

pub struct Instance {
    // Every handle remains owned until shutdown, including the first instance.
    // A connected slot owns its pending operations and session.
    slots: Vec<Option<Slot>>,
    pub(super) hub: Hub,
    users: UsersOwner,
    #[cfg(test)]
    peer_fixture: PeerFixture,
    fixture_tick: Option<Instant>,
}

impl Instance {
    pub fn acquire(namespace: &str) -> io::Result<Self> {
        let first = PipeServer::acquire(namespace)?;
        let mut slots = Vec::with_capacity(MAX_CONNECTIONS);
        for _ in 1..MAX_CONNECTIONS {
            slots.push(Some(Slot::Accept(first.additional()?)));
        }
        slots.push(Some(Slot::Accept(first)));
        Ok(Self {
            slots,
            hub: Hub::default(),
            users: UsersOwner::default(),
            #[cfg(test)]
            peer_fixture: PeerFixture::default(),
            fixture_tick: (std::env::var_os("LANLINK_TEST_FIXTURE_EVENTS").as_deref()
                == Some(std::ffi::OsStr::new("1")))
            .then(Instant::now),
        })
    }

    #[cfg(test)]
    pub fn install_snapshot_fixture(&mut self, table: lanlink_core::peer_table::PeerTable) {
        self.peer_fixture.install(table);
    }

    #[cfg(test)]
    pub fn snapshot_active(&self) -> bool {
        self.users.fixture_active()
    }

    #[cfg(test)]
    pub fn poll(&mut self) -> io::Result<()> {
        self.poll_sessions(None, None)
    }

    pub fn poll_discovery(
        &mut self,
        discovery: &mut DiscoveryOwner<impl Source>,
    ) -> io::Result<bool> {
        if STOP.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let revoked = discovery.poll(&mut self.hub);
        self.poll_sessions(discovery.peers(), None)?;
        Ok(revoked)
    }

    pub(super) fn probe_text(&mut self) {
        for slot in self.slots.iter_mut().flatten() {
            if let Slot::Connected(session) = slot {
                session.probe_text();
            }
        }
    }

    pub(super) fn poll_sessions(
        &mut self,
        peers: Option<&PeerTable>,
        bound: Option<Endpoint<'_>>,
    ) -> io::Result<()> {
        if bound.is_none()
            && let Some(next) = self.fixture_tick
            && Instant::now() >= next
        {
            self.hub
                .publish_fixture(&"synthetic-fixture ".repeat(400))
                .map_err(|_| io::Error::other("fixture event failed"))?;
            self.fixture_tick = Some(Instant::now() + Duration::from_millis(50));
        }
        #[cfg(test)]
        let peers = peers.or_else(|| self.peer_fixture.peers());
        let mut endpoint = bound.unwrap_or(Endpoint::Ordinary(&mut self.hub, peers));
        for slot in &mut self.slots {
            if STOP.load(Ordering::Relaxed) {
                break;
            }
            let current = slot
                .take()
                .ok_or_else(|| io::Error::other("missing pipe slot"))?;
            *slot = Some(match current {
                Slot::Accept(mut pipe) => {
                    if pipe.accept()? {
                        Slot::Connected(Session::new(pipe))
                    } else {
                        Slot::Accept(pipe)
                    }
                }
                Slot::Connected(mut session) => {
                    match session.poll_using(&mut endpoint, &mut self.users) {
                        Ok(Progress::Pending) => Slot::Connected(session),
                        Ok(Progress::Stop) => {
                            STOP.store(true, Ordering::Relaxed);
                            Slot::Connected(session)
                        }
                        Ok(Progress::Close) | Err(_) => {
                            let mut pipe = endpoint.release(session)?;
                            pipe.reset()?;
                            Slot::Accept(pipe)
                        }
                    }
                }
            });
        }
        Ok(())
    }
}
