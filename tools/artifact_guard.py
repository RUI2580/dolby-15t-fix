#!/usr/bin/env python3
"""Reusable CI / temporary-workflow guards (Python 3.12 stdlib only, no third-party deps).

Subcommands:
  manifest-write    Copy an ELF artifact into a staging dir with SHA256SUMS + MANIFEST.json.
  manifest-verify   Verify SHA256SUMS, file size/ELF header, MANIFEST.json and commit SHA.
  ref-check         Assert local git HEAD SHA (and optionally branch/ref) matches expectation.
  cleanup           Plan (default dry-run) or execute deletion of temporary branch/tag/release.
  r8-keep-check     Assert every app/src **/*Native.java class and native method is kept.
  jni-coverage      Assert CI's llvm-nm symbol list covers every Java native and Rust export.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

HEX64 = re.compile(r"^[0-9a-fA-F]{64}$")
HEX40 = re.compile(r"^[0-9a-fA-F]{40}$")
SAFE_NAME = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]*$")
SUMS_LINE = re.compile(r"^([0-9a-f]{64})  ([A-Za-z0-9][A-Za-z0-9._-]*)$")
NATIVE_DECL = re.compile(r"\bnative\s+[A-Za-z0-9_.$\[\]<>?]+\s+(\w+)\s*\(")
JNI_EXPORT = re.compile(r'pub\s+extern\s+"C"\s+fn\s+(Java_[A-Za-z0-9_]+)\s*\(')


class GuardError(Exception):
    pass


def fail(msg: str) -> None:
    raise GuardError(msg)


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def ensure_elf(path: Path) -> int:
    if not path.is_file():
        fail(f"missing artifact file: {path}")
    size = path.stat().st_size
    if size <= 4:
        fail(f"artifact too small ({size} bytes): {path}")
    with path.open("rb") as f:
        magic = f.read(4)
    if magic != b"\x7fELF":
        fail(f"artifact is not an ELF binary (magic={magic!r}): {path}")
    return size


def cmd_manifest_write(a: argparse.Namespace) -> int:
    src = Path(a.so)
    size = ensure_elf(src)
    digest = sha256_file(src)
    out_dir = Path(a.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)
    dest = out_dir / "libdolby_app_jni.so"
    if src.resolve() != dest.resolve():
        shutil.copyfile(src, dest)
    (out_dir / "SHA256SUMS").write_text(f"{digest}  {dest.name}\n", encoding="utf-8", newline="\n")
    meta = {
        "file": dest.name,
        "sha256": digest,
        "size": size,
        "commit": a.commit or os.environ.get("GITHUB_SHA", ""),
        "ref": a.ref or os.environ.get("GITHUB_REF_NAME", ""),
        "run_id": a.run_id or os.environ.get("GITHUB_RUN_ID", ""),
        "jni_symbols": a.symbols,
    }
    (out_dir / "MANIFEST.json").write_text(
        json.dumps(meta, indent=2, sort_keys=True) + "\n", encoding="utf-8", newline="\n"
    )
    print(f"manifest written: {dest} sha256={digest} size={size} commit={meta['commit']}")
    return 0


def cmd_manifest_verify(a: argparse.Namespace) -> int:
    d = Path(a.dir)
    sums_path = d / "SHA256SUMS"
    if not sums_path.is_file():
        fail(f"missing {sums_path}")
    raw_lines = [ln for ln in sums_path.read_text(encoding="utf-8").splitlines() if ln != ""]
    if len(raw_lines) != 1:
        fail(f"expected exactly 1 non-empty line in SHA256SUMS, got {len(raw_lines)}")
    m = SUMS_LINE.match(raw_lines[0])
    if not m:
        fail(f"malformed SHA256SUMS line (strict '<64hex>  <safe-name>' required): {raw_lines[0]!r}")
    want_hex, name = m.group(1), m.group(2)
    if ".." in name or "/" in name or "\\" in name:
        fail(f"unsafe filename in SHA256SUMS: {name!r}")
    target = d / name
    size = ensure_elf(target)
    got_hex = sha256_file(target)
    if got_hex != want_hex:
        fail(f"SHA256 mismatch for {name}: sums={want_hex} actual={got_hex}")
    meta_path = d / "MANIFEST.json"
    if meta_path.is_file():
        meta = json.loads(meta_path.read_text(encoding="utf-8"))
        if meta.get("file") != name:
            fail(f"MANIFEST.json file mismatch: {meta.get('file')!r} != {name!r}")
        if str(meta.get("sha256", "")).lower() != want_hex:
            fail(f"MANIFEST.json sha256 mismatch with SHA256SUMS")
        if meta.get("size") != size:
            fail(f"MANIFEST.json size {meta.get('size')} != actual {size}")
        mc = str(meta.get("commit", "")).strip().lower()
        if a.expected_sha:
            exp = a.expected_sha.strip().lower()
            if not HEX40.match(exp):
                fail(f"--expected-sha is not a full 40-hex commit: {a.expected_sha!r}")
            if mc and mc != exp:
                fail(f"artifact commit {mc} != expected commit {exp} (stale artifact risk)")
    if a.expect_sha256 and got_hex != a.expect_sha256.lower():
        fail(f"SHA256 {got_hex} != --expect-sha256 {a.expect_sha256.lower()}")
    if a.expect_symbols is not None:
        if not meta_path.is_file():
            fail("--expect-symbols requires MANIFEST.json")
        meta = json.loads(meta_path.read_text(encoding="utf-8"))
        if meta.get("jni_symbols") != a.expect_symbols:
            fail(f"MANIFEST.json jni_symbols {meta.get('jni_symbols')} != {a.expect_symbols}")
    print(f"manifest verified OK: {target} sha256={got_hex} size={size}")
    return 0


def git_out(repo: Path, args: list[str]) -> str:
    r = subprocess.run(["git", "-C", str(repo), *args], capture_output=True, text=True)
    if r.returncode != 0:
        fail(f"git {' '.join(args)} failed: {r.stderr.strip()}")
    return r.stdout.strip()


def cmd_ref_check(a: argparse.Namespace) -> int:
    repo = Path(a.repo)
    exp = a.expected_sha.strip().lower()
    if not HEX40.match(exp):
        fail(f"--expected-sha must be 40 hex chars: {a.expected_sha!r}")
    head = git_out(repo, ["rev-parse", "HEAD"]).lower()
    if head != exp:
        fail(f"HEAD {head} != expected commit {exp}")
    if a.expected_ref:
        ref = a.expected_ref.removeprefix("refs/heads/")
        env_ref = os.environ.get("GITHUB_HEAD_REF") or os.environ.get("GITHUB_REF_NAME")
        if env_ref:
            actual_ref = env_ref.removeprefix("refs/heads/")
        else:
            actual_ref = git_out(repo, ["rev-parse", "--abbrev-ref", "HEAD"])
        if actual_ref != ref:
            fail(f"current ref {actual_ref!r} != expected ref {ref!r}")
    print(f"ref verified OK: commit={head}" + (f" ref={a.expected_ref}" if a.expected_ref else ""))
    return 0


def cmd_cleanup(a: argparse.Namespace) -> int:
    if "/" not in a.repo or not SAFE_NAME.match(a.repo.split("/")[0]):
        fail(f"--repo must be OWNER/REPO: {a.repo!r}")
    targets: list[tuple[str, str]] = []
    if a.branch:
        if a.branch in ("main", "master") or not a.branch.startswith("tmp-"):
            fail(f"refuse deleting non-temporary branch {a.branch!r} (must start with 'tmp-')")
        if a.expected_sha:
            r = subprocess.run(
                ["gh", "api", f"repos/{a.repo}/git/ref/heads/{a.branch}", "--jq", ".object.sha"],
                capture_output=True, text=True,
            )
            if r.returncode != 0:
                fail(f"cannot read remote head of {a.branch}: {r.stderr.strip()}")
            remote_sha = r.stdout.strip().lower()
            if remote_sha != a.expected_sha.strip().lower():
                fail(f"remote {a.branch} sha {remote_sha} != expected {a.expected_sha}")
        targets.append(("branch", f"repos/{a.repo}/git/refs/heads/{a.branch}"))
    if a.tag:
        if not a.tag.startswith("tmp-"):
            fail(f"refuse deleting non-temporary tag {a.tag!r} (must start with 'tmp-')")
        targets.append(("tag", f"repos/{a.repo}/git/refs/tags/{a.tag}"))
        targets.append(("release", f"repos/{a.repo}/releases/tags/{a.tag}"))
    if not targets:
        fail("nothing to clean (pass --branch and/or --tag)")
    for kind, endpoint in targets:
        if a.execute:
            r = subprocess.run(["gh", "api", "-X", "DELETE", endpoint], capture_output=True, text=True)
            if r.returncode != 0:
                fail(f"DELETE {endpoint} failed: {r.stderr.strip()}")
            print(f"deleted {kind}: {endpoint}")
        else:
            print(f"DRY-RUN delete {kind}: gh api -X DELETE {endpoint}")
    if not a.execute:
        print("dry-run only; pass --execute to actually delete")
    return 0


def discover_native_classes(app_src: Path) -> dict[str, list[str]]:
    classes: dict[str, list[str]] = {}
    for p in sorted(app_src.rglob("*Native.java")):
        text = p.read_text(encoding="utf-8")
        mp = re.search(r"^package\s+([\w.]+)\s*;", text, re.M)
        if not mp:
            fail(f"no package declaration in {p}")
        fqcn = f"{mp.group(1)}.{p.stem}"
        methods = sorted(set(NATIVE_DECL.findall(text)))
        classes[fqcn] = methods
    return classes


def cmd_r8_keep_check(a: argparse.Namespace) -> int:
    classes = discover_native_classes(Path(a.app_src))
    rules = Path(a.rules).read_text(encoding="utf-8")
    for fqcn, methods in classes.items():
        pat = re.compile(r"(?m)^\s*keep(?:classmembers|classeswithmembers)?\s+class\s+" + re.escape(fqcn) + r"\s*\{([^}]*)\}")
        m = pat.search(rules)
        if not m:
            fail(f"missing R8 keep rule for {fqcn} in {a.rules}")
        body = m.group(1).strip()
        if body != "*;" and body != "* ;":
            for meth in methods:
                if not re.search(r"\b" + re.escape(meth) + r"\s*\(", body):
                    fail(f"R8 rule for {fqcn} does not keep native method {meth}")
    print(f"R8 keep rules OK: {len(classes)} Native classes, {sum(len(v) for v in classes.values())} native methods")
    return 0


def cmd_jni_coverage(a: argparse.Namespace) -> int:
    classes = discover_native_classes(Path(a.app_src))
    expected: set[str] = set()
    for fqcn, methods in classes.items():
        for meth in methods:
            expected.add("Java_" + fqcn.replace(".", "_") + "_" + meth)
    lib_text = Path(a.jni_lib).read_text(encoding="utf-8")
    exported = set(JNI_EXPORT.findall(lib_text))
    if expected != exported:
        fail(f"Java native set != Rust JNI exports: missing_export={sorted(expected - exported)} extra_export={sorted(exported - expected)}")
    ci = Path(a.ci_file).read_text(encoding="utf-8")
    missing_in_ci = [s for s in sorted(expected) if s not in ci]
    if missing_in_ci:
        fail(f"CI llvm-nm symbol check missing {len(missing_in_ci)} symbols: {missing_in_ci}")
    print(f"JNI symbol coverage OK: {len(expected)} Java native == Rust exports, all listed in CI llvm-nm check")
    return 0


def build_parser() -> argparse.ArgumentParser:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)

    w = sub.add_parser("manifest-write")
    w.add_argument("--so", required=True)
    w.add_argument("--out-dir", required=True)
    w.add_argument("--commit")
    w.add_argument("--ref")
    w.add_argument("--run-id")
    w.add_argument("--symbols", type=int, default=19)
    w.set_defaults(fn=cmd_manifest_write)

    v = sub.add_parser("manifest-verify")
    v.add_argument("--dir", required=True)
    v.add_argument("--expected-sha")
    v.add_argument("--expect-sha256")
    v.add_argument("--expect-symbols", type=int)
    v.set_defaults(fn=cmd_manifest_verify)

    r = sub.add_parser("ref-check")
    r.add_argument("--repo", default=".")
    r.add_argument("--expected-sha", required=True)
    r.add_argument("--expected-ref")
    r.set_defaults(fn=cmd_ref_check)

    c = sub.add_parser("cleanup")
    c.add_argument("--repo", required=True)
    c.add_argument("--branch")
    c.add_argument("--tag")
    c.add_argument("--expected-sha")
    c.add_argument("--execute", action="store_true")
    c.set_defaults(fn=cmd_cleanup)

    k = sub.add_parser("r8-keep-check")
    k.add_argument("--app-src", default="app/src")
    k.add_argument("--rules", default="app/proguard-rules.pro")
    k.set_defaults(fn=cmd_r8_keep_check)

    j = sub.add_parser("jni-coverage")
    j.add_argument("--app-src", default="app/src")
    j.add_argument("--jni-lib", default="crates/dolby_app_jni/src/lib.rs")
    j.add_argument("--ci-file", default=".github/workflows/ci.yml")
    j.set_defaults(fn=cmd_jni_coverage)
    return p


def main(argv: list[str] | None = None) -> int:
    args = build_parser().parse_args(argv)
    try:
        return args.fn(args)
    except GuardError as e:
        print(f"ERROR: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
