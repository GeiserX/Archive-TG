// SPDX-License-Identifier: GPL-3.0-or-later
//! The OpenAPI document of the viewer: what the last Python viewer described, and what v10
//! adds to it (`fixtures/openapi.json`).
//!
//! It needs a checkout of v9.16.2 with its locked packages. The title and the version of the
//! document that is already here stay.

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result, bail, ensure};
use clap::Args as Arguments;
use serde_json::{Value, json};
use ta_xtask::process::canonical;

use crate::json::first_diff;
use crate::oracle::Reference;
use crate::run::run;

const DOCUMENT: &str = "rust/crates/ta-viewer/api/openapi.json";
const VERSION: &str = "9.16.2";

#[derive(Arguments)]
pub struct Args {
    /// Checkout of this repository
    #[arg(long, default_value = ".")]
    repo: PathBuf,
    #[command(flatten)]
    reference: Reference,
    /// Only fail if the document is not up to date
    #[arg(long)]
    check: bool,
}

fn list<'a>(value: &'a Value, name: &str) -> Result<&'a Vec<Value>> {
    let items = value[name].as_array().filter(|items| !items.is_empty());
    items.with_context(|| format!("openapi.json has no {name}"))
}

/// Put everything that v10 adds into the document of 9.16.2. A place that is not there, or
/// that has the addition already, is an error: then the reference is not the one expected.
pub fn add_v10(document: &mut Value, additions: &Value) -> Result<()> {
    fn find<'a>(document: &'a mut Value, item: &Value) -> Result<&'a mut Value> {
        let (route, method) = (
            item["route"].as_str().unwrap_or_default(),
            item["method"].as_str().unwrap_or("get"),
        );
        let found = document["paths"]
            .get_mut(route)
            .and_then(|path| path.get_mut(method));
        found
            .filter(|found| found.is_object())
            .with_context(|| format!("no {method} {route} in the reference"))
    }
    for item in list(additions, "request_bodies")? {
        let operation = find(document, item)?;
        ensure!(
            operation.get("requestBody").is_none(),
            "{} has a body already",
            item["route"]
        );
        operation["requestBody"] = item["body"].clone();
    }
    for item in list(additions, "parameters")? {
        let (before, new) = (&item["before"], &item["parameter"]);
        let parameters = find(document, item)?["parameters"].as_array_mut();
        let parameters =
            parameters.with_context(|| format!("{} has no parameters", item["route"]))?;
        ensure!(
            !parameters.iter().any(|known| known["name"] == new["name"]),
            "{} is there already",
            new["name"]
        );
        let place = parameters.iter().position(|known| known["name"] == *before);
        parameters.insert(
            place.with_context(|| format!("no parameter {before}"))?,
            new.clone(),
        );
    }
    for item in list(additions, "descriptions")? {
        let operation = find(document, item)?;
        let text = operation["description"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        operation["description"] =
            (text + item["text"].as_str().context("a description is a text")?).into();
    }
    let folders = find(document, &json!({"route": "/api/folders"}))?;
    let schema = folders.pointer_mut("/responses/200/content/application~1json/schema");
    let schema = schema
        .filter(|schema| **schema == json!({}))
        .context("/api/folders has a schema already")?;
    *schema = additions["folders_schema"].clone();
    for (route, path) in additions["paths"]
        .as_object()
        .filter(|paths| !paths.is_empty())
        .context("no new routes")?
    {
        ensure!(
            document["paths"].get(route).is_none(),
            "{route} is there already"
        );
        document["paths"][route] = path.clone();
    }
    Ok(())
}

pub fn main(args: &Args) -> Result<()> {
    let (repo, reference) = (canonical(&args.repo)?, args.reference.checked()?);
    let folder = tempfile::tempdir()?;
    let file = |name: &str| folder.path().join(name).into_os_string();
    let env = [
        ("HOME".to_owned(), folder.path().into()),
        ("PATH".to_owned(), "/usr/bin:/bin".into()),
        ("PYTHON_DOTENV_DISABLED".to_owned(), "1".into()),
        ("PYTHONDONTWRITEBYTECODE".to_owned(), "1".into()),
        ("BACKUP_PATH".to_owned(), folder.path().into()),
        ("SESSION_DIR".to_owned(), folder.path().into()),
        ("DATABASE_PATH".to_owned(), file("telegram_backup.db")),
    ];
    let ask = |request: Value| -> Result<Value> {
        let mut command: Command = reference.ask(&request, &env).0;
        let ran = run(&mut command, Stdio::null(), Duration::from_secs(300))?;
        if ran.code != Some(0) {
            bail!("the reference failed: {}", ran.stderr);
        }
        Ok(serde_json::from_str(&ran.stdout)?)
    };
    let version = ask(json!(["version"]))?["telegram_archive"].clone();
    ensure!(
        version == VERSION,
        "the reference is {version}, expected {VERSION}"
    );
    let mut document = ask(json!(["openapi"]))?;
    add_v10(
        &mut document,
        &serde_json::from_str(include_str!("../fixtures/openapi.json"))?,
    )?;
    let path = repo.join(DOCUMENT);
    let known = fs::read_to_string(&path).with_context(|| format!("cannot read {DOCUMENT}"))?;
    let known_document: Value = serde_json::from_str(&known)?;
    document["info"] = known_document["info"].clone();
    let text = document.to_string();
    if args.check {
        let place =
            first_diff(&known_document, &document).unwrap_or("the order or the form".into());
        ensure!(text == known, "{DOCUMENT} is not up to date: {place}");
        println!("{DOCUMENT} is up to date");
    } else {
        fs::write(&path, text)?;
        println!("wrote {DOCUMENT}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn additions() -> Value {
        serde_json::from_str(include_str!("../fixtures/openapi.json")).unwrap()
    }

    /// A document with every place that v10 adds to.
    fn document() -> Value {
        let additions = additions();
        let mut paths = json!({});
        for item in list(&additions, "request_bodies").unwrap() {
            paths[item["route"].as_str().unwrap()][item["method"].as_str().unwrap()] = json!({});
        }
        let named = |name: &str| json!({"name": name});
        paths["/api/chats"]["get"] =
            json!({"description": "a", "parameters": [named("limit"), named("viewer_auth")]});
        paths["/api/chats/{chat_ref}/messages"]["get"] = json!({"parameters": [named("after_id")]});
        paths["/api/folders"]["get"] =
            json!({"responses": {"200": {"content": {"application/json": {"schema": {}}}}}});
        json!({"info": {"version": "1"}, "paths": paths})
    }

    #[test]
    fn the_additions_go_to_their_places() {
        let mut found = document();
        add_v10(&mut found, &additions()).unwrap();
        let names = |route: &str| -> Vec<_> {
            let parameters = found["paths"][route]["get"]["parameters"]
                .as_array()
                .unwrap();
            parameters
                .iter()
                .map(|parameter| parameter["name"].as_str().unwrap().to_owned())
                .collect()
        };
        assert_eq!(
            names("/api/chats"),
            ["limit", "folder_account_id", "folder", "viewer_auth"]
        );
        assert_eq!(
            names("/api/chats/{chat_ref}/messages"),
            ["after_date", "after_id"]
        );
        assert!(
            found["paths"]["/api/chats"]["get"]["description"]
                .as_str()
                .unwrap()
                .starts_with("a\n\nv10 also")
        );
        assert!(found["paths"]["/api/login"]["post"]["requestBody"]["required"] == true);
        assert!(found["paths"]["/api/drafts"]["delete"].is_object());
        // The same again means that the reference is not 9.16.2.
        assert!(add_v10(&mut found, &additions()).is_err());
    }

    #[test]
    fn a_missing_place_is_an_error() {
        for (place, value) in [
            ("/paths/~1api~1login/post", json!(null)),
            ("/paths/~1api~1chats/get/parameters", json!([])),
            ("/paths/~1api~1folders/get/responses/200", json!({})),
        ] {
            let mut bad = document();
            *bad.pointer_mut(place).expect(place) = value;
            assert!(add_v10(&mut bad, &additions()).is_err(), "{place}");
        }
    }
}
