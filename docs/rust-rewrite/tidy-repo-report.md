# Repository tidy sweep report

This report records the three-round repository tidy sweep on `GeiserX/Archive-TG` from base commit `d5fedcc9` through `330a3f77` and the Round 3 pull request.

## Pull requests and file metrics

| Pull request | Commit | Scope | Diff metrics | Files moved, deleted, or added |
| --- | --- | --- | --- | --- |
| `#1168` | `328069e` | Round 1: CI workflows, packaging, scripts, docs, and guards | 33 files (`+527 / -60`) | 1 moved ([RENAME-CHECKLIST.md](RENAME-CHECKLIST.md)), 0 deleted, 4 added |
| `#1170` | `10f3a23` | Round 1: Rust and viewer bugs, security, and performance | 29 files (`+973 / -261`) | 0 moved, 0 deleted, 1 added |
| `#1172` | `0515c20` | Round 2: Rust, viewer, 9.16.3 docs, and guards | 39 files (`+1267 / -300`) | 0 moved, 0 deleted, 3 added |
| Round 3 pull request | Pending merge | Round 3: version hash trees, checklist fields, viewer pins, docs, link guard, and this report | 25 files planned | 0 moved, 0 deleted, 2 added |

Pull request `#1171` (`330a3f77`) landed concurrently outside the tidy sweep. It added Telegram checklist capture (`MessageMedia::ToDo` as `raw_data.rich_message` block trees and `MessageAction::TodoAppendTasks` as `raw_data.new_tasks`), updated [api.md](../reference/api.md), and broke no existing public contract.

## Before and after contract inventory

Every public contract surface was checked from `d5fedcc9` to `330a3f77`:

| Contract surface | Before (`d5fedcc9`) | After (`330a3f77`) | Status |
| --- | --- | --- | --- |
| CLI commands, flags, and exit codes ([cli.md](../reference/cli.md)) | All subcommands, global prefix flags, exit codes `0`, `1`, `2`, `130`, `143`, and 9.x Docker translation | All `ta-command` long flags match [cli.md](../reference/cli.md) | Match |
| HTTP and WebSocket routes ([openapi.json](../../rust/crates/ta-viewer/api/openapi.json), [api.md](../reference/api.md)) | 57 OpenAPI paths plus `/ws/updates`, `/api/transcriptions/callback`, `/docs*`, `/redoc`, `/static*`, and `/api/oidc/callback` | Same 57 OpenAPI paths and zero route changes | Match |
| Environment variables ([environment-variables.md](../reference/environment-variables.md), [.env.example](../../.env.example)) | 179 registry variables and 141 `.env.example` variables | 179 of 179 registry variables and 141 of 141 `.env.example` variables documented | Match |
| Database schema ([migrate.rs](../../rust/crates/ta-db/src/migrate.rs)) | `HEAD = "044"` and `V10_COLUMNS = &[("chat_folders", "ref")]` | Identical head revision and v10 columns | Match |
| Packaging ([wheel.py](../../rust/packaging/wheel.py)) | Wheel, release archive, and release note contracts | Hardened `RECORD` validation in `#1168` with the same output contract | Match |
| CI workflows ([.github/workflows/rust-audit.yml](../../.github/workflows/rust-audit.yml)) | 17 workflows | 18 workflows, all external actions pinned by full commit SHA, `persist-credentials: false`, timeouts, and permissions | Hardened |
| Privacy and log contract ([ta-messages](../../rust/crates/ta-messages/src/message.rs)) | Zero chat or message content logged by default | Zero new log lines added across the Rust changes | Match |

## Mechanical guards added

Every guard below was proven to fail on the unfixed state before the fix landed:

1. [rust-audit.yml](../../.github/workflows/rust-audit.yml): runs pinned `cargo-audit v0.23.0` (SHA-256 verified) without advisory exceptions.
2. [workflow_pins.rs](../../rust/tools/repo-tests/tests/workflow_pins.rs): enforces full commit SHA pins, `persist-credentials: false`, `timeout-minutes`, permissions, indentless `steps:` lists, and both `*.yml` and `*.yaml` workflows.
3. [init_auth.rs](../../rust/tools/repo-tests/tests/init_auth.rs): proves `init_auth.sh` propagates non-zero exit codes from `docker`.
4. [release_name.rs](../../rust/tools/repo-tests/tests/release_name.rs): forbids the old repository address in [README.md](../../README.md) and [upgrading.md](../operations/upgrading.md).
5. [docs_links.rs](../../rust/tools/repo-tests/tests/docs_links.rs): verifies relative Markdown links across all tracked `*.md` files, tracks code fence characters and lengths, reports unclosed fences, checks used reference-style links, and percent-decodes relative paths.
6. [compose.rs](../../rust/tools/repo-tests/tests/compose.rs): guards `.dockerignore` hygiene entries (`.beads/`, `.worktrees/`, `.omc/`, `.venv*/`).
7. [test_wheel.py](../../rust/packaging/tests/test_wheel.py): checks 3-field `RECORD` rows and empty `RECORD` hash and size fields.
8. [docs_round2.rs](../../rust/tools/repo-tests/tests/docs_round2.rs), [docs_readme_docker.rs](../../rust/tools/repo-tests/tests/docs_readme_docker.rs), [docs_ops_config.rs](../../rust/tools/repo-tests/tests/docs_ops_config.rs), and [rollback_viewer_command.rs](../../rust/tools/repo-tests/tests/rollback_viewer_command.rs): guard `9.16.3` mover docs, `--only-avatar-history`, `--entrypoint python`, rollback tags, the PostgreSQL sequence boundary, 9.x upgrade links, and checklist `raw_data` docs.
9. Rust and viewer regression guards:
   - [merge.rs](../../rust/crates/ta-merge/tests/merge.rs): exhaustive per-account metadata key table including `refused_messages_`.
   - [open.rs](../../rust/crates/ta-viewer-media/src/open.rs): opener environment denylist.
   - [tests.rs](../../rust/crates/ta-viewer-access/src/tests.rs): 10,000 login attempt cap and eviction rules.
   - [http.rs](../../rust/crates/ta-viewer-media/tests/http.rs): SQLite `EXPLAIN QUERY PLAN` guard on gallery transcripts.
   - [mtproxy/tests.rs](../../rust/crates/ta-telegram/src/mtproxy/tests.rs): accept-loop error recovery.
   - [archive.rs](../../rust/crates/ta-import-store/tests/archive.rs): deleted-message media skip on SQLite and PostgreSQL.
   - [frontend_audit_fixes.rs](../../rust/tools/web-tests/tests/frontend_audit_fixes.rs): completion markers on async Node viewer tests.

## Open decisions and deferred items

Two items from Round 1 are closed and shipped in `#1170`: the buffered backup caption check in [ta-backup/src/store.rs](../../rust/crates/ta-backup/src/store.rs) (compares `m.edit_date >= edited`, recorded in [9x-port-ledger.md](9x-port-ledger.md)) and fullscreen video keyboard and swipe handling (`test_fullscreen_video_keeps_arrow_keys_and_swipes`).

The following items remain open for later work:

- Move large inline Rust `#[cfg(test)]` modules in files over 1,000 lines into child files. Recommendation: do this in one move-only pull request later.
- Add CodeQL for Rust as a non-required CI job. Recommendation: trial it once to measure runtime and signal-to-noise.
- Review the `X-Forwarded-Proto` trust boundary and an opt-in `X-Forwarded-For` hop count. Recommendation: keep `X-Forwarded-Proto` as documented and treat hop count as a separate feature.
- Split [web/templates/index.html](../../web/templates/index.html) (over 25,000 lines) and tighten CSP (`unsafe-eval` and the Vue template compiler). Recommendation: treat this as a separate project.
- Bump the rollback fixture pins in [tests.yml](../../.github/workflows/tests.yml) and [docker-check.yml](../../.github/workflows/docker-check.yml) from `9.16.2` to `9.16.3`. Recommendation: land this in a separate CI pull request, because `9.16.3` changes no schema.
- Apply live reaction and transcript WebSocket updates to the pinned message list, matching how Round 3 handles pinned message deletions.
- Add explicit completion markers to the remaining async Node viewer tests that do not yet assert completion.

## Measured and refused

- Adding `t.account_id+0=$1` to the gallery transcript query was measured on SQLite 3.54.1 and PostgreSQL 18.7 (50 recordings per page across 5 accounts, 18,000 transcripts). It saved 0.3 ms on SQLite and at most 2 ms on PostgreSQL, with no gain on single-account archives. The outer query already checks the account, so no data leaks. The query was left unchanged to avoid adding a planner trick to an access-control query.

## Scope limits

- Round 3 did not read every Rust crate in the workspace. Its review coverage applies only to the crates and viewer paths inspected in this round.
- No real browser ran during the review rounds. End-to-end browser verification of pinned message navigation, deletions, topics, and reconnects runs during user-journey testing before release.
