"""P01.06 artifact verification negatives (no daemon or system changes)."""
import hashlib
from pathlib import Path
import tempfile
import unittest
import zipfile

import verify


class ArtifactTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.destination = self.root / "out"
        self.destination.mkdir()
        self.archive = self.root / "artifact.zip"

    def bundle(self, extra=None, omit=None):
        with zipfile.ZipFile(self.archive, "w") as bundle:
            for name in sorted(verify.FILES - {omit}):
                bundle.writestr(name, b"synthetic")
            if extra:
                bundle.writestr(extra, b"unexpected")
        return hashlib.sha256(self.archive.read_bytes()).hexdigest()

    def test_exact_zip(self):
        verify.extract(self.archive, self.bundle(), self.destination)
        self.assertEqual({str(p.relative_to(self.destination)).replace("\\", "/")
                          for p in self.destination.rglob("*") if p.is_file()}, verify.FILES)

    def test_wrong_digest(self):
        self.bundle()
        with self.assertRaisesRegex(verify.Failure, "ZIP SHA256 mismatch"):
            verify.extract(self.archive, "0" * 64, self.destination)
        self.assertFalse(list(self.destination.iterdir()))

    def test_traversal(self):
        digest = self.bundle(extra="../escape")
        with self.assertRaisesRegex(verify.Failure, "file set"):
            verify.extract(self.archive, digest, self.destination)
        self.assertFalse((self.root / "escape").exists())

    def test_missing_daemon(self):
        digest = self.bundle(omit="release/" + verify.DAEMON)
        with self.assertRaisesRegex(verify.Failure, "file set"):
            verify.extract(self.archive, digest, self.destination)

    def write_checksums(self):
        lines = []
        for name in sorted(verify.FILES - {"SHA256SUMS"}):
            path = self.destination / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"test")
            lines.append(f"{verify.sha(b'test')}  {name}\n")
        (self.destination / "SHA256SUMS").write_text("".join(lines), encoding="utf-8")

    def test_valid_checksums(self):
        self.write_checksums()
        verify.checksums(self.destination)

    def test_tampered_file(self):
        self.write_checksums()
        (self.destination / "LICENSE").write_bytes(b"changed")
        with self.assertRaisesRegex(verify.Failure, "checksum mismatch"):
            verify.checksums(self.destination)

    def test_duplicate_checksum(self):
        self.write_checksums()
        path = self.destination / "SHA256SUMS"
        lines = path.read_text(encoding="utf-8")
        path.write_text(lines + lines.splitlines()[0] + "\n", encoding="utf-8")
        with self.assertRaisesRegex(verify.Failure, "checksum file set"):
            verify.checksums(self.destination)

    def test_metadata_duplicate(self):
        with self.assertRaisesRegex(verify.Failure, "duplicate metadata"):
            verify.metadata(b"target=one\ntarget=two\n")


if __name__ == "__main__":
    unittest.main()
