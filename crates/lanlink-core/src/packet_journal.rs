//! P03.03B2a: bounded, append-only local packet reservation journal.
//! Only use in a trusted application-private directory. No automatic creation
//! on recovery, no truncation or repair, no network or product startup hook.
//! This detects invalid history, not hostile edits or whole-file rollback.

use crate::packet_numbers::{PacketNumberError, SharedPacketNumbers};
use std::fs::{self, File, Metadata, OpenOptions, TryLockError};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

const MAGIC: &[u8; 8] = b"LLPN0001";
const RECORD_BYTES: usize = 24;
pub const RESERVATION_SIZE: u32 = 4096;
const MAX_BYTES: u64 = (2 + u32::MAX as u64 / RESERVATION_SIZE as u64) * RECORD_BYTES as u64;

fn invalid(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Record {
    epoch: u64,
    through: u32,
}

impl Record {
    const INITIAL: Self = Self {
        epoch: 0,
        through: 0,
    };

    fn next(self, new_epoch: bool) -> io::Result<Self> {
        if self.through == u32::MAX {
            return Err(invalid("packet number space exhausted"));
        }
        let epoch = if new_epoch {
            self.epoch
                .checked_add(1)
                .ok_or_else(|| invalid("packet epoch exhausted"))?
        } else {
            self.epoch
        };
        if epoch == 0 {
            return Err(invalid("missing packet epoch"));
        }
        Ok(Self {
            epoch,
            through: self.through.saturating_add(RESERVATION_SIZE),
        })
    }

    fn encode(self) -> [u8; RECORD_BYTES] {
        let mut bytes = [0; RECORD_BYTES];
        bytes[..8].copy_from_slice(MAGIC);
        bytes[8..16].copy_from_slice(&self.epoch.to_le_bytes());
        bytes[16..20].copy_from_slice(&self.through.to_le_bytes());
        let check = checksum(&bytes[..20]);
        bytes[20..].copy_from_slice(&check.to_le_bytes());
        bytes
    }

    fn decode(bytes: &[u8; RECORD_BYTES]) -> io::Result<Self> {
        if &bytes[..8] != MAGIC {
            return Err(invalid("unknown packet journal version"));
        }
        let epoch = u64::from_le_bytes(
            bytes[8..16]
                .try_into()
                .map_err(|_| invalid("invalid packet epoch"))?,
        );
        let through = u32::from_le_bytes(
            bytes[16..20]
                .try_into()
                .map_err(|_| invalid("invalid packet watermark"))?,
        );
        if (Self { epoch, through }).encode() != *bytes {
            return Err(invalid("invalid packet journal checksum"));
        }
        Ok(Self { epoch, through })
    }
}

// FNV-1a detects accidental corruption; this is not a MAC.
fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(2_166_136_261, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(16_777_619)
    })
}

fn options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Deny deletion/rename while live and inspect reparse points themselves.
        options.share_mode(3).custom_flags(0x0020_0000);
    }
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(0x20000 | 0x800);
    }
    options
}

fn regular(metadata: &Metadata) -> io::Result<()> {
    if !metadata.file_type().is_file() {
        return Err(invalid("packet journal is not a regular file"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.mode() & 0o077 != 0 || metadata.nlink() != 1 {
            return Err(invalid("packet journal is not private"));
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return Err(invalid("packet journal reparse point"));
        }
    }
    Ok(())
}

// Explicit unlock on every successfully locked handle's terminal path.
// On Unix another descriptor (including a transient fork child before exec)
// can share the open file description after this process closes its file.
// Merely closing our descriptor need not release the flock immediately.
struct LockedFile(File);

impl LockedFile {
    fn acquire(file: File) -> io::Result<Self> {
        match file.try_lock() {
            Ok(()) => Ok(Self(file)),
            Err(TryLockError::WouldBlock) => Err(io::ErrorKind::WouldBlock.into()),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }
}

impl std::ops::Deref for LockedFile {
    type Target = File;

    fn deref(&self) -> &File {
        &self.0
    }
}

impl std::ops::DerefMut for LockedFile {
    fn deref_mut(&mut self) -> &mut File {
        &mut self.0
    }
}

impl Drop for LockedFile {
    fn drop(&mut self) {
        // No further writes or number allocations can occur. If explicit
        // unlock fails, closing the handle remains the OS cleanup fallback.
        let _ = self.0.unlock();
    }
}

/// The same opened file remains locked for the entire reservation lifetime.
/// Its caller is responsible for a trusted directory and canonical owner.
pub type VerifyFile = fn(&File) -> io::Result<()>;

fn no_extra_verification(_: &File) -> io::Result<()> {
    Ok(())
}

struct Journal {
    path: PathBuf,
    file: LockedFile,
    latest: Record,
    bytes: u64,
    verify: VerifyFile,
}

impl Journal {
    /// Provision only after an explicit externally authorized first-use
    /// decision. Never call this in response to a missing recovery file.
    fn provision(path: &Path, verify: VerifyFile) -> io::Result<()> {
        let file = options().create_new(true).open(path)?;
        regular(&file.metadata()?)?;
        let mut file = LockedFile::acquire(file)?;
        verify(&file)?;
        file.write_all(&Record::INITIAL.encode())?;
        file.sync_all()?;
        #[cfg(unix)]
        {
            let parent = path
                .parent()
                .filter(|path| !path.as_os_str().is_empty())
                .ok_or_else(|| invalid("missing packet journal parent"))?;
            File::open(parent)?.sync_all()?;
        }
        Ok(())
    }

    fn open(path: &Path, verify: VerifyFile) -> io::Result<Self> {
        regular(&fs::symlink_metadata(path)?)?;
        let file = options().open(path)?;
        regular(&file.metadata()?)?;
        let mut file = LockedFile::acquire(file)?;
        verify(&file)?;
        let bytes = file.metadata()?.len();
        if !(RECORD_BYTES as u64..=MAX_BYTES).contains(&bytes)
            || !bytes.is_multiple_of(RECORD_BYTES as u64)
        {
            return Err(invalid("invalid packet journal length"));
        }
        let mut buffer = [0; RECORD_BYTES];
        file.read_exact(&mut buffer)?;
        let mut latest = Record::decode(&buffer)?;
        if latest != Record::INITIAL {
            return Err(invalid("invalid initial packet journal record"));
        }
        for _ in 1..bytes / RECORD_BYTES as u64 {
            file.read_exact(&mut buffer)?;
            let current = Record::decode(&buffer)?;
            let expected = latest.next(current.epoch != latest.epoch)?;
            if current != expected {
                return Err(invalid("nonmonotonic packet journal"));
            }
            latest = current;
        }
        let journal = Self {
            path: path.to_owned(),
            file,
            latest,
            bytes,
            verify,
        };
        journal.check_path()?;
        Ok(journal)
    }

    // Detect missing files and ordinary metadata changes. On Unix also
    // compare device/inode. This is not a defense against hostile replacement
    // in a directory writable by an attacker.
    fn check_path(&self) -> io::Result<()> {
        let path = fs::symlink_metadata(&self.path)?;
        let opened = self.file.metadata()?;
        regular(&path)?;
        regular(&opened)?;
        (self.verify)(&self.file)?;
        if path.len() != self.bytes || opened.len() != self.bytes {
            return Err(invalid("packet journal length changed"));
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if path.dev() != opened.dev() || path.ino() != opened.ino() {
                return Err(invalid("packet journal replaced"));
            }
        }
        Ok(())
    }

    fn reserve(&mut self, new_epoch: bool) -> io::Result<(u64, u32, u32)> {
        self.check_path()?;
        let next = self.latest.next(new_epoch)?;
        let first = self
            .latest
            .through
            .checked_add(1)
            .ok_or_else(|| invalid("packet number space exhausted"))?;
        self.file.seek(SeekFrom::End(0))?;
        self.file.write_all(&next.encode())?;
        // Never expose a new range before the file reports successful sync.
        self.file.sync_all()?;
        self.bytes += RECORD_BYTES as u64;
        self.latest = next;
        self.check_path()?;
        Ok((next.epoch, first, next.through))
    }
}

/// An explicitly provisioned journal and one live shared allocator.
/// Retains the OS file lock until drop; cannot be cloned. No sockets.
pub struct PersistentPacketNumbers {
    journal: Journal,
    numbers: SharedPacketNumbers,
    failed: bool,
}

impl PersistentPacketNumbers {
    /// First-use-only provisioning; never overwrites an existing path.
    /// The caller must provide independent authority to initialize a new
    /// namespace. This API cannot infer that a missing file means first use.
    pub fn provision(path: &Path) -> io::Result<()> {
        Self::provision_verified(path, no_extra_verification)
    }

    /// Platform owner validates the actual locked handle before genesis write.
    pub fn provision_verified(path: &Path, verify: VerifyFile) -> io::Result<()> {
        Journal::provision(path, verify)
    }

    /// Validate existing history without appending or creating a record.
    pub fn inspect_verified(path: &Path, verify: VerifyFile) -> io::Result<()> {
        Journal::open(path, verify).map(|_| ())
    }

    /// Recover an existing journal and commit a new session's range before
    /// returning a usable allocator. Missing or invalid history is an error.
    pub fn open(path: &Path) -> io::Result<Self> {
        Self::open_verified(path, no_extra_verification)
    }

    /// Authenticate the locked file before replay, reservation and allocation.
    pub fn open_verified(path: &Path, verify: VerifyFile) -> io::Result<Self> {
        let mut journal = Journal::open(path, verify)?;
        let (epoch, first, last) = journal.reserve(true)?;
        let numbers = SharedPacketNumbers::new(epoch, first, last)
            .map_err(|_| invalid("invalid reserved packet range"))?;
        Ok(Self {
            journal,
            numbers,
            failed: false,
        })
    }

    pub fn epoch(&self) -> u64 {
        self.numbers.epoch()
    }

    pub fn reserved_through(&self) -> u32 {
        self.numbers.reserved_through()
    }

    /// Check state before allocating; refill only after range exhaustion.
    /// Any observed file or allocation failure permanently closes this owner.
    pub fn allocate(&mut self) -> io::Result<u32> {
        if self.failed {
            return Err(invalid("packet reservation closed"));
        }
        let result = self.allocate_inner();
        if result.is_err() {
            self.close();
        }
        result
    }

    /// Permanently stop issuing numbers without releasing the journal lock.
    /// The reserved range is never returned; only dropping the owner unlocks it.
    pub fn close(&mut self) {
        self.failed = true;
        self.numbers.close();
    }

    fn allocate_inner(&mut self) -> io::Result<u32> {
        self.journal.check_path()?;
        match self.numbers.allocate() {
            Ok(number) => Ok(number),
            Err(PacketNumberError::Exhausted) => {
                let (epoch, first, last) = self.journal.reserve(false)?;
                if epoch != self.numbers.epoch() {
                    return Err(invalid("unexpected packet epoch"));
                }
                self.numbers
                    .extend(first, last)
                    .map_err(|_| invalid("invalid extended packet range"))?;
                self.numbers
                    .allocate()
                    .map_err(|_| invalid("packet allocation failed"))
            }
            Err(_) => Err(invalid("packet allocation failed")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::process::{Child, Command, Stdio};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc;
    use std::thread;
    use std::time::Duration;

    static NEXT: AtomicU64 = AtomicU64::new(0);

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "lanlink-packet-journal-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> PathBuf {
            self.0.join("numbers")
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn verified_inspection_and_rejection_do_not_append() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let initial = fs::read(&path).unwrap();
        fn reject(_: &File) -> io::Result<()> {
            Err(io::ErrorKind::PermissionDenied.into())
        }
        PersistentPacketNumbers::inspect_verified(&path, no_extra_verification).unwrap();
        assert!(PersistentPacketNumbers::open_verified(&path, reject).is_err());
        assert_eq!(fs::read(&path).unwrap(), initial);
    }

    #[test]
    fn close_is_sticky_and_retains_lock_until_drop() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let mut owner = PersistentPacketNumbers::open(&path).unwrap();
        assert_eq!(owner.allocate().unwrap(), 1);
        owner.close();
        owner.close();
        assert!(owner.allocate().is_err());
        assert!(PersistentPacketNumbers::open(&path).is_err());
        drop(owner);
        let mut reopened = PersistentPacketNumbers::open(&path).unwrap();
        assert_eq!(reopened.epoch(), 2);
        assert_eq!(reopened.allocate().unwrap(), RESERVATION_SIZE + 1);
    }

    #[test]
    fn missing_state_is_never_implicitly_created() {
        let fixture = Fixture::new();
        let path = fixture.path();
        assert!(PersistentPacketNumbers::open(&path).is_err());
        assert!(!path.exists());
        PersistentPacketNumbers::provision(&path).unwrap();
        assert!(PersistentPacketNumbers::provision(&path).is_err());
        assert_eq!(fs::metadata(&path).unwrap().len(), RECORD_BYTES as u64);
    }

    #[test]
    fn reopen_discards_unused_numbers_and_increments_epoch() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let mut first = PersistentPacketNumbers::open(&path).unwrap();
        assert_eq!(first.epoch(), 1);
        assert_eq!(first.reserved_through(), RESERVATION_SIZE);
        assert_eq!(first.allocate().unwrap(), 1);
        drop(first);
        let mut second = PersistentPacketNumbers::open(&path).unwrap();
        assert_eq!(second.epoch(), 2);
        assert_eq!(second.allocate().unwrap(), RESERVATION_SIZE + 1);
        assert_eq!(second.reserved_through(), RESERVATION_SIZE * 2);
    }

    #[test]
    fn range_refill_is_committed_before_allocation() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let mut numbers = PersistentPacketNumbers::open(&path).unwrap();
        for n in 1..=RESERVATION_SIZE {
            assert_eq!(numbers.allocate().unwrap(), n);
        }
        assert_eq!(numbers.allocate().unwrap(), RESERVATION_SIZE + 1);
        assert_eq!(numbers.epoch(), 1);
        assert_eq!(numbers.reserved_through(), RESERVATION_SIZE * 2);
        drop(numbers);
        let mut recovered = PersistentPacketNumbers::open(&path).unwrap();
        assert_eq!(recovered.allocate().unwrap(), RESERVATION_SIZE * 2 + 1);
    }

    #[test]
    fn truncated_or_corrupt_records_are_not_repaired() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        drop(PersistentPacketNumbers::open(&path).unwrap());
        let mut original = fs::read(&path).unwrap();
        original[RECORD_BYTES + 8] ^= 1;
        fs::write(&path, &original).unwrap();
        assert!(PersistentPacketNumbers::open(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
        original.pop();
        fs::write(&path, &original).unwrap();
        assert!(PersistentPacketNumbers::open(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), original);
    }

    #[test]
    fn valid_checksums_do_not_override_monotonic_history() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let bad = Record {
            epoch: 2,
            through: RESERVATION_SIZE,
        };
        let mut file = options().open(&path).unwrap();
        file.seek(SeekFrom::End(0)).unwrap();
        file.write_all(&bad.encode()).unwrap();
        file.sync_all().unwrap();
        drop(file);
        assert!(PersistentPacketNumbers::open(&path).is_err());
    }

    #[test]
    fn lock_contention_and_release() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let first = PersistentPacketNumbers::open(&path).unwrap();
        assert!(PersistentPacketNumbers::open(&path).is_err());
        drop(first);
        assert!(PersistentPacketNumbers::open(&path).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn owner_drop_unlocks_even_with_duplicate_descriptor() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let mut owner = PersistentPacketNumbers::open(&path).unwrap();
        let duplicate = owner.journal.file.try_clone().unwrap();
        owner.close();
        assert!(PersistentPacketNumbers::open(&path).is_err());
        drop(owner);
        let mut next = PersistentPacketNumbers::open(&path).unwrap();
        assert_eq!(next.epoch(), 2);
        assert_eq!(next.allocate().unwrap(), RESERVATION_SIZE + 1);
        // A duplicate is not an allocator and cannot retain the lock after
        // explicit release. Keep it alive throughout the reopen.
        drop(duplicate);
    }

    #[test]
    fn failed_commit_poisoned_owner_cannot_allocate_again() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let mut numbers = PersistentPacketNumbers::open(&path).unwrap();
        for _ in 0..RESERVATION_SIZE {
            numbers.allocate().unwrap();
        }
        // Inject a real read-only file handle, so a refill's write fails.
        numbers.journal.file.0 = File::open(&path).unwrap();
        assert!(numbers.allocate().is_err());
        assert!(numbers.failed);
        assert!(numbers.allocate().is_err());
        assert_eq!(numbers.reserved_through(), RESERVATION_SIZE);
    }

    #[test]
    fn unexpected_length_change_closes_live_owner() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let mut numbers = PersistentPacketNumbers::open(&path).unwrap();
        // Modify the held handle itself; Windows locks prevent a second
        // independent writer. A truncated journal must fail closed.
        numbers.journal.file.set_len(1).unwrap();
        assert!(numbers.allocate().is_err());
        assert!(numbers.allocate().is_err());
        drop(numbers);
        assert!(PersistentPacketNumbers::open(&path).is_err());
    }

    #[test]
    fn range_and_epoch_exhaustion_do_not_wrap() {
        let last = Record {
            epoch: u64::MAX,
            through: u32::MAX - 1,
        };
        assert!(last.next(true).is_err());
        let end = last.next(false).unwrap();
        assert_eq!(end.through, u32::MAX);
        assert!(end.next(false).is_err());
    }

    #[test]
    fn packet_journal_child_fixture() {
        let Some(path) = std::env::var_os("LANLINK_PACKET_JOURNAL_FIXTURE") else {
            return;
        };
        let mut numbers = PersistentPacketNumbers::open(Path::new(&path)).unwrap();
        assert_eq!(numbers.allocate().unwrap(), 1);
        println!("PACKET_JOURNAL_READY");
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
    fn process_kill_releases_lock_and_preserves_reservation() {
        let fixture = Fixture::new();
        let path = fixture.path();
        PersistentPacketNumbers::provision(&path).unwrap();
        let mut child = ChildGuard(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "packet_journal::tests::packet_journal_child_fixture",
                    "--nocapture",
                ])
                .env("LANLINK_PACKET_JOURNAL_FIXTURE", &path)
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
                if line.ends_with("PACKET_JOURNAL_READY") {
                    let _ = tx.send(());
                }
            }
        });
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(PersistentPacketNumbers::open(&path).is_err());
        child.0.kill().unwrap();
        assert!(!child.0.wait().unwrap().success());
        let mut reopened = PersistentPacketNumbers::open(&path).unwrap();
        assert_eq!(reopened.epoch(), 2);
        assert_eq!(reopened.allocate().unwrap(), RESERVATION_SIZE + 1);
    }
}
