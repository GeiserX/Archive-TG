// SPDX-License-Identifier: GPL-3.0-or-later
use ta_repo_tests::*;

#[test]
fn upgrading_start_capture_covers_viewer_first_order() {
    let text = read("docs/operations/upgrading.md");
    let s = between(
        &text,
        "Then start the backup and wait for its startup migration",
        "### Roll back to 9.x",
    );
    assert!(s.contains("DATABASE_TIMEOUT"));
    either(
        &s.to_lowercase(),
        "whichever service reaches the database first",
        "starting both services together",
    );
}
