// SPDX-License-Identifier: GPL-3.0-or-later
//! Verify libtest output logs so an empty, crashed, filtered or miscounted run fails CI.

use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Result, bail, ensure};
use clap::Args;
use regex::Regex;

use crate::files::read_text;

static RUNNING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^running ([0-9]+) tests?$").expect("valid regex"));

static SUMMARY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^test result: (ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed; ([0-9]+) ignored; ([0-9]+) measured; ([0-9]+) filtered out(?:; finished in .+)?$",
    )
    .expect("valid regex")
});

#[derive(Args, Clone, Debug)]
pub struct CheckArgs {
    /// Path to the captured `cargo test` stdout log
    pub log: std::path::PathBuf,
    /// Minimum total passed tests across all binaries in the log
    #[arg(long, conflicts_with = "exact_passed")]
    pub min_passed: Option<u64>,
    /// Exact total passed tests across all binaries in the log
    #[arg(long, conflicts_with = "min_passed")]
    pub exact_passed: Option<u64>,
    /// Exact total ignored tests across all binaries in the log
    #[arg(long, default_value_t = 0)]
    pub ignored: u64,
    /// Allow non-zero `filtered out` counts when the invocation filtered on purpose
    #[arg(long)]
    pub allow_filtered: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Totals {
    pub summaries: u64,
    pub passed: u64,
    pub ignored: u64,
    pub filtered: u64,
}

/// Parse every libtest suite header and summary line in `text`.
/// Fails if any `running N tests` header lacks a matching summary line, or if counts disagree.
pub fn parse(text: &str) -> Result<Totals> {
    let mut totals = Totals::default();
    let mut pending: Option<u64> = None;

    for line in text.lines() {
        if let Some(found) = RUNNING.captures(line) {
            ensure!(
                pending.is_none(),
                "a test binary stopped before printing its libtest summary"
            );
            pending = Some(found[1].parse()?);
            continue;
        }
        if let Some(found) = SUMMARY.captures(line) {
            let status = &found[1];
            let passed: u64 = found[2].parse()?;
            let failed: u64 = found[3].parse()?;
            let ignored: u64 = found[4].parse()?;
            let filtered: u64 = found[6].parse()?;
            let Some(expected) = pending.take() else {
                bail!("libtest summary line had no matching `running N tests` header");
            };
            ensure!(
                status == "ok" && failed == 0,
                "libtest reported failure: {line}"
            );
            ensure!(
                passed + failed + ignored == expected,
                "libtest summary ({passed} passed + {failed} failed + {ignored} ignored) != running {expected}"
            );
            totals.summaries += 1;
            totals.passed += passed;
            totals.ignored += ignored;
            totals.filtered += filtered;
        }
    }

    ensure!(
        pending.is_none(),
        "a test binary stopped before printing its libtest summary"
    );
    ensure!(totals.summaries > 0, "no libtest summary line found");
    Ok(totals)
}

pub fn check(text: &str, args: &CheckArgs) -> Result<Totals> {
    let totals = parse(text)?;
    if let Some(min) = args.min_passed {
        ensure!(
            totals.passed >= min,
            "expected at least {min} passed tests, found {}",
            totals.passed
        );
    }
    if let Some(exact) = args.exact_passed {
        ensure!(
            totals.passed == exact,
            "expected exactly {exact} passed tests, found {}",
            totals.passed
        );
    }
    ensure!(
        totals.ignored == args.ignored,
        "expected exactly {} ignored tests, found {}",
        args.ignored,
        totals.ignored
    );
    if !args.allow_filtered {
        ensure!(
            totals.filtered == 0,
            "expected 0 filtered out tests, found {}",
            totals.filtered
        );
    }
    Ok(totals)
}

pub fn main(args: &CheckArgs) -> Result<()> {
    let text = read_text(Path::new(&args.log))?;
    let totals = check(&text, args)?;
    println!(
        "verified {} libtest summaries: {} passed, {} ignored, {} filtered out",
        totals.summaries, totals.passed, totals.ignored, totals.filtered
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(
        min_passed: Option<u64>,
        exact_passed: Option<u64>,
        ignored: u64,
        allow_filtered: bool,
    ) -> CheckArgs {
        CheckArgs {
            log: std::path::PathBuf::new(),
            min_passed,
            exact_passed,
            ignored,
            allow_filtered,
        }
    }

    #[test]
    fn sums_multiple_test_binaries_including_singular_and_zero_suites() {
        let log = "\
running 1 test
test one ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

running 0 tests

test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s

running 75 tests
test result: ok. 0 passed; 0 failed; 75 ignored; 0 measured; 0 filtered out; finished in 0.00s
";
        let totals = check(log, &args(Some(1), None, 75, false)).unwrap();
        assert_eq!(
            totals,
            Totals {
                summaries: 3,
                passed: 1,
                ignored: 75,
                filtered: 0,
            }
        );
    }

    #[test]
    fn rejects_empty_crashed_failed_changed_format_and_mismatched_logs() {
        let cases = [
            ("", "no libtest summary line found"),
            ("all tests passed!\n", "no libtest summary line found"),
            (
                "running 5 tests\ntest a ... ok\n",
                "stopped before printing",
            ),
            (
                "running 5 tests\nrunning 2 tests\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
                "stopped before printing",
            ),
            (
                "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
                "no matching",
            ),
            (
                "running 2 tests\ntest result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n",
                "reported failure",
            ),
            (
                "running 3 tests\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
                "!= running 3",
            ),
        ];
        for (log, expected) in cases {
            let err = check(log, &args(Some(1), None, 0, false))
                .unwrap_err()
                .to_string();
            assert!(err.contains(expected), "{log:?}: {err}");
        }
    }

    #[test]
    fn enforces_passed_ignored_and_filtered_constraints() {
        let zero = "\
running 0 tests
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
";
        assert!(check(zero, &args(Some(1), None, 0, false)).is_err());
        assert!(check(zero, &args(Some(0), None, 0, false)).is_ok());

        let ignored = "\
running 75 tests
test result: ok. 0 passed; 0 failed; 75 ignored; 0 measured; 0 filtered out; finished in 0.00s
";
        assert!(check(ignored, &args(Some(0), None, 75, false)).is_ok());
        assert!(check(ignored, &args(Some(0), None, 0, false)).is_err());
        assert!(check(ignored, &args(Some(1), None, 75, false)).is_err());

        let filtered = "\
running 2 tests
test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 10 filtered out; finished in 0.01s
";
        assert!(check(filtered, &args(None, Some(2), 0, false)).is_err());
        assert!(check(filtered, &args(None, Some(2), 0, true)).is_ok());
        assert!(check(filtered, &args(None, Some(1), 0, true)).is_err());
    }
}
