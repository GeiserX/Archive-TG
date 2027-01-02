// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

// With flex-col-reverse the bottom is zero and scrolling up makes scrollTop negative.
const PRELUDE: &str = r"
const pane = { scrollTop: 0, scrollHeight: 4000, clientHeight: 600 }
const messagesContainer = { value: pane }
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
const requestAnimationFrame = (fn) => setTimeout(fn, 16)
";

fn snap(drive: &str, top: i32) {
    let epilogue = [
        "(async () => {\n",
        drive,
        "\nconsole.log(JSON.stringify({ top: pane.scrollTop }))\n})().catch((e) => { console.error(e); process.exit(1) })",
    ].concat();
    let out = run_setup_program(
        &HTML,
        &[
            "const STICK_TO_BOTTOM_PX = ",
            "const isNearMessageBottom = (container) =>",
            "const scrollToBottom = (immediate = false) =>",
        ],
        PRELUDE,
        &epilogue,
    );
    assert_eq!(out, json!({"top":top}));
}

cases!(
    snap,
    reader_keeps_their_place(
        "scrollToBottom()\nawait sleep(50)\npane.scrollTop = -1500\nawait sleep(400)",
        -1500
    ),
    growing_media_near_the_bottom_is_followed(
        "scrollToBottom()\nawait sleep(50)\npane.scrollTop = -120\nawait sleep(400)\nawait sleep(20)",
        0
    ),
    explicit_snap_reaches_bottom_from_far_up(
        "pane.scrollTop = -3000\nscrollToBottom()\nawait sleep(400)\nawait sleep(20)",
        0
    ),
);
