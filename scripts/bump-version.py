#!/usr/bin/env python3
"""Bump Ramal's version in Cargo.toml, Cargo.lock and the Windows installer."""
import argparse
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SEMVER = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)")


def replace_once(text, pattern, replacement, label):
    result, count = re.subn(pattern, replacement, text, count=0, flags=re.MULTILINE)
    if count != 1:
        raise ValueError(f"{label}: expected one version entry, found {count}")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("level", choices=("major", "minor", "fix", "patch"))
    parser.add_argument("--dry-run", action="store_true", help="Show the change without writing files")
    args = parser.parse_args()
    manifest = ROOT / "Cargo.toml"
    lock = ROOT / "Cargo.lock"
    installer = ROOT / "packaging/windows/ramal.iss"
    # Preserve the installer BOM and the files' original line endings.
    files = {path: path.read_bytes().decode("utf-8") for path in (manifest, lock, installer)}
    package = re.search(r'(?ms)^\[package\]\s*.*?(?=^\[|\Z)', files[manifest])
    if not package or not re.search(r'^name\s*=\s*"ramal"\s*$', package.group(), re.MULTILINE):
        raise ValueError("Cargo.toml: expected package ramal")
    version = re.search(r'^version\s*=\s*"([^"]+)"', package.group(), re.MULTILINE)
    if not version or not (parts := SEMVER.fullmatch(version.group(1))):
        raise ValueError("Cargo.toml: expected a stable major.minor.patch version")
    old = version.group(1)
    major, minor, patch = map(int, parts.groups())
    if args.level == "major":
        major, minor, patch = major + 1, 0, 0
    elif args.level == "minor":
        minor, patch = minor + 1, 0
    else:
        patch += 1
    new = f"{major}.{minor}.{patch}"
    escaped = re.escape(old)
    package_text = replace_once(package.group(), rf'^(version\s*=\s*"){escaped}(")', rf'\g<1>{new}\g<2>', "Cargo.toml")
    files[manifest] = files[manifest][:package.start()] + package_text + files[manifest][package.end():]
    files[lock] = replace_once(files[lock],
        rf'(^\[\[package\]\]\r?\nname = "ramal"\r?\nversion = "){escaped}(")',
        rf'\g<1>{new}\g<2>', "Cargo.lock")
    files[installer] = replace_once(files[installer],
        rf'^(\s*#define AppVersion\s*"){escaped}(")',
        rf'\g<1>{new}\g<2>', "ramal.iss")
    if not args.dry_run:
        for path, content in files.items():
            path.write_bytes(content.encode("utf-8"))
    print(f"{old} -> {new}" + (" (dry run)" if args.dry_run else ""))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        raise SystemExit(str(error)) from error
