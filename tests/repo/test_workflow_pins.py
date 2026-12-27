"""Workflow security hygiene: SHA-pinned actions, checkout credentials, timeouts, permissions."""

from __future__ import annotations

import re
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
WORKFLOWS = REPO / ".github" / "workflows"
FULL_SHA = re.compile(r"^[^@]+@[0-9a-f]{40}$")
KEY_RE = re.compile(r"^([ ]*)(-\s+)?([A-Za-z0-9_.-]+):(.*)$")


def _strip_comment(value: str) -> str:
    in_single = False
    in_double = False
    for idx, ch in enumerate(value):
        if ch == "\x27" and not in_double:
            in_single = not in_single
        elif ch == '"' and not in_single:
            in_double = not in_double
        elif ch == "#" and not in_single and not in_double and (idx == 0 or value[idx - 1].isspace()):
            return value[:idx].strip()
    return value.strip()


def _unquote(value: str) -> str:
    val = _strip_comment(value)
    if len(val) >= 2 and val[0] == val[-1] and val[0] in ("\x27", '"'):
        return val[1:-1]
    return val


def audit_workflow_text(name: str, text: str) -> list[str]:
    """Audit a GitHub Actions workflow YAML file without requiring PyYAML.

    Reads only the 2-space block style of this repo; does not parse quoted
    keys, flow mappings, job-level uses, or 4-space indentation.
    """
    lines = text.splitlines()
    wf_permissions = False
    jobs: dict[str, dict[str, object]] = {}

    in_jobs = False
    current_job: str | None = None
    in_steps = False
    steps_indent = 0
    current_step: dict[str, object] | None = None
    in_with = False
    with_indent = 0
    block_scalar_indent: int | None = None

    for lineno, raw in enumerate(lines, start=1):
        stripped = raw.strip()
        if not stripped or stripped.startswith("#"):
            continue
        indent = len(raw) - len(raw.lstrip(" "))

        if block_scalar_indent is not None:
            if indent > block_scalar_indent:
                continue
            block_scalar_indent = None

        if indent == 0:
            in_jobs = False
            current_job = None
            in_steps = False
            current_step = None
            in_with = False
            if stripped.startswith("permissions:"):
                wf_permissions = True
            elif stripped.startswith("jobs:"):
                in_jobs = True
            continue

        if not in_jobs:
            continue

        if indent == 2 and not stripped.startswith("-"):
            m = KEY_RE.match(raw)
            if m:
                current_job = m.group(3)
                jobs[current_job] = {
                    "has_steps": False,
                    "has_timeout": False,
                    "has_permissions": False,
                    "steps": [],
                }
                in_steps = False
                current_step = None
                in_with = False
            continue

        if current_job is None:
            continue

        job = jobs[current_job]

        if indent == 4 and not stripped.startswith("-"):
            in_steps = False
            current_step = None
            in_with = False
            m = KEY_RE.match(raw)
            if m:
                key = m.group(3)
                val = _strip_comment(m.group(4))
                if key == "timeout-minutes":
                    job["has_timeout"] = True
                elif key == "permissions":
                    job["has_permissions"] = True
                elif key == "steps":
                    job["has_steps"] = True
                    in_steps = True
                    steps_indent = indent
                if val in ("|", "|-", "|+", ">", ">-", ">+"):
                    block_scalar_indent = indent
            continue

        if not in_steps or indent < steps_indent or (indent == steps_indent and not stripped.startswith("-")):
            continue

        if in_with and indent <= with_indent:
            in_with = False

        if stripped.startswith("-"):
            # New step item (e.g. `- uses: ...`, `- name: ...`, `- &anchor`, `- *alias`).
            current_step = {"lineno": lineno, "uses": None, "persist_credentials": None}
            job["steps"].append(current_step)  # type: ignore[union-attr]
            in_with = False
            after_dash = stripped[1:].lstrip()
            if after_dash.startswith("&") or after_dash.startswith("*"):
                continue
            m = KEY_RE.match(raw)
            if m:
                key = m.group(3)
                val = _unquote(m.group(4))
                if key == "uses":
                    current_step["uses"] = val
                elif key == "with":
                    in_with = True
                    with_indent = indent + 2
                if _strip_comment(m.group(4)) in ("|", "|-", "|+", ">", ">-", ">+"):
                    block_scalar_indent = indent + 2
            continue

        if current_step is None:
            continue

        m = KEY_RE.match(raw)
        if not m:
            continue
        key = m.group(3)
        raw_val = _strip_comment(m.group(4))
        val = _unquote(m.group(4))

        if in_with:
            if key == "persist-credentials":
                current_step["persist_credentials"] = val.lower()
            if raw_val in ("|", "|-", "|+", ">", ">-", ">+"):
                block_scalar_indent = indent
            continue

        if key == "uses":
            current_step["uses"] = val
        elif key == "with":
            in_with = True
            with_indent = indent
        if raw_val in ("|", "|-", "|+", ">", ">-", ">+"):
            block_scalar_indent = indent

    issues: list[str] = []
    for job_name, job in jobs.items():
        if not job["has_steps"]:
            continue
        if not job["has_timeout"]:
            issues.append(f"{name}: job {job_name!r} is missing timeout-minutes")
        if not wf_permissions and not job["has_permissions"]:
            issues.append(f"{name}: job {job_name!r} has no workflow- or job-level permissions")
        for step in job["steps"]:  # type: ignore[attr-defined]
            uses = step["uses"]
            if not uses or uses.startswith("./") or uses.startswith("docker://"):
                continue
            if not FULL_SHA.match(uses):
                issues.append(f"{name}:{step['lineno']}: action {uses!r} is not pinned to a 40-char SHA")
            if uses.startswith("actions/checkout@") and step["persist_credentials"] != "false":
                issues.append(
                    f"{name}:{step['lineno']}: actions/checkout in job {job_name!r} must set persist-credentials: false"
                )
    return issues


def _workflow_files(directory: Path = WORKFLOWS) -> list[Path]:
    return sorted([*directory.glob("*.yml"), *directory.glob("*.yaml")])


def test_every_workflow_pins_actions_sets_timeouts_permissions_and_checkout_credentials():
    workflow_files = _workflow_files()
    assert workflow_files, "expected workflow YAML files under .github/workflows/"
    issues = [
        issue for path in workflow_files for issue in audit_workflow_text(path.name, path.read_text(encoding="utf-8"))
    ]
    assert not issues, "Workflow hygiene violations:\n" + "\n".join(issues)


def test_parser_catches_violations():
    """Guard the guard: synthetic violations must be reported."""
    bad = """name: Bad
on: push
jobs:
  check:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v7
      - uses: actions/setup-python@v7
"""
    issues = audit_workflow_text("bad.yml", bad)
    assert any("missing timeout-minutes" in i for i in issues)
    assert any("no workflow- or job-level permissions" in i for i in issues)
    assert any("actions/checkout@v7" in i and "40-char SHA" in i for i in issues)
    assert any("persist-credentials: false" in i for i in issues)
    assert any("actions/setup-python@v7" in i and "40-char SHA" in i for i in issues)


def test_parser_catches_indentless_steps_and_accepts_clean_indentless_steps():
    bad = """name: Indentless Bad
on: push
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
    - uses: actions/checkout@v7
    - name: Setup
      uses: actions/setup-python@v7
"""
    issues = audit_workflow_text("indentless-bad.yml", bad)
    assert len(issues) == 3, issues
    assert any("actions/checkout@v7" in i and "40-char SHA" in i for i in issues)
    assert any("persist-credentials: false" in i for i in issues)
    assert any("actions/setup-python@v7" in i and "40-char SHA" in i for i in issues)

    good = """name: Indentless Good
on: push
permissions:
  contents: read
jobs:
  check:
    runs-on: ubuntu-latest
    timeout-minutes: 10
    steps:
    - uses: actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1
      with:
        persist-credentials: false
    - name: Setup
      uses: actions/setup-python@6d4fd22b20465ccc0f7354476588e8df7c9ca0e0
"""
    assert audit_workflow_text("indentless-good.yml", good) == []


def test_workflow_files_finds_both_yml_and_yaml(tmp_path):
    (tmp_path / "a.yml").write_text("", encoding="utf-8")
    (tmp_path / "b.yaml").write_text("", encoding="utf-8")
    (tmp_path / "c.txt").write_text("", encoding="utf-8")
    assert [p.name for p in _workflow_files(tmp_path)] == ["a.yml", "b.yaml"]
