#!/usr/bin/env python3
"""Bump Ramal's version in Cargo.toml, Cargo.lock and the Windows installer."""
import argparse
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
SEMVER = re.compile(r"(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:-rc\.([1-9][0-9]*))?")


def replace_once(text, pattern, replacement, label):
    result, count = re.subn(pattern, replacement, text, count=0, flags=re.MULTILINE)
    if count != 1:
        raise ValueError(f"{label}: expected one version entry, found {count}")
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("level", choices=("major", "minor", "fix", "patch", "rc", "release"))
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
        raise ValueError("Cargo.toml: expected major.minor.patch with optional -rc.N")
    old = version.group(1)
    major, minor, patch = map(int, parts.groups()[:3])
    rc = parts.group(4)
    if args.level == "major":
        major, minor, patch = major + 1, 0, 0
    elif args.level == "minor":
        minor, patch = minor + 1, 0
    elif args.level in ("fix", "patch"):
        patch += 1
    new = f"{major}.{minor}.{patch}"
    if args.level == "rc":
        if rc is None:
            new = f"{major + 1}.0.0-rc.1"
        else:
            new += f"-rc.{int(rc) + 1}"
    elif args.level == "release" and rc is None:
        raise ValueError("The current version is already stable")
    escaped = re.escape(old)
    package_text = replace_once(package.group(), rf'^(version\s*=\s*"){escaped}(")', rf'\g<1>{new}\g<2>', "Cargo.toml")
    files[manifest] = files[manifest][:package.start()] + package_text + files[manifest][package.end():]
    old_rpm = old.replace("-", "~", 1)
    new_rpm = new.replace("-", "~", 1)
    rpm = re.search(r'(?ms)^\[package\.metadata\.generate-rpm\]\s*.*?(?=^\[|\Z)', files[manifest])
    if not rpm:
        raise ValueError("Cargo.toml: RPM metadata not found")
    rpm_text = replace_once(rpm.group(), rf'^(version\s*=\s*"){re.escape(old_rpm)}(")', rf'\g<1>{new_rpm}\g<2>', "Cargo.toml RPM")
    files[manifest] = files[manifest][:rpm.start()] + rpm_text + files[manifest][rpm.end():]
    files[lock] = replace_once(files[lock],
        rf'(^\[\[package\]\]\r?\nname = "ramal"\r?\nversion = "){escaped}(")',
        rf'\g<1>{new}\g<2>', "Cargo.lock")
    files[installer] = replace_once(files[installer],
        rf'^(\s*#define AppVersion\s*"){escaped}(")',
        rf'\g<1>{new}\g<2>', "ramal.iss")
    old_numeric = old.split("-", 1)[0] + ".0"
    new_numeric = new.split("-", 1)[0] + ".0"
    files[installer] = replace_once(files[installer],
        rf'^(\s*#define AppNumericVersion\s*"){re.escape(old_numeric)}(")',
        rf'\g<1>{new_numeric}\g<2>', "ramal.iss numeric version")
    if not args.dry_run:
        for path, content in files.items():
            path.write_bytes(content.encode("utf-8"))
    print(f"{old} -> {new}" + (" (dry run)" if args.dry_run else ""))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        raise SystemExit(str(error)) from error
