# Development

Archive-TG runs the backup and viewer from one Rust executable.
Send v10 changes to `main`. A critical or security fix for 9.x goes to `release/9.x`, as the [security policy](https://github.com/GeiserX/Archive-TG/blob/main/SECURITY.md) says.
Contributions use the GPL-3.0-or-later license.

## Two rules that come first

!!! warning "The archive rule"
    Keep everything the archive captures. Record new state in a new row, column or file. Let the viewer decide what to show.

    Keep earlier message versions, soft-deleted messages and their media, removed reactions, old avatars and every avatar change. Some chat and user metadata still changes in place. Do not copy that pattern.

    Only the operator may enable removal.

    - `DELETION_MODE=hard` permits hard deletion. The default is `soft`.
    - `EXCLUDE_DELETE_EXISTING` permits cleanup of excluded chats.
    - `SKIP_MEDIA_DELETE_EXISTING` permits cleanup of skipped media.
    - `YOUTUBE_VIDEOS_DELETE_EXISTING` permits cleanup of saved YouTube preview videos when downloads of these videos are off.
    - `VERIFY_MEDIA` can replace a corrupt file with a fresh copy of the same media.

    A new or wider removal path needs a setting that keeps data by default. Add a row to the [settings reference](reference/environment-variables.md) that says what it deletes. Get explicit maintainer approval in the pull request.

    In reviews, state what the change deletes, overwrites and forgets, in that order.

!!! danger "The privacy rule"
    Everything you publish is public, including issues, commits, pull requests, reviews, releases, code, docs and tests.

    - Never name a person or quote a private conversation, even in part.
    - Never describe a real deployment. Omit account labels, chat titles and IDs, counts, hosts, ports, domains and paths.
    - Use obviously fake data such as `Account A` or `+1 555 0100`.

    Never log message text. Omit chat and topic IDs and titles by default.
    Only `LOG_CHAT_TITLES=true` allows the chat details returned by `chat_title_for_log` and `chat_id_for_log` in `ta-messages/src/identity.rs`.
    Keep private contact names out of logs even then.

    If you push private information, remove it from every affected place at once. Edit the comment or pull request. Rewrite the commit on an unmerged branch. Fix affected files in a follow-up commit. Report the removal without repeating the detail. If it reached `main`, tell the maintainer, who decides whether to rewrite history.

## Set up a checkout

Install the newest stable Rust with Cargo, rustfmt and Clippy. Install a C toolchain and CMake.
The repository pins no Rust version, and CI installs the newest stable release on every run. Run `rustup update stable` if CI reports a lint that you do not see.
For the page and repository checks, install [uv](https://docs.astral.sh/uv/) and Node.js 24.
Use your fork's URL and directory name. An older fork can still be called `Telegram-Archive`.

```sh
git clone https://github.com/YOUR_USERNAME/Archive-TG.git
cd Archive-TG
git switch -c fix/viewer-search
cd rust
cargo build --locked --bin telegram-archive --bin generate-dummy-db
cd ..
```

### Project structure

| Path | What to change here |
| --- | --- |
| `rust/crates/ta-cli`, `ta-command`, `ta-config` | Commands, argument parsing and settings |
| `ta-telegram`, `ta-capture`, `ta-listener` | Sessions, history and live updates |
| `ta-backup`, `ta-reconcile`, `ta-db` | Archive writes, checks against Telegram and schema upgrades |
| `ta-messages`, `ta-media`, `ta-media-db` | Message conversion, files and media records |
| `ta-viewer` and `ta-viewer-*` | HTTP routes, access checks and WebSocket updates |
| `web/templates/index.html`, `web/static/` | Viewer page, scripts, styles and assets |
| `rust/parity/` | Search comparison, upgrades from released images and the browser demo |
| `rust/packaging/` | Python entry points of the native wheels |
| `rust/tools/xtask` | Wheels, release archives and notes, image tags, CI verdicts and the site check |
| `rust/tools/repo-tests` | Documentation, workflows, Compose settings and rollback commands |
| `rust/tools/web-tests` | Viewer markup, assets and JavaScript under Node.js 24 |
| `rust/tools/parity` | Comparison of upgrades, viewer answers and searches with the released Python versions |
| `scripts/rollback-viewer.sh`, `scripts/prepare_viewer_rollback.py` | Viewer rollback tools for 9.x |

Find the application crates under `rust/crates/`. Keep Rust dependencies in the Cargo manifests and commit changes to `rust/Cargo.lock`. `rust/tools/` is a workspace of its own with its own lock file.

## Run the backup and the viewer from a checkout

Run these commands at the repository root. Use a clean shell without archive settings or a local `.env`.
Shell variables override settings files. A database override such as `DATABASE_URL` can point at another archive even with `--data-dir`.

### Browse sample data

This demo needs no Telegram login. Install [FFmpeg](#ffmpeg) first for playable media.
Use anonymous access only for the isolated demo.

```sh
work=$(mktemp -d)
rust/target/debug/generate-dummy-db --data-dir "$work/sample"
BACKUP_PATH="$work/sample/backups" ALLOW_ANONYMOUS_VIEWER=true \
  VIEWER_HOST=127.0.0.1 VIEWER_PORT=8000 rust/target/debug/telegram-archive viewer
```

Open <http://127.0.0.1:8000/>. Press Ctrl+C to stop the viewer.

### Back up a test account

Create a private directory outside the checkout. Use `$HOME/archive-tg-dev` for this example.
Create `backup.env` there with your [Telegram credentials](getting-started/telegram-login.md#credentials).
For one account, set `TELEGRAM_API_ID`, `TELEGRAM_API_HASH` and `TELEGRAM_PHONE`.
Choose [which chats to back up](configuration/choosing-chats.md) before you start.
Keep the settings and session files private.

```sh
data="$HOME/archive-tg-dev"
cli=rust/target/debug/telegram-archive
"$cli" --env-file "$data/backup.env" --data-dir "$data" config check
"$cli" --env-file "$data/backup.env" --data-dir "$data" migrate
"$cli" --env-file "$data/backup.env" --data-dir "$data" auth
"$cli" --env-file "$data/backup.env" --data-dir "$data" backup
```

Stop writers before `migrate`. Run `auth` once for a fresh login.
The backup uses `$data/backups` for the archive and `$data/session` for logins.
After the first backup finishes, use `schedule` in place of `backup` for scheduled runs.

Create `viewer.env` in the same directory with `VIEWER_USERNAME` and `VIEWER_PASSWORD`.
Keep Telegram credentials out of that file and the viewer's environment.
The viewer reads `BACKUP_PATH` and rejects `--data-dir`.

```sh
BACKUP_PATH="$data/backups" VIEWER_HOST=127.0.0.1 VIEWER_PORT=8000 \
  "$cli" --env-file "$data/viewer.env" viewer
```

For live updates on SQLite, set the same `VIEWER_HOST` and `VIEWER_PORT` in `backup.env`.
The viewer reads `web/` from the repository root. If you start elsewhere, export `VIEWER_WEB_DIR` with the absolute path to `web/`.

## Tests

Add a test with each change. For a bug fix, show that the test fails without the fix.
Use synthetic messages and disposable databases. The tests need no Telegram login.

```sh
cd rust
cargo test --locked -p ta-db --test archive
cargo test --locked --workspace --no-fail-fast
cd ..
cargo test --locked --manifest-path rust/tools/Cargo.toml --workspace --no-fail-fast
```

The `ta-xtask` tests need Python 3 with `venv` and `pip` on `PATH`.
Run `ta-repo-tests` on Linux with Git, Bash, GNU coreutils, `jq`, Python 3 and Docker with Compose.
The rollback check runs the shell script’s embedded code on `python3.6` from `PATH` or in `python:3.6.15-slim`.
The check fails if neither is available.

Run the required `test` job from the repository root. CI uses Python 3.14 and Node.js 24.

```sh
cargo test --locked --manifest-path rust/tools/Cargo.toml -p ta-repo-tests -p ta-web-tests --no-fail-fast
```

A separate job runs `tests/rollback/test_prepare_viewer_rollback.py` with the 9.16.2 source and fixtures. It rejects skipped tests.

### SQLite and PostgreSQL

The workspace tests include SQLite. To run the integration tests on Unix, install the PostgreSQL server tools, `pg_trgm` and FFmpeg.
Run as an ordinary user.

```sh
cd rust
export PATH="$(pg_config --bindir):$PATH"
bash ci/integration.sh
cd ..
```

The script creates a temporary PostgreSQL cluster with `initdb`.
It listens only on a private Unix socket. The script creates test databases, runs the selected ignored tests serially and stops and removes the cluster on exit.

### Comparison with Python 9.x

`ta-parity` in `rust/tools/parity` compares this program with the released Python versions.
It needs a checkout of that release with its locked packages, and never uses a real archive.
Only the code that must run inside the old program is Python: `rust/parity/oracle.py`, `rust/parity/viewer/reference.py`, and `seed.py` and `probe.py` in `rust/parity/upgrade/`.

```sh
git worktree add --detach /tmp/python-9.14.2 v9.14.2
uv sync --project /tmp/python-9.14.2 --locked --extra dev --no-install-project
export PATH="$(pg_config --bindir):$PATH"
cargo build --locked --manifest-path rust/tools/Cargo.toml -p ta-parity
rust/tools/target/debug/ta-parity search --reference /tmp/python-9.14.2
rust/tools/target/debug/ta-parity migrations --reference /tmp/python-9.14.2
```

`migrations` makes its own archives and runs the ignored fixture tests of `ta-db` on SQLite and PostgreSQL. Add `--sqlite-only` to leave PostgreSQL out.
`.github/workflows/rust-upgrade.yml` runs `ta-parity images` on every released image.
`ta-parity openapi --check` compares `rust/crates/ta-viewer/api/openapi.json` with a checkout of 9.16.2 and the additions in `rust/tools/parity/fixtures/openapi.json`. Without `--check` it writes the file.

The settings tests need a built program. Run them as an ordinary user and outside a container.

```sh
cargo build --locked --manifest-path rust/Cargo.toml --bin telegram-archive
TA_UPGRADE_CLI="$PWD/rust/target/debug/telegram-archive" TA_UPGRADE_ENTRYPOINTS="$PWD/rust/docker" \
  cargo test --locked --manifest-path rust/tools/Cargo.toml -p ta-parity --test config -- --ignored
```

### FFmpeg

Put `ffmpeg` and `ffprobe` on `PATH`. The demo media test needs libopus, libx264, AAC and libvpx-vp9.

```sh
cd rust
cargo test --locked -p ta-demo --test generator playable_media -- --ignored --exact
cd ..
```

## Lint and format

```sh
cd rust
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cd ..
cargo fmt --manifest-path rust/tools/Cargo.toml --all -- --check
cargo clippy --locked --manifest-path rust/tools/Cargo.toml --workspace --all-targets -- -D warnings
uvx ruff@0.17.8 check .
uvx ruff@0.17.8 format --check .
uvx pre-commit@4.6.2 run --all-files --show-diff-on-failure
```

Review any edits from the hooks. Keep the Ruff versions in `.pre-commit-config.yaml` and `.github/workflows/lint.yml` in sync.
Leave vendored files alone. `rust/tools/web-tests/tests/page_assets.rs` checks their hashes under `web/static/vendor/`.
If a vendored file has no license header, put its license notice beside it and list both in `VENDOR-MANIFEST.txt`. `lottie-web-5.13.0.LICENSE.md` is an example.

## Database changes

Work in `rust/crates/ta-db/`. `Database::migrate` calls the Rust migrator in `src/migrate.rs`.
`src/schema.rs` reads a single three-digit revision from `alembic_version.version_num`.
It accepts `001` through `HEAD`. [10.0.x to 10.3.x keep revision `044`](operations/upgrading.md#upgrading-to-100) for 9.x compatibility. Revision `045` adds the three tables of unsent drafts and changes no other table.
An archive at `044` can still lack v10 additions.

1. Update the relevant SQLite and PostgreSQL definitions in `sql/`. Keep `sql/columns.txt` in sync with columns and ordered primary keys.
2. Handle both older archives and the separate `HEAD` path in `Session::upgrade`. Check what exists before each change. Make backfills safe to repeat. Follow `chat_folders.ref` for a column added to an existing 9.x table.
3. Keep `V10_COLUMNS` in `src/migrate.rs` and `tests/v10_additions.json` in sync. That file also lists the tables and indexes that v10 adds. Check the demo schema in `../ta-demo/fixtures/schema.sql`.
4. Test fresh creation, upgrades, a second run and rollback on both engines. Start with `tests/archive.rs` and `tests/legacy.rs`. Preserve unknown-revision rejection. Never edit a stamp by hand.

Scope queries by account. Convert chat IDs to the marked Bot API form before storage.
See `ta-capture/src/mapping.rs` and `ta-listener/src/wire.rs`.
Convert timestamps to UTC before dropping the zone with `naive_utc()`.
Bind archive timestamps with `ta_db::Stamp`. It writes six fractional digits on SQLite and a native timestamp on PostgreSQL.
Test the same field conversions on insert and update.

## Build the docs locally

From the repository root, use a Python 3.13 virtual environment and Node.js.

```sh
uv venv --no-project --python 3.13 --seed .venv-docs
source .venv-docs/bin/activate
pip install -r docs/requirements-docs.txt
python -m zensical build --clean --strict
cargo run --locked --manifest-path rust/tools/Cargo.toml -- site-check site
node .github/scripts/check-pages-redirect.cjs
```

Use `python -m zensical serve` for a local preview. Add new pages to `nav` in `zensical.toml`.
Link between pages with relative paths. The site check catches missing images, pages outside the navigation, links that start at `/` and list items that Markdown left as text.

## Branches, commits and pull requests

Branch from `main`. Use a descriptive name such as `fix/viewer-search`.
Use [Conventional Commits](https://www.conventionalcommits.org/) for commits and the pull request title.
Follow the [contribution guide](https://github.com/GeiserX/Archive-TG/blob/main/CONTRIBUTING.md) for release notes.
Describe tests, database changes and any steps an operator must take.

These four checks are required on `main`.

| Check | What it checks |
| --- | --- |
| `test` | Page, repository, upgrade and Compose [tests](#tests) |
| `ruff` | Python lint and formatting |
| `Analyze` | CodeQL analysis of Python |
| `build (strict)` | [Strict docs build](#build-the-docs-locally), site checks and redirects |

Review the other jobs too. CI checks Rust on Linux and Windows, runs pre-commit and analyzes JavaScript.
`rust-upgrade.yml` tests upgrades from released images. For relevant changes, `wheels.yml` tests native wheels and `docker-check.yml` checks both images and rollback on Linux amd64 and arm64.

## Issues and security

Use the [issue forms](https://github.com/GeiserX/Archive-TG/issues/new/choose) for bugs, features and questions.
Check the [roadmap](roadmap/index.md) before suggesting a feature.
Remove private details from logs and screenshots.
Report vulnerabilities privately through [GitHub Security Advisories](https://github.com/GeiserX/Archive-TG/security/advisories/new) or the [security policy](https://github.com/GeiserX/Archive-TG/blob/main/SECURITY.md).
10.x gets every fix. 9.x gets critical and security fixes only. Versions below 9 are unsupported.
