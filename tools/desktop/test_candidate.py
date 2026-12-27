"""Synthetic archives only. No uploaded binary is run by these unit tests."""
import io
from pathlib import Path
import tempfile
import unittest
import warnings
import zipfile

import candidate as c


class ArchiveTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.destination = Path(folder.name) / "checked"
        self.expected = c.manifest("a" * 40, "123", "1", "push", "none", "0.1.0-dev")
        self.info = c.identity("a" * 40, "none", "0.1.0-dev")
        self.files = {c.BINARY: b"synthetic", c.INFO: self.info, c.MANIFEST: self.expected,
                      "LICENSE": b"sample"}
        self.files["SHA256SUMS"] = c.checksums(self.files)

    def archive(self, extra=None):
        stream = io.BytesIO()
        with zipfile.ZipFile(stream, "w") as bundle:
            for name, content in self.files.items():
                bundle.writestr(name, content)
            if extra:
                bundle.writestr(extra, b"extra")
        return stream.getvalue()

    def reject(self, data, digest=None):
        with self.assertRaises(ValueError):
            c.unpack(data, digest or c.sha(data), self.expected, self.info, self.destination)
        self.assertFalse(self.destination.exists())

    def test_valid_extracts_only_desktop(self):
        data = self.archive()
        binary = c.unpack(data, c.sha(data), self.expected, self.info, self.destination)
        self.assertEqual(binary.read_bytes(), b"synthetic")
        self.assertEqual(list(self.destination.iterdir()), [binary])

    def test_digest_and_inner_binary_mismatch(self):
        self.reject(self.archive(), "0" * 64)
        self.files[c.BINARY] += b"!"
        self.reject(self.archive())

    def test_missing_extra_traversal_and_duplicate(self):
        with warnings.catch_warnings():
            warnings.simplefilter("ignore", UserWarning)
            for extra in ("extra", "../outside", c.BINARY):
                self.reject(self.archive(extra))
        del self.files["LICENSE"]
        self.reject(self.archive())
        self.assertFalse((self.destination.parent / "outside").exists())

    def test_wrong_provenance_even_with_fresh_checksums(self):
        for before, after in [(b"push", b"pull_request"), (b"123", b"321"),
                              (b"attempt=1", b"attempt=2"), (b"a" * 40, b"b" * 40),
                              (c.TARGET.encode(), b"wrong"), (b"release", b"debug")]:
            self.files[c.MANIFEST] = self.expected.replace(before, after)
            self.files["SHA256SUMS"] = c.checksums(self.files)
            self.reject(self.archive())
        self.files[c.MANIFEST] = self.expected
        self.files[c.INFO] = self.info.replace(b"0.1.0", b"0.2.0")
        self.files["SHA256SUMS"] = c.checksums(self.files)
        self.reject(self.archive())
