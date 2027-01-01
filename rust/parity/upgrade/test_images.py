# SPDX-License-Identifier: GPL-3.0-or-later
"""Offline controls for the historical rollback baseline of the image driver.

The tests of `ta-xtask upgrade-images` cover the verdict of the workflow.
"""

import shutil
import sys

import pytest

from rust.parity.upgrade import images


def test_reference_must_use_the_current_comparison(tmp_path):
    oracle = tmp_path / "oracle"
    archive = oracle / "telegram_archive"
    archive.mkdir(parents=True)
    (archive / "alembic.ini").touch()
    dest = oracle / "rust/parity"
    shutil.copytree(images.ROOT / "rust/parity", dest)
    for relative in images.REFERENCE_FILES:
        if not (oracle / relative).exists():
            (oracle / relative).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(images.ROOT / relative, oracle / relative)
    args = [
        "v9.14.2",
        "--reference",
        str(oracle),
        "--viewer",
        sys.executable,
        "--rust",
        sys.executable,
        "--out",
        str(tmp_path / "evidence"),
    ]
    selected = images.parse(args)
    assert selected.reference == oracle.resolve()
    assert selected.repo == images.ROOT
    (dest / "viewer/v10_shapes.py").write_text("# stale response expectations\n")
    with pytest.raises(SystemExit) as error:
        images.parse(args)
    assert error.value.code == 2
    shutil.copyfile(images.ROOT / "rust/parity/viewer/v10_shapes.py", dest / "viewer/v10_shapes.py")
    images.parse(args)
    # v10_shapes.py reads ta-viewer files on import; a reference without them cannot compare.
    (oracle / "rust/crates/ta-viewer/src/docs.rs").unlink()
    with pytest.raises(SystemExit) as error:
        images.parse(args)
    assert error.value.code == 2


def test_9142_needs_a_clean_published_start_on_a_v10_archive():
    digest = "2" * 64
    sections = {name: {"passed": True, "findings": []} for name in images.SECTIONS}
    report = {
        "passed": True,
        "telegram_archive": "9.14.2",
        "rust": {"sha256": digest},
        "backends": {db: {"failed": False, "sections": dict(sections)} for db in ("postgres", "sqlite")},
    }
    # Older releases do not start the published 9.14.2 image; 9.14.2 must.
    assert images.check_report(report, digest, "v9.10.0") == []
    assert images.check_report(report, digest, "v9.14.2")
    for outcome in report["backends"].values():
        outcome["sections"]["published-9-start"] = {"passed": True, "findings": []}
    assert images.check_report(report, digest, "v9.14.2") == []
    # A start that changed a row is not a pass.
    changed = {"passed": False, "findings": [{"kind": "rows", "table": "messages"}]}
    report["backends"]["sqlite"]["sections"]["published-9-start"] = changed
    assert images.check_report(report, digest, "v9.14.2")
