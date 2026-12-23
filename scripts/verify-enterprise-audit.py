#!/usr/bin/env python3
"""Verify a Ramal .raudit export. Requires Python 3 and OpenSSL."""
import argparse
import base64
from datetime import datetime, timezone
import hashlib
import json
import re
from pathlib import Path
import subprocess
import tempfile


def decode(value):
    return base64.urlsafe_b64decode(value + "=" * (-len(value) % 4))


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def openssl(*args, data=None):
    result = subprocess.run(["openssl", *args], input=data, capture_output=True)
    if result.returncode:
        raise ValueError("OpenSSL verification failed: " + result.stderr.decode(errors="replace").strip())
    return result.stdout


def read_public(path):
    data = path.read_bytes().strip()
    if data.startswith(b"-----BEGIN"):
        return openssl("pkey", "-pubin", "-outform", "DER", data=data)
    return decode(data.decode("ascii"))


def utc_date(text):
    value = datetime.fromisoformat(text.replace("Z", "+00:00"))
    if value.tzinfo is None:
        raise ValueError("Dates must include a timezone.")
    return value.astimezone(timezone.utc)


def verify_audit(path, audit_key=None, policy_key=None, start=None, end=None):
    bundle = json.loads(path.read_text(encoding="utf-8"))
    if bundle.get("format") != "ramal-audit" or bundle.get("version") != 1:
        raise ValueError("Unsupported audit format.")
    public = decode(bundle["public_key"])
    if len(public) != 32:
        raise ValueError("Invalid audit public key.")
    if audit_key and public != read_public(audit_key):
        raise ValueError("The audit key does not match the trusted key.")
    trusted_policy = read_public(policy_key) if policy_key else None
    records = bundle.get("records")
    if not isinstance(records, list) or not records:
        raise ValueError("The audit contains no records.")
    previous = None
    last_time = None
    current_hash = None
    current_state = None
    configs = {}
    runs = []
    active = {}
    unsigned = False
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp)
        # Ed25519 SubjectPublicKeyInfo wrapping the raw 32-byte audit key.
        (folder / "audit.der").write_bytes(bytes.fromhex("302a300506032b6570032100") + public)
        if trusted_policy:
            (folder / "policy.der").write_bytes(trusted_policy)
        for index, token in enumerate(records):
            h, p, s = token.split(".")
            if json.loads(decode(h)) != {"alg": "EdDSA", "typ": "JWT"}:
                raise ValueError("Invalid audit header.")
            (folder / "message").write_bytes((h + "." + p).encode("ascii"))
            (folder / "signature").write_bytes(decode(s))
            openssl("pkeyutl", "-verify", "-pubin", "-keyform", "DER",
                    "-inkey", str(folder / "audit.der"), "-rawin",
                    "-in", str(folder / "message"), "-sigfile", str(folder / "signature"))
            entry = json.loads(decode(p))
            timestamp = utc_date(entry["utc"])
            if int(timestamp.timestamp()) != entry["iat"]:
                raise ValueError("Audit UTC and timestamp differ.")
            if (entry["iss"] != "ramal-local-audit" or entry["sequence"] != index
                    or entry["previous_sha256"] != previous
                    or (last_time is not None and entry["iat"] < last_time)):
                raise ValueError("Broken audit chain or clock moved backwards.")
            state, policy_hash = entry["state"], entry["policy_sha256"]
            if state not in ("managed", "personal", "blocked"):
                raise ValueError("Unknown policy state.")
            changed = state != current_state or policy_hash != current_hash
            if changed and state == "managed":
                document = entry.get("policy_document")
                config = entry.get("configuration_json")
                if not isinstance(document, str) or not isinstance(config, str):
                    raise ValueError("Missing policy snapshot.")
                if sha256(document.encode()) != policy_hash:
                    raise ValueError("Policy document hash mismatch.")
                policy_token = document.strip()
                verify_key = trusted_policy
                if policy_token.startswith("{"):
                    obj = json.loads(policy_token)
                    if obj.get("format") == "ramal-policy" and obj.get("version") == 1:
                        embedded = decode(obj["public_key"])
                        if trusted_policy and embedded != trusted_policy:
                            raise ValueError("Policy key differs from the trusted key.")
                        verify_key = embedded
                        policy_token = obj["jwt"]
                    else:
                        original = obj
                        unsigned = True
                        policy_token = None
                if policy_token is not None:
                    ph, pp, ps = policy_token.split(".")
                    if json.loads(decode(ph)) != {"alg": "PS256", "typ": "JWT"}:
                        raise ValueError("Invalid policy header.")
                    claims = json.loads(decode(pp))
                    if (claims["iss"] != "ramal-enterprise" or claims["aud"] != "ramal"
                            or claims["exp"] <= entry["iat"] or claims["iat"] > entry["iat"] + 60):
                        raise ValueError("Invalid policy claims at application time.")
                    if verify_key:
                        (folder / "verify-policy.der").write_bytes(verify_key)
                        (folder / "signature").write_bytes(decode(ps))
                        openssl("dgst", "-sha256", "-verify", str(folder / "verify-policy.der"),
                                "-keyform", "DER", "-signature", str(folder / "signature"),
                                "-sigopt", "rsa_padding_mode:pss", "-sigopt", "rsa_pss_saltlen:32",
                                data=(ph + "." + pp).encode("ascii"))
                    original = claims["policy"]
                if original != json.loads(config):
                    raise ValueError("Applied configuration differs from the policy document.")
                configs[policy_hash] = original
            if state == "managed":
                config = configs.get(policy_hash, {})
                if config.get("required_mail"):
                    email = entry.get("user_email")
                    if not isinstance(email, str) or not re.fullmatch(r"[A-Za-z0-9._+\-]+@[A-Za-z0-9.\-]+", email):
                        raise ValueError("Required audit email is missing or invalid.")
                    patterns = config.get("required_mail_patterns", [])
                    if patterns and not any(re.fullmatch(re.escape(p).replace(r"\*", ".*"), email, re.I) for p in patterns):
                        raise ValueError("Required audit email does not match the policy.")
            session = entry.get("session_id") or "legacy"
            run = active.get(session)
            if run and (state != "managed" or run["hash"] != policy_hash or run["email"] != entry.get("user_email")):
                run["status"] = "policy changed"
                run["end"] = entry["utc"]
                active.pop(session)
                run = None
            if state == "managed":
                if run is None:
                    run = {"hash": policy_hash, "start": entry["utc"], "end": entry["utc"],
                           "status": "no clean close", "session": session, "email": entry.get("user_email")}
                    runs.append(run)
                    active[session] = run
                run["end"] = entry["utc"]
                if entry["event"] == "session_closed":
                    run["status"] = "closed"
                    active.pop(session, None)
            current_state, current_hash = state, policy_hash
            previous = sha256(token.encode("ascii"))
            last_time = entry["iat"]
        if entry["event"] != "export":
            raise ValueError("The audit does not end with an export checkpoint.")
    runs = [r for r in runs if (start is None or utc_date(r["end"]) >= start)
            and (end is None or utc_date(r["start"]) <= end)]
    return public, len(records), runs, unsigned


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("audit", type=Path)
    parser.add_argument("--audit-public-key", type=Path, help="Previously trusted audit public key (raw base64url)")
    parser.add_argument("--policy-public-key", type=Path, help="Trusted RSA policy public key (PEM or base64url SPKI)")
    parser.add_argument("--from", dest="start", help="Start of reported observations, ISO 8601 with timezone")
    parser.add_argument("--to", dest="end", help="End of reported observations, ISO 8601 with timezone")
    args = parser.parse_args()
    try:
        start = utc_date(args.start) if args.start else None
        end = utc_date(args.end) if args.end else None
        if start and end and start > end:
            raise ValueError("The start date must precede the end date.")
        public, count, runs, unsigned = verify_audit(args.audit, args.audit_public_key, args.policy_public_key, start, end)
        print(f"Audit key SHA-256: {sha256(public)}")
        print(f"Verified records: {count}")
        for run in runs:
            print(f"Policy {run['hash']}: {run['start']} to {run['end']} ({run['status']}) — {run['email'] or 'no email'}")
        if not args.audit_public_key:
            print("Warning: audit key was not pinned independently.")
        if not args.policy_public_key or unsigned:
            print("Warning: the policy key was not pinned independently or some policies were unsigned.")
        print("Local timestamps and observations do not prove continuous use or prevent deletion.")
    except (OSError, ValueError, KeyError, TypeError) as error:
        parser.exit(1, f"Verification failed: {error}\n")


if __name__ == "__main__":
    main()
