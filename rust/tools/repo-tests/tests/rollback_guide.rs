// SPDX-License-Identifier: GPL-3.0-or-later
use std::collections::BTreeSet;
use ta_repo_tests::*;

const GUIDE: &str = "docs/operations/upgrading.md";
#[test]
fn windows_shells_named_for_the_native_command_get_a_download_that_works_there() {
    let text = read(GUIDE);
    let s = after(&text, "#### Revoke viewer logins")
        .split("\n### ")
        .next()
        .unwrap();
    contains(s, &["cmd.exe", "PowerShell"]);
    let sh = matches("(?ms)^```sh\n(.*?)^```$", s).join("\n");
    let urls: BTreeSet<_> = matches(r"(https://\S+/prepare_viewer_rollback\.py)", &sh)
        .into_iter()
        .collect();
    assert_eq!(urls.len(), 1);
    let url = urls.first().unwrap();
    let cmd = one("(?ms)^```bat\n(.*?)^```$", s);
    let ps = one("(?ms)^```powershell\n(.*?)^```$", s);
    for block in [&cmd, &ps] {
        assert!(!block.contains("mkdir -p") && !block.replace(url, "").contains('/'));
        assert!(block.contains(&format!(
            r"curl.exe -fsSLo ..\ta-rollback\prepare_viewer_rollback.py {url}"
        )));
    }
    assert!(
        cmd.lines()
            .any(|l| l == r"if not exist ..\ta-rollback mkdir ..\ta-rollback")
    );
    assert!(ps.contains(r"New-Item -ItemType Directory -Force ..\ta-rollback"));
}

#[test]
fn every_helper_download_accepts_revision_045() {
    let url = re(
        r"Archive-TG/v(\d+)\.(\d+)\.\d+/scripts/(?:prepare_viewer_rollback\.py|rollback-viewer\.sh)",
    );
    for (path, count) in [(GUIDE, 4), ("docs/getting-started/unraid.md", 1)] {
        let versions: Vec<(u32, u32)> = url
            .captures_iter(&read(path))
            .map(|c| (c[1].parse().unwrap(), c[2].parse().unwrap()))
            .collect();
        assert_eq!(versions.len(), count, "{path}");
        assert!(versions.iter().all(|v| *v >= (10, 4)), "{path}");
    }
}
