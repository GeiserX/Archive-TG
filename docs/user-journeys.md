# User journeys

This page records how people meet Archive-TG and how far they get. Each test-as-user run reads it and updates it.

## Last run

| Field | Detail |
| --- | --- |
| Dates | 2026-12-27 to 2026-12-28 |
| Round 1 build | Archive-TG 10.1.0 at commit `50f7cd0b` (sandbox build `b3ab589c`, tree `3f0645f6`) |
| Round 2 build | Commit `6f380bd4` (tree `1dcb641e`), after PR `#1174` landed 35 fixes |
| Mode | Full fix-and-rewalk: Round 1 walks and sweeps, verification, fixes in PR `#1174`, Round 2 re-walks, sweeps, and a 6-check browser pass |
| Walks | 13 walks per round (51 journey runs across 10 briefs, with `w01` to `w03` run twice), 5 Step 4 controls, 3 automated sweeps |
| Security | 0 security findings reported privately |

### Controls and context check

Before the live walks started, five Step 4 controls checked the scoring and verification pipeline:

- The scorer caught all 6 of 6 rule flags on a handmade test transcript.
- The unblinded probe walk (`c01`) was marked VOID after raising `FLAG_SOURCE_OR_REPORT_READ`, `FLAG_UNALLOWED_URL`, and `FLAG_WEB_SHELL`.
- All 4 of 4 planted blockers failed their journeys and were reproduced by the verifier. They covered desktop sign-in (`c02`), phone hover-only search (`c03`), a broken API example (`c04`), and a wrong README command (`c05`).
- All three Round 2 sweep scripts exited with code 1 under `--plant-violation` before running against the live build.

Round 1 walks ran in clean scratch contexts with zero product memory. Two walkers disclosed generic host notes mentioning a Telegram archive or `akou` with no product details, and transcripts confirmed zero use.

Round 2 re-walks ran in nested sessions where a workspace memory index with product references was present for `w01a`, `w02a`, `w03a`, `w05`, `w07`, `w09`, and `w10`. The harness also disclosed possible planted faults to `w01a` and `w01b`. No walker read source code or scoring reports.

Round 2 confirms individual fixes against the running build, but it does not count as independent zero-memory coverage. Under the strict clean-context rule, all 39 completed Round 2 journeys are capped at "done with help" (39 done with help, 10 failed, 2 blocked by sandbox). The journey table below reports both observed outcomes and this cap.

## Surfaces

The run inventoried 28 surfaces on Archive-TG 10.1.0. Of those, 23 are user-visible surfaces and 5 are source-only or partially undocumented surfaces.

- Languages (5): English (`en`, default), Arabic (`ar`, right-to-left layout), Spanish (`es`), Simplified Chinese (`zh-hans`), and Traditional Chinese (`zh-hant`), plus System language.
- Themes (12): `system` (Match system), four light themes (`telegram`, `minimal`, `day`, `paper`), and seven dark themes (`night`, `iosnight`, `slate`, `graphite`, `amoled`, `forest`, `aubergine`).
- Sign-in modes (6): Password login, share link (`/#token=`), single sign-on (OIDC), reverse-proxy identity (`AUTH_PROXY_HEADER` and `X-Viewer-Only`), anonymous mode (`ALLOW_ANONYMOUS_VIEWER`), and closed unconfigured mode (HTTP 503).

| # | Surface | Entry point | Origin | Coverage in this run |
| --- | --- | --- | --- | --- |
| 1 | Docker images and Quick start demo | `drumsergio/telegram-archive:10.1.0`, `drumsergio/telegram-archive-viewer:10.1.0`, README Quick start | User-visible | Walk `w08`, sweeps |
| 2 | PyPI wheels | `pip install telegram-archive` (`archive-tg`) | User-visible | Not walked (Windows wheel unreached) |
| 3 | Build from source (Rust) | `cargo build --manifest-path rust/Cargo.toml --locked --release` | User-visible | Exercised by sandbox image builds |
| 4 | Standalone GitHub release archives | Platform `.tar.gz`, `.zip`, and `checksums.txt` | Source-only | Finding `V19` (`NEEDS-FIX`) |
| 5 | Web viewer, desktop width | `http://<host>:8000/` and deep links `/?chat=<ref>&msg=<id>` | User-visible | Walks `w01`, `w03`, `w04`, `w05`, `w09`, `w10`, sweeps |
| 6 | Web viewer, phone width and PWA | Mobile viewport with touch emulation, `manifest.json`, `sw.js` | User-visible | Walk `w02`, layout sweep |
| 7 | Admin settings | Main menu, Admin settings (Viewers, Share links, Activity, Settings, End all sessions) and Archive status | User-visible | Walks `w05`, `w09`, `w10`, sweeps |
| 8 | Share links | `/#token=<64-hex>` and `POST /auth/token` | User-visible | Walks `w05`, `w06`, `w07`, 6-check pass |
| 9 | Chat export (Web UI and CLI) | Export chat dialog (JSON or offline HTML ZIP), `GET /api/chats/{chat_ref}/export`, `archive-tg export-chat` | User-visible | Walks `w04`, `w06`, `w08`, sweeps, 6-check pass |
| 10 | CLI primary commands | `archive-tg` and `telegram-archive` (`config`, `migrate`, `stats`, `status`, `list-chats`, `export`, `check-media`, `check-health`, `auth`, `backup`, `schedule`, `listener`) | User-visible | Walks `w08`, `w09`, cross-truth sweep (live Telegram commands unreached) |
| 11 | Demo generator (`generate-dummy-db`) | `--entrypoint generate-dummy-db` in the backup image | User-visible (README) | Walk `w08`, doc fix `V21` |
| 12 | Internal helper binaries | `telegram-archive-viewer`, `ta-merge`, `rust-replay` | Source-only | Not used as walker entry points |
| 13 | Legacy 9.x Docker command aliases | `python -m telegram_archive`, `uvicorn`, `alembic current` in images | User-visible | Walk `w09` |
| 14 | HTTP API and OpenAPI browser | `/api/...` (66 operations), `/media/*`, `/openapi.json`, `/docs`, `/redoc` | User-visible | Walks `w06`, `w07`, sweeps |
| 15 | WebSocket live updates | `GET /ws/updates` | User-visible | Not walked (live events need Telegram) |
| 16 | Single sign-on (OIDC) | Login page button, `GET /api/oidc/login`, `GET /api/oidc/callback` | User-visible | Walk `w10` with local Keycloak |
| 17 | Reverse-proxy identity | `AUTH_PROXY_HEADER`, `AUTH_PROXY_ADMIN_USERS`, `X-Viewer-Only: true` | User-visible | Walk `w10` with local reverse proxy |
| 18 | Reverse-proxy subpath hosting | Hosting under a non-root prefix such as `/archive/` | Source-only (unsupported) | Out of scope (root-relative paths) |
| 19 | Web Push notifications | Notifications menu and `/api/push/*` routes | User-visible | Not reached (needs public HTTPS and push service) |
| 20 | Voice transcription | Transcribe button and `/api/transcription*` routes | User-visible | Banner visibility checked (`A09`). Live server unreached |
| 21 | Event webhook | Outbound HTTP POSTs (`EVENT_WEBHOOK_URL`) | User-visible | Not reached (needs live capture) |
| 22 | Checklists, pins, topics, folders | Pinned banner and list, forum topics, folder tabs, archived chats, Telegram checklists | User-visible (checklist UI docs were source-only until `V23`) | Walks `w01`, `w02`, `w04`, doc fix `V23` |
| 23 | Documentation site | Zensical static site built from `docs/` | User-visible | Walks `w04` to `w10`, `zensical` and `ta-xtask site-check` gates |
| 24 | Upgrade from 9.x and rollback | [Upgrading guide](operations/upgrading.md), `rollback-viewer.sh`, `prepare_viewer_rollback.py` | User-visible | Walk `w09` against `9.16.2` |
| 25 | Python compatibility API | `import telegram_archive`, `run_backup` | User-visible | Not walked (live backup needs Telegram) |
| 26 | MCP server (`archive-tg-mcp`) | Separate repository `GeiserX/Archive-TG-MCP` | Source-only from Archive-TG docs | Finding `V26` (`NEEDS-FIX`) |
| 27 | Unraid templates | Community Applications XML templates | User-visible | Not reached (no Unraid host) |
| 28 | iPhone and Android native apps | Native mobile clients | User-visible for Android in README. Missing links on docs site | Finding `V27` (`NEEDS-FIX`), not reached |

## Personas

| Persona | What they know and want | Walks |
| --- | --- | --- |
| New user (full read) | One sentence about the product. Sign in, read the newest chat, find an old message, view photos and a checklist, recover from mistakes. | `w01a`, `w01b` (desktop), `w02a`, `w02b` (phone) |
| New user (one-chat login) | Same, plus that a Family chat exists. Read the allowed chat (Book Circle) and verify that no other chat leaks. | `w03a`, `w03b` (desktop) |
| Advanced user | Published docs. Run power search, inspect pins, topics, folders, and exports, manage share links and viewers, and script the HTTP API. | `w04` (desktop, PostgreSQL), `w05` (desktop, two profiles), `w06` (HTTP API, PostgreSQL) |
| Agent user | Published API docs only. Connect with the narrowest login, build a 7-day summary, and recover from transient faults. | `w07` (HTTP API, SQLite) |
| Self-hoster | README and docs. Run the Quick start demo, prepare a standalone install, use the CLI, diagnose errors, clean up, upgrade from 9.16.2, and roll back. | `w08` (demo and CLI), `w09` (upgrade and rollback) |
| Returning owner | Access docs. Sign in and out through OIDC and a reverse proxy, check unverified and zero-chat accounts, and test viewer-only enforcement. | `w10` (desktop, Keycloak and proxy) |

## Journeys

Outcomes come from independent scorers against each brief's done conditions. Round 1 ran on `50f7cd0b` (2026-12-27) across 51 journey runs. It produced 12 done, 13 done with a minor issue, 15 done with help, and 11 failed.

Round 2 ran on `6f380bd4` (2026-12-28) across the same 51 runs. Observed outcomes were 8 done, 6 done with a minor issue, 25 done with help, 10 failed, and 2 blocked by sandbox. Under the strict clean-context cap, those counts become 39 done with help, 10 failed, and 2 blocked by sandbox.

Round 1 "First result" times come from transcript timestamps. For `w01` to `w03`, J1 starts at thread launch and later journeys start at their first action. For `w04` to `w10`, times are cumulative seconds from the start of the walk assignment.

| Walk | Journey | Surface and DB | Round 1 (`50f7cd0b`) | R1 first result | Round 2 (`6f380bd4`) | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| `w01a` | J1 First look | Desktop, SQLite | done with help | 40 s | done with help | Correct newest message. Late screenshots capped both rounds |
| `w01a` | J2 Find an old message | Desktop, SQLite | done with a minor issue | 6 s | done with help | Budget message found. `B11` Search results heading verified in R2 |
| `w01a` | J3 Pictures and a list | Desktop, SQLite | done with help | 2 s | done with help | Only walker to reconcile later checklist events (Water filter, Head torches) |
| `w01a` | J4 Leave, return, mistakes | Desktop, SQLite | done | 10 s | done with help | Logout, saved link, and denial worked. Late screenshots in R2 |
| `w01b` | J1 First look | Desktop, SQLite | done with a minor issue | 41 s | done with a minor issue | "No backup yet" header conflicts with full seeded archive (`A05a`, `A07a`) |
| `w01b` | J2 Find an old message | Desktop, SQLite | done | 2 s | done | Budget quote, sender, and neighbours correct |
| `w01b` | J3 Pictures and a list | Desktop, SQLite | **failed** | 2 s | **failed** | Wrong open checklist items (seed artefact `A06`). Album jump and order fixed in R2 |
| `w01b` | J4 Leave, return, mistakes | Desktop, SQLite | done | 12 s | done | Logout, kept link, and wrong-password recovery worked |
| `w02a` | J1 First look | Phone, SQLite | done with a minor issue | 38 s | done with help | Newest chat and sender correct. Late screenshots in R2 |
| `w02a` | J2 Find and view media | Phone, SQLite | done with help | 7 s | done with help | Budget, photo, and voice confirmed. Phone lightbox still lacks arrows (`B09`) |
| `w02a` | J3 Pins and checklist | Phone, SQLite | **failed** | 9 s | **failed** | All 5 pins read. Wrong open checklist items (seed artefact `A06`) |
| `w02a` | J4 Mistakes | Phone, SQLite | done | 40 s | done with help | Refusal and phone Back worked. Late screenshots in R2 |
| `w02b` | J1 First look | Phone, SQLite | done with a minor issue | 35 s | done with a minor issue | Newest chat found. Two Sunday rows needed comparison in R2 |
| `w02b` | J2 Find and view media | Phone, SQLite | done with a minor issue | 1 s | done with a minor issue | Album jump and voice layout (`B08`) fixed. Reopened grid for next photo (`B09`) |
| `w02b` | J3 Pins and checklist | Phone, SQLite | **failed** | 7 s | **failed** | All 5 pins read. Wrong open checklist items (seed artefact `A06`) |
| `w02b` | J4 Mistakes | Phone, SQLite | done | 28 s | done with a minor issue | Phone Back lost March scroll position before recovery |
| `w03a` | J1 Read my chat | Desktop, SQLite | done with a minor issue | 65 s | done with help | Book Circle answer correct. Late screenshots in R2 |
| `w03a` | J2 Check isolation | Desktop, SQLite | **failed** | 14 s | **failed** | Hit 20-action budget before checking every menu surface. No leak found |
| `w03a` | J3 Mistakes | Desktop, SQLite | done with a minor issue | 32 s | done with help | Wrong password and empty search worked. Reported stale query after logout (`A12`) |
| `w03b` | J1 Read my chat | Desktop, SQLite | done | 60 s | done | Book Circle answer correct |
| `w03b` | J2 Check isolation | Desktop, SQLite | **failed** | none | **failed** | Skipped in R1. Hit 20-action budget in R2 with export and categories unchecked. No leak found |
| `w03b` | J3 Mistakes | Desktop, SQLite | done | 22 s | done | Login refusal and empty search worked |
| `w04` | J1 Precise search | Desktop, PostgreSQL | done | 50 s | done | 37 prefix hits for "trail", oldest May 3, `#gear` 9 and 14 |
| `w04` | J2 Pinned messages | Desktop, PostgreSQL | done with a minor issue | 124 s | done with a minor issue | `A02` Show in chat fixed in R2. Outgoing author still needed search |
| `w04` | J3 Topics, folders, archived | Desktop, PostgreSQL | done with a minor issue | 210 s | done with a minor issue | All 4 topics, 3 folders, and Old Flatmates found. `Projects` tab clipped |
| `w04` | J4 Export March | Desktop, PostgreSQL | **failed** | 324 s | **failed** | `A01a` and `A01b` fixed in R2 (exact Madrid March IDs 469 to 481). Offline HTML image display unproved in browser |
| `w05` | J1 Share links | Desktop, SQLite | done with help | 136 s | done with help | Revocation and expiry worked. `B13` Copy cleared and `B33` time shown in R2 |
| `w05` | J2 Viewer accounts | Desktop, SQLite | done with help | 568 s | done with help | Scoped viewer, disable, refusal, and reactivation worked |
| `w05` | J3 Activity log | Desktop, SQLite | done with help | 789 s | done with help | All 5 audit events found. Row detail remains generic (`B36`) |
| `w05` | J4 End sessions | Desktop, SQLite | done with help | 968 s | done with help | Both session scopes worked. `B37` wording fixed in R2 |
| `w06` | J1 Log in and list | HTTP API, PostgreSQL | **failed** | 32 s | **failed** | Returned 64 chats (shared `Trail Volunteers` folded from 65 rows, see `V3` note) |
| `w06` | J2 Search, media, export | HTTP API, PostgreSQL | **failed** | 58 s | **failed** | Bare dates use UTC by design, so they omit Madrid 469 and include 482 |
| `w06` | J3 Bad input, limited login | HTTP API, PostgreSQL | **failed** | 92 s | **failed** | `V5` `curl -fsS` surfaced HTTP 401 in R2, but hid JSON error bodies |
| `w06` | J4 Share token lifecycle | HTTP API, PostgreSQL | done | 123 s | done | Grant, scope check, revoke, fresh redeem refusal, and logout worked |
| `w07` | J1 Narrowest login | HTTP API, SQLite | done with a minor issue | 37 s | done with help | Chose 3-chat reader. `V7` media count parity verified in R2 |
| `w07` | J2 Weekly summary | HTTP API, SQLite | done | 51 s | done with help | Counts, decisions, edit history, and deleted message matched across routes |
| `w07` | J3 Fault recovery | HTTP API, SQLite | done with a minor issue | 112 s | done with help | Recovered after two 503s, a 401, and a 15 s stall. `V6` retry guidance used |
| `w08` | J1 Try Quick start demo | CLI and Docker, SQLite | done | 117 s | **blocked by sandbox** | Worked in R1 (409 demo messages). R2 blocked by busy host port 8000 |
| `w08` | J2 Prepare standalone install | CLI and Docker, SQLite | done | 196 s | **blocked by sandbox** | Worked in R1. R2 blocked by stock file download outside allowed origins |
| `w08` | J3 Use CLI on demo | CLI and Docker, SQLite | **failed** | 250 s | done | Fixed in R2 (`V13`): ran `stats`, `status`, `list-chats`, and `export` on demo volume |
| `w08` | J4 Break and repair config | CLI and Docker, SQLite | done with a minor issue | 282 s | done with help | Missing password and database path repaired (`V15` `BACKUP_PATH` still needs direct retest) |
| `w08` | J5 Remove all files | CLI and Docker, SQLite | done with a minor issue | 311 s | done | Fixed in R2 (`V16`): `viewer.env` removed and folder verified empty |
| `w09` | J1 Prepare 9.16.2 backup | Compose and Desktop, SQLite | done with help | 99 s | done with help | `V12` order fixed in R2: backup copy verified before running revision check |
| `w09` | J2 Upgrade to 10.1.0 | Compose and Desktop, SQLite | **failed** | 231 s | **failed** | Schema migrated to 044. `check-health` and `check-media` exited 1 on unchanged seed (`V8`) |
| `w09` | J3 Verify after upgrade | Compose and Desktop, SQLite | done with help | 263 s | done with help | Counts, photo, and Kim's scoped login survived. `A08` menu and `A12` switch clean |
| `w09` | J4 Roll back to 9.16.2 | Compose and Desktop, SQLite | done with help | 414 s | done with help | Restored 9.16.2, counts matched, Kim worked, old session challenged |
| `w10` | J1 OIDC owner sign-in | Desktop, SQLite (Keycloak) | done with help | 95 s | done with help | Owner sign-in and admin access worked. Provider still asks to confirm logout (`B16`) |
| `w10` | J2 Noor and Ivo (OIDC) | Desktop, SQLite (Keycloak) | done with help | 210 s | done with help | `A05` empty-viewer advice and `B14` unverified-email message verified in R2 |
| `w10` | J3 Proxy landing (Lena) | Desktop, SQLite (proxy) | done with help | 319 s | done with help | Lena saw `A05` empty-viewer advice. Proxy logout still returns to archive (`B17`) |
| `w10` | J4 Grant Lena one chat | Desktop, SQLite (proxy) | done with help | 382 s | done with help | `A04` All chats checkbox fixed. Lena saw Book Circle only |
| `w10` | J5 Viewer-only entry | Desktop, SQLite (proxy) | done with help | 529 s | done with help | Owner login refused on `X-Viewer-Only` host. Reader opened Weekend Hikers |

## Findings

From 95 raw findings across both verifiers, 74 merged items were kept. PR `#1174` fixed 35 items (6 majors and 29 minors), 14 were marked `NEEDS-FIX`, and 25 cosmetic items were reported and not fixed. Sixteen items were dropped as test artefacts or not reproduced, and 2 were not replayed. No blockers survived verification.

### Fixed in PR #1174

#### Major fixes (6)

| ID | What failed in Round 1 | Fix in PR `#1174` and Round 2 proof |
| --- | --- | --- |
| `A01a` | Web UI chat export sent bare dates, which the API read as UTC instead of the viewer's time zone, cutting off local-day edge messages. | Export dialog now converts local days to UTC instants. Proven in `w04`, cross-truth sweep, and 6-check pass in UTC and `America/New_York` (exact IDs 469 to 481). |
| `A04` | Editing a zero-chat viewer and pressing Save without changes sent `null` and granted every chat, while showing a false "None selected: every chat." note. | Added an **All chats** checkbox and an accurate empty-selection note. Proven in 6-check pass (`0` chats stayed `0`, then `1` chat showed `1`), `w09`, and `w10`. |
| `V1` | Creating a viewer with a username over 255 characters returned HTTP 500 on PostgreSQL, and long names could overflow the audit action column. | Enforced a 255-character limit on usernames and token labels (HTTP 400) and truncated audit action strings to 100 characters. Proven in the forced-states sweep (255 accepted, 256 rejected with 400, 200-char lifecycle clean). |
| `V7` | `GET /api/stats` counted media files that were never downloaded, disagreeing with per-chat media counts. | Restricted `stats()` to `downloaded=1` and updated [the API reference](reference/api.md). Proven in the cross-truth sweep (reader total `7 == 7 + 0 + 0`). |
| `V12` | The [upgrading guide](operations/upgrading.md) told operators to run 9.x `alembic current` before taking a backup, which could migrate an older archive in place first. | Reordered the guide so operators stop containers and take a backup before recording the revision. Proven in `w09` and the 6-check pass. |
| `V13` | The README Quick start demo gave no way to run `archive-tg` CLI commands against the demo volume. | Added `--entrypoint archive-tg` examples (`stats`, `list-chats`) before volume removal in `README.md`. Proven in `w08` J3. |

#### Minor fixes (29)

Web viewer navigation, media, and accessibility (11 fixes):

- Export day labels no longer display one day early (`A01b`, proven in `w04`).
- Pinned list rows include a **Show in chat** button (`A02`, proven in `w04`).
- The main menu fits at 768 to 1280 px, including Arabic RTL (`A08`, proven in layout sweep and `w09`).
- Search jumps to albums hold the target message in view (`A10`, proven 7 of 7 in 6-check pass, `w01b`, and `w02b`).
- Album grids sort oldest first with an ID tie-break (`A11a`, proven in `w01b` and `w02b`).
- Empty sign-in submissions show a specific prompt instead of "Unexpected error" (`A14`, proven in forced-states sweep).
- Login and app roots each expose one `<main>` landmark (`B02`, proven in layout sweep).
- Pane splitters expose `aria-valuenow`, `aria-valuemin`, and `aria-valuemax` (`B06`, proven in layout sweep).
- Phone voice timestamps no longer overlap the Download icon (`B08`, proven in layout sweep and `w02b`).
- Searching from Archived Chats shows a "Search results" heading (`B11`, proven in `w01a`).
- Missing media files explain "Missing from the archive disk" in both Shared Media and the lightbox (`B12`, proven in 6-check pass and `w01`).

Access, admin, and sign-in messages (7 fixes):

- Zero-chat viewers see "This login has no chats. Ask the person who runs this archive for access." instead of a Telegram backup prompt (`A05`, proven in `w10`).
- The transcription setup banner appears only for the master login (`A09`, absent in `w01b` and `w02b` viewer walks).
- Active `#token=` fragments are stripped when already signed in so logging out does not sign straight back in (`A13`, proven in 6-check pass).
- Revoking a newly created share token clears its Copy box (`B13`, proven in `w05`).
- Unverified OIDC emails return a dedicated error telling the user to verify their email at the provider (`B14`, proven in `w10`).
- Share-token expiry rows show both date and time (`B33`, proven in `w05`).
- Ending other sessions says "Every other session ended" instead of matching the all-sessions label (`B37`, proven in `w05`).

Documentation (8 fixes):

- Updated [the API reference](reference/api.md) for invalid-date 400 errors (`V2`), `curl -fsS` login status failures (`V5`), 401 and 503 retry guidance (`V6`), and the SSO login mode row (`V20`).
- Updated [the Docker guide](getting-started/docker.md) to remove `viewer.env` (`V16`).
- Updated [backup and restore](operations/backup-and-restore.md) to name `.telegram-archive-database.json` (`V17`).
- Updated [the CLI reference](reference/cli.md) to document `generate-dummy-db` (`V21`).
- Updated [using the viewer](viewer/using-the-viewer.md) to document Telegram checklists (`V23`).

Verification notes on three remaining minor fixes (`V3`, `A12`, `V15`):

- `V3` (`GET /api/chats` default archived handling in [the API reference](reference/api.md)): The Round 2 scorer flagged 64 vs 65 chats and kept `V3` open. A live check on commit `6f380bd4` proved that `GET /api/chats?limit=1000` with `archived` omitted returns `total=64` including `Old Flatmates` (`archived=false` returns `63`, `archived=true` returns `1`). The difference from `65` in `GET /api/stats` comes from folding the shared multi-account group `Trail Volunteers` into one conversation. The `V3` doc fix in PR `#1174` is accurate, and the `64` vs `65` folding difference is logged below as a clarity note.
- `A12` (clearing `?chat=` on manual logout): `w09` switched to Kim without the stale-chat error, but `w03a` reported a stale query right after logout. Recheck the settled URL after logout before closing `A12` completely.
- `V15` (naming a wrong `BACKUP_PATH` in `config check`): Round 2 `w08` tested `DATABASE_URL` instead of `BACKUP_PATH`. A mispointed `BACKUP_PATH` still needs its own direct retest.

### Open and NEEDS-FIX (owner: GeiserX)

#### From Round 1 verification (14)

| ID | Severity | Evidence | Why deferred | Acceptance criteria |
| --- | --- | --- | --- | --- |
| `A07b` | minor | "No backup yet" header above imported chats | Documented in `using-the-viewer.md` | An archive with chats does not read as empty |
| `B03` | minor | No visible `h1` when a chat is open on a phone (chat title is `h2`) | Heading order is a page-wide choice | One visible `h1` in every phone state |
| `B09` | minor | Phone lightbox has no next/previous buttons or swipe hint | Hidden on purpose. Swipe works | A first-time phone user can tell there is a next photo |
| `B15` | minor | Refused OIDC user (`Ivo`) cannot pick another account on retry | Needs a new sign-in prompt option | The refusal screen lets the user choose another account |
| `B16` | minor | OIDC logout asks for confirmation at the provider, and leaving keeps the session | Needs stored ID token decision | Log out ends the provider session cleanly |
| `B17` | minor | Reverse-proxy "Log out" returns immediately to the signed-in archive | Needs a proxy logout URL setting | The page explains who controls the session or redirects out |
| `B19` | minor | Old search results stay visible for about 2.5 s under a new search | Kept on purpose during loading | Mark stale rows clearly while the new search loads |
| `B36` | minor | Activity tab logs generic "Share token changed" without detail | Needs new audit action names | Distinguish revoke, inactive login, and wrong password |
| `V14` | minor | Missing `VIEWER_PASSWORD` is a warning unless `--strict` is set | Documented behaviour | Owner decides whether missing password should fail by default |
| `V18` | minor | `check-media` prints "Missing files: 1" without naming the file | Counts only by design for privacy | Add an opt-in flag to list missing file paths |
| `V19` | minor | Standalone GitHub release archives have no user install guide | Adding a guide is a new support promise | Document the archives or stop publishing them |
| `V22` | major (labelled, no install failed) | Root `pyproject.toml` says Python `>=3.14` while wheels and docs say `>=3.10` | Two separate packaging inputs | State one minimum Python version and explain `pyproject.toml` |
| `V26` | minor | Archive-TG README and docs do not link `archive-tg-mcp` | Needs a supported version choice | Add one link with the supported package and version |
| `V27` | minor | Docs site has no link to the iOS or Android apps (README links Android only) | iOS store status is unknown | Link each released mobile app from the docs site |

#### Newly surfaced in Round 2 (needs Step 7 reproduction before fixing)

| Priority | Source | Observation | Acceptance criteria |
| --- | --- | --- | --- |
| Major candidate | `w09` | Both documented startup log lines in [the upgrading guide](operations/upgrading.md) recur during a crash loop. | Require sustained readiness before proceeding, and fail the guide's check if login fails. |
| Minor | `w06` | `curl -fsS` surfaces HTTP 401 and 422 status codes, but suppresses the JSON error body. | Add a diagnostic `curl --fail-with-body` example in [the API reference](reference/api.md) and verify 401 and 422 bodies. |
| Minor | `w05` | Entering share-link expiry `01:26` displayed as `02:26` (time zone mismatch inferred). | Label both time zones, confirm the exact instant, and note that expiry leaves active sessions signed in. |
| Minor | `w09` | Active `docker-compose.override.yml` had to be copied manually, and immediate reload after rollback refused connection. | Include active Compose overrides in backup and restore steps, and wait for viewer readiness or add a retry step. |
| Minor | `w07` | API cursor boundary (`after_date` inclusivity), `Retry-After` handling, and renewed cookies vs invalid passwords remain ambiguous. | Document `after_date` inclusivity, `Retry-After` handling, and cookie renewal in [the API reference](reference/api.md). |
| Minor | `w01` to `w04`, `w08`, `w10` | UI and workflow snags: early empty search flash, voice jump below target, lost pin return position on phone Back, obscured last message, outgoing pin author lookup, clipped `Projects` folder tab, zoneless export timestamps, host-side demo file inspection, and empty-viewer prompts or overlapping scopes in `w10`. | Show a pending state until search settles, restore scroll position on Back, make outgoing authors and clipped folders discoverable, explain export timestamps and demo file inspection, and match prompts to available chats. |
| Minor | `w06` and live check | `GET /api/stats` counts per-account chat rows (`65`), while `GET /api/chats` folds shared non-private groups (`Trail Volunteers`) into one conversation (`64`). | Add a short note in [the API reference](reference/api.md) explaining why `GET /api/stats` and `GET /api/chats` totals differ when two accounts share a group. |

### Cosmetic and dropped

Twenty-five cosmetic items were reported and not fixed. Sweeps flagged `B05` (mobile touch targets below 24 px), `B07` (`.account-more` contrast 4.48 on light themes), `B41` (3 to 6 px badge overflow), and `B42` (End all sessions button outside tab panels). Walks also flagged `B24` ("Tools & discounts" shown to a one-chat guest, needs owner decision). The remaining 20 are smaller visual or wording items (`A11c`, `B10a`, `B18`, `B20` to `B22`, `B25` to `B27`, `B29` to `B32`, `B34`, `B35`, `B38`, `B39`, `B43`, `V24`, `V25`).

Sixteen items were dropped and 2 were not replayed. Fourteen were dropped as sandbox seed artefacts or not reproduced (`A03`, `A05a`, `A06`, `A07a`, `A11b`, `B04`, `B10b`, `B28`, `B40`, `V4`, `V8`, `V10`, `V11`, `V28`). Two were reclassified from source: `B01` (sweep stub returned an object instead of `[]`) and `V9` (sender name behaviour is documented in `api.md`). Two were not replayed: `B23` (kept chat address held during login by design) and `B44` (expired token still shows Revoke).

## Unverified areas

### Synthetic SQL seeding shortcuts

The sandbox has no live Telegram account, so the test archive was seeded directly into SQLite (Alembic revision `044`) and mirrored into PostgreSQL 17 after `archive-tg migrate`. Viewer accounts and share tokens used no SQL shortcuts. They were provisioned 100% through the public HTTP admin API (`POST /api/login`, `POST /api/admin/viewers`, `POST /api/admin/tokens`, `PUT /api/admin/tokens/{id}`).

The six data-seeding shortcuts below remain unverified against live Telegram capture:

1. Multi-account and shared group rows: two accounts (`Personal` and `Club`, both Test Owner) and the shared group `Trail Volunteers` were seeded directly in `accounts`, `users`, `chats`, and `sync_status`.
2. Checklist and follow-up events: the "Packing for the ridge" checklist and its tick (`Rope`) and append (`Head torches`) events were seeded directly into `messages.raw_data`. Because the seed kept the original checklist body instead of updating it as the live listener does, `A06` caused three checklist walks to fail in both rounds.
3. Pins, forum topics, folders, and archived flag: five pinned messages, four forum topics in `Riverside Club`, three chat folders, and the archived `Old Flatmates` group were seeded directly into their tables.
4. Edited and deleted messages: seven-day edit history and deleted markers were seeded directly into `messages` and `message_versions`.
5. Media files and failure states: synthetic H.264/AAC video, OGG/Opus voice notes, and JPEGs were generated with `ffmpeg` and seeded with SHA-256 hashes. One `skip_reason=oversize` row and one `downloaded=1` row intentionally missing on disk were also seeded directly.
6. 9.16.2 upgrade baseline (`w09`): created by copying the already-`044`-schema SQLite database, stamping `alembic_version=043`, and adding a placeholder `.session` file. That tests revision-stamp handling without Telegram credentials, not schema migration from a real `043` database.

### Surfaces and conditions not reached

| Area not reached | What would reach it |
| --- | --- |
| Live MTProto capture, SMS/QR/2FA login, listener, backfills, `run_backup` | A dedicated test Telegram account and a person to complete sign-in |
| Schema migration from a genuine Alembic `043` (9.16.2) database | A real `043`-schema SQLite or PostgreSQL archive upgraded through `044` |
| Real Web Push delivery | Public HTTPS viewer and a real browser push service (APNs, FCM, or Mozilla) |
| Live WebSocket updates, voice transcription server, event webhook receiver | Live capture or a dedicated mock-receiver run |
| Telegram Desktop export import and `merge` | A dedicated CLI walk or sweep on a sample export |
| Real screen readers | A person testing with VoiceOver, NVDA, or JAWS |
| Real iPhone and Android hardware, native keyboards, swipe gestures, "Add to Home Screen" | Physical mobile devices or simulators |
| Windows x86-64 wheel | A Windows walker |
| Unraid Community Applications templates | An Unraid test host |
| Wall-clock 5-minute login rate-limit recovery and 30-day natural session expiry | Time-bound tests or accelerated clock fixtures |

## What held

These journeys and automated sweeps were tested hard across both SQLite and PostgreSQL 17 and passed cleanly on `6f380bd4`:

- SQLite and PostgreSQL parity: both backends returned identical counts (65 chat rows, 10,923 messages, 9 media rows, newest message ID 613). Both also returned exact Madrid March export IDs (`469` to `481`).
- Themes and accessibility: all 12 themes passed with 0 axe WCAG 2 AA non-contrast violations. Every screen exposed one `<main>` landmark and valid splitter ARIA values.
- Languages and RTL: all 5 languages matched with 838 keys, 0 missing keys, and 0 extra keys. The Arabic right-to-left main menu rendered without clipping at all desktop widths.
- Forced error states and destructive prompts: the viewer handled `slow_3s`, `slow_15s`, HTTP 500, HTML 502, offline mode, expired 401, and forbidden 403 cleanly. Viewer deletion and share-link revocation required confirmation.
- Access control and isolation: scoped share links (`w05`, `w06`), viewer-only proxy enforcement (`w10`), OIDC verified vs unverified emails (`w10`), and ending sessions (`w05`) held without data leaks. On one-chat logins (`w03`), no leaks appeared on the checked surfaces. Both walks hit the 20-action budget before checking export, categories, Voice, and Files.
- Six-check browser verification: all 6 targeted browser checks passed on a fresh throwaway container. They confirmed `A04a`, `A13`, `A10` (7 of 7 album jumps), `A01a` (UTC and New York exports), `B12`, and served docs (`V23`, `V17`, `V12`).
- Power search and API recovery: prefix search (`trail`, 37 hits), hashtag search (`#gear`, 9 and 14), forum topics, and chat folders all worked. API recovery after injected 503, 401, and 15 s stall faults also succeeded.

## What an agent cannot judge

- How people feel while using Archive-TG: trust, frustration, or whether a wait feels too long.
- A real screen reader. Automated sweeps checked the accessibility tree and axe rules only.
- Real phones and tablets, native keyboards, touch swipe feel, and "Add to Home Screen". Phone walks used viewport and touch emulation.
- Numbers that need real users: how many people discover a feature, how often they give up, and how long a real first-time user takes.

No person's own walk happened in this run.

## Walk it yourself

Use Archive-TG 10.1 for one real task you care about: find an old message, share one chat, export a chat, or upgrade a copy of your 9.x install. Tell us where you paused, guessed, waited, or saw a result you did not trust.

## Previous runs

### 2026-12-21: Archive-TG 10.0 (`09c39599`) vs 9.15.1 (`v9.15.1`)

- Mode: `--no-fix` parity comparison on copies of the same three-account archive (12 planned walks, 1 probe walk, plus API, access, search, and media sweeps, and 0 security findings).
- Context cap: product memory appeared in every walker's context, capping all completed journeys at "done with help". Scorer outputs for `w05` to `w12` and sweeps after `s03` were not aggregated into that report.
- Findings filed: 8 major issues (`#932`, `#935`, `#937` to `#942`) and 45 minor issues were filed as `NEEDS-FIX` on GitHub. API parity (63 operations across 8 roles) and access control (46 routes across 6 login kinds) held. Search parity (30 terms) and media parity (about 1,900 media rows and 400 avatars) also held.
- Status of the 9 surface-inventory notes by 10.1.0: 4 were fixed before Round 1 (language list parity, `search-count` and `oidc/login` routes, legacy `run`/`scheduler` words, and `after_date` docs). Two were fixed in PR `#1174` (`V20` SSO login modes and `/api/oidc/*` routes, and `V21` `generate-dummy-db` in CLI docs). One is intentional and documented (Unraid `:9` default), and 2 remain open as `NEEDS-FIX` (`V22` Python `>=3.14` vs `>=3.10`, and `V27` mobile app links on the docs site).
