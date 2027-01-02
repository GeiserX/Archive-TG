// SPDX-License-Identifier: GPL-3.0-or-later
//! The comparisons of Archive-TG with the released Python versions.

#[cfg(not(unix))]
fn main() -> std::process::ExitCode {
    eprintln!("error: the comparison needs Unix sockets and file modes");
    std::process::ExitCode::from(2)
}

#[cfg(unix)]
fn main() -> std::process::ExitCode {
    use clap::Parser;
    use ta_parity::{compare, images, migrations, openapi, search};

    #[derive(Parser)]
    #[command(name = "ta-parity", about)]
    enum Cli {
        /// Upgrade two copies of one old archive, with Python and with Rust, and compare everything
        Compare(compare::Args),
        /// Seed an archive in each released image, then run the comparison on it
        Images(images::Args),
        /// Compare migrations from every Alembic revision on SQLite and PostgreSQL
        Migrations(migrations::Args),
        /// Compare the search queries for every Unicode character
        Search(search::Args),
        /// Write or check the viewer's openapi.json
        Openapi(openapi::Args),
    }

    ta_xtask::process::clean_up_on_interrupt();
    let code = match Cli::parse() {
        Cli::Compare(args) => compare::main(args),
        Cli::Images(args) => images::main(args),
        Cli::Migrations(args) => migrations::main(&args).map(|()| 0),
        Cli::Search(args) => search::main(&args).map(|()| 0),
        Cli::Openapi(args) => openapi::main(&args).map(|()| 0),
    };
    // `compare` and `images` collect every difference, write the report and exit 1.
    // The others stop at the first difference. That, and everything else that goes wrong, is 2.
    std::process::ExitCode::from(code.unwrap_or_else(|error| {
        eprintln!("error: {error:#}");
        2
    }))
}
