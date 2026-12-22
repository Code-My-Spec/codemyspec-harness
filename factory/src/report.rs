//! What a run of the tests found, read from the reports its recipe left in the folder it was given: CTRF JSON
//! (`{"results": {"tests": [{"name", "status", "message"}]}}`), whatever tool ran them. A stage's test names it:
//! `<key>: stage 2`.

use serde_json::Value;
use std::path::Path;

pub struct Failure {
    /// The test's own name.
    pub name: String,
    /// The part of the work it names, if any.
    pub part: Option<usize>,
    /// The first lines of what it failed with, as one.
    pub line: String,
}

/// The failed tests in every CTRF report in `folder`.
pub fn failures(folder: &Path, key: &str, word: &str) -> Vec<Failure> {
    let reports = std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == "json" || e == "sarif"));
    let read = |f: std::fs::DirEntry| std::fs::read_to_string(f.path()).ok().and_then(|text| serde_json::from_str::<Value>(&text).ok());
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let by_number = format!("{key}: {word} ");
    reports
        .filter_map(read)
        .flat_map(|report| {
            // A SARIF report (ExUnit's, as an Elixir app's recipes leave it) says a failed test as an error whose
            // text is the test's name on a line, then what it failed with.
            let sarif = report["runs"].as_array().into_iter().flatten().flat_map(|run| run["results"].as_array().cloned().unwrap_or_default()).filter(|r| r["level"] == "error").map(|r| {
                let said = text(&r["message"]["text"]);
                let (name, rest) = said.split_once('\n').unwrap_or((&said, ""));
                serde_json::json!({ "name": name, "status": "failed", "message": rest })
            });
            report["results"]["tests"].as_array().cloned().unwrap_or_default().into_iter().chain(sarif).collect::<Vec<_>>()
        })
        .filter(|test| test["status"] == "failed")
        .map(|test| {
            let name = text(&test["name"]);
            let part = name.split_once(&by_number).and_then(|(_, rest)| rest.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok());
            let said = [text(&test["message"]), text(&test["trace"])].join("\n");
            Failure { name, part, line: first_lines(&said) }
        })
        .collect()
}

// The first three lines that say anything, without the colours a terminal would show, cut to a line's length.
fn first_lines(said: &str) -> String {
    let mut plain = String::new();
    let mut chars = said.chars();
    while let Some(c) = chars.next() {
        match c {
            // An escape runs to its closing letter.
            '\u{1b}' => drop(chars.by_ref().find(|c| c.is_ascii_alphabetic())),
            c => plain.push(c),
        }
    }
    let lines: Vec<&str> = plain.lines().map(str::trim).filter(|l| !l.is_empty()).take(3).collect();
    lines.join(" | ").chars().take(300).collect()
}

/// The work's own tests that are at fault themselves: one of its parts', whose lines hold any of `patterns`.
/// Seen live: another journey's test broke, and a work was sent back three times and held for it.
pub fn unsound<'a>(failures: &'a [Failure], patterns: &[&str]) -> Vec<&'a Failure> {
    failures.iter().filter(|f| f.part.is_some() && patterns.iter().any(|p| !p.is_empty() && f.line.contains(p))).collect()
}

/// One line a failure: the part it names, or else the test's name, and what it failed with.
pub fn compact<'a>(failures: impl IntoIterator<Item = &'a Failure>, word: &str) -> String {
    let mut lines: Vec<(usize, String)> = failures
        .into_iter()
        .map(|f| match f.part {
            Some(n) => (n, format!("- {word} {n}: {}", f.line)),
            None => (usize::MAX, format!("- {}: {}", f.name, f.line)),
        })
        .collect();
    lines.sort();
    lines.into_iter().map(|(_, line)| line).collect::<Vec<_>>().join("\n")
}

#[test]
fn a_report_gives_each_failed_test_its_stage_and_its_first_lines() {
    let dir = std::env::temp_dir().join(format!("cms-report-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let tests = serde_json::json!([
        {"name": "buy: stage 12 - pays", "status": "failed", "message": "\u{1b}[2mError:\u{1b}[22m expect(locator).toBeVisible() failed\n\nLocator: getByRole('heading', { name: 'Paid' })\nExpected: visible\nTimeout: 5000ms"},
        {"name": "buy: stage 2 - adds", "status": "failed", "message": "TypeError: page.clickOn is not a function"},
        {"name": "buy: stage 3 - looks", "status": "passed"},
        {"name": "the cart adds up", "status": "failed", "message": "", "trace": "expected 3, got 2"},
        {"name": "sell: stage 4 - ships", "status": "failed", "message": "TypeError: another journey's, and not this work's to put right"}
    ]);
    std::fs::write(dir.join("journeys.ctrf.json"), serde_json::json!({"results": {"tests": tests}}).to_string()).unwrap();
    // Any other JSON the recipe leaves there is no report.
    std::fs::write(dir.join("meta.json"), "{}").unwrap();
    let failed = failures(&dir, "buy", "stage");
    assert_eq!(
        compact(&failed, "stage"),
        "- stage 2: TypeError: page.clickOn is not a function\n- stage 12: Error: expect(locator).toBeVisible() failed | Locator: getByRole('heading', { name: 'Paid' }) | Expected: visible\n- sell: stage 4 - ships: TypeError: another journey's, and not this work's to put right\n- the cart adds up: expected 3, got 2"
    );
    assert_eq!(unsound(&failed, &["TypeError", ""]).iter().map(|f| f.part).collect::<Vec<_>>(), [Some(2)]);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_elixir_app_s_sarif_report_gives_each_failed_stage_too() {
    let dir = std::env::temp_dir().join(format!("cms-report-sarif-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let results = serde_json::json!([
        {"level": "error", "message": {"text": "test buy: stage 1 - pays (ShopWeb.BuyTest)\n** (ArgumentError) Could not find element with selector \"a\" and text \"Pay\"."}},
        {"level": "error", "message": {"text": "test buy: stage 2 - adds (ShopWeb.BuyTest)\n** (UndefinedFunctionError) function PhoenixTest.clickk/2 is undefined"}},
        {"level": "note", "message": {"text": "test buy: stage 3 - passed"}}
    ]);
    std::fs::write(dir.join("exunit.sarif"), serde_json::json!({"runs": [{"results": results}]}).to_string()).unwrap();
    let failed = failures(&dir, "buy", "stage");
    assert_eq!(failed.iter().map(|f| f.part).collect::<Vec<_>>(), [Some(1), Some(2)]);
    // Not there yet is the right way to fail; a call the library does not have is the test's own fault.
    let wrong = unsound(&failed, &["(UndefinedFunctionError)"]);
    assert_eq!(wrong.iter().map(|f| f.part).collect::<Vec<_>>(), [Some(2)]);
    let _ = std::fs::remove_dir_all(&dir);
}
