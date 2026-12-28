#!/usr/bin/env python3
"""Generate structured, user-friendly Markdown release notes from git history.

GitHub's built-in `generate_release_notes: true` only lists merged Pull Requests
and ignores direct commits to `main`. This script inspects `git log` between the
previous semantic version tag and the target tag (or HEAD), groups conventional
commits into readable sections, extracts bullet points from multi-line commit
bodies when present, and writes clean Markdown suitable for both GitHub Releases
and the in-app `System -> Software Updates -> What's New` viewer.
"""

from __future__ import annotations

import argparse
import os
import re
import subprocess
import sys
from pathlib import Path

SECTION_ORDER = [
    ("security", "Security"),
    ("features", "New Features"),
    ("ui", "UI & Home Assistant"),
    ("fixes", "Bug Fixes"),
    ("improvements", "Improvements"),
    ("dependencies", "Dependencies"),
    ("maintenance", "Maintenance & Docs"),
]

UI_SCOPES = {"ui", "web", "frontend", "homeassistant", "ha", "card", "pwa"}
DEP_SCOPES = {"deps", "deps-dev"}
SKIP_PATTERNS = [
    re.compile(r"^chore(\([^)]+\))?:\s*bump version\b", re.IGNORECASE),
    re.compile(r"^chore\(release\):", re.IGNORECASE),
    re.compile(r"^release\s+v?\d+\.\d+", re.IGNORECASE),
    re.compile(r"^merge\s+", re.IGNORECASE),
]
CONVENTIONAL_RE = re.compile(
    r"^(?P<ctype>[a-zA-Z]+)(?:\((?P<scope>[^)]+)\))?(?P<breaking>!)?:\s*(?P<desc>.+)$"
)
BULLET_RE = re.compile(r"^\s*[-*]\s+(.+)$")


def run_git(*args: str) -> str:
    proc = subprocess.run(
        ["git", *args],
        check=True,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
    )
    return proc.stdout


def ref_exists(ref: str) -> bool:
    proc = subprocess.run(
        ["git", "rev-parse", "--verify", "--quiet", f"{ref}^{{commit}}"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    return proc.returncode == 0


def is_ancestor(older: str, newer: str) -> bool:
    proc = subprocess.run(
        ["git", "merge-base", "--is-ancestor", older, newer],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    return proc.returncode == 0


def detect_repo_slug() -> str | None:
    env_repo = os.environ.get("GITHUB_REPOSITORY", "").strip()
    if env_repo:
        return env_repo
    try:
        url = run_git("remote", "get-url", "origin").strip()
    except subprocess.CalledProcessError:
        return None
    m = re.search(r"github\.com[:/]([^/]+/[^/]+?)(?:\.git)?$", url)
    return m.group(1) if m else None


def find_previous_tag(target_ref: str, exclude_tag: str | None) -> str | None:
    try:
        tags = [t.strip() for t in run_git("tag", "--sort=-v:refname").splitlines() if t.strip()]
    except subprocess.CalledProcessError:
        return None

    target_sha = run_git("rev-parse", f"{target_ref}^{{commit}}").strip()
    for tag in tags:
        if exclude_tag and tag == exclude_tag:
            continue
        try:
            tag_sha = run_git("rev-parse", f"{tag}^{{commit}}").strip()
        except subprocess.CalledProcessError:
            continue
        if tag_sha == target_sha:
            continue
        if is_ancestor(tag, target_ref):
            return tag
    return None


def capitalize_first(text: str) -> str:
    text = text.strip()
    if not text:
        return text
    # Preserve leading backticks or lowercase identifiers like `sprinklrs-card.js`.
    if text[0].islower() and not text.startswith(("http://", "https://")):
        return text[0].upper() + text[1:]
    return text


def format_scope(scope: str) -> str:
    special = {
        "ui": "UI",
        "api": "API",
        "ha": "Home Assistant",
        "homeassistant": "Home Assistant",
        "mqtt": "MQTT",
        "ci": "CI",
        "tls": "TLS",
        "gpio": "GPIO",
        "pwa": "PWA",
    }
    key = scope.strip().lower()
    return special.get(key, scope.strip().capitalize())


def classify_commit(subject: str) -> tuple[str, str | None, str]:
    """Return (section_key, formatted_scope_or_none, cleaned_description)."""
    m = CONVENTIONAL_RE.match(subject.strip())
    if not m:
        return ("maintenance", None, capitalize_first(subject))

    ctype = m.group("ctype").lower()
    scope_raw = (m.group("scope") or "").strip()
    desc = capitalize_first(m.group("desc"))
    scope_lower = scope_raw.lower()
    scope_fmt = format_scope(scope_raw) if scope_raw else None

    if ctype in {"security", "sec"}:
        return ("security", scope_fmt, desc)
    if ctype == "feat":
        if scope_lower in UI_SCOPES:
            return ("ui", scope_fmt, desc)
        return ("features", scope_fmt, desc)
    if ctype == "fix":
        return ("fixes", scope_fmt, desc)
    if ctype in {"perf", "refactor"}:
        return ("improvements", scope_fmt, desc)
    if scope_lower in DEP_SCOPES:
        return ("dependencies", None, desc)
    return ("maintenance", scope_fmt, desc)


def extract_body_bullets(body: str) -> list[str]:
    bullets: list[str] = []
    for line in body.splitlines():
        m = BULLET_RE.match(line)
        if m:
            item = capitalize_first(m.group(1))
            if item:
                bullets.append(item)
    return bullets


def build_release_notes(tag: str, repo: str | None) -> str:
    target_ref = tag if ref_exists(tag) else "HEAD"
    prev_tag = find_previous_tag(target_ref, exclude_tag=tag)
    log_range = f"{prev_tag}..{target_ref}" if prev_tag else target_ref

    raw = run_git("log", "--no-merges", "--format=%H%x1f%s%x1f%b%x1e", log_range)
    sections: dict[str, list[str]] = {key: [] for key, _ in SECTION_ORDER}
    seen: set[str] = set()

    for record in raw.split("\x1e"):
        record = record.strip()
        if not record:
            continue
        parts = record.split("\x1f")
        if len(parts) < 2:
            continue
        subject = parts[1].strip()
        body = parts[2] if len(parts) >= 3 else ""

        if not subject or any(p.search(subject) for p in SKIP_PATTERNS):
            continue

        sec_key, scope_fmt, desc = classify_commit(subject)
        body_bullets = [] if sec_key == "dependencies" else extract_body_bullets(body)

        if len(body_bullets) >= 2:
            entries = body_bullets
        else:
            entry = f"**{scope_fmt}**: {desc}" if scope_fmt else desc
            entries = [entry]

        for item in entries:
            norm = item.lower()
            if norm not in seen:
                seen.add(norm)
                sections[sec_key].append(item)

    lines: list[str] = []
    has_changes = False
    for key, title in SECTION_ORDER:
        items = sections[key]
        if not items:
            continue
        has_changes = True
        lines.append(f"### {title}")
        for item in items:
            lines.append(f"- {item}")
        lines.append("")

    if not has_changes:
        lines.append("### Changes")
        lines.append(f"- Maintenance release `{tag}`.")
        lines.append("")

    lines.extend(
        [
            "### Upgrading",
            "- **Web UI**: Open **System → Software Updates**, click **Check for Updates**, then **Verify & Install**.",
            "- **Verification**: Release binaries include `.sha256` and `.sig` (Ed25519) files and are verified before atomic swap.",
        ]
    )

    if prev_tag and repo:
        lines.append("")
        lines.append(f"**Full Changelog**: https://github.com/{repo}/compare/{prev_tag}...{tag}")

    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    parser = argparse.ArgumentParser(description="Generate structured release notes from git log.")
    parser.add_argument(
        "--tag",
        default=None,
        help="Release tag name (defaults to exact tag on HEAD or 'HEAD').",
    )
    parser.add_argument(
        "--repo",
        default=None,
        help="GitHub repository slug owner/name (auto-detected if omitted).",
    )
    parser.add_argument(
        "--out",
        default=None,
        help="Optional output Markdown file path (writes to stdout if omitted).",
    )
    args = parser.parse_args()

    tag = args.tag
    if not tag:
        try:
            tag = run_git("describe", "--tags", "--exact-match").strip()
        except subprocess.CalledProcessError:
            tag = "HEAD"

    repo = args.repo or detect_repo_slug()
    notes = build_release_notes(tag, repo)

    if args.out:
        Path(args.out).write_text(notes, encoding="utf-8")
    else:
        sys.stdout.write(notes)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
