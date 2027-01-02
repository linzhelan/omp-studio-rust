#!/usr/bin/env python3
"""Regression for bounded, fail-closed fixture cleanup; no process/network use."""
import importlib.util
from pathlib import Path
import unittest
from unittest.mock import Mock

spec = importlib.util.spec_from_file_location("smoke", Path(__file__).with_name("studio-mcp-status-smoke.py"))
smoke = importlib.util.module_from_spec(spec)
spec.loader.exec_module(smoke)

class CleanupTests(unittest.TestCase):
    def test_transient_windows_lock_retries(self):
        directory = Mock()
        directory.cleanup.side_effect = [PermissionError("locked"), None]
        smoke.cleanup_fixture(directory, windows=True, timeout=1)
        self.assertEqual(directory.cleanup.call_count, 2)

    def test_persistent_lock_fails(self):
        directory = Mock()
        directory.cleanup.side_effect = PermissionError("locked")
        with self.assertRaises(PermissionError):
            smoke.cleanup_fixture(directory, windows=True, timeout=0)
        directory.cleanup.assert_called_once()

    def test_nonwindows_lock_fails_immediately(self):
        directory = Mock()
        directory.cleanup.side_effect = PermissionError("locked")
        with self.assertRaises(PermissionError):
            smoke.cleanup_fixture(directory, windows=False)
        directory.cleanup.assert_called_once()

    def test_owned_temp_directory_removed(self):
        with smoke.fixture_directory("studio-cleanup-test-") as root:
            (root / "owned").write_text("synthetic", encoding="utf-8")
        self.assertFalse(root.exists())

if __name__ == "__main__":
    unittest.main()
