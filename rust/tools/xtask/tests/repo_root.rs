// SPDX-License-Identifier: GPL-3.0-or-later
use std::fs;
use std::path::Path;
use std::process::Command;

use ta_xtask::files::{read_toml, repo_root};

fn release_notes(tag: &str, out: &Path, manifest_dir: Option<&Path>) -> std::process::Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_ta-xtask"));
    command.args(["release-notes", tag]).arg(out);
    match manifest_dir {
        Some(path) => {
            command.env("CARGO_MANIFEST_DIR", path);
        }
        None => {
            command.env_remove("CARGO_MANIFEST_DIR");
        }
    }
    command.output().expect("ta-xtask runs")
}

#[test]
fn built_binary_uses_runtime_manifest_dir_and_falls_back_to_compile_time() {
    let current = read_toml(&repo_root().join("pyproject.toml")).unwrap();
    let tag = format!("v{}", current["project"]["version"].as_str().unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let out = tmp.path().join("notes.md");

    // 1. Without Cargo (CARGO_MANIFEST_DIR unset), falls back to the compiled checkout.
    let without_cargo = release_notes(&tag, &out, None);
    assert!(
        without_cargo.status.success(),
        "{}",
        String::from_utf8_lossy(&without_cargo.stderr)
    );

    // 2. Started by Cargo from another package inside this checkout.
    let other_inside = repo_root().join("rust/crates/ta-cli");
    assert!(other_inside.is_dir());
    let from_other_inside = release_notes(&tag, &out, Some(&other_inside));
    assert!(
        from_other_inside.status.success(),
        "{}",
        String::from_utf8_lossy(&from_other_inside.stderr)
    );

    // 3. Started by Cargo from a package outside this repository: falls back to compile-time root.
    let outside = tempfile::tempdir().unwrap();
    let from_outside = release_notes(&tag, &out, Some(outside.path()));
    assert!(
        from_outside.status.success(),
        "{}",
        String::from_utf8_lossy(&from_outside.stderr)
    );

    // 4. Started from a second checkout sharing the target directory: uses the runtime checkout.
    let checkout = tempfile::tempdir().unwrap();
    let root = checkout.path();
    fs::create_dir_all(root.join("rust/tools/repo-tests")).unwrap();
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(root.join("rust/Cargo.toml"), "[workspace]\n").unwrap();
    fs::write(root.join("rust/tools/Cargo.toml"), "[workspace]\n").unwrap();
    fs::copy(
        repo_root().join("zensical.toml"),
        root.join("zensical.toml"),
    )
    .unwrap();
    fs::write(
        root.join("pyproject.toml"),
        "[project]\nversion = \"99.0.0\"\n",
    )
    .unwrap();
    fs::write(
        root.join("docs/CHANGELOG.md"),
        "# Changelog\n\n## [99.0.0] - 2026-01-01\n\n- Second checkout entry\n",
    )
    .unwrap();
    let second_out = tmp.path().join("second.md");
    let from_second = release_notes(
        "v99.0.0",
        &second_out,
        Some(&root.join("rust/tools/repo-tests")),
    );
    assert!(
        from_second.status.success(),
        "expected second checkout to be used, got: {}",
        String::from_utf8_lossy(&from_second.stderr)
    );
    let text = fs::read_to_string(&second_out).unwrap();
    assert!(text.contains("Second checkout entry"), "{text}");
}
