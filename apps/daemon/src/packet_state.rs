//! Explicit offline maintenance and lifetime-bound persistent packet owner.
//! No automatic provisioning, UDP, IPC methods or text activation.
use crate::platform::Instance;
use lanlink_core::packet_journal::PersistentPacketNumbers;
#[cfg(target_os = "linux")]
use lanlink_ipc::linux::packet_state as native;
#[cfg(target_os = "windows")]
use lanlink_ipc::windows::packet_state as native;
use std::ffi::OsString;
use std::io;
use std::path::Path;

#[cfg(all(test, target_os = "linux"))]
mod private_ipc;

const JOURNAL: &str = "numbers.v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Initialize,
    Check,
    Reserve,
}

impl Action {
    pub fn parse(args: &[OsString]) -> Option<Self> {
        match args {
            [command, confirm]
                if command == "--initialize-packet-state"
                    && confirm == "--confirm-new-namespace" =>
            {
                Some(Self::Initialize)
            }
            [command] if command == "--check-packet-state" => Some(Self::Check),
            [command] if command == "--reserve-packet-state" => Some(Self::Reserve),
            _ => None,
        }
    }
}

// The directory must have been exclusively created by this explicit operation.
// No cleanup or repair after partial provisioning: leave history unavailable.
fn provision_at(_instance: &mut Instance, directory: &Path) -> io::Result<()> {
    PersistentPacketNumbers::provision_verified(
        &directory.join(JOURNAL),
        native::verify_journal_file,
    )
}

fn inspect_at(_instance: &mut Instance, directory: &Path) -> io::Result<()> {
    PersistentPacketNumbers::inspect_verified(&directory.join(JOURNAL), native::verify_journal_file)
}

/// The borrow prevents the daemon ownership guard from being dropped or
/// independently reused while a journal owner is alive.
struct PacketOwner<'a> {
    numbers: PersistentPacketNumbers,
    _instance: &'a mut Instance,
}

impl<'a> PacketOwner<'a> {
    fn recover(instance: &'a mut Instance, directory: &Path) -> io::Result<Self> {
        let numbers = PersistentPacketNumbers::open_verified(
            &directory.join(JOURNAL),
            native::verify_journal_file,
        )?;
        Ok(Self {
            numbers,
            _instance: instance,
        })
    }

    fn allocate(&mut self) -> io::Result<u32> {
        self.numbers.allocate()
    }
}

// Transfer the recovered journal without releasing the same Instance.
// Rust drops fields in declaration order: source (journal) before Instance.
#[cfg(any(test, target_os = "linux"))]
pub(super) struct CandidateOwner<S> {
    source: S,
    instance: Instance,
}

#[cfg(any(test, target_os = "linux"))]
pub(super) fn recover_candidate_at<S>(
    mut instance: Instance,
    directory: &Path,
    bind: impl FnOnce(PersistentPacketNumbers) -> io::Result<S>,
) -> io::Result<CandidateOwner<S>> {
    let PacketOwner {
        numbers,
        _instance: _,
    } = PacketOwner::recover(&mut instance, directory)?;
    let source = bind(numbers)?;
    Ok(CandidateOwner { source, instance })
}

// The internal native path always uses the canonical owner and verified
// directory, never an externally supplied path or automatic initialization.
#[cfg(any(test, target_os = "linux"))]
pub(super) fn recover_candidate<S>(
    bind: impl FnOnce(PersistentPacketNumbers) -> io::Result<S>,
) -> io::Result<CandidateOwner<S>> {
    let instance = Instance::acquire("v1")?;
    let directory = native::verify_packet_state_directory()?;
    recover_candidate_at(instance, &directory, bind)
}

#[cfg(target_os = "linux")]
pub(super) fn open_text(
    config: crate::text_config::TextCandidateConfig,
) -> io::Result<crate::text_delivery::TextService> {
    let bound = recover_candidate(|numbers| crate::text_config::bind_source(config, numbers))?;
    crate::text_delivery::TextService::from_pending(bound.instance, bound.source)
}

// Consume the owner so every return (including IPC failure) drops the source
// before Instance. A revoked explicit candidate is terminal, not fallback.
#[cfg(test)]
pub(super) fn run_candidate_until<S: crate::discovery::Source>(
    mut owner: CandidateOwner<crate::discovery::DiscoveryOwner<S>>,
    stop: &std::sync::atomic::AtomicBool,
) -> io::Result<()> {
    crate::run_until(stop, || {
        if owner.instance.poll_discovery(&mut owner.source)? {
            return Err(io::Error::other("text candidate revoked"));
        }
        Ok(())
    })?;
    owner.source.stop()
}

pub fn execute(action: Action) -> io::Result<()> {
    // Exactly the production IPC ownership namespace, even though maintenance
    // itself is local and does not start the server polling loop.
    let mut instance = Instance::acquire("v1")?;
    match action {
        Action::Initialize => {
            let directory = native::create_packet_state_directory()?;
            provision_at(&mut instance, &directory)?;
        }
        Action::Check => {
            let directory = native::verify_packet_state_directory()?;
            inspect_at(&mut instance, &directory)?;
        }
        Action::Reserve => {
            let directory = native::verify_packet_state_directory()?;
            let mut owner = PacketOwner::recover(&mut instance, &directory)?;
            // Diagnostic operation deliberately burns a reserved range;
            // no packet is emitted. Never expose the owner without the guard.
            owner.allocate()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lanlink_core::packet_journal::RESERVATION_SIZE;
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Fixture {
        directory: PathBuf,
        namespace: String,
    }

    impl Fixture {
        fn new() -> Self {
            let namespace = format!(
                "packet-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            );
            let directory = std::env::temp_dir().join(format!("lanlink-{namespace}"));
            native::create_fixture_directory(&directory).unwrap();
            Self {
                directory,
                namespace,
            }
        }

        fn acquire(&self) -> Instance {
            Instance::acquire(&self.namespace).unwrap()
        }

        fn journal(&self) -> PathBuf {
            self.directory.join(JOURNAL)
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }

    #[test]
    fn maintenance_arguments_are_exclusive_and_explicit() {
        let parse = |values: &[&str]| {
            Action::parse(
                &values
                    .iter()
                    .copied()
                    .map(OsString::from)
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(parse(&["--initialize-packet-state"]), None);
        assert_eq!(
            parse(&["--initialize-packet-state", "--confirm-new-namespace"]),
            Some(Action::Initialize)
        );
        assert_eq!(parse(&["--check-packet-state"]), Some(Action::Check));
        assert_eq!(parse(&["--reserve-packet-state"]), Some(Action::Reserve));
        assert_eq!(parse(&["--foreground", "--reserve-packet-state"]), None);
    }

    #[test]
    fn explicit_initialization_and_read_only_inspection() {
        let fixture = Fixture::new();
        let mut instance = fixture.acquire();
        assert!(inspect_at(&mut instance, &fixture.directory).is_err());
        assert!(!fixture.journal().exists());
        provision_at(&mut instance, &fixture.directory).unwrap();
        let initial = fs::read(fixture.journal()).unwrap();
        assert!(provision_at(&mut instance, &fixture.directory).is_err());
        inspect_at(&mut instance, &fixture.directory).unwrap();
        assert_eq!(fs::read(fixture.journal()).unwrap(), initial);
        assert!(Instance::acquire(&fixture.namespace).is_err());
        {
            let mut owner = PacketOwner::recover(&mut instance, &fixture.directory).unwrap();
            assert_eq!(owner.allocate().unwrap(), 1);
        }
        // Dropping a packet owner does not release the daemon owner.
        assert!(Instance::acquire(&fixture.namespace).is_err());
        drop(instance);
        let mut next = fixture.acquire();
        let mut owner = PacketOwner::recover(&mut next, &fixture.directory).unwrap();
        assert_eq!(owner.allocate().unwrap(), RESERVATION_SIZE + 1);
    }

    #[test]
    fn rejected_persistent_bind_burns_range_but_keeps_instance_owned() {
        let fixture = Fixture::new();
        let mut instance = fixture.acquire();
        provision_at(&mut instance, &fixture.directory).unwrap();
        let owner = PacketOwner::recover(&mut instance, &fixture.directory).unwrap();
        let PacketOwner { numbers, _instance } = owner;
        assert!(
            lanlink_network::discovery_session::DiscoverySession::bind_persistent(
                &[],
                b"local",
                b"host",
                numbers,
            )
            .is_err()
        );
        assert!(Instance::acquire(&fixture.namespace).is_err());
        let mut next = PacketOwner::recover(_instance, &fixture.directory).unwrap();
        assert_eq!(next.allocate().unwrap(), RESERVATION_SIZE + 1);
    }

    #[test]
    fn candidate_handoff_keeps_same_instance_and_journal_until_source_drop() {
        use std::cell::Cell;
        use std::rc::Rc;

        struct SourceProbe {
            numbers: PersistentPacketNumbers,
            namespace: String,
            held_on_drop: Rc<Cell<bool>>,
        }

        impl Drop for SourceProbe {
            fn drop(&mut self) {
                self.held_on_drop
                    .set(Instance::acquire(&self.namespace).is_err());
            }
        }

        let fixture = Fixture::new();
        let mut instance = fixture.acquire();
        provision_at(&mut instance, &fixture.directory).unwrap();
        let held_on_drop = Rc::new(Cell::new(false));
        let mut candidate = recover_candidate_at(instance, &fixture.directory, |numbers| {
            assert!(Instance::acquire(&fixture.namespace).is_err());
            Ok(SourceProbe {
                numbers,
                namespace: fixture.namespace.clone(),
                held_on_drop: Rc::clone(&held_on_drop),
            })
        })
        .unwrap();
        assert_eq!(candidate.source.numbers.allocate().unwrap(), 1);
        assert!(Instance::acquire(&fixture.namespace).is_err());
        assert!(PersistentPacketNumbers::open(&fixture.journal()).is_err());
        drop(candidate);
        assert!(held_on_drop.get());
        let mut instance = fixture.acquire();
        let mut recovered = PacketOwner::recover(&mut instance, &fixture.directory).unwrap();
        assert_eq!(recovered.allocate().unwrap(), RESERVATION_SIZE + 1);
    }

    #[test]
    fn candidate_bind_failure_burns_reservation_and_releases_instance() {
        let fixture = Fixture::new();
        let mut instance = fixture.acquire();
        provision_at(&mut instance, &fixture.directory).unwrap();
        let result = recover_candidate_at(instance, &fixture.directory, |mut numbers| {
            assert!(Instance::acquire(&fixture.namespace).is_err());
            assert_eq!(numbers.allocate().unwrap(), 1);
            Err::<(), _>(io::Error::other("synthetic bind failure"))
        });
        assert!(result.is_err());
        let mut instance = fixture.acquire();
        let mut recovered = PacketOwner::recover(&mut instance, &fixture.directory).unwrap();
        assert_eq!(recovered.allocate().unwrap(), RESERVATION_SIZE + 1);
    }

    #[test]
    fn candidate_missing_history_never_provisions_or_invokes_binder() {
        let fixture = Fixture::new();
        let instance = fixture.acquire();
        let mut invoked = false;
        let result = recover_candidate_at(instance, &fixture.directory, |_| {
            invoked = true;
            Ok(())
        });
        assert!(result.is_err());
        assert!(!invoked);
        assert!(!fixture.journal().exists());
        drop(fixture.acquire());
    }

    #[test]
    fn candidate_loop_stops_or_aborts_same_owned_source_and_releases_history() {
        use crate::discovery::{DiscoveryOwner, Source};
        use lanlink_core::peer_table::{PeerChange, PeerPolicy, PeerTable};
        use std::cell::Cell;
        use std::sync::atomic::AtomicBool;

        struct LoopProbe<'a> {
            numbers: PersistentPacketNumbers,
            table: PeerTable,
            stop: &'a AtomicBool,
            fail: bool,
            stops: &'a Cell<usize>,
            aborts: &'a Cell<usize>,
        }

        impl Source for LoopProbe<'_> {
            fn poll(&mut self, _: Duration) -> io::Result<Vec<PeerChange>> {
                assert_eq!(self.numbers.allocate().unwrap(), 1);
                if self.fail {
                    return Err(io::Error::other("synthetic poll failure"));
                }
                self.stop.store(true, Ordering::Relaxed);
                Ok(Vec::new())
            }

            fn peers(&self) -> Option<&PeerTable> {
                Some(&self.table)
            }

            fn stop(&mut self, _: Duration) -> io::Result<()> {
                self.stops.set(self.stops.get() + 1);
                Ok(())
            }

            fn abort(&mut self) {
                self.aborts.set(self.aborts.get() + 1);
            }
        }

        for (cancel_before_poll, fail) in [(true, false), (false, false), (false, true)] {
            let fixture = Fixture::new();
            let mut instance = fixture.acquire();
            provision_at(&mut instance, &fixture.directory).unwrap();
            let stop = AtomicBool::new(cancel_before_poll);
            let stops = Cell::new(0);
            let aborts = Cell::new(0);
            let owner = recover_candidate_at(instance, &fixture.directory, |numbers| {
                let source = LoopProbe {
                    numbers,
                    table: PeerTable::new(PeerPolicy::default()).unwrap(),
                    stop: &stop,
                    fail,
                    stops: &stops,
                    aborts: &aborts,
                };
                Ok(DiscoveryOwner::new(Some(source)))
            })
            .unwrap();
            assert_eq!(run_candidate_until(owner, &stop).is_err(), fail);
            assert_eq!(stops.get(), usize::from(!cancel_before_poll && !fail));
            assert_eq!(aborts.get(), usize::from(cancel_before_poll || fail));
            let mut instance = fixture.acquire();
            let mut recovered = PacketOwner::recover(&mut instance, &fixture.directory).unwrap();
            assert_eq!(recovered.allocate().unwrap(), RESERVATION_SIZE + 1);
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires private E3c2 Linux network and mount namespace fixture"]
    fn native_candidate_process_in_private_namespace() {
        use std::net::{Ipv4Addr, UdpSocket};
        use std::os::unix::fs::MetadataExt;

        // Refuse before provisioning or binding, even when an exact ignored
        // test is invoked directly on an ordinary machine.
        for (kind, expected, host) in [
            ("net", "LANLINK_E3C_NETNS", "LANLINK_E3C_HOST_NETNS"),
            ("mnt", "LANLINK_E3C_MNTNS", "LANLINK_E3C_HOST_MNTNS"),
        ] {
            let expected = std::env::var(expected).expect("E3c private namespace required");
            let host = std::env::var(host).expect("E3c private namespace required");
            let current = fs::read_link(format!("/proc/self/ns/{kind}")).unwrap();
            assert_ne!(expected, host);
            assert_eq!(current.to_str(), Some(expected.as_str()));
        }
        let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap();
        assert!(!mounts.lines().any(|line| {
            line.split(" - ")
                .next()
                .unwrap()
                .split_whitespace()
                .any(|field| field.starts_with("shared:"))
        }));
        assert!(mounts.lines().any(|line| {
            line.split_once(" - ").is_some_and(|(left, right)| {
                left.split_whitespace().nth(4) == Some("/tmp")
                    && right.split_whitespace().next() == Some("tmpfs")
            })
        }));
        assert_eq!(std::env::temp_dir(), Path::new("/tmp"));
        let tmp = fs::symlink_metadata("/tmp").unwrap();
        assert!(tmp.is_dir());
        assert_eq!(tmp.uid(), 0);
        assert_eq!(tmp.mode() & 0o7777, 0o1777);
        let routes = fs::read_to_string("/proc/net/route").unwrap();
        assert!(
            !routes
                .lines()
                .skip(1)
                .any(|row| row.split_whitespace().nth(1) == Some("00000000"))
        );
        let rows = lanlink_network::snapshot().unwrap();
        let mut addresses: Vec<_> = rows
            .iter()
            .map(|row| row.interface.selection.address)
            .collect();
        addresses.sort();
        assert_eq!(
            addresses,
            [
                Ipv4Addr::LOCALHOST,
                Ipv4Addr::new(192, 0, 2, 1),
                Ipv4Addr::new(198, 51, 100, 1),
            ]
        );
        let chosen = rows
            .iter()
            .find(|row| row.interface.selection.address == Ipv4Addr::new(192, 0, 2, 1))
            .unwrap()
            .interface
            .selection;
        let excluded = rows
            .iter()
            .find(|row| row.interface.selection.address == Ipv4Addr::new(198, 51, 100, 1))
            .unwrap()
            .interface
            .selection;
        assert_eq!((chosen.prefix, excluded.prefix), (24, 24));
        assert_ne!(chosen.index, excluded.index);

        let scenario = std::env::var("LANLINK_E3C_SCENARIO").unwrap();
        let ipc = match scenario.as_str() {
            "ipc-client" | "ipc-revoke-client" => {
                private_ipc::client(chosen.index, scenario == "ipc-revoke-client");
                return;
            }
            "ipc-check" | "ipc-finish" => {
                private_ipc::after_client_loss(chosen.index, scenario == "ipc-finish");
                return;
            }
            "ipc" | "ipc-revoke" | "ipc-kill" | "desktop" | "cli" => true,
            "normal" | "revoke" | "crash" | "recover" => false,
            _ => panic!("unknown private scenario"),
        };

        // Only the two crash/recovery processes share this fixed fixture,
        // after the private network and tmpfs guards above have passed.
        let fixture = if matches!(scenario.as_str(), "crash" | "recover") {
            let namespace = "packet-e3c-crash".to_owned();
            let directory = std::env::temp_dir().join(format!("lanlink-{namespace}"));
            if scenario == "crash" {
                native::create_fixture_directory(&directory).unwrap();
            }
            Fixture {
                directory,
                namespace,
            }
        } else {
            let mut fixture = Fixture::new();
            if matches!(scenario.as_str(), "desktop" | "cli") {
                // Unmodified Desktop and CLI use v1. Only expose it in
                // the fresh private tmpfs, with a separate fixture journal.
                assert!(!Path::new("/tmp/lanlink-0").try_exists().unwrap());
                fixture.namespace = "v1".to_owned();
            } else if ipc {
                fixture.namespace = private_ipc::NAMESPACE.to_owned();
            }
            fixture
        };
        let mut instance = fixture.acquire();
        // The second process is recovery-only; never recreate missing history.
        if scenario == "recover" {
            inspect_at(&mut instance, &fixture.directory).unwrap();
        } else {
            provision_at(&mut instance, &fixture.directory).unwrap();
        }
        let index = chosen.index.to_string();
        let args: Vec<_> = [
            "--foreground",
            "--text-candidate",
            &index,
            "192.0.2.1/24",
            "fixture",
            "host",
            "--ack-plaintext",
            "--confirm-isolated-network",
            "--confirm-no-legacy-identity",
            "--peer",
            "192.0.2.2:2425",
            "allowed",
            "host",
        ]
        .into_iter()
        .map(OsString::from)
        .collect();
        assert!(!crate::STOP.load(Ordering::Relaxed));
        crate::platform::prepare(false).unwrap();
        let result = if ipc {
            private_ipc::serve(instance, &fixture.directory, &args, scenario != "ipc")
        } else {
            crate::text_candidate::run_private_fixture(
                instance,
                &fixture.directory,
                &args,
                &crate::STOP,
            )
        };
        assert_ne!(scenario, "crash", "crash fixture returned before SIGKILL");
        if scenario == "revoke" {
            assert_eq!(result.unwrap_err().to_string(), "text candidate revoked");
            assert!(!crate::STOP.load(Ordering::Relaxed));
        } else {
            result.unwrap();
            assert!(crate::STOP.load(Ordering::Relaxed));
        }
        // Real port and both owners must be released even though this process
        // remains alive. Reopening the journal must burn the old reservation.
        let port = UdpSocket::bind("0.0.0.0:2425").unwrap();
        drop(port);
        let mut instance = fixture.acquire();
        let mut recovered = PacketOwner::recover(&mut instance, &fixture.directory).unwrap();
        let expected = if scenario == "recover" {
            RESERVATION_SIZE * 2 + 1
        } else {
            RESERVATION_SIZE + 1
        };
        assert_eq!(recovered.allocate().unwrap(), expected);
        if ipc {
            println!("[PASS] B2c2 {scenario} stopped, port released and journal resumed at 4097");
        } else if scenario == "revoke" {
            println!("[PASS] E3c2b1 candidate revoked and owners recovered");
        } else if scenario == "recover" {
            println!("[PASS] E3c2b2 recovered candidate stopped and owners recovered");
        } else {
            println!("[PASS] E3c2a candidate stopped and owners recovered");
        }
    }

    #[test]
    fn corrupt_missing_or_linked_history_is_not_recreated() {
        let fixture = Fixture::new();
        let mut instance = fixture.acquire();
        provision_at(&mut instance, &fixture.directory).unwrap();
        let link = fixture.directory.join("alias");
        fs::hard_link(fixture.journal(), &link).unwrap();
        assert!(PacketOwner::recover(&mut instance, &fixture.directory).is_err());
        fs::remove_file(link).unwrap();
        fs::write(fixture.journal(), b"broken").unwrap();
        assert!(PacketOwner::recover(&mut instance, &fixture.directory).is_err());
        assert_eq!(fs::read(fixture.journal()).unwrap(), b"broken");
        fs::remove_file(fixture.journal()).unwrap();
        assert!(PacketOwner::recover(&mut instance, &fixture.directory).is_err());
        assert!(!fixture.journal().exists());
    }

    #[test]
    fn packet_owner_child_fixture() {
        let Some(namespace) = std::env::var_os("LANLINK_TEST_PACKET_OWNER_NAMESPACE") else {
            return;
        };
        let directory = PathBuf::from(std::env::var_os("LANLINK_TEST_PACKET_OWNER_DIR").unwrap());
        let mut instance = Instance::acquire(namespace.to_str().unwrap()).unwrap();
        let mut owner = PacketOwner::recover(&mut instance, &directory).unwrap();
        assert_eq!(owner.allocate().unwrap(), 1);
        println!("PACKET_OWNER_READY");
        io::stdout().flush().unwrap();
        let mut line = String::new();
        io::stdin().read_line(&mut line).unwrap();
    }

    struct ChildGuard(Child);

    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn process_kill_releases_both_owners_without_reuse() {
        let fixture = Fixture::new();
        {
            let mut instance = fixture.acquire();
            provision_at(&mut instance, &fixture.directory).unwrap();
        }
        let mut child = ChildGuard(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "packet_state::tests::packet_owner_child_fixture",
                    "--nocapture",
                ])
                .env("LANLINK_TEST_PACKET_OWNER_NAMESPACE", &fixture.namespace)
                .env("LANLINK_TEST_PACKET_OWNER_DIR", &fixture.directory)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let stdout = child.0.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if line.ends_with("PACKET_OWNER_READY") {
                    let _ = tx.send(());
                }
            }
        });
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(Instance::acquire(&fixture.namespace).is_err());
        child.0.kill().unwrap();
        assert!(!child.0.wait().unwrap().success());
        let mut instance = fixture.acquire();
        let mut owner = PacketOwner::recover(&mut instance, &fixture.directory).unwrap();
        assert_eq!(owner.allocate().unwrap(), RESERVATION_SIZE + 1);
    }
}
