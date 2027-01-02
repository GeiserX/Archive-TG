// SPDX-License-Identifier: GPL-3.0-or-later
//! Build the search query of every Unicode character with Python 9.14.2 and with `ta-search`.
//!
//! The reference needs no packages, but Python 3.14 as 9.14.2 had: the Unicode tables change
//! with the Python version.

use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;

use anyhow::{Context, Result, bail};
use clap::Args as Arguments;
use serde_json::{Value, json};
use ta_xtask::process::canonical;

use crate::oracle::{Oracle, Reference};

#[derive(Arguments)]
pub struct Args {
    /// Checkout of this repository
    #[arg(long, default_value = ".")]
    repo: PathBuf,
    #[command(flatten)]
    reference: Reference,
}

/// All characters without the surrogates, in blocks.
const BLOCK: u32 = 256;
const BLOCKS: u32 = (0x11_0000 - 0x800) / BLOCK;
const SAMPLES: [&str; 9] = [
    "",
    "___",
    "foo_bar",
    "A\0B",
    "line\nbreak",
    "a \"b\" OR (c)",
    "café Ⅳ ²",
    "covid-19",
    "東 京",
];

/// Short texts, every block of characters as one text, and every character alone.
pub fn cases() -> impl Iterator<Item = String> {
    let starts = (0..=u32::from(char::MAX)).step_by(BLOCK as usize);
    let blocks = starts.map(|start| {
        (start..start + BLOCK)
            .filter_map(char::from_u32)
            .collect::<String>()
    });
    let blocks = blocks.filter(|block| !block.is_empty());
    let texts = blocks.flat_map(|block| {
        let alone: Vec<_> = block.chars().map(String::from).collect();
        std::iter::once(block).chain(alone)
    });
    SAMPLES.into_iter().map(str::to_owned).chain(texts)
}

/// How many [`cases`] there must be.
pub const CASES: usize = SAMPLES.len() + BLOCKS as usize + (BLOCKS * BLOCK) as usize;

/// The line that the Rust side must print for an answer `[has words, query]` of Python.
pub fn expected_line(answer: &Value) -> Result<String> {
    let words = answer[0].as_bool().context("the reference gave no flag")?;
    Ok(match &answer[1] {
        Value::Null => format!("{words}\tnone\n"),
        query => format!(
            "{words}\tsome\t{}\n",
            query.as_str().context("the reference gave no query")?
        ),
    })
}

pub fn main(args: &Args) -> Result<()> {
    let (repo, reference) = (canonical(&args.repo)?, args.reference.checked()?);
    let mut oracle = Oracle::start(&reference, &[])?;
    let python = oracle.ask(&json!(["version"]))?;
    let minor = python["python"].as_str().unwrap_or_default();
    if !minor.starts_with("3.14.") {
        bail!("the reference runs on Python {minor}, and its Unicode tables are those of 3.14");
    }
    let mut command = Command::new("cargo");
    command.args([
        "run",
        "--locked",
        "--quiet",
        "-p",
        "ta-search",
        "--example",
        "compare",
    ]);
    let pipes = command
        .current_dir(repo.join("rust"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut rust = pipes.spawn().context("cannot start cargo")?;
    let mut input = rust.stdin.take().expect("piped");
    let writer = thread::spawn(move || -> std::io::Result<()> {
        let mut text = std::io::BufWriter::new(&mut input);
        for case in cases() {
            let codes: Vec<_> = case
                .chars()
                .map(|c| format!("{:x}", u32::from(c)))
                .collect();
            writeln!(text, "{}", codes.join(" "))?;
        }
        text.flush()
    });
    let mut lines = BufReader::new(rust.stdout.take().expect("piped"));
    let mut line = |line: &mut String| -> Result<()> {
        line.clear();
        lines
            .read_line(line)
            .map(drop)
            .context("the Rust side stopped")
    };
    let result = compare(&mut oracle, &mut line);
    // The reader ends first, so a writer that still waits stops too.
    drop(lines);
    let written = writer.join().expect("the writer does not panic");
    let status = rust.wait()?;
    let count = result?;
    written.context("the Rust side did not read every input")?;
    if !status.success() {
        bail!("the Rust side failed: {status}");
    }
    oracle.finish()?;
    println!(
        "Matched the PostgreSQL expression and {count} search inputs across all Unicode scalar values."
    );
    Ok(())
}

fn compare(oracle: &mut Oracle, next: &mut impl FnMut(&mut String) -> Result<()>) -> Result<usize> {
    let mut line = String::new();
    let (mut cases, mut count) = (cases().peekable(), 0);
    while cases.peek().is_some() {
        let batch: Vec<_> = cases.by_ref().take(20_000).collect();
        let answer = oracle.ask(&json!(["search", batch]))?;
        if count == 0 {
            next(&mut line)?;
            let sql = answer[0]
                .as_str()
                .unwrap_or_default()
                .replace(":fts_search", "$1");
            if sql.is_empty() || line.trim_end_matches('\n') != sql {
                bail!("the PostgreSQL search expression differs: Python {sql:?}, Rust {line:?}");
            }
        }
        let answers = answer[1]
            .as_array()
            .filter(|answers| answers.len() == batch.len());
        for answer in answers.context("the reference gave another number of answers")? {
            count += 1;
            next(&mut line)?;
            let expected = expected_line(answer)?;
            if line != expected {
                bail!("search input {count} differs: Python {expected:?}, Rust {line:?}");
            }
        }
    }
    next(&mut line)?;
    if count != CASES || !line.is_empty() {
        bail!("{count} search inputs were compared instead of {CASES}, or Rust wrote too much");
    }
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_character_is_a_case() {
        let all: Vec<_> = cases().collect();
        assert_eq!((all.len(), CASES), (1_116_417, 1_116_417));
        let mut alone: Vec<_> = all[SAMPLES.len()..]
            .iter()
            .filter(|case| case.chars().count() == 1)
            .collect();
        alone.sort();
        alone.dedup();
        assert_eq!(alone.len(), 0x11_0000 - 0x800);
    }

    #[test]
    fn a_missing_query_is_not_an_empty_one() {
        assert_eq!(
            expected_line(&json!([false, null])).unwrap(),
            "false\tnone\n"
        );
        assert_eq!(expected_line(&json!([true, ""])).unwrap(), "true\tsome\t\n");
        assert!(
            expected_line(&json!([1, null])).is_err() && expected_line(&json!([true, 1])).is_err()
        );
    }
}
