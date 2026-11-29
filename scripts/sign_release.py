#!/usr/bin/env python3
"""Compute SHA-256 checksums and raw Ed25519 signatures for release artifacts.

Expects `RELEASE_SIGNING_KEY_HEX` in the environment containing a 32-byte
hex-encoded Ed25519 private key seed. Produces `<file>.sha256` and `<file>.sig`
(64-byte lowercase hex signature compatible with `sprinklrs-updater`).
"""

from __future__ import annotations

import hashlib
import os
import pathlib
import sys

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


def main(argv: list[str]) -> int:
    if len(argv) < 2:
        print("usage: sign_release.py <artifact> [<artifact> ...]", file=sys.stderr)
        return 2

    key_hex = os.environ.get("RELEASE_SIGNING_KEY_HEX", "").strip()
    if not key_hex:
        print("error: RELEASE_SIGNING_KEY_HEX is not set", file=sys.stderr)
        return 1

    key_bytes = bytes.fromhex(key_hex)
    if len(key_bytes) != 32:
        print(f"error: expected 32-byte Ed25519 seed, got {len(key_bytes)} bytes", file=sys.stderr)
        return 1

    private_key = Ed25519PrivateKey.from_private_bytes(key_bytes)

    for raw_path in argv[1:]:
        path = pathlib.Path(raw_path)
        if not path.is_file():
            continue
        payload = path.read_bytes()

        digest = hashlib.sha256(payload).hexdigest()
        sha_path = pathlib.Path(f"{path}.sha256")
        sha_path.write_text(f"{digest}  {path.name}\n", encoding="utf-8")

        sig_hex = private_key.sign(payload).hex()
        sig_path = pathlib.Path(f"{path}.sig")
        sig_path.write_text(f"{sig_hex}\n", encoding="utf-8")

        print(f"Signed {path.name}: sha256={digest[:16]}... sig={sig_hex[:16]}...")

    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv))
