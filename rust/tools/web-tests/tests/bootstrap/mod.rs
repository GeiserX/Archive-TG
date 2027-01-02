// SPDX-License-Identifier: GPL-3.0-or-later

/// Drop whole comment lines but keep inline text and URL literals.
pub fn code_only(body: &str) -> String {
    body.lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}
