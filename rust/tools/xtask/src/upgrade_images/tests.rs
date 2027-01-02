// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline controls for the historical rollback baseline and its verdict.

use tempfile::TempDir;

use super::*;
use crate::files::repo_root;
use crate::wheel::tests::refused;

/// A digest or a commit made of one repeated digit.
fn hex(digit: char, length: usize) -> String {
    digit.to_string().repeat(length)
}

fn image(digit: char) -> String {
    format!("sha256:{}", hex(digit, 64))
}

fn write(path: &Path, value: &Value) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, value.to_string()).unwrap();
}

fn tags(text: &str) -> Vec<String> {
    split_tags(text).unwrap()
}

fn viewer_answers(stage: &str) -> Value {
    json!([{
        "kind": "note",
        "stage": stage,
        "note": "viewer-answers",
        "fixture": "seed",
        "answers": {
            "python/python": 12,
            "python/native": 12,
            "rust/python": 12,
            "rust/native": 12,
        }
    }])
}

/// A clean report of both databases with `sections`.
fn report(sections: &[&str]) -> Value {
    let clean = |name: &&str| {
        let notes = match *name {
            "viewer-after-migrations" => viewer_answers("migrated"),
            "viewer-after-reopen" => viewer_answers("reopened"),
            _ => json!([]),
        };
        (
            (*name).to_owned(),
            json!({"passed": true, "findings": [], "notes": notes}),
        )
    };
    let sections: serde_json::Map<_, _> = sections.iter().map(clean).collect();
    let backend = json!({"failed": false, "sections": sections});
    json!({
        "passed": true,
        "telegram_archive": "9.14.2",
        "rust": {"sha256": hex('1', 64)},
        "backends": {"sqlite": backend, "postgres": backend},
    })
}

/// A report of 9.14.2, which also starts the published 9.14.2 image on the v10 archive.
fn published() -> Value {
    report(&[&SECTIONS[..], &[PUBLISHED_9_SECTION]].concat())
}

mod reports {
    use super::*;

    fn problems(report: &Value, tag: &str) -> Vec<String> {
        check_report(report, &hex('1', 64), tag)
    }

    #[test]
    fn verdict_requires_python_9142_and_both_viewer_runs() {
        let clean = report(&SECTIONS);
        assert_eq!(problems(&clean, ""), [""; 0]);
        for wrong in [Value::Null, json!("9.15.0"), json!("10.0.0")] {
            let mut report = clean.clone();
            report["telegram_archive"] = wrong;
            let expected = ["migration and rollback must run on Python 9.14.2"];
            assert_eq!(problems(&report, ""), expected);
        }
        for backend in BACKENDS {
            for section in SECTIONS {
                let mut report = clean.clone();
                let sections = report["backends"][backend]["sections"].as_object_mut();
                sections.unwrap().remove(section).unwrap();
                let expected = format!("{backend}: missing sections ['{section}']");
                assert_eq!(problems(&report, ""), [expected]);
            }
        }
    }

    #[test]
    fn a_9142_needs_a_clean_published_start_on_a_v10_archive() {
        // Older releases do not start the published 9.14.2 image; 9.14.2 must.
        assert_eq!(problems(&report(&SECTIONS), "v9.10.0"), [""; 0]);
        assert_eq!(problems(&report(&SECTIONS), PUBLISHED_9_TAG).len(), 2);
        let mut report = published();
        assert_eq!(problems(&report, PUBLISHED_9_TAG), [""; 0]);
        // A start that changed a row is not a pass.
        report["backends"]["sqlite"]["sections"][PUBLISHED_9_SECTION] =
            json!({"passed": false, "findings": [{"kind": "rows", "table": "messages"}]});
        let expected = ["sqlite published-9-start: not a clean pass"];
        assert_eq!(problems(&report, PUBLISHED_9_TAG), expected);
    }

    #[test]
    fn missing_or_zero_viewer_answer_counts_fail() {
        for section in ["viewer-after-migrations", "viewer-after-reopen"] {
            for backend in BACKENDS {
                let mut no_notes = report(&SECTIONS);
                no_notes["backends"][backend]["sections"][section]["notes"] = json!([]);
                assert_eq!(
                    problems(&no_notes, ""),
                    [format!(
                        "{backend} {section}: missing or zero viewer answer counts"
                    )]
                );

                for pair in [
                    "python/python",
                    "python/native",
                    "rust/python",
                    "rust/native",
                ] {
                    for bad in [json!(0), Value::Null] {
                        let mut one = report(&SECTIONS);
                        one["backends"][backend]["sections"][section]["notes"][0]["answers"]
                            [pair] = bad;
                        assert_eq!(
                            problems(&one, ""),
                            [format!(
                                "{backend} {section}: missing or zero viewer answer counts"
                            )],
                            "{backend} {section} {pair}"
                        );
                    }
                    let mut missing = report(&SECTIONS);
                    missing["backends"][backend]["sections"][section]["notes"][0]["answers"]
                        .as_object_mut()
                        .unwrap()
                        .remove(pair);
                    assert_eq!(
                        problems(&missing, ""),
                        [format!(
                            "{backend} {section}: missing or zero viewer answer counts"
                        )],
                        "{backend} {section} missing {pair}"
                    );
                }
            }
        }
    }

    #[test]
    fn every_part_of_a_report_can_fail() {
        let change = |pointer: &str, value: Value| {
            let mut report = report(&SECTIONS);
            *report.pointer_mut(pointer).expect(pointer) = value;
            problems(&report, "").join("; ")
        };
        assert_eq!(change("/passed", json!(1)), "report.passed is not true");
        let other = json!(hex('2', 64));
        assert_eq!(
            change("/rust/sha256", other),
            "report names a different Rust binary"
        );
        let only = change("/backends", json!({"sqlite": {}}));
        assert_eq!(
            only,
            "report covers ['sqlite'], expected ['postgres', 'sqlite']"
        );
        assert!(change("/backends", Value::Null).starts_with("report covers []"));
        let sqlite = "/backends/sqlite";
        assert_eq!(change(sqlite, json!({})), "sqlite: no sections");
        let failed = change(&format!("{sqlite}/failed"), Value::Null);
        assert_eq!(failed, "sqlite: failed is not false");
        let part = format!("{sqlite}/sections/migrations");
        for bad in [
            json!({"passed": true}),
            json!({"passed": true, "findings": [1]}),
        ] {
            assert_eq!(change(&part, bad), "sqlite migrations: not a clean pass");
        }
        let mut report = report(&SECTIONS);
        report["error"] = Value::Null;
        assert_eq!(problems(&report, ""), ["report has an error"]);
    }
}

mod evidence {
    use super::*;

    const TAG: &str = PUBLISHED_9_TAG;

    /// The checkout, and the evidence of one shard that passed.
    struct Shard {
        folder: TempDir,
        matrix: Matrix,
        commits: ByTag,
        summary: Value,
        report: Value,
    }

    impl Shard {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let repo = folder.path();
            let mut files = json!({"driver": hex('5', 64)});
            for (key, relative) in [("seed", SEED), ("matrix", MATRIX)] {
                write(&repo.join(relative), &json!(relative));
                files[key] = sha256(&repo.join(relative)).unwrap().into();
            }
            let mut report = published();
            report["viewer_sha256"] = hex('2', 64).into();
            report["sqlite_source_sha256"] = hex('3', 64).into();
            report["workdir"] = format!("/scratch/{TAG}/compare").into();
            let result = json!({
                "tag": TAG,
                "status": "pass",
                "image": {"source": "registry", "digest": image('a'), "verified_digest": true},
                "seed": {"sqlite": {"sha256": hex('3', 64)}},
                "steps": [{"step": "compare", "argv": ["compare", "--viewer", "/viewer"]}],
                "compare": {"returncode": 0},
            });
            let summary = json!({
                "schema": SCHEMA,
                "selected": [TAG],
                "complete": true,
                "passed": true,
                "counts": {"pass": 1, "fail": 0, "error": 0},
                "rust": {"sha256": hex('1', 64)},
                "viewer": {"path": "/viewer", "sha256": hex('2', 64)},
                "files": files,
                "results": [result],
            });
            fs::create_dir(repo.join("shard")).unwrap();
            fs::write(repo.join("shard/driver-exit"), "0\n").unwrap();
            Self {
                matrix: vec![(TAG.into(), Some(image('a')))],
                commits: ByTag::new(),
                folder,
                summary,
                report,
            }
        }

        fn images(&self) -> PathBuf {
            self.folder.path().join("shard/images")
        }

        /// Write the evidence with a right hash of the report, then check it.
        fn problems(&mut self) -> String {
            let path = self.images().join(TAG).join("compare.json");
            write(&path, &self.report);
            let hash = sha256(&path).unwrap();
            if let Some(result) = self.summary["results"].get_mut(0) {
                result["compare"]["report_sha256"] = hash.into();
            }
            self.written().join("; ")
        }

        /// Write the summary and the result alone, then check the evidence.
        fn written(&self) -> Vec<String> {
            write(&self.images().join("summary.json"), &self.summary);
            let result = self.images().join(TAG).join("result.json");
            write(&result, &self.summary["results"][0]);
            self.check().unwrap()
        }

        fn check(&self) -> Result<Vec<String>> {
            let (rust, viewer, parity) = (&hex('1', 64), &hex('2', 64), &hex('5', 64));
            let trusted = Trusted {
                repo: self.folder.path(),
                matrix: &self.matrix,
                commits: self.commits.clone(),
                rust,
                viewer,
                parity,
            };
            check_shard(&self.folder.path().join("shard"), &[TAG.into()], &trusted)
        }
    }

    /// The problem that one change of the summary gives.
    fn changed(pointer: &str, value: Value) -> String {
        let mut shard = Shard::new();
        *shard.summary.pointer_mut(pointer).expect(pointer) = value;
        shard.problems()
    }

    #[test]
    fn complete_evidence_passes() {
        assert_eq!(Shard::new().problems(), "");
    }

    #[test]
    fn a_reused_report_is_refused_even_with_updated_hashes() {
        for (key, value, problem) in [
            (
                "viewer_sha256",
                hex('1', 64),
                "report names a different viewer binary",
            ),
            (
                "sqlite_source_sha256",
                hex('4', 64),
                "report does not match the seeded SQLite fixture",
            ),
            (
                "workdir",
                "/scratch/v9.9.0/compare".into(),
                "report belongs to a different release directory",
            ),
            (
                "workdir",
                format!("/scratch/{TAG}"),
                "report belongs to a different release directory",
            ),
        ] {
            let mut shard = Shard::new();
            shard.report[key] = value.into();
            assert_eq!(shard.problems(), format!("{TAG}: {problem}"));
        }
        // A report that another run left behind has another hash.
        let mut shard = Shard::new();
        assert_eq!(shard.problems(), "");
        let path = shard.images().join(TAG).join("compare.json");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(&path, text + "\n").unwrap();
        let expected = format!("{TAG}: compare.json differs from the recorded report");
        assert_eq!(shard.written(), [expected]);
        fs::remove_file(&path).unwrap();
        assert_eq!(shard.written(), [format!("{TAG}: no compare.json")]);
    }

    #[test]
    fn a_result_file_must_match_the_summary() {
        let mut shard = Shard::new();
        assert_eq!(shard.problems(), "");
        let path = shard.images().join(TAG).join("result.json");
        let expected = [format!(
            "{TAG}: result.json is missing or differs from the summary"
        )];
        let mut result = shard.summary["results"][0].clone();
        result["tag"] = "v9.9.0".into();
        write(&path, &result);
        assert_eq!(shard.check().unwrap(), expected);
        fs::remove_file(&path).unwrap();
        assert_eq!(shard.check().unwrap(), expected);
    }

    #[test]
    fn every_part_of_a_summary_can_fail() {
        for (pointer, value, problem) in [
            ("/schema", json!("x"), "summary schema 'x'"),
            (
                "/selected",
                json!([]),
                "summary selected [], expected ['v9.14.2']",
            ),
            (
                "/complete",
                json!(false),
                "summary is not complete and passed",
            ),
            ("/passed", Value::Null, "summary is not complete and passed"),
            (
                "/rust/sha256",
                json!("x"),
                "summary names a different Rust binary",
            ),
            (
                "/viewer/sha256",
                json!("x"),
                "summary names a different viewer binary",
            ),
            (
                "/files/matrix",
                json!("x"),
                "summary used a different images.json",
            ),
            (
                "/files/seed",
                json!("x"),
                "summary used a different rust/parity/upgrade/seed.py",
            ),
            (
                "/files/driver",
                json!("x"),
                "summary names a different ta-parity binary",
            ),
            (
                "/results",
                json!([]),
                "summary results do not list exactly the shard's tags",
            ),
        ] {
            assert_eq!(changed(pointer, value), problem, "{pointer}");
        }
        let counts = changed("/counts/error", json!(1));
        assert!(counts.starts_with("summary counts {"), "{counts}");
    }

    #[test]
    fn every_part_of_a_result_can_fail() {
        for (pointer, value, problem) in [
            ("/status", json!("fail"), "status 'fail'"),
            (
                "/image/digest",
                json!(image('b')),
                "image is not the verified pinned digest",
            ),
            (
                "/image/verified_digest",
                json!(false),
                "image is not the verified pinned digest",
            ),
            (
                "/image/source",
                json!("git"),
                "image is not the verified pinned digest",
            ),
            ("/compare/returncode", json!(3), "compare exit 3"),
            (
                "/steps",
                json!([]),
                "compare did not run with the shard's --viewer",
            ),
            (
                "/steps/0/argv/2",
                json!("/other"),
                "compare did not run with the shard's --viewer",
            ),
            (
                "/seed/sqlite/sha256",
                json!("x"),
                "report does not match the seeded SQLite fixture",
            ),
        ] {
            let problems = changed(&format!("/results/0{pointer}"), value);
            assert_eq!(problems, format!("{TAG}: {problem}"), "{pointer}");
        }
        let mut shard = Shard::new();
        shard.summary["results"][0]["error"] = "boom".into();
        assert_eq!(
            shard.problems(),
            format!("{TAG}: error or problems recorded")
        );
        for word in ["--published-9-command", "--published-9-command=sh"] {
            let mut shard = Shard::new();
            let argv = &mut shard.summary["results"][0]["steps"][0]["argv"];
            argv.as_array_mut().unwrap().push(word.into());
            let expected = "compare ran a red-control command for the 9.14.2 start";
            assert_eq!(shard.problems(), format!("{TAG}: {expected}"), "{word}");
        }
    }

    #[test]
    fn a_source_build_needs_the_trusted_commit() {
        let mut shard = Shard::new();
        shard.matrix[0].1 = None;
        let commit = hex('c', 40);
        shard.summary["results"][0]["image"] = json!({"source": "git", "commit": commit});
        let problem = format!("{TAG}: source build is not the trusted tag commit");
        assert_eq!(shard.problems(), problem);
        shard.commits.insert(TAG.into(), hex('d', 40));
        assert_eq!(shard.problems(), problem);
        shard.commits.insert(TAG.into(), commit);
        assert_eq!(shard.problems(), "");
    }

    #[test]
    fn the_exit_status_of_the_driver_counts() {
        let mut shard = Shard::new();
        let path = shard.folder.path().join("shard/driver-exit");
        fs::write(&path, "1\n").unwrap();
        assert_eq!(shard.problems(), "driver exit status is '1', not '0'");
        fs::remove_file(path).unwrap();
        assert_eq!(shard.problems(), "driver exit status is None, not '0'");
    }

    #[test]
    fn evidence_without_a_summary_is_refused() {
        let shard = Shard::new();
        refused(shard.check(), "cannot read");
        write(&shard.images().join("summary.json"), &json!([]));
        assert!(shard.check().unwrap().len() > 5);
    }
}

mod plans {
    use super::*;

    fn matrix(length: u32) -> Matrix {
        (0..length)
            .map(|patch| (format!("v9.0.{patch}"), Some(image('a'))))
            .collect()
    }

    #[test]
    fn a_plan_covers_every_tag_once() {
        let include = json!([
            {"shard": "01", "tags": "v9.0.0 v9.0.1"},
            {"shard": "02", "tags": "v9.0.2"},
        ]);
        assert_eq!(
            plan(&matrix(3), 2, 3).unwrap(),
            json!({ "include": include })
        );
        // GitHub reads this as one line of output.
        let text = plan(&matrix(1), 4, 1).unwrap().to_string();
        assert_eq!(text, r#"{"include":[{"shard":"01","tags":"v9.0.0"}]}"#);
    }

    #[test]
    fn a_plan_of_the_wrong_size_is_refused() {
        refused(
            plan(&matrix(3), 2, 4),
            "the matrix has 3 tags; the workflow expects 4",
        );
        for size in [0, -1] {
            refused(plan(&matrix(3), size, 3), "shard size must be positive");
        }
        plan(&matrix(99), 1, 99).unwrap();
        refused(plan(&matrix(100), 1, 100), "more than 99 shards");
    }

    #[test]
    fn the_committed_matrix_and_pins_are_valid() {
        let repo = repo_root();
        let matrix = load_matrix(&repo.join(MATRIX)).unwrap();
        assert!(matrix.iter().any(|(tag, _)| tag == PUBLISHED_9_TAG));
        let pins = load_pins(&repo.join("rust/ci/upgrade-source-pins.json"), &matrix).unwrap();
        assert!(!pins.is_empty());
    }

    #[test]
    fn a_bad_matrix_or_pin_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("data.json");
        for (bad, message) in [
            (json!({}), "must be a non-empty JSON object"),
            (json!([]), "must be a non-empty JSON object"),
            (json!({"9.0.0": null}), "bad entry '9.0.0': None"),
            (json!({"v9.0.0": "latest"}), "bad entry 'v9.0.0': 'latest'"),
            (json!({"v9.0.0": 1}), "bad entry 'v9.0.0': 1"),
        ] {
            write(&path, &bad);
            refused(load_matrix(&path), message);
        }
        fs::write(&path, "{").unwrap();
        refused(load_matrix(&path), "cannot read");

        let matrix = vec![("v9.0.0".into(), None), ("v9.0.1".into(), Some(image('a')))];
        let pin = hex('b', 40);
        write(&path, &json!({"_note": "why", "v9.0.0": pin}));
        assert_eq!(
            load_pins(&path, &matrix).unwrap(),
            [("v9.0.0".into(), pin.clone())].into()
        );
        for (bad, message) in [
            (json!([]), "must be a JSON object"),
            (json!({"v9.0.0": "main"}), "bad pin 'v9.0.0': 'main'"),
            (
                json!({}),
                "pins [], but the matrix builds ['v9.0.0'] from git",
            ),
            (
                json!({"v9.0.0": pin, "v9.0.1": pin}),
                "pins ['v9.0.0', 'v9.0.1'], but",
            ),
        ] {
            write(&path, &bad);
            refused(load_pins(&path, &matrix), message);
        }
    }

    #[test]
    fn a_tag_list_has_no_duplicates_and_is_not_empty() {
        assert_eq!(tags("v1,v2 v3\n"), ["v1", "v2", "v3"]);
        for bad in ["", " , ", "v1 v1", "v1,v2,v1"] {
            refused(split_tags(bad), "bad tag list");
        }
    }
}

mod trust {
    use super::*;
    use crate::process::run;

    fn git(repo: &Path, args: &[&str]) -> String {
        let mut git = Command::new("git");
        git.arg("-C").arg(repo).args(args);
        for role in ["AUTHOR", "COMMITTER"] {
            git.env(format!("GIT_{role}_NAME"), "Example");
            git.env(format!("GIT_{role}_EMAIL"), "example@example.org");
        }
        run(&mut git).unwrap().trim().to_owned()
    }

    #[test]
    fn only_a_tag_that_still_names_the_pinned_object_is_trusted() {
        let folder = tempfile::tempdir().unwrap();
        let repo = folder.path();
        git(repo, &["init", "-q"]);
        // No hook or signing key of this host may take part.
        git(repo, &["config", "core.hooksPath", "none"]);
        git(repo, &["config", "tag.gpgSign", "false"]);
        git(
            repo,
            &[
                "commit",
                "-q",
                "--no-gpg-sign",
                "--allow-empty",
                "-m",
                "one",
            ],
        );
        git(repo, &["tag", "v9.0.0"]);
        git(repo, &["tag", "-a", "-m", "two", "v9.0.1"]);
        let commit = git(repo, &["rev-parse", "HEAD"]);
        let object = git(repo, &["rev-parse", "refs/tags/v9.0.1"]);
        assert_ne!(commit, object);

        let trust = |tag: &str, pin: &str| {
            trusted_commits(repo, &[(tag.into(), pin.into())].into(), &[tag.into()])
        };
        // A pin names the tag object or the commit; the commit is what gets built.
        for (tag, pin) in [
            ("v9.0.0", &commit),
            ("v9.0.1", &commit),
            ("v9.0.1", &object),
        ] {
            assert_eq!(trust(tag, pin).unwrap(), [(tag.into(), commit.clone())]);
        }
        refused(trust("v9.0.0", &object), "the pinned revision is");
        refused(trust("v9.0.2", &commit), "refs/tags/v9.0.2 is missing");
        // A tag without a pin comes from the registry, so git has no say.
        let none = trusted_commits(repo, &ByTag::new(), &["v9.0.2".into()]).unwrap();
        assert_eq!(none, []);
    }
}

mod aggregates {
    use super::*;

    #[test]
    fn only_the_latest_attempt_counts_and_every_shard_is_required() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path();
        let matrix = vec![
            ("v9.14.1".into(), Some(image('a'))),
            ("v9.14.2".into(), Some(image('b'))),
        ];
        let expected = plan(&matrix, 1, 2).unwrap();
        let planned = expected.to_string();
        // Individual report verification is tested above. Isolate the selection
        // of artifacts when a failed Actions job is rerun.
        let check = |path: &Path, _: &[String]| {
            let passed = path.join("pass").is_file();
            Ok(if passed {
                vec![]
            } else {
                vec!["failed comparison".into()]
            })
        };
        let result = || aggregate(&planned, &expected, root, check).unwrap();
        let attempt = |name: &str| {
            let path = root.join(name);
            fs::create_dir(&path).unwrap();
            path.join("pass")
        };
        fs::write(attempt("upgrade-shard-01-attempt-1"), "").unwrap();
        assert_eq!(result().0, ["shard 02: no evidence artifact"]);
        let other = attempt("upgrade-shard-02-attempt-9");
        fs::write(&other, "").unwrap();
        assert_eq!(result().0, [""; 0]);

        let current = attempt("upgrade-shard-02-attempt-10");
        let (problems, rows) = result();
        let expected_problem = "shard 02 (upgrade-shard-02-attempt-10): failed comparison";
        assert_eq!(problems, [expected_problem]);
        assert_eq!(
            rows,
            ["| v9.14.1 | 01 | pass |", "| v9.14.2 | 02 | NOT PASSED |"]
        );
        fs::write(&current, "").unwrap();
        fs::remove_file(other).unwrap();
        assert_eq!(result().0, [""; 0]);

        let mut stale = expected.clone();
        stale["include"][1]["tags"] = "v9.14.1".into();
        let stale = aggregate(&stale.to_string(), &expected, root, check);
        refused(stale, "the shard plan differs from the matrix");
        refused(
            aggregate("{", &expected, root, check),
            "the shard plan is not JSON",
        );
    }

    #[test]
    fn broken_evidence_is_a_problem_of_its_shard() {
        let folder = tempfile::tempdir().unwrap();
        fs::create_dir(folder.path().join("upgrade-shard-01-attempt-1")).unwrap();
        // A file, and names of other artifacts, are no evidence.
        fs::write(folder.path().join("upgrade-shard-02-attempt-1"), "").unwrap();
        fs::create_dir(folder.path().join("upgrade-shard-2-attempt-1")).unwrap();
        let matrix = vec![("v9.0.0".into(), None), ("v9.0.1".into(), None)];
        let expected = plan(&matrix, 1, 2).unwrap();
        let check = |_: &Path, _: &[String]| bail!("cannot read summary.json");
        let planned = expected.to_string();
        let (problems, rows) = aggregate(&planned, &expected, folder.path(), check).unwrap();
        assert_eq!(
            problems,
            [
                "shard 01 (upgrade-shard-01-attempt-1): Refused: cannot read summary.json",
                "shard 02: no evidence artifact",
            ]
        );
        assert_eq!(
            rows,
            ["| v9.0.0 | 01 | NOT PASSED |", "| v9.0.1 | 02 | missing |"]
        );
    }
}
