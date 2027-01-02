"""Check that relative Markdown links in tracked docs point to existing files."""

from __future__ import annotations

import re
import subprocess
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parents[2]
FENCE_PREFIX = re.compile(r"^(?:[ \t]*>[ \t]*|[ \t]*(?:[-*+]|\d+[.)])[ \t]+|[ \t])*")
FENCE_OPEN = re.compile(r"^(`{3,}|~{3,})(.*)$")
MD_LINK = re.compile(r"\[[^\]]*\]\((?:<([^>\n]+)>|([^)\s]+))(?:\s+[^)]*)?\)")
REF_DEF = re.compile(r"^[ \t]{0,3}\[([^\]]+)\]:[ \t]*(?:<([^>\n]+)>|([^\s]+))")
REF_FULL_OR_COLLAPSED = re.compile(r"\[([^\]]+)\]\[([^\]]*)\]")
REF_SHORT = re.compile(r"\[([^\]]+)\]")
URL_SCHEME = re.compile(r"^[A-Za-z][A-Za-z0-9+.-]*:")
# This report records past work as it was, so its links to files that were removed later stay.
HISTORY = ROOT / "docs" / "rust-rewrite" / "tidy-repo-report.md"
REMOVED_LATER = ("../../rust/packaging/wheel.py", "../../rust/packaging/tests/test_wheel.py")


def _normalize_ref(label: str) -> str:
    return re.sub(r"\s+", " ", label.strip()).casefold()


def _strip_fenced_code(text: str) -> tuple[str, bool]:
    """Remove fenced code blocks line by line; return (kept_text, unclosed)."""
    kept: list[str] = []
    fence_char: str | None = None
    fence_len = 0

    for line in text.splitlines(keepends=True):
        stripped_nl = line.rstrip("\r\n")
        prefix = FENCE_PREFIX.match(stripped_nl)
        rest = stripped_nl[prefix.end() :] if prefix else stripped_nl

        if fence_char is None:
            match = FENCE_OPEN.match(rest)
            if match:
                marker, info = match.group(1), match.group(2)
                if marker[0] == "`" and "`" in info:
                    kept.append(line)
                else:
                    fence_char = marker[0]
                    fence_len = len(marker)
            else:
                kept.append(line)
        else:
            if re.match(rf"^{re.escape(fence_char)}{{{fence_len},}}[ \t]*$", rest):
                fence_char = None
                fence_len = 0

    return "".join(kept), fence_char is not None


def _strip_inline_code(text: str) -> str:
    """Remove CommonMark inline code spans matching equal-length backtick runs."""
    out: list[str] = []
    i = 0
    n = len(text)
    while i < n:
        if text[i] != "`":
            out.append(text[i])
            i += 1
            continue
        run_end = i
        while run_end < n and text[run_end] == "`":
            run_end += 1
        tick_len = run_end - i
        j = run_end
        close_end = -1
        while j < n:
            if text[j] != "`":
                j += 1
                continue
            cand_end = j
            while cand_end < n and text[cand_end] == "`":
                cand_end += 1
            if cand_end - j == tick_len:
                close_end = cand_end
                break
            j = cand_end
        if close_end != -1:
            out.append(" ")
            i = close_end
        else:
            out.append(text[i:run_end])
            i = run_end
    return "".join(out)


def _check_target(path: Path, raw: str, broken: list[str]) -> None:
    raw = raw.strip("<>")
    if not raw or raw.startswith(("#", "/")) or URL_SCHEME.match(raw):
        return
    target = raw.split("#", 1)[0].split("?", 1)[0]
    if not target:
        return
    resolved = (path.parent / unquote(target)).resolve()
    if not resolved.exists():
        broken.append(f"{path}: broken relative link {raw!r}")


def check_markdown_links(path: Path, text: str) -> list[str]:
    """Return broken relative file link targets and unclosed fences in a Markdown document."""
    broken: list[str] = []
    no_fences, unclosed = _strip_fenced_code(text)
    if unclosed:
        broken.append(f"{path}: unclosed code fence")

    ref_defs: dict[str, str] = {}
    body_lines: list[str] = []
    for line in no_fences.splitlines(keepends=True):
        m_def = REF_DEF.match(line.rstrip("\r\n"))
        if m_def:
            key = _normalize_ref(m_def.group(1))
            ref_defs.setdefault(key, m_def.group(2) or m_def.group(3))
        else:
            body_lines.append(line)

    cleaned = _strip_inline_code("".join(body_lines))

    def _collect_inline(match: re.Match[str]) -> str:
        raw = match.group(1) or match.group(2)
        _check_target(path, raw, broken)
        return " "

    without_inline = MD_LINK.sub(_collect_inline, cleaned)

    used_refs: list[str] = []
    seen_refs: set[str] = set()

    def _record_ref(label: str) -> None:
        key = _normalize_ref(label)
        if key in ref_defs and key not in seen_refs:
            seen_refs.add(key)
            used_refs.append(key)

    def _collect_full_ref(match: re.Match[str]) -> str:
        _record_ref(match.group(2) if match.group(2) else match.group(1))
        return " "

    without_full_refs = REF_FULL_OR_COLLAPSED.sub(_collect_full_ref, without_inline)
    for match in REF_SHORT.finditer(without_full_refs):
        _record_ref(match.group(1))

    for key in used_refs:
        _check_target(path, ref_defs[key], broken)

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
    known = [f"{HISTORY}: broken relative link {raw!r}" for raw in REMOVED_LATER]
    unexpected = [issue for issue in broken if issue not in known]
    assert not unexpected, "Broken relative Markdown links:\n" + "\n".join(unexpected)
    assert sorted(broken) == sorted(known), "REMOVED_LATER names a link that works again"


def test_broken_relative_link_is_caught(tmp_path):
    doc = tmp_path / "docs" / "sample.md"
    doc.parent.mkdir(parents=True)
    text = (
        "See [missing](does/not/exist.md#section), [anchor](#local), "
        "[ext](https://example.com), [mail](mailto:a@example.com), and [phone](tel:+1234567890)."
    )
    issues = check_markdown_links(doc, text)
    assert len(issues) == 1
    assert "does/not/exist.md#section" in issues[0]


def test_four_backtick_fence_hides_inner_triple_backticks(tmp_path):
    doc = tmp_path / "docs" / "sample.md"
    doc.parent.mkdir(parents=True)
    text = "````markdown\n```\n[inside-four](missing-inside.md)\n```\n````\n[outside](missing-outside.md)\n"
    issues = check_markdown_links(doc, text)
    assert len(issues) == 1
    assert "missing-outside.md" in issues[0]


def test_tilde_fence_hides_inner_backticks(tmp_path):
    doc = tmp_path / "docs" / "sample.md"
    doc.parent.mkdir(parents=True)
    text = "~~~~markdown\n```\n~~~\n[inside-tilde](missing-inside.md)\n```\n~~~~\n[outside](missing-outside.md)\n"
    issues = check_markdown_links(doc, text)
    assert len(issues) == 1
    assert "missing-outside.md" in issues[0]


def test_used_and_unused_reference_links(tmp_path):
    doc = tmp_path / "docs" / "sample.md"
    doc.parent.mkdir(parents=True)
    (tmp_path / "docs" / "exists.md").write_text("ok", encoding="utf-8")
    text = (
        "See [good][Good   Ref], [bad][Bad Ref], and [not a ref][undefined].\n\n"
        "[good ref]: exists.md\n"
        "[good ref]: ignored-duplicate.md\n"
        "[bad ref]: missing-ref.md\n"
        "[unused ref]: also-missing.md\n"
    )
    issues = check_markdown_links(doc, text)
    assert len(issues) == 1
    assert "missing-ref.md" in issues[0]


def test_short_and_collapsed_reference_links(tmp_path):
    doc = tmp_path / "docs" / "sample.md"
    doc.parent.mkdir(parents=True)
    text = (
        "See [Short Ref] and [Collapsed Ref][].\n\n"
        "[short ref]: missing-short.md\n"
        "[collapsed ref]: missing-collapsed.md\n"
    )
    issues = check_markdown_links(doc, text)
    assert len(issues) == 2
    assert any("missing-short.md" in issue for issue in issues)
    assert any("missing-collapsed.md" in issue for issue in issues)


def test_percent_encoded_relative_paths(tmp_path):
    doc = tmp_path / "docs" / "sample.md"
    doc.parent.mkdir(parents=True)
    (tmp_path / "docs" / "my doc.md").write_text("ok", encoding="utf-8")
    (tmp_path / "docs" / "a#b.md").write_text("ok", encoding="utf-8")
    text = "See [ok](my%20doc.md#sec), [hash](a%23b.md#top), and [bad](no%20such%20file.md).\n"
    issues = check_markdown_links(doc, text)
    assert len(issues) == 1
    assert "no%20such%20file.md" in issues[0]


def test_unclosed_fence_is_reported(tmp_path):
    doc = tmp_path / "docs" / "sample.md"
    doc.parent.mkdir(parents=True)
    text = "```python\nx = 1\n"
    issues = check_markdown_links(doc, text)
    assert len(issues) == 1
    assert "unclosed" in issues[0].lower()


def test_double_backtick_inline_code_hides_link(tmp_path):
    doc = tmp_path / "docs" / "sample.md"
    doc.parent.mkdir(parents=True)
    text = "Ignore ``[inline `code`](missing-inline.md)`` and catch [real](missing-real.md).\n"
    issues = check_markdown_links(doc, text)
    assert len(issues) == 1
    assert "missing-real.md" in issues[0]
