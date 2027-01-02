"""Local static synchronization checks, not a PowerShell or Windows execution test."""
import pathlib
import re
import unittest

HERE = pathlib.Path(__file__).resolve().parent
PACKAGE = (HERE / "package.ps1").read_text(encoding="utf-8")
PROBE = (HERE / "windows-candidate-performance.ps1").read_text(encoding="utf-8")


class CandidateProbeContract(unittest.TestCase):
    def test_exact_archive_entries_match_packager(self):
        line = re.search(r"Compress-Archive -LiteralPath (.+?) -DestinationPath", PACKAGE)[1]
        packaged = {pathlib.PurePosixPath(s.strip("'")).name for s in line.split(",")}
        allowlist = re.search(r"\$allowed=@\{(.+?)\}", PROBE)[1]
        accepted = set(re.findall(r"'([^']+)'=\d+L", allowlist))
        self.assertEqual(packaged, accepted)
        self.assertEqual(len(accepted), 6)

    def test_runtime_pin_matches_packager(self):
        size = re.search(r"\$size = \[int64\](\d+)", PACKAGE)[1]
        digest = re.search(r"\$digest = '([a-f0-9]{64})'", PACKAGE)[1]
        self.assertIn(f"$runtime).Length -ne {size}", PROBE)
        self.assertIn(f"$runtimeHash -ne '{digest}'", PROBE)

    def test_identity_and_disposable_environment_precede_launch(self):
        launch = PROBE.index("[Diagnostics.Process]::Start($psi)")
        for check in (
            "RUNNER_ENVIRONMENT -ne 'github-hosted'",
            "$stream.Length -ne $ExpectedSize",
            "$actual -ne $ExpectedSha256.ToLowerInvariant()",
            "$exeHash -ne $ExpectedAppSha256.ToLowerInvariant()",
            "Get-NetFirewallApplicationFilter",
            "$psi.Environment.Clear()",
            "OMP_STUDIO_HOME=$studio",
            "update_watch=@{enabled=$false}",
        ):
            self.assertLess(PROBE.index(check), launch)
        self.assertNotIn("Invoke-WebRequest", PROBE)
        self.assertNotIn("https://", PROBE)

    def test_claims_distinguish_measurement_and_forced_cleanup(self):
        self.assertIn("$result.status='inconclusive'", PROBE)
        self.assertIn("not_first_frame=$true", PROBE)
        self.assertIn("GetDpiForWindow", PROBE)
        self.assertIn("PostMessageW($handle,0x0010", PROBE)
        self.assertIn("if ($process.ExitCode -ne 0)", PROBE)
        self.assertIn("$result.forced_cleanup_termination=$true", PROBE)
        self.assertIn("[IO.FileMode]::CreateNew", PROBE)


if __name__ == "__main__":
    unittest.main()
