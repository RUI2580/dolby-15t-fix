"""Unit tests for tools/artifact_guard.py (stdlib unittest only)."""

import hashlib
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "tools"))

import artifact_guard as ag  # noqa: E402


def run_cli(*args: str) -> int:
    return ag.main([str(x) for x in args])


class ArtifactGuardTest(unittest.TestCase):
    def make_elf(self, root: Path, name: str = "libdolby_app_jni.so", payload: bytes = b"\x00" * 128) -> Path:
        root.mkdir(parents=True, exist_ok=True)
        p = root / name
        p.write_bytes(b"\x7fELF" + payload)
        return p

    def test_manifest_roundtrip_and_tamper_detection(self):
        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            so = self.make_elf(td / "src")
            out = td / "bundle"
            sha40 = "a" * 40
            self.assertEqual(run_cli("manifest-write", "--so", so, "--out-dir", out, "--commit", sha40, "--symbols", 19), 0)
            self.assertEqual(run_cli("manifest-verify", "--dir", out, "--expected-sha", sha40, "--expect-symbols", 19), 0)
            data = bytearray((out / "libdolby_app_jni.so").read_bytes())
            data[10] ^= 0xFF
            (out / "libdolby_app_jni.so").write_bytes(bytes(data))
            self.assertEqual(run_cli("manifest-verify", "--dir", out, "--expected-sha", sha40), 1)

    def test_manifest_rejects_stub_html_and_wrong_commit(self):
        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            fake = td / "fake.so"
            fake.write_bytes(b"<html>404 Not Found</html>")
            self.assertEqual(run_cli("manifest-write", "--so", fake, "--out-dir", td / "o"), 1)

            so = self.make_elf(td / "src")
            out = td / "bundle"
            run_cli("manifest-write", "--so", so, "--out-dir", out, "--commit", "b" * 40)
            self.assertEqual(run_cli("manifest-verify", "--dir", out, "--expected-sha", "c" * 40), 1)
            self.assertEqual(run_cli("manifest-verify", "--dir", out, "--expected-sha", "cccc"), 1)

    def test_manifest_path_traversal_and_bad_sums_line_rejected(self):
        with tempfile.TemporaryDirectory() as td:
            td = Path(td)
            so = self.make_elf(td / "src")
            out = td / "bundle"
            run_cli("manifest-write", "--so", so, "--out-dir", out)
            digest = hashlib.sha256(b"x").hexdigest()
            for bad in (
                digest + "  ../libdolby_app_jni.so\n",
                "not-a-hash  libdolby_app_jni.so\n",
                "  \n",
                digest + "  libdolby_app_jni.so\n" + digest + "  libdolby_app_jni.so\n",
            ):
                (out / "SHA256SUMS").write_text(bad, encoding="utf-8")
                self.assertEqual(run_cli("manifest-verify", "--dir", out), 1)

    def test_ref_check_on_real_git_repo(self):
        with tempfile.TemporaryDirectory() as td:
            repo = Path(td)
            subprocess.run(["git", "init", "-q", "-b", "tmp-guard-test"], cwd=repo, check=True)
            (repo / "f.txt").write_text("hello", encoding="utf-8")
            subprocess.run(["git", "add", "f.txt"], cwd=repo, check=True)
            subprocess.run(
                ["git", "-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", "init"],
                cwd=repo, check=True,
            )
            head = subprocess.run(["git", "rev-parse", "HEAD"], cwd=repo, check=True, capture_output=True, text=True).stdout.strip()
            clean_gh = {"GITHUB_HEAD_REF": "", "GITHUB_REF_NAME": "", "GITHUB_REF": ""}
            with mock.patch.dict(os.environ, clean_gh, clear=False):
                self.assertEqual(run_cli("ref-check", "--repo", repo, "--expected-sha", head, "--expected-ref", "tmp-guard-test"), 0)
                self.assertEqual(run_cli("ref-check", "--repo", repo, "--expected-sha", "0" * 40), 1)
                self.assertEqual(run_cli("ref-check", "--repo", repo, "--expected-sha", head, "--expected-ref", "other"), 1)
            # In GitHub Actions, GITHUB_HEAD_REF must take precedence (prevents wrong-branch checkout).
            with mock.patch.dict(os.environ, {"GITHUB_HEAD_REF": "wrong-pr-branch"}, clear=False):
                self.assertEqual(run_cli("ref-check", "--repo", repo, "--expected-sha", head, "--expected-ref", "tmp-guard-test"), 1)

    def test_cleanup_refuses_main_and_non_tmp_tags_and_dry_run_never_calls_gh(self):
        self.assertEqual(run_cli("cleanup", "--repo", "o/r", "--branch", "main"), 1)
        self.assertEqual(run_cli("cleanup", "--repo", "o/r", "--branch", "release-1"), 1)
        self.assertEqual(run_cli("cleanup", "--repo", "o/r", "--tag", "v1.0.0"), 1)
        self.assertEqual(run_cli("cleanup", "--repo", "o/r"), 1)
        self.assertEqual(run_cli("cleanup", "--repo", "o/r", "--branch", "tmp-x", "--tag", "tmp-tag"), 0)

    def test_r8_keep_check_repo_passes_and_missing_class_fails(self):
        self.assertEqual(run_cli("r8-keep-check", "--app-src", ROOT / "app/src", "--rules", ROOT / "app/proguard-rules.pro"), 0)
        with tempfile.TemporaryDirectory() as td:
            rules = Path(td) / "r.pro"
            txt = (ROOT / "app/proguard-rules.pro").read_text(encoding="utf-8")
            rules.write_text("\n".join(ln for ln in txt.splitlines() if "Ac4ProbeNative" not in ln), encoding="utf-8")
            self.assertEqual(run_cli("r8-keep-check", "--app-src", ROOT / "app/src", "--rules", rules), 1)

    def test_jni_coverage_repo_passes_and_missing_symbol_fails(self):
        self.assertEqual(run_cli("jni-coverage"), 0)
        with tempfile.TemporaryDirectory() as td:
            ci = Path(td) / "ci.yml"
            txt = (ROOT / ".github/workflows/ci.yml").read_text(encoding="utf-8")
            ci.write_text(txt.replace("Java_org_lunaris_dolby_info_Ac4ProbeNative_probedCodec", "REMOVED_SYM"), encoding="utf-8")
            self.assertEqual(run_cli("jni-coverage", "--ci-file", ci), 1)


if __name__ == "__main__":
    unittest.main()
