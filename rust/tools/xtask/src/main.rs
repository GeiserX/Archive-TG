// SPDX-License-Identifier: GPL-3.0-or-later
//! The packaging, release, CI and documentation tools of Archive-TG.

mod browser_demo;
mod html;
mod images;
mod logo_sheet;
#[cfg(test)]
#[path = "process/tests/programs.rs"]
mod programs;
mod release_archives;
mod release_notes;
mod site_check;
mod test_log;
mod upgrade_images;
use ta_xtask::{files, process, py, url};
mod wheel;

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "ta-xtask", about)]
struct Cli {
    #[command(subcommand)]
    task: Task,
}

#[derive(Subcommand)]
enum Task {
    /// Build, check, smoke-test and release-gate the Python wheels
    Wheel {
        #[command(subcommand)]
        task: wheel::Task,
    },
    /// Turn the checked wheels into the downloads of the GitHub Release
    ReleaseArchives {
        #[command(subcommand)]
        task: release_archives::Task,
    },
    /// Write the changelog entry of a tag with absolute links
    ReleaseNotes { tag: String, out: PathBuf },
    /// Fail unless the image index on standard input has amd64 and arm64, and the digest if given
    CheckManifestArches {
        #[arg(default_value = "<image>")]
        tag: String,
        digest: Option<String>,
    },
    /// Print the floating Docker tags that the release in GITHUB_REF moves
    ReleaseAliases,
    /// Check a built documentation site for what the strict build does not enforce
    SiteCheck {
        site: PathBuf,
        #[arg(default_value = "zensical.toml")]
        config: PathBuf,
    },
    /// Plan the upgrade test of every released image, and judge its evidence
    UpgradeImages(upgrade_images::Args),
    /// Browse a copy of the generated demo and save its dark-mode screenshots
    BrowserDemo {
        demo: PathBuf,
        screenshots: PathBuf,
        /// The viewer program and its arguments
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        viewer: Vec<OsString>,
    },
    /// Draw the comparison pictures for the logo proposals
    LogoSheet,
    /// Verify libtest summary lines in a captured cargo test log
    CheckTestLog(test_log::CheckArgs),
}

impl Cli {
    /// Do the task. `false` means that a check found problems and printed them.
    fn run(self) -> Result<bool> {
        match self.task {
            Task::Wheel { task } => wheel::main(task)?,
            Task::ReleaseArchives { task } => release_archives::main(task)?,
            Task::ReleaseNotes { tag, out } => release_notes::main(&tag, &out)?,
            Task::CheckManifestArches { tag, digest } => {
                return images::check_manifest_arches(&tag, digest.as_deref());
            }
            Task::ReleaseAliases => images::release_aliases()?,
            Task::SiteCheck { site, config } => return site_check::main(&site, &config),
            Task::UpgradeImages(args) => return Ok(upgrade_images::main(&args)),
            Task::BrowserDemo {
                demo,
                screenshots,
                viewer,
            } => browser_demo::main(&demo, &screenshots, &viewer)?,
            Task::LogoSheet => logo_sheet::main()?,
            Task::CheckTestLog(args) => test_log::main(&args)?,
        }
        Ok(true)
    }
}

fn main() -> ExitCode {
    let result = Cli::parse().run();
    if process::interrupted() {
        eprintln!("interrupted");
        return ExitCode::from(130);
    }
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(error) => {
            eprintln!("error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn the_command_line_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn the_viewer_keeps_its_own_options() {
        let words = [
            "ta-xtask",
            "browser-demo",
            "demo",
            "out",
            "viewer",
            "--port",
            "1",
        ];
        let Task::BrowserDemo { viewer, .. } = Cli::parse_from(words).task else {
            panic!("another task");
        };
        assert_eq!(viewer, ["viewer", "--port", "1"]);
    }
}
