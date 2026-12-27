"""Check that relative Markdown links in tracked docs point to existing files."""

from __future__ import annotations

import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
FENCED_CODE = re.compile(r"```.*?```|~~~.*?~~~", re.S)
INLINE_CODE = re.compile(r"`[^`\n]+`")
MD_LINK = re.compile(r"\[[^\]]*\]\(([^)\s]+)(?:\s+[^)]*)?\)")


def check_markdown_links(path: Path, text: str) -> list[str]:
    """Return broken relative file link targets in a Markdown document."""
    cleaned = INLINE_CODE.sub("", FENCED_CODE.sub("", text))
    broken: list[str] = []
    for match in MD_LINK.finditer(cleaned):
        raw = match.group(1).strip("<>")
        if not raw or raw.startswith(("#", "/")) or "://" in raw or raw.startswith("mailto:"):
            continue
        target = raw.split("#", 1)[0].split("?", 1)[0]
        if not target:
            continue
        resolved = (path.parent / target).resolve()
        if not resolved.exists():
            broken.append(f"{path}: broken relative link {raw!r}")
    return broken


def test_tracked_markdown_relative_links_exist():
    output = subprocess.run(
        ["git", "ls-files", "*.md"],
        cwd=ROOT,
        capture_output=True,
        check=True,
        text=True,
    ).stdout
    files = [ROOT / line for line in output.splitlines() if line]
    assert files, "expected tracked Markdown files"
    broken = [issue for path in files for issue in check_markdown_links(path, path.read_text(encoding="utf-8"))]
    assert not broken, "Broken relative Markdown links:\n" + "\n".join(broken)


def test_broken_relative_link_is_caught(tmp_path):
    doc = tmp_path / "docs" / "sample.md"
    doc.parent.mkdir(parents=True)
    text = "See [missing](does/not/exist.md#section) and [anchor](#local) and [ext](https://example.com)."
    issues = check_markdown_links(doc, text)
    assert len(issues) == 1
    assert "does/not/exist.md#section" in issues[0]
