#!/usr/bin/env python3
"""Fail when the public tree contains credentials or private deployment values.

The optional SAMPADA_FORBIDDEN_VALUES environment variable contains newline- or
comma-separated values known only to the deployment owner. Findings print only a
path, line and category; candidate values are never echoed.
"""
from __future__ import annotations

import json
import os
import re
import subprocess
import sys
from pathlib import Path

SKIP_PREFIXES = (
    "worker/rust/vendor/",
    "worker/rust/sampada-worker-rs/build/",
)
SKIP_FILES = {
    "package-lock.json",
    "frontend/package-lock.json",
    "worker/package-lock.json",
}
SECRET_PATTERNS = {
    "github-token": re.compile(r"\b(?:gh[pousr]_[A-Za-z0-9]{30,255}|github_pat_[A-Za-z0-9_]{40,255})\b"),
    "openai-key": re.compile(r"\bsk-(?:proj-)?[A-Za-z0-9_-]{20,}\b"),
    "google-api-key": re.compile(r"\bAIza[0-9A-Za-z_-]{35}\b"),
    "aws-access-key": re.compile(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"),
    "resend-key": re.compile(r"\bre_[A-Za-z0-9_-]{20,}\b"),
    "stripe-secret": re.compile(r"\b(?:sk|rk)_live_[A-Za-z0-9]{16,}\b"),
    "sendgrid-key": re.compile(r"\bSG\.[A-Za-z0-9_-]{16,64}\.[A-Za-z0-9_-]{16,64}\b"),
    "slack-token": re.compile(r"\bxox[baprs]-[A-Za-z0-9-]{20,}\b"),
    "jwt": re.compile(r"\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\b"),
    "private-key": re.compile(r"-----BEGIN (?:RSA |EC |OPENSSH )?PRIVATE KEY-----"),
}
SECRET_ASSIGNMENT = re.compile(
    r"(?i)\b[A-Z0-9_]*(?:SECRET|TOKEN|PASSWORD|PASSWD|PRIVATE_KEY|API_KEY)[A-Z0-9_]*"
    r"\s*[:=]\s*['\"]([^'\"\n]{16,})['\"]"
)
PLACEHOLDER = re.compile(
    r"(?i)(example|placeholder|changeme|change[_-]?me|dummy|fake|test|sample|redacted|process\.env|your[_-]|<[^>]+>|\.{3}|x+)"
)
PRIVATE_IP = re.compile(
    r"\b(?:10(?:\.\d{1,3}){3}|172\.(?:1[6-9]|2\d|3[01])(?:\.\d{1,3}){2}|192\.168(?:\.\d{1,3}){2})\b"
)
INTERNAL_URL = re.compile(r"https?://([^\s/:?#]+)", re.I)
INTERNAL_SUFFIXES = (".internal", ".lan", ".ts.net")


def forbidden_values(raw: str) -> list[str]:
    if not raw.strip():
        return []
    if raw.lstrip().startswith("["):
        try:
            parsed = json.loads(raw)
            if isinstance(parsed, list):
                return [str(value).strip() for value in parsed if str(value).strip()]
        except json.JSONDecodeError:
            pass
    if "\n" in raw:
        values = raw.splitlines()
    else:
        values = raw.split(",")
    return [value.strip() for value in values if value.strip()]


def tracked_files(root: Path) -> list[Path]:
    output = subprocess.check_output(
        ["git", "-C", str(root), "ls-files", "-z"], text=True, errors="ignore"
    )
    paths = [Path(item) for item in output.split("\0") if item]
    return [path for path in paths if str(path) not in SKIP_FILES and not str(path).startswith(SKIP_PREFIXES)]


def scan_text(path: str, text: str, forbidden: list[str]) -> list[tuple[int, str]]:
    findings: list[tuple[int, str]] = []
    for lineno, line in enumerate(text.splitlines(), 1):
        for value in forbidden:
            if value in line:
                findings.append((lineno, "forbidden-deployment-value"))
                break
        for category, pattern in SECRET_PATTERNS.items():
            if pattern.search(line):
                findings.append((lineno, category))
        for match in SECRET_ASSIGNMENT.finditer(line):
            if not PLACEHOLDER.search(match.group(1)):
                findings.append((lineno, "secret-assignment"))
        if PRIVATE_IP.search(line):
            findings.append((lineno, "private-ip"))
        for match in INTERNAL_URL.finditer(line):
            host = match.group(1).lower()
            if host.endswith(INTERNAL_SUFFIXES):
                findings.append((lineno, "internal-host"))
        if path.endswith(".toml") and ("wrangler" in path or "production" in path):
            identifier = re.search(r"^\s*(?:account_id|database_id)\s*=\s*['\"]([^'\"]+)['\"]", line)
            if identifier and not re.search(
                r"(?i)example|placeholder|change[_-]?me|^0+(?:-0+)*$", identifier.group(1)
            ):
                findings.append((lineno, "tracked-cloudflare-identifier"))
    return findings


def main() -> int:
    root = Path(__file__).resolve().parents[1]
    forbidden = forbidden_values(os.environ.get("SAMPADA_FORBIDDEN_VALUES", ""))
    findings: list[tuple[str, int, str]] = []
    scanned = 0
    for relative in tracked_files(root):
        path = root / relative
        if not path.is_file():
            continue
        try:
            data = path.read_bytes()
        except OSError:
            continue
        if b"\0" in data:
            continue
        try:
            text = data.decode("utf-8")
        except UnicodeDecodeError:
            continue
        scanned += 1
        is_test = ".test." in str(relative) or str(relative).endswith((".test.ts", ".test.js"))
        is_rfc_vector = "RFC 8291" in text
        is_session_string_fixture = "session-string-rs" in str(relative) and "cases.jsonl" in str(relative)
        for lineno, category in scan_text(str(relative), text, forbidden):
            if is_test and category == "private-ip":
                continue  # test fixtures, not deployment endpoints
            if is_rfc_vector and category == "secret-assignment":
                continue  # published RFC 8291 worked-example vectors
            if is_session_string_fixture and category == "forbidden-deployment-value":
                continue  # test recording of cookie flags for production host
            findings.append((str(relative), lineno, category))

    for path, lineno, category in findings:
        print(f"{path}:{lineno}: {category}")
    print(f"Scanned {scanned} tracked text files; findings: {len(findings)}")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
