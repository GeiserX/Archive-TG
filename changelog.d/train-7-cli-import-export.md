### Fixed

- **Import (`#1121`)**: Keep the backup position behind any message the database refused and report refused counts and `--merge` retry guidance in the import summary.
- **Import (`#1060`)**: Replace unpaired UTF-16 surrogates in Telegram Desktop JSON exports with U+FFFD so imports continue instead of aborting.
- **Merge (`#1061`)**: Name the offending file path when refusing a damaged or inconsistent shared or target media file.
- **CLI (`#1077`)**: Clean up staging `.part` files created by the current `import` or `export` process on interrupt while leaving other processes' `.part` files untouched.
- **CLI (`#1083`)**: Handle `SIGTERM` (`docker stop`) for one-shot commands, install interrupt handlers before reading settings, and enforce the 5-second clean-up deadline on Windows.
- **Export (`#1110`)**: Write directly to Windows reserved device names (`NUL`, `CON`, `PRN`, `AUX`, `COM1`..`COM9`, `LPT1`..`LPT9`) and `\\.\` paths without failing when post-write size metadata is unavailable.
- **Gap-fill (`#1048`)**: Refresh cached statistics whenever at least one batch was stored (including before a mid-gap sign-out), count long rich messages stored incomplete, and report deferred map pictures with `backfill-details --apply`.
- **CLI (`#1080`)**: Print full sanitized settings diagnostics (without leaking secret values) for invalid settings in `export-chat`, `check-media`, and `backfill-details`, while keeping runtime and database errors type-only.
