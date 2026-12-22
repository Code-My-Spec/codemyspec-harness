//! A story and a journey are built from their parts: a story's enforced
//! scenarios ("criterion"), a journey's stages ("stage"). QA writes every part's test in one turn. A part is tested once
//! a test in the copy names it: `<key>: criterion 2`, or a scenario by its id,
//! `@tag criterion: "<scenario id>"`.

use serde_json::Value;
use std::path::Path;

pub struct Parts {
    /// "criterion" or "stage".
    pub word: &'static str,
    /// What each part asks, in the file's order.
    pub texts: Vec<String>,
    /// A story's scenario ids, in the same order; empty strings where a part has none.
    ids: Vec<String>,
    /// Stages the architect's plan defers: no test is asked for one.
    deferred: Vec<usize>,
}

fn yaml(path: &Path) -> Option<Value> {
    serde_yaml::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// The parts of the work `key`, read from its own file in the copy's project folder `here`; none where it has no file or no parts.
pub fn of(here: &Path, key: &str) -> Option<Parts> {
    if let Some(journey) = yaml(&here.join(format!(".code_my_spec/journeys/{key}.yml"))) {
        let stages = journey["stages"].as_array()?;
        let texts = stages.iter().map(|s| [text(&s["name"]), text(&s["done_when"])].join(": ")).collect();
        let ids: Vec<String> = stages.iter().map(|s| text(&s["id"])).collect();
        // Seen live: the plan said a stage waited on another story; QA was still asked for its test,
        // the reviewer failed the build for it, the coder took it out, QA put it back, and the work parked.
        let plan: Option<Value> = std::fs::read_to_string(here.join(format!(".code_my_spec/plans/{key}.json"))).ok().and_then(|p| serde_json::from_str(&p).ok());
        let waiting: Vec<String> = plan
            .iter()
            .flat_map(|p| p["per_criterion"].as_array().cloned().unwrap_or_default())
            .filter(|c| !text(&c["deferred"]).is_empty())
            .map(|c| text(&c["id"]))
            .collect();
        let deferred = ids.iter().enumerate().filter(|(_, id)| waiting.contains(id)).map(|(i, _)| i + 1).collect();
        return Some(Parts { word: "stage", texts, ids: vec![], deferred }).filter(|p| !p.texts.is_empty());
    }
    let story = [".code_my_spec/stories", "stories"].iter().find_map(|dir| yaml(&here.join(format!("{dir}/{key}.yml"))))?;
    let mut parts = Parts { word: "criterion", texts: vec![], ids: vec![], deferred: vec![] };
    if let Some(criteria) = story["criteria"].as_array() {
        parts.texts = criteria.iter().map(text).collect();
        parts.ids = vec![String::new(); parts.texts.len()];
    }
    for rule in story["rules"].as_array().into_iter().flatten() {
        // Only a scenario marked `enforce: true` is built.
        for scenario in rule["scenarios"].as_array().into_iter().flatten().filter(|s| s["enforce"] == true || s["enforce"] == "true") {
            let asks = ["happy_path", "failure_path", "scenario", "text"].iter().map(|k| text(&scenario[k])).find(|t| !t.is_empty()).unwrap_or_default();
            // A criterion names its rule's and scenario's ids, so a test can name them.
            parts.texts.push(format!("{} {asks} (rule {}, scenario {})", text(&rule["rule"]), text(&rule["id"]), text(&scenario["id"])));
            parts.ids.push(text(&scenario["id"]));
        }
    }
    Some(parts).filter(|p| !p.texts.is_empty())
}

impl Parts {
    /// The numbers of the parts a file under one of `dirs` names.
    pub fn named(&self, here: &Path, key: &str, dirs: &[&str]) -> Vec<usize> {
        let mut files = vec![];
        dirs.iter().for_each(|dir| walk(&here.join(dir), &mut files));
        let by_number = format!("{key}: {} ", self.word);
        (1..=self.texts.len())
            .filter(|n| {
                let id = self.ids.get(n - 1).filter(|id| !id.is_empty()).map(|id| format!("criterion: \"{id}\""));
                files.iter().any(|file| {
                    // The number is whole: "criterion 1" is not named by "criterion 12".
                    let numbered = file.match_indices(&by_number).any(|(i, m)| {
                        let rest = &file[i + m.len()..];
                        rest.strip_prefix(&n.to_string()).is_some_and(|after| !after.starts_with(|c: char| c.is_ascii_digit()))
                    });
                    numbered || id.as_ref().is_some_and(|id| file.contains(id))
                })
            })
            .collect()
    }

    /// The parts with no test that are not deferred, in order.
    pub fn missing(&self, here: &Path, key: &str, dirs: &[&str]) -> Vec<usize> {
        let named = self.named(here, key, dirs);
        (1..=self.texts.len()).filter(|n| !named.contains(n) && !self.deferred.contains(n)).collect()
    }

    /// The first part with no test that is not deferred.
    pub fn next(&self, here: &Path, key: &str, dirs: &[&str]) -> Option<usize> {
        self.missing(here, key, dirs).first().copied()
    }
}

fn walk(dir: &Path, files: &mut Vec<String>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        match path.is_dir() {
            true => walk(&path, files),
            false => files.extend(std::fs::read_to_string(&path).ok()),
        }
    }
}

/// Whether the work `key` is already specified in the checkout `here`: a journey whose every stage says what
/// makes it done, or a story with something to build.
pub fn specified(here: &Path, key: &str) -> bool {
    match yaml(&here.join(format!(".code_my_spec/journeys/{key}.yml"))) {
        Some(journey) => journey["stages"].as_array().is_some_and(|stages| !stages.is_empty() && stages.iter().all(|s| !text(&s["done_when"]).is_empty())),
        None => of(here, key).is_some(),
    }
}

/// A journey file's text as the product manager handed it in for the work `key`: the works it comes `after`, or what
/// is wrong with it.
pub fn journey(content: &str, key: &str) -> Result<Vec<String>, String> {
    let file = serde_yaml::from_str::<Value>(content).map_err(|e| format!("it is not YAML: {e}"))?;
    if text(&file["slug"]) != key {
        return Err(format!("its `slug` must be `{key}`"));
    }
    if text(&file["title"]).is_empty() {
        return Err("it has no `title`".into());
    }
    let stages = file["stages"].as_array().filter(|stages| !stages.is_empty()).ok_or("it has no `stages`")?;
    if let Some(n) = stages.iter().position(|s| ["id", "name", "done_when"].iter().any(|k| text(&s[k]).is_empty())) {
        return Err(format!("stage {} needs an `id`, a `name` and a `done_when`", n + 1));
    }
    let after: Vec<String> = file["after"].as_array().into_iter().flatten().map(text).filter(|a| !a.is_empty()).collect();
    match after.iter().any(|a| a == key) {
        true => Err("it cannot come `after` itself".into()),
        false => Ok(after),
    }
}

/// Whether the work `key` needs no plan in the checkout `here`: it has one, or the project keeps no structure
/// file, and so has no architect.
pub fn planned(here: &Path, key: &str) -> bool {
    !here.join(".code_my_spec/architecture/structure.json").exists() || here.join(format!(".code_my_spec/plans/{key}.json")).exists()
}

/// Why a story or journey file's text cannot land, or nothing. A story (`.code_my_spec/stories`) has a title, a
/// `story_id`, and rules or none yet; each rule and scenario its own id, unique in the file; each scenario says `enforce` and
/// puts its words under exactly one of `happy_path` or `failure_path`, the only keys the server reads. Seen live:
/// stories written with `happy:` and `fails:` read as having no criteria, and their builds stopped.
pub fn refused(path: &str, content: &str) -> Option<String> {
    let Ok(file) = serde_yaml::from_str::<Value>(content) else { return Some(format!("{path} is not YAML")) };
    if !file.is_object() {
        return Some(format!("{path} is not a mapping"));
    }
    if !path.contains(".code_my_spec/stories/") {
        return None;
    }
    // A story with no rules is a stub, however it says so: `rules: []`, `rules:` or no such key.
    let rules = match &file["rules"] {
        Value::Null => &vec![],
        Value::Array(rules) => rules,
        _ => return Some(format!("{path} needs its `rules:` to be a list, each rule with scenarios")),
    };
    if text(&file["title"]).is_empty() {
        return Some(format!("{path} needs a `title:`"));
    }
    let mut wrong = vec![];
    let mut ids = vec![text(&file["story_id"])];
    for (r, rule) in rules.iter().enumerate() {
        ids.push(text(&rule["id"]));
        for (s, scenario) in rule["scenarios"].as_array().into_iter().flatten().enumerate() {
            ids.push(text(&scenario["id"]));
            let words: Vec<&String> = scenario.as_object().into_iter().flat_map(|o| o.keys()).filter(|k| *k != "id" && *k != "enforce").collect();
            if !scenario["enforce"].is_boolean() {
                wrong.push(format!("scenario {} of rule {} does not say `enforce: true` or `enforce: false`", s + 1, r + 1));
            }
            if words.len() != 1 || !["happy_path", "failure_path"].contains(&words[0].as_str()) {
                wrong.push(format!("scenario {} of rule {} must put its words under exactly one of `happy_path` or `failure_path`", s + 1, r + 1));
            }
        }
    }
    // A story with rules is one to build: with nothing marked to be built it would land and build nothing.
    let enforced = rules.iter().flat_map(|r| r["scenarios"].as_array().cloned().unwrap_or_default()).filter(|s| s["enforce"] == true).count();
    if !rules.is_empty() && enforced == 0 {
        wrong.push("no scenario is marked `enforce: true`: mark the one or two the story is not worth having without".into());
    }
    if ids.iter().any(String::is_empty) {
        wrong.push("the story (`story_id`), every rule and every scenario needs an `id`".into());
    }
    let named: std::collections::BTreeSet<&String> = ids.iter().filter(|id| !id.is_empty()).collect();
    if named.len() != ids.iter().filter(|id| !id.is_empty()).count() {
        wrong.push("two of its ids are the same: each is its own".into());
    }
    (!wrong.is_empty()).then(|| format!("{path}: {}", wrong.join("; ")))
}

#[test]
fn a_story_file_lands_only_in_the_shape_the_server_reads() {
    let good = "title: pay\nstory_id: st1\nrules:\n  - id: r1\n    scenarios:\n      - id: s1\n        enforce: true\n        happy_path: a good card pays\n";
    let path = ".code_my_spec/stories/pay.yml";
    assert_eq!(refused(path, good), None);
    let bad = refused(path, &good.replace("happy_path", "happy").replace("        enforce: true\n", "").replace("id: s1", "id: r1")).unwrap();
    assert!(bad.contains("does not say `enforce") && bad.contains("exactly one of") && bad.contains("the same"), "{bad}");
    assert!(refused(path, "title: pay\nrules: []\n").unwrap().contains("needs an `id`"));
    assert!(refused(path, &good.replace("enforce: true", "enforce: false")).unwrap().contains("no scenario is marked `enforce: true`"));
    assert_eq!(refused(".code_my_spec/journeys/buy.yml", "name: buy\n"), None);
    assert!(refused(".code_my_spec/journeys/buy.yml", "- [").is_some());
}

#[test]
fn a_story_with_no_rules_is_a_stub_and_lands() {
    let path = ".code_my_spec/stories/pay.yml";
    for rules in ["rules: []\n", "rules:\n", ""] {
        assert_eq!(refused(path, &format!("title: pay\nstory_id: st1\n{rules}")), None, "{rules:?}");
    }
    assert!(refused(path, "story_id: st1\nrules: []\n").unwrap().contains("needs a `title:`"));
    assert!(refused(path, "title: pay\nstory_id: st1\nrules: cards only\n").unwrap().contains("`rules:`"));
    // Once it has rules it is one to build, so a rule with no scenarios is not a stub to land.
    assert!(refused(path, "title: pay\nstory_id: st1\nrules:\n  - id: r1\n").unwrap().contains("no scenario is marked `enforce: true`"));
}
