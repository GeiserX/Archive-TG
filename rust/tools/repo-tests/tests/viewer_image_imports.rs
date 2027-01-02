// SPDX-License-Identifier: GPL-3.0-or-later
use ta_repo_tests::*;

#[test]
fn the_old_wallpaper_mount_path_still_reaches_the_served_static_dir() {
    let dockerfile = read("Dockerfile");
    let target = between(&dockerfile, " AS viewer\n", "\nFROM ");
    let web = one(r"WEB_DIR[= ](\S+)", target);
    assert!(
        re(r"ln -s (\S+) (\S+)")
            .captures_iter(target)
            .any(|c| c[1] == format!("{web}/static") && &c[2] == "/app/src/web/static")
    );
}
