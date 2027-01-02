// SPDX-License-Identifier: GPL-3.0-or-later
use ta_web_tests::*;

fn name(id: &str, label: &str, dark: bool) -> Value {
    let rows = after(&HTML, r#"<template v-for="row in themePickerRows""#);
    let button = after(
        rows,
        r#"<button v-else type="button" @click="setTheme(row.theme.id)""#,
    );
    let class = button.find(r#"class="sheet-row menu-row"#).unwrap();
    let tag = &button[..class + button[class..].find('>').unwrap()];
    let expression = one(r#"\s:aria-label="([^"]+)""#, tag).replace("&quot;", "\"");
    let script = format!(
        r"const t = (key, params = {{}}) => key.replace(/\{{(\w+)\}}/g, (_, name) => String(params[name]));
const row = {{ theme: {{ id: {}, label: {} }} }};
const systemIsDark = {dark};
process.stdout.write(JSON.stringify(({expression}) ?? null));
",
        json!(id),
        json!(label)
    );
    parse_json(&run_node_output(&script))
}

#[test]
fn match_system_names_label_and_current_theme() {
    assert_eq!(
        name("system", "Match system", false),
        "Match system, now Telegram Day"
    );
    assert_eq!(
        name("system", "Match system", true),
        "Match system, now Telegram Night"
    );
}

#[test]
fn other_theme_rows_keep_their_visible_label_as_name() {
    assert_eq!(name("night", "Telegram Night", true), Value::Null);
}

#[test]
fn name_strings_exist_in_every_dictionary() {
    let mut count = 0;
    for entry in std::fs::read_dir(repo_root().join(STATIC).join("i18n")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "json") && path.file_stem().unwrap() != "languages"
        {
            let dictionary = parse_json(&read(&path));
            assert!(
                dictionary.get("Match system, now {theme}").is_some(),
                "{}",
                path.display()
            );
            count += 1;
        }
    }
    assert!(count > 0);
}
