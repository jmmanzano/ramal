#!/usr/bin/env python3
"""Generate RSA keys and sign Ramal enterprise policies using OpenSSL."""
import argparse
import base64
import json
import os
import re
from pathlib import Path
import subprocess
import time


def b64(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def openssl(*args, data=None):
    return subprocess.run(
        ["openssl", *args], input=data, stdout=subprocess.PIPE,
        stderr=subprocess.PIPE, check=True
    ).stdout


def public_key(private):
    der = openssl("pkey", "-in", str(private), "-pubout", "-outform", "DER")
    # OpenSSL rejects non-RSA keys here. Check the public modulus size.
    rsa_der = openssl("rsa", "-in", str(private), "-pubout", "-outform", "DER")
    if der != rsa_der:
        raise ValueError("Use a standard RSA key.")
    details = openssl("pkey", "-pubin", "-inform", "DER", "-text", "-noout", data=der)
    match = re.search(rb"Public-Key: \((\d+) bit", details)
    if not match or not 2048 <= int(match.group(1)) <= 8192:
        raise ValueError("RSA keys must be between 2048 and 8192 bits.")
    return b64(der)


def create_keys(private, public):
    if private.exists() or public.exists():
        raise ValueError("Key files already exist. Choose new paths.")
    data = openssl("genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:3072")
    fd = os.open(private, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(data)
    try:
        key = public_key(private)
        with public.open("x", encoding="ascii") as stream:
            stream.write(key + "\n")
    except Exception:
        private.unlink(missing_ok=True)
        raise


def sign(policy_path, private, output, days):
    if not 1 <= days <= 3650:
        raise ValueError("Validity must be between 1 and 3650 days.")
    if output.exists():
        raise ValueError("The output file already exists. Choose a new path.")
    public = public_key(private)  # Reject other key types.
    policy = json.loads(policy_path.read_text(encoding="utf-8"))
    if not isinstance(policy, dict) or policy.get("version") != 1:
        raise ValueError("Expected a version 1 Ramal policy.")
    now = int(time.time())
    header = b64(b'{"alg":"PS256","typ":"JWT"}')
    claims = {"iss": "ramal-enterprise", "aud": "ramal", "iat": now,
              "exp": now + days * 86400, "policy": policy}
    payload = b64(json.dumps(claims, separators=(",", ":"), ensure_ascii=False).encode())
    message = f"{header}.{payload}".encode("ascii")
    signature = openssl("dgst", "-sha256", "-sign", str(private),
                        "-sigopt", "rsa_padding_mode:pss",
                        "-sigopt", "rsa_pss_saltlen:32", data=message)
    bundle = {"format": "ramal-policy", "version": 1, "public_key": public,
              "jwt": message.decode("ascii") + "." + b64(signature)}
    with output.open("x", encoding="ascii") as stream:
        json.dump(bundle, stream, separators=(",", ":"))
        stream.write("\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    keys = sub.add_parser("keygen")
    keys.add_argument("--private", required=True, type=Path)
    keys.add_argument("--public", required=True, type=Path)
    signing = sub.add_parser("sign")
    signing.add_argument("--policy", required=True, type=Path)
    signing.add_argument("--private", required=True, type=Path)
    signing.add_argument("--out", required=True, type=Path)
    signing.add_argument("--days", type=int, default=90)
    args = parser.parse_args()
    try:
        if args.action == "keygen":
            create_keys(args.private, args.public)
        else:
            sign(args.policy, args.private, args.out, args.days)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"Error: {error}\n")


if __name__ == "__main__":
    main()
