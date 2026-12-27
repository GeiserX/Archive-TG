// SPDX-License-Identifier: GPL-3.0-or-later
#![forbid(unsafe_code)]
#![recursion_limit = "256"]
#![deny(clippy::print_stdout, clippy::print_stderr)]
#![cfg_attr(test, allow(clippy::print_stdout, clippy::print_stderr))]
use std::{
    ffi::OsString,
    io,
    path::PathBuf,
    process::ExitCode,
    sync::{Arc, atomic::AtomicUsize},
};
use ta_config::v10::{Loaded, Role, commands};

fn main() -> ExitCode {
    let mut args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut file = None;
    let mut role = Role::Backup;
    let mut index = 0;
    let mut config = None;
    // Keep data directory options for the command parser. Use that parser
    // to distinguish a root switch or subcommand from a path of the same name.
    while let Some(arg) = args.get(index) {
        let word = arg.to_str().unwrap_or_default();
        if !matches!(word, "config" | "viewer" | "--version" | "--env-file")
            && !word.starts_with("--env-file=")
        {
            index += 1;
            continue;
        }
        let Ok(prefix) = ta_command::parse(&args[..index]) else {
            index += 1;
            continue;
        };
        if prefix.command.is_some() {
            break;
        }
        if (role == Role::Viewer || word == "viewer") && prefix.data_dir.is_some() {
            ta_say::err!("viewer does not accept --data-dir.");
            return ExitCode::from(2);
        }
        match word {
            "config" => {
                config = Some((index, prefix.data_dir));
                break;
            }
            "--version" if role == Role::Backup => {
                return ExitCode::from(ta_say::status(ta_say::out!(
                    "Archive-TG {}",
                    ta_export::APP_VERSION
                )));
            }
            "viewer" if role == Role::Backup => {
                role = Role::Viewer;
                args.remove(index);
            }
            "--version" | "viewer" => break,
            _ => {
                let option = args.remove(index);
                let path = if option == "--env-file" {
                    (index < args.len()).then(|| args.remove(index))
                } else {
                    option
                        .to_str()
                        .and_then(|s| s.strip_prefix("--env-file="))
                        .map(OsString::from)
                };
                let Some(path) = path.filter(|p| !p.is_empty() && file.is_none()) else {
                    ta_say::err!("Use --env-file PATH once before the command.");
                    return ExitCode::from(2);
                };
                file = Some(PathBuf::from(path));
            }
        }
    }
    if let Some((index, data_dir)) = config {
        end_on_interrupt(false);
        let Ok(options) = args[index + 1..]
            .iter()
            .cloned()
            .map(OsString::into_string)
            .collect::<Result<Vec<_>, _>>()
        else {
            ta_say::err!("Invalid config option.");
            return ExitCode::from(2);
        };
        let mut loaded = if options.first().is_some_and(|v| v == "docs") {
            Loaded::read(role, Default::default(), None, true)
        } else {
            Loaded::from_arguments(role, file.as_deref(), folders(data_dir), false)
        };
        let validates = options
            .first()
            .is_some_and(|v| matches!(v.as_str(), "check" | "show"));
        if role == Role::Backup
            && validates
            && let Some(error) = loaded.schedule_error()
        {
            loaded.report.errors.push(error);
        }
        if validates
            && let Some(config) = loaded.config()
            && let Err(error) = ta_db::Database::check_config(config)
        {
            loaded.report.errors.push(format!("DATABASE_URL: {error}"));
        }
        if role == Role::Viewer
            && validates
            && let Some(config) = loaded.config()
        {
            let warning = match ta_db::Database::configured_backup_matches(config) {
                Ok(Some(true)) => None,
                Ok(Some(false)) => Some(
                    "Viewer and backup database locations or revisions differ. Check DATABASE_URL, DB_TYPE and the archive mount.".to_owned(),
                ),
                Ok(None) if ta_db::Database::configured_postgres_agrees(config) => {
                    loaded.report.notices.push(
                        "The PostgreSQL host, port, database and schema revision match those the backup recorded. This check does not connect to PostgreSQL.".into(),
                    );
                    None
                }
                _ => {
                    let mut warning = "The backup database location could not be verified. Check the archive mount and start the backup first.".to_owned();
                    // Only a file is named. A database URL can hold a password.
                    let set = |key| config.database_option(key).unwrap_or_default();
                    if set("DATABASE_URL").is_empty()
                        && !set("DB_TYPE").to_ascii_lowercase().starts_with("postgres")
                    {
                        warning += &format!(
                            " The viewer looks for {}.",
                            config.database_path.display()
                        );
                    }
                    Some(warning)
                }
            };
            if let Some(warning) = warning {
                loaded.report.warnings.push(warning);
            }
        }
        if role == Role::Backup
            && validates
            && let Some(config) = loaded.config()
            && let Err(error) = config.validate_credentials()
        {
            loaded.report.errors.push(error.to_string());
        }
        let report = if options.first().is_some_and(|v| v == "migrate") {
            loaded.migration_report()
        } else {
            loaded.report
        };
        let code = commands::run(
            &options,
            &report,
            &mut io::stdout().lock(),
            &mut io::stderr().lock(),
        );
        return ExitCode::from(code as u8);
    }
    if role == Role::Viewer && !args.is_empty() {
        if ta_command::parse(&args).is_ok_and(|p| p.data_dir.is_some()) {
            ta_say::err!("viewer does not accept --data-dir.");
            return ExitCode::from(2);
        }
        if args == ["--help"] || args == ["-h"] {
            return ExitCode::from(ta_say::status(ta_say::out!(
                "Usage: archive-tg viewer [config <check|show|migrate|docs>]"
            )));
        }
        ta_say::err!("Unexpected viewer arguments. Use archive-tg viewer --help.");
        return ExitCode::from(2);
    }
    let args = ta_cli::native_args(args);
    // Keep help and liveness probes independent of archive and credential settings.
    // A 9.x entry point such as `telegram_archive.listener` runs its command
    // with no arguments, so it loads the settings like any other command.
    // The other 9.x modules ignore argv, so `--help` there runs the command.
    let reads_argv = ta_cli::entry_point().is_none_or(|e| {
        matches!(
            e.split_once('.'),
            Some((_, "" | "__main__" | "export_backup"))
        )
    });
    let health = ta_cli::legacy_command(&args).filter(|(_, name, _)| *name == "check-health");
    let early = role == Role::Backup
        && (health.is_some()
            || reads_argv
                && match ta_command::parse(&args) {
                    // Without a command, 9.x prints the help.
                    Ok(cli) => cli.command.is_none(),
                    Err(error) => error.exit_code() == 0,
                });
    let mut cleans = false;
    let mut caught = Arc::default();
    let env = if early {
        let settings = if let Some((_, _, options)) = health {
            // The probe reads the heartbeat path the scheduler writes.
            match Loaded::heartbeat(file.as_deref(), folders(options.data_dir)) {
                Ok(values) => values,
                Err(error) => {
                    ta_say::err!("error: {error}");
                    return ExitCode::FAILURE;
                }
            }
        } else {
            Default::default()
        };
        ta_command::Environment::from_map(&settings)
    } else {
        // A 9.x module that ignores argv also ignores a --data-dir there.
        let parsed = ta_command::parse(&args)
            .ok()
            .filter(|_| role == Role::Backup && reads_argv);
        let migrate = parsed.as_ref().is_some_and(|parsed| {
            matches!(parsed.command, Some(ta_command::Command::Migrate { .. }))
        });
        let command = parsed.as_ref().and_then(|cli| cli.command.as_ref());
        let module = ta_cli::entry_point().unwrap_or_default();
        let (handled, cleans_cmd) = signal_policy(role, command, &module);
        cleans = cleans_cmd;
        if !handled {
            caught = end_on_interrupt(cleans);
        }
        let data_dir = parsed.as_ref().and_then(|parsed| parsed.data_dir.clone());
        // As in 9.x, the folders exist before the search for .env, which can
        // be a link through them. ta_command creates them too and reports
        // a failure.
        for (_, path) in folders(data_dir.clone()) {
            let _ = std::fs::create_dir_all(path);
        }
        let loaded = Loaded::from_arguments(role, file.as_deref(), folders(data_dir), migrate);
        for notice in &loaded.report.notices {
            ta_say::err!("notice: {notice}");
        }
        // ta_command prints the warnings of every command it runs. The viewer
        // and a failed load never reach it.
        if role == Role::Viewer || loaded.config().is_none() {
            for warning in &loaded.report.warnings {
                if role == Role::Viewer
                    && loaded.config().is_some()
                    && warning == ta_config::VIEWER_AUTH_UNCONFIGURED_WARNING
                {
                    // ta-viewer-access logs the single startup ERROR for this condition.
                    continue;
                }
                ta_say::err!("warning: {warning}");
            }
        }
        for error in &loaded.report.errors {
            let message = command.map_or_else(
                || format!("error: {error}"),
                |cmd| cmd.settings_failure(error),
            );
            ta_say::err!("{message}");
        }
        let Ok(loaded) = loaded.install() else {
            return ExitCode::FAILURE;
        };
        if role == Role::Viewer {
            return ta_viewer::serve();
        }

        ta_command::Environment::from_loaded(loaded)
    };
    ta_say::log_archive(env.get("LOG_LEVEL").unwrap_or_default());
    let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        ta_say::err!("Cannot start the backup runtime.");
        return ExitCode::FAILURE;
    };
    let code = runtime.block_on(async {
        tokio::select! {
            biased;
            exit = ta_cli::interrupted(&caught), if cleans => Err(exit),
            code = ta_cli::run(env, args) => Ok(code),
        }
    });
    match code {
        Ok(code) => code,
        Err(exit) => {
            // Stop any blocking import/export copy so its NamedTempFile drops cleanly.
            ta_import::request_stop();
            ta_export::cli::request_stop();
            // A blocking thread can still hold a temporary file.
            runtime.shutdown_timeout(CLEAN_UP);
            ExitCode::from(exit)
        }
    }
}

/// Decide `(handled, cleans)` for signal installation before settings load.
/// Services and interactive auth install their own handlers (`handled = true`).
/// One-shot commands that write sweeps or staging files clean up on stop (`cleans = true`).
fn signal_policy(role: Role, command: Option<&ta_command::Command>, module: &str) -> (bool, bool) {
    use ta_command::Command::{
        Auth, BackfillTopics, Backup, Export, ExportChat, FillGaps, Import, Schedule,
    };
    let handled = role == Role::Viewer
        || matches!(command, Some(Schedule | Auth { action: None, .. }))
        || module.ends_with(".scheduler")
        || module.ends_with(".listener")
        || module.ends_with(".setup_auth");
    let cleans = !handled
        && (matches!(
            command,
            Some(
                Backup
                    | BackfillTopics { .. }
                    | FillGaps { .. }
                    | Export(_)
                    | ExportChat(_)
                    | Import(_)
            )
        ) || module.ends_with(".telegram_backup")
            || module.ends_with(".export_backup"));
    (handled, cleans)
}

/// How long Ctrl+C waits for the temporary files of a command.
const CLEAN_UP: std::time::Duration = std::time::Duration::from_secs(5);

/// Linux drops a signal that process 1 does not handle, so without this Ctrl+C
/// does nothing to a one-shot command in a container. End inside the handler:
/// the main thread can be busy, and the sign-in prompt raises SIGINT and then
/// reports a failed login. Any other process keeps the default action.
///
/// With `cleans`, in any process, only the second Ctrl+C ends there. The first
/// one drops the work in `main`, and a thread ends the wait even if `main` is
/// blocked on a full pipe. The returned number is the exit code of the signal
/// that came, or 0, so that `main` sees one from before its runtime too.
fn end_on_interrupt(cleans: bool) -> Arc<AtomicUsize> {
    let caught = Arc::new(AtomicUsize::new(0));
    #[cfg(unix)]
    if cleans && let Ok((mut signal, sender)) = std::os::unix::net::UnixStream::pair() {
        use signal_hook::{
            consts::{SIGINT, SIGTERM},
            flag,
            low_level::pipe,
        };
        use std::sync::atomic::{AtomicBool, Ordering};
        let again = Arc::new(AtomicBool::new(false));
        let _ = flag::register_conditional_shutdown(SIGINT, 130, Arc::clone(&again));
        let _ = flag::register_conditional_shutdown(SIGTERM, 143, Arc::clone(&again));
        let _ = flag::register(SIGINT, Arc::clone(&again));
        let _ = flag::register(SIGTERM, again);
        let _ = flag::register_usize(SIGINT, Arc::clone(&caught), 130);
        let _ = flag::register_usize(SIGTERM, Arc::clone(&caught), 143);
        let code = Arc::clone(&caught);
        if let Ok(term_sender) = sender.try_clone() {
            let _ = pipe::register(SIGTERM, term_sender);
        }
        let _ = pipe::register(SIGINT, sender);
        std::thread::spawn(move || {
            if io::Read::read_exact(&mut signal, &mut [0]).is_ok() {
                std::thread::sleep(CLEAN_UP);
                std::process::exit(code.load(Ordering::Relaxed) as i32);
            }
        });
    } else if std::process::id() == 1 {
        let always = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let _ = signal_hook::flag::register_conditional_shutdown(
            signal_hook::consts::SIGINT,
            130,
            Arc::clone(&always),
        );
        let _ = signal_hook::flag::register_conditional_shutdown(
            signal_hook::consts::SIGTERM,
            143,
            always,
        );
    }

    #[cfg(not(unix))]
    if cleans {
        // Run a dedicated Ctrl+C watchdog off the main thread so a blocked
        // stdout/stderr pipe still honors the 5-second clean-up deadline and
        // exits immediately on a second Ctrl+C.
        let code = Arc::clone(&caught);
        std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async {
                if tokio::signal::ctrl_c().await.is_err() {
                    return;
                }
                code.store(130, std::sync::atomic::Ordering::Relaxed);
                ta_db::STOPPING.store(true, std::sync::atomic::Ordering::Relaxed);
                ta_import::request_stop();
                ta_export::cli::request_stop();
                tokio::select! {
                    _ = tokio::time::sleep(CLEAN_UP) => {}
                    _ = tokio::signal::ctrl_c() => {}
                }
                std::process::exit(130);
            });
        });
    }
    caught
}

/// --data-dir selects the folders before the settings load, so a
/// ${BACKUP_PATH} in the .env file names them, as in 9.x.
fn folders(data_dir: Option<String>) -> impl Iterator<Item = (String, String)> {
    data_dir
        .filter(|path| !path.is_empty())
        .and_then(|path| ta_command::data_dir_paths(&path).ok())
        .map(|(backup, session)| {
            [("BACKUP_PATH", backup), ("SESSION_DIR", session)]
                .map(|(key, path)| (key.to_owned(), path.to_string_lossy().into_owned()))
        })
        .into_iter()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::signal_policy;
    use ta_config::v10::Role;

    #[test]
    fn signal_policy_classifies_services_and_cleanup_commands() {
        for argv in [
            &["backup"][..],
            &["fill-gaps"][..],
            &["backfill-topics", "-c", "1"][..],
            &["export", "-o", "out.json"][..],
            &["export-chat", "--chat", "1"][..],
            &["import", "--path", "dump"][..],
        ] {
            let cmd = ta_command::parse(argv).unwrap().command;
            assert_eq!(
                signal_policy(Role::Backup, cmd.as_ref(), ""),
                (false, true),
                "argv={argv:?}"
            );
        }

        for argv in [&["stats"][..], &["status"][..], &["check-media"][..]] {
            let cmd = ta_command::parse(argv).unwrap().command;
            assert_eq!(
                signal_policy(Role::Backup, cmd.as_ref(), ""),
                (false, false),
                "argv={argv:?}"
            );
        }

        let sched = ta_command::parse(["schedule"]).unwrap().command;
        assert_eq!(
            signal_policy(Role::Backup, sched.as_ref(), ""),
            (true, false)
        );

        let auth = ta_command::parse(["auth"]).unwrap().command;
        assert_eq!(
            signal_policy(Role::Backup, auth.as_ref(), ""),
            (true, false)
        );

        assert_eq!(
            signal_policy(Role::Backup, None, "telegram_archive.export_backup"),
            (false, true)
        );
        assert_eq!(
            signal_policy(Role::Backup, None, "telegram_archive.scheduler"),
            (true, false)
        );
        assert_eq!(signal_policy(Role::Viewer, None, ""), (true, false));
    }
}
