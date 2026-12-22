use cms_line::line;
use factory::*;
use std::collections::BTreeMap;

/// The world outside the factory, as these journeys need it.
#[derive(Default)]
struct World {
    /// Every step performed, as `key/step`.
    did: Vec<String>,
    /// Where `work` was told the checkout is, each time it ran.
    worked_in: Vec<String>,
    /// Verdicts to give instead of done, taken in order, by step name.
    say: BTreeMap<&'static str, Vec<&'static str>>,
    /// Whether the project has CI. With none, the ci step is done at once; with one, its verdict comes from outside.
    has_ci: bool,
    /// Whether the manager, at hold, messages support and leaves its step unfinished.
    taps_out: bool,
}

impl Hooks for World {
    fn perform(&mut self, step: &Step, t: &Traveler) -> Vec<Evidence> {
        self.did.push(format!("{}/{}", t.key, step.name));
        let verdict = self.say.get_mut(step.name.as_str()).filter(|v| !v.is_empty()).map(|v| v.remove(0)).unwrap_or(DONE);
        match step.name.as_str() {
            // The checkout's path is kept on the traveler, for every later step.
            "copy" => vec![Evidence::new("copy", DONE).pointer(&format!("/copies/{}", t.key))],
            "work" => {
                self.worked_in.push(t.evidence.iter().rev().find(|e| e.name == "copy" && !e.pointer.is_empty()).map(|e| e.pointer.clone()).unwrap_or_default());
                vec![Evidence::new("work", verdict)]
            }
            // CI and the owner are outside: nothing is said here, and their verdict is recorded when it comes.
            "ci" if self.has_ci => vec![],
            "approve" => vec![],
            // The manager taps out: it messages support and says nothing of its step.
            "resolve" if self.taps_out => vec![],
            // What landed is on the traveler, for an assembly that waits on its parts.
            "promote" if verdict == DONE => vec![Evidence::new("landed", DONE).pointer("abc123"), Evidence::new("promote", DONE)],
            name => vec![Evidence::new(name, verdict)],
        }
    }
}

fn at(f: &Factory, key: &str) -> (String, State) {
    let t = f.get(key).unwrap();
    (t.station.clone(), t.state)
}

fn count(world: &World, what: &str) -> usize {
    world.did.iter().filter(|d| *d == what).count()
}

const EVERYONE: &[(&str, usize)] = &[("product_manager", 1), ("architect", 1), ("coder", 1), ("manager", 1), ("seat", 1), ("ci", 1)];

#[test]
fn specs_and_bugs_wait_in_stock_while_their_lines_are_busy_and_are_taken_in_the_order_given() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World::default();
    for key in ["one", "two", "three"] {
        f.place("interview", key, "interviews").unwrap();
    }
    // No builder is free: every interview is still specified, one after another, and rests in stock.
    while !work(&mut f, "loop", &[("seat", 1), ("product_manager", 1)], &mut world).is_empty() {}
    f.pull("loop", &[]);
    for key in ["one", "two", "three"] {
        assert_eq!(at(&f, key), ("specs".into(), State::Finished));
    }
    // A bug has a line of its own, so it waits for no spec; the specs are taken in the order they were put in.
    f.place("issue", "flake", "incoming").unwrap();
    while !work(&mut f, "loop", &[("product_manager", 1)], &mut world).is_empty() {}
    f.reorder(&["three", "one", "two"]);
    f.pull("loop", &[]);
    assert_eq!(at(&f, "flake"), ("triaged".into(), State::Finished));
    let built: Vec<String> = f.pull("loop", &[("coder", 9)]).into_iter().map(|(key, _)| key).collect();
    assert_eq!(built, ["three", "one", "two", "flake"]);
}

#[test]
fn a_spec_stays_in_stock_until_its_kit_is_full() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World::default();
    for key in ["colonial", "feudal"] {
        f.place("interview", key, "agreed").unwrap();
    }
    while !work(&mut f, "loop", &[("product_manager", 1)], &mut world).is_empty() {}
    f.pull("loop", &[]);
    assert_eq!(at(&f, "colonial"), ("specs".into(), State::Finished));
    // First in stock, and the next one is taken instead, until what it needs has landed.
    f.record("colonial", None, vec![Evidence::new(NEEDS, DONE).pointer("feudal")]).unwrap();
    let built = |f: &mut Factory| f.pull("loop", &[("coder", 1)]).into_iter().map(|(key, _)| key).collect::<Vec<_>>();
    assert_eq!(built(&mut f), ["feudal"]);
    assert!(built(&mut f).is_empty());
    f.record("feudal", None, vec![Evidence::new("landed", DONE)]).unwrap();
    assert_eq!(built(&mut f), ["colonial"]);
}

#[test]
fn as_many_works_are_built_at_once_as_there_are_production_lines() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World { has_ci: true, ..World::default() };
    for key in ["a", "b", "c", "d", "e"] {
        f.place("task", key, "specs").unwrap();
    }
    // Four production lines, however many coders come: the fifth waits in stock.
    let many: &[(&str, usize)] = &[("coder", 9), ("ci", 9)];
    assert_eq!(f.pull("loop", many).len(), 4);
    assert_eq!(at(&f, "e"), ("specs".into(), State::Finished));

    // Merged, a work is off its line: what waits on CI holds up no build.
    let mut f = Factory::new(line()).unwrap();
    for key in ["a", "b", "c", "d", "e"] {
        f.place("task", key, "specs").unwrap();
    }
    for _ in 0..4 {
        work(&mut f, "loop", many, &mut world);
    }
    for key in ["a", "b", "c", "d", "e"] {
        assert_eq!(at(&f, key), ("ci".into(), State::Waiting));
    }
}

#[test]
fn the_line_is_a_valid_factory() {
    line().validate().unwrap();
}

#[test]
fn an_issue_is_triaged_into_stock_while_a_story_is_built() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World::default();
    f.place("story", "s", "build").unwrap();
    f.place("issue", "i", "triage").unwrap();

    // One turn: the product manager sorts the issue off the build line, and the coder builds the story.
    let worked = work(&mut f, "loop", EVERYONE, &mut world);
    assert!(worked.contains(&"i".to_string()) && worked.contains(&"s".to_string()), "{worked:?}");
    assert_eq!(count(&world, "i/triage"), 1);
    assert_eq!(at(&f, "s"), ("build".into(), State::Finished));

    // The triaged issue is built next, with no one asking for it.
    settle(&mut f, &mut world);
    assert_eq!(at(&f, "i").0, "landed");
    assert_eq!(at(&f, "s").0, "landed");
}

#[test]
fn a_checkout_is_made_once_and_every_later_step_is_told_where_it_is() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World { say: BTreeMap::from([("run", vec!["failed"]), ("review", vec!["failed"])]), ..World::default() };
    f.place("story", "s", "build").unwrap();

    work(&mut f, "loop", EVERYONE, &mut world);

    // Sent back to work twice, by a failed run and a rejected review: the checkout is not made again.
    assert_eq!(count(&world, "s/copy"), 1);
    assert_eq!(world.worked_in, ["/copies/s", "/copies/s", "/copies/s"]);
    assert_eq!(at(&f, "s"), ("build".into(), State::Finished));
}

#[test]
fn a_ci_that_has_not_reported_is_waited_for_and_a_red_one_sends_the_work_back() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World { has_ci: true, ..World::default() };
    f.place("task", "t", "build").unwrap();

    // Landed, and CI has not reported: the task waits, holds no coder, and no turn is spent asking about it.
    settle(&mut f, &mut world);
    assert_eq!(steps(&world, "t"), ["copy", "work", "certify", "review", "promote", "ci"]);
    assert_eq!(at(&f, "t"), ("ci".into(), State::Waiting));
    assert!(work(&mut f, "loop", EVERYONE, &mut world).is_empty());

    // CI reports red, from outside: it goes back to stock, and onto a build line in its old place. Its copy went when it landed, so it is made again, then to the coder
    // with what failed, and everything after is done again.
    f.record("t", None, vec![Evidence::new("ci", "red").note("PayTest: expected 200, got 500")]).unwrap();
    settle(&mut f, &mut world);
    assert_eq!(steps(&world, "t")[6..], ["copy", "work", "certify", "review", "promote", "ci"]);
    assert_eq!(at(&f, "t"), ("ci".into(), State::Waiting));

    // Green: done, and it moves on.
    f.record("t", None, vec![Evidence::new("ci", DONE)]).unwrap();
    settle(&mut f, &mut world);
    assert_eq!(at(&f, "t").0, "landed");
}

#[test]
fn a_manager_who_cannot_go_on_asks_support_and_the_work_goes_back_where_it_was() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World { say: BTreeMap::from([("work", vec!["stuck"])]), ..World::default() };
    f.place("story", "s", "build").unwrap();

    // Nothing routes `stuck`: an exception, so the story goes to hold.
    work(&mut f, "loop", EVERYONE, &mut world);
    assert_eq!(at(&f, "s").0, HOLD);

    // The manager taps out by message, which is no business of the line's: its step is not done, the story
    // waits, and the manager is not asked again.
    world.taps_out = true;
    work(&mut f, "loop", &[("manager", 1)], &mut world);
    assert_eq!(at(&f, "s"), (HOLD.into(), State::Waiting));
    assert!(work(&mut f, "loop", &[("manager", 1)], &mut world).is_empty());

    // Support's answer comes to the manager as a message. The manager says for itself that the work can go on:
    // the story is back at build, and is built.
    f.record("s", None, vec![Evidence::new("resolve", DONE).note("support said to restart the walk server; restarted")]).unwrap();
    settle(&mut f, &mut world);
    assert_eq!(at(&f, "s").0, "landed");
    // Coming back from hold is a new visit, so the checkout step is asked again: it must find the copy
    // it made, not make another.
    assert_eq!(count(&world, "s/copy"), 2);
    assert_eq!(world.worked_in, ["/copies/s", "/copies/s"]);
}

/// The steps done for `key`, in order.
fn steps(world: &World, key: &str) -> Vec<String> {
    world.did.iter().filter_map(|d| d.strip_prefix(&format!("{key}/")).map(str::to_string)).collect()
}

/// Turns until one changes nothing: what is left is waiting on someone outside.
fn settle(f: &mut Factory, world: &mut World) {
    let seen = |f: &Factory| f.travelers.iter().map(|t| (t.station.clone(), t.evidence.len())).collect::<Vec<_>>();
    for _ in 0..50 {
        let before = seen(f);
        work(f, "loop", EVERYONE, world);
        if seen(f) == before {
            return;
        }
    }
    panic!("the line never came to rest");
}

#[test]
fn a_work_waiting_on_ci_keeps_no_one_else_out_of_the_build() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World { has_ci: true, ..World::default() };
    f.place("task", "t", "build").unwrap();
    settle(&mut f, &mut world);
    assert_eq!(at(&f, "t"), ("ci".into(), State::Waiting));

    // CI has not reported on the task. A story ordered now is specified, planned and built with the one coder,
    // up to its own wait on CI, while the task still waits.
    f.place("story", "s", "specify").unwrap();
    settle(&mut f, &mut world);
    // Its plan landed and CI is green on that: nothing of its own holds it back from the build.
    f.record("s", None, vec![Evidence::new("ci", DONE)]).unwrap();
    settle(&mut f, &mut world);
    assert!(steps(&world, "s").contains(&"work".to_string()), "{:?}", steps(&world, "s"));
    assert_eq!(steps(&world, "s").last().map(String::as_str), Some("ci"));
    assert_eq!(at(&f, "t"), ("ci".into(), State::Waiting));

    // A red verdict still sends the task back to the coder.
    f.record("t", None, vec![Evidence::new("ci", "red")]).unwrap();
    settle(&mut f, &mut world);
    assert_eq!(steps(&world, "t")[6..], ["copy", "work", "certify", "review", "promote", "ci"]);
}

#[test]
fn an_issue_dismissed_at_triage_is_never_built() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World { say: BTreeMap::from([("triage", vec!["dismissed"])]), ..World::default() };
    f.place("issue", "i", "triage").unwrap();
    settle(&mut f, &mut world);

    // It never reaches the stock the builders take from.
    assert!(!f.get("i").unwrap().evidence.iter().any(|e| e.station == "triaged"));
    assert_eq!(steps(&world, "i"), ["triage"]);
    assert_eq!(at(&f, "i"), ("landed".into(), State::Finished));
}

#[test]
fn an_issue_is_triaged_fixed_certified_reviewed_landed_and_checked() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World { say: BTreeMap::from([("certify", vec!["failed"]), ("review", vec!["failed"])]), ..World::default() };
    f.place("issue", "i", "triage").unwrap();
    settle(&mut f, &mut world);

    // A failed certify and a failed review each go back to the coder's fix, and everything after is done again.
    assert_eq!(
        steps(&world, "i"),
        ["triage", "copy", "fix", "certify", "fix", "certify", "review", "fix", "certify", "review", "promote", "ci"]
    );
    assert_eq!(at(&f, "i").0, "landed");
}

#[test]
fn a_story_is_specified_planned_and_built_each_landing_on_its_own() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World::default();
    f.place("story", "s", "specify").unwrap();
    settle(&mut f, &mut world);

    // Three operations, three workers, three landings: the product manager's interview, the architect's plan, the build.
    assert_eq!(
        steps(&world, "s"),
        [
            "copy", "interview", "promote",
            "copy", "plan", "certify", "promote", "ci",
            "copy", "specify", "work", "run", "certify", "review", "promote", "ci"
        ]
    );
    assert_eq!(at(&f, "s").0, "landed");
}

#[test]
fn a_journey_waits_for_its_owner() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World::default();
    f.place("journey", "j", "build").unwrap();
    settle(&mut f, &mut world);

    // Built and demoed, it is left on its owner: no one holds it and no worker is spent waiting.
    assert_eq!(steps(&world, "j").last().map(String::as_str), Some("approve"));
    assert_eq!(at(&f, "j"), ("build".into(), State::Waiting));

    // The owner rejects the demo: back to the coder and demoed again. Approved, it lands.
    f.record("j", None, vec![Evidence::new("approve", "rejected").note("the photo is missing")]).unwrap();
    settle(&mut f, &mut world);
    assert_eq!(at(&f, "j"), ("build".into(), State::Waiting));
    f.record("j", None, vec![Evidence::new("approve", DONE)]).unwrap();
    settle(&mut f, &mut world);
    let did = steps(&world, "j");
    assert_eq!(did.iter().filter(|s| *s == "demo").count(), 2);
    assert_eq!(did[did.len() - 2..], ["promote", "ci"]);
    assert_eq!(at(&f, "j").0, "landed");
}

#[test]
fn a_journey_with_no_stories_is_built_as_it_is() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World::default();
    f.place("journey", "j", "build").unwrap();
    settle(&mut f, &mut world);
    // Nothing to wait for: built and demoed, and left on its owner.
    assert_eq!(steps(&world, "j"), ["copy", "specify", "work", "run", "certify", "review", "demo", "approve"]);
}

#[test]
fn a_story_is_built_one_criterion_at_a_time() {
    let mut f = Factory::new(line()).unwrap();
    let mut world = World::default();
    // QA's first test passes already, so it is sent back to it; and after the first criterion is built, another has no test.
    world.say.insert("specify", vec!["again"]);
    world.say.insert("run", vec!["more"]);
    f.place("story", "s", "build").unwrap();
    settle(&mut f, &mut world);
    assert_eq!(steps(&world, "s"), ["copy", "specify", "specify", "work", "run", "specify", "work", "run", "certify", "review", "promote", "ci"]);
}

/// The line with a file of workflows laid over it: workflows of the same name are replaced.
fn lean() -> Config {
    // The lean line is one piece from the interview to landed: it has no drafted and made halves.
    let mut line = laid(include_str!("../lean.json"));
    line.routings.retain(|r| !(r.kind == "interview" && r.version == 2));
    line
}

fn laid(over: &str) -> Config {
    let mut line = serde_json::to_value(line()).unwrap();
    let over: serde_json::Value = serde_json::from_str(over).unwrap();
    for workflow in over["workflows"].as_array().unwrap() {
        let all = line["workflows"].as_array_mut().unwrap();
        let at = all.iter().position(|w| w["name"] == workflow["name"]).expect("the file names a workflow the line has");
        all[at] = workflow.clone();
    }
    serde_json::from_value(line).unwrap()
}

#[test]
fn on_the_lean_line_one_order_is_specified_tested_built_certified_and_landed_in_one_place() {
    let mut f = Factory::new(lean()).unwrap();
    let mut world = World { has_ci: true, say: BTreeMap::from([("certify", vec!["failed"])]), ..World::default() };
    f.place("interview", "i", "specify").unwrap();
    settle(&mut f, &mut world);

    // One place, two agents: the builder specifies, the tester writes the tests, the builder builds. A failed
    // certify goes back to the builder. No review, no demo and no approval: what is left is the checks and CI.
    assert_eq!(steps(&world, "i"), ["copy", "interview", "specify", "work", "run", "certify", "work", "run", "certify", "promote", "ci"]);
    assert_eq!(at(&f, "i"), ("specify".into(), State::Waiting));
    f.record("i", None, vec![Evidence::new("ci", DONE)]).unwrap();
    settle(&mut f, &mut world);
    assert_eq!(at(&f, "i").0, "landed");
}

#[test]
fn on_the_flow_line_one_work_goes_through_spec_kit_s_steps_and_its_tests_are_run_at_the_end() {
    let mut f = Factory::new(laid(include_str!("../flow.json"))).unwrap();
    let mut world = World { has_ci: true, say: BTreeMap::from([("run", vec!["failed"])]), ..World::default() };
    f.place("interview", "i", "interviews").unwrap();
    settle(&mut f, &mut world);

    // The interview (held from outside, with the person), specify from what they agreed, plan, the tester's
    // tests, tasks, implement. Tests that fail when run send it back to implement, and nowhere earlier.
    assert_eq!(
        steps(&world, "i"),
        ["interview", "specify", "copy", "kit", "plan", "review", "tests", "check", "tasks", "dispute", "implement", "run", "implement", "run", "certify", "demo", "promote", "ci"]
    );
    f.record("i", None, vec![Evidence::new("ci", DONE)]).unwrap();
    settle(&mut f, &mut world);
    assert_eq!(at(&f, "i").0, "landed");
}

// The flow line's tester and builder, driven by the real step runner: every step is one `cms-step` process, as a plant runs
// it, with a stand-in for the agents and a stand-in suite that leaves the report a real one would.

/// A plant on the flow line: the app's main copy, and what each agent does on each of its turns.
struct Plant {
    tmp: std::path::PathBuf,
    did: Vec<String>,
}

/// Everyone but the manager: what goes to hold stays there to be looked at.
const MAKERS: &[(&str, usize)] = &[("seat", 1), ("product_manager", 1), ("coder", 1), ("ci", 1)];
const KEY: &str = "crm";

impl Plant {
    /// A project whose `run` recipe runs the stand-in tests under `test/journeys` and leaves a CTRF report.
    /// A test is a file: its name on the first line, and on the second `needs <file>` (it fails, as a sound test
    /// does, until the app has that file) or `breaks` (it fails of itself, whatever the app has).
    fn new(name: &str) -> Plant {
        let tmp = std::env::temp_dir().join(format!("cms-flow-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let app = tmp.join("app");
        std::fs::create_dir_all(tmp.join("turns")).unwrap();
        std::fs::create_dir_all(tmp.join("bin")).unwrap();
        std::fs::create_dir_all(&app).unwrap();
        let sh = |dir: &std::path::Path, script: &str| assert!(std::process::Command::new("sh").args(["-ec", script]).current_dir(dir).status().unwrap().success(), "{script}");
        std::fs::write(app.join("justfile"), "copy-setup:\n    true\nrun dir:\n    sh run.sh {{dir}}\ncertify dir:\n    true\ndemo dir:\n    touch {{dir}}/stage-1.png\n").unwrap();
        std::fs::write(
            app.join("run.sh"),
            r#"failed=""
for t in test/journeys/*.test; do
  [ -f "$t" ] || continue
  name=`sed -n 1p "$t"`; how=`sed -n 2p "$t"`
  case "$how" in
    breaks) said="TypeError: page.clickOn is not a function" ;;
    *) [ -f "${how#needs }" ] && continue; said="Error: expect(locator).toBeVisible() failed\\n\\nLocator: getByText('${how#needs }')" ;;
  esac
  failed="$failed{\"name\":\"$name\",\"status\":\"failed\",\"message\":\"$said\"},"
done
[ -f test/journeys/unloadable ] && { echo "SyntaxError: the file does not load"; exit 2; }
printf '{"results":{"tests":[%s]}}' "${failed%,}" > "$1/journeys.ctrf.json"
yes "a wall of output" | head -n 400
[ -z "$failed" ]
"#,
        )
        .unwrap();
        // The app has the line's kit already, as all but a new one do.
        std::fs::create_dir_all(app.join(".claude/skills/specify")).unwrap();
        std::fs::write(app.join(".claude/skills/specify/SKILL.md"), "").unwrap();
        sh(&app, "git init -q -b main && git config user.name t && git config user.email t@example.com && git add -A && git commit -q -m start");
        // The agents. Each turn's brief is kept as `turns/<step>.<n>.brief`; what it does is `turns/<step>.<n>`
        // where the journey gives one, or else the step's usual work. All commit, as their briefs ask.
        std::fs::write(
            tmp.join("alloy"),
            format!(
                r#"#!/bin/sh
turns={0}/turns
while [ "$1" != --prompts ]; do shift; done
step=`basename "$2"/*.md .md`; brief="$2/$step.md"
while [ "$1" != --cwd ]; do shift; done
cwd="$2"
while [ "$1" != --session ]; do shift; done
session="$2"; printf '{{"provider":{{"id":"%s"}}}}' "`basename "$session" .json`" > "$session"
n=$((`ls $turns | grep -c "^$step\.[0-9]*\.brief$"` + 1))
cp "$brief" "$turns/$step.$n.brief"; basename "$session" > "$turns/$step.$n.session"
cd "$cwd" && cat > /dev/null
verdict=done; note="$step $n"
stage() {{ mkdir -p test/journeys; printf '{1}: stage %s - it\n%s\n' "$1" "$2" > test/journeys/s$1.test; }}
if [ -f "$turns/$step.$n" ]; then . "$turns/$step.$n"; else case $step in
  plan) echo plan > .code_my_spec/plan.md ;;
  tasks) echo tasks > .code_my_spec/tasks.md ;;
  specify) note='slug: {1}\ntitle: A studio CRM\nafter: []\nstages:\n  - id: a\n    name: adds\n    done_when: the contact is listed\n  - id: b\n    name: finds\n    done_when: the contact is found' ;;
  tests) stage 1 "needs built/1"; stage 2 "needs built/2" ;;
  implement) mkdir -p built; touch built/1 built/2; echo built >> lib.txt ;;
esac; fi
if [ "$step" != specify ]; then git add -A && git commit -q -m "$step $n" --allow-empty; fi
printf '{{"verdict": "%s", "note": "%s"}}' "$verdict" "$note"
"#,
                tmp.display(),
                KEY
            ),
        )
        .unwrap();
        // A work that lands closes its browser: there is none here.
        std::fs::write(tmp.join("bin/agent-browser"), "#!/bin/sh\nexit 0\n").unwrap();
        sh(&tmp, "chmod +x alloy bin/agent-browser");
        Plant { tmp, did: vec![] }
    }

    /// What the agent does on its `n`th turn at `step`, as shell: it may set `verdict` and `note`.
    fn turn(&self, step: &str, n: usize, script: &str) {
        std::fs::write(self.tmp.join(format!("turns/{step}.{n}")), script).unwrap();
    }

    /// What the agent was told on its `n`th turn at `step`, and the conversation it was told it in.
    fn told(&self, step: &str, n: usize) -> (String, String) {
        let read = |kind: &str| std::fs::read_to_string(self.tmp.join(format!("turns/{step}.{n}.{kind}"))).unwrap_or_default();
        (read("brief"), read("session").trim().to_string())
    }

    /// The work is ordered and worked until it rests: landed, or at hold.
    fn build(&mut self) -> Factory {
        let mut f = Factory::new(laid(include_str!("../flow.json"))).unwrap();
        f.place("interview", KEY, "interviews").unwrap().note = Some("Keep track of who we talk to".into());
        for _ in 0..16 {
            work(&mut f, "loop", MAKERS, self);
            // The interview is a seat, held from outside before the work has a copy: whoever sits in it hands in what
            // was agreed.
            if let Some(seat) = f.get(KEY).and_then(|t| t.evidence.last()).filter(|e| e.name == "seat").cloned() {
                self.did.pop();
                assert!(seat.note.contains("Keep track of who we talk to"), "{}", seat.note);
                // Sent back by the product manager, the seat is told what to ask the person. The work has no copy yet, whoever holds it.
                match self.did.iter().any(|step| step == "specify") {
                    true => assert!(seat.note.contains("The specify step ended `unclear`:\n\nask who may see a contact"), "{}", seat.note),
                    false => assert!(!seat.note.contains("The specify step ended"), "{}", seat.note),
                }
                assert!(seat.note.contains("change nothing in it") && !f.get(KEY).unwrap().evidence.iter().any(|e| e.name == "copy"), "{}", seat.note);
                f.record(KEY, None, vec![Evidence::new("handed", DONE).note("agreed")]).unwrap();
                continue;
            }
        }
        f
    }

    fn steps(&self) -> Vec<&str> {
        self.did.iter().map(String::as_str).collect()
    }
}

impl Hooks for Plant {
    // As the harness does it: the step and the traveler in, what the step left and its own verdict out.
    fn perform(&mut self, step: &Step, t: &Traveler) -> Vec<Evidence> {
        use std::io::Write;
        self.did.push(step.name.clone());
        let path = format!("{}:{}", self.tmp.join("bin").display(), std::env::var("PATH").unwrap());
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_cms-step"))
            .args(["--repo", self.tmp.join("app").to_str().unwrap(), "--prompts", concat!(env!("CARGO_MANIFEST_DIR"), "/prompts-flow"), "--kit", concat!(env!("CARGO_MANIFEST_DIR"), "/scaffold-kit/codemyspec,", env!("CARGO_MANIFEST_DIR"), "/scaffold-kit/ash"), "--ci", "none"])
            .env("ALLOY_BIN", self.tmp.join("alloy"))
            // The machine's places for heavy steps are the machine's: a test waits on none of them.
            .env("TMPDIR", &self.tmp)
            .env("PATH", path)
            .env("CLAUDE_CONFIG_DIR", self.tmp.join("claude"))
            .env_remove("FACTORY_SERVER")
            .env_remove("FACTORY_TOKEN")
            .env_remove("CMS_STEP_LOGS")
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(serde_json::json!({ "step": step, "traveler": t }).to_string().as_bytes()).unwrap();
        let said: serde_json::Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
        let mut left: Vec<Evidence> = said["evidence"].as_array().into_iter().flatten().map(|e| serde_json::from_value(e.clone()).unwrap()).collect();
        if let Some(verdict) = said["verdict"].as_str() {
            left.push(Evidence::new(&step.name, verdict).note(said["note"].as_str().unwrap_or_default()).pointer(said["pointer"].as_str().unwrap_or_default()));
        }
        left
    }
}

/// The verdicts recorded on `t` under `name`, in order.
fn verdicts(t: &Traveler, name: &str) -> Vec<String> {
    t.evidence.iter().filter(|e| e.name == name).map(|e| e.verdict.clone()).collect()
}

/// The note of the last record on `t` named `name`.
fn noted(t: &Traveler, name: &str) -> String {
    t.evidence.iter().rev().find(|e| e.name == name).map(|e| e.note.clone()).unwrap_or_default()
}

const SOUND: [&str; 16] = ["interview", "specify", "copy", "kit", "plan", "review", "tests", "check", "tasks", "dispute", "implement", "run", "certify", "demo", "promote", "ci"];

#[test]
fn every_agent_step_of_the_flow_line_has_its_brief() {
    let line = laid(include_str!("../flow.json"));
    line.validate().unwrap();
    let prompts = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/prompts-flow"));
    for workflow in &line.workflows {
        for step in workflow.steps.iter().filter(|s| !["copy", "kit", "recipe", "merge", "wait", "owner"].contains(&s.actor.as_str())) {
            assert!(prompts.join(&workflow.name).join(format!("{}.md", step.name)).is_file(), "{}/{} has no brief", workflow.name, step.name);
        }
    }
}

#[test]
fn on_the_flow_line_tests_proven_to_fail_are_built_to_and_landed() {
    let mut plant = Plant::new("sound");
    let f = plant.build();
    let t = f.get(KEY).unwrap();

    // One pass: the tester's tests fail the right way, the builder builds, the tests pass, then the whole check,
    // the merge and CI.
    assert_eq!(plant.steps(), SOUND);
    assert_eq!(t.station, "landed");
    assert_eq!(verdicts(t, "part"), ["red"]);
    assert_eq!(noted(t, "part"), "2 of 2 stages have a test that fails because what it looks for is not built yet.");
    assert!(plant.tmp.join("app/built/2").exists() && plant.tmp.join("app/test/journeys/s2.test").exists());
    // The tester is its own conversation for the work; the builder carries on the one that planned it.
    assert_eq!(plant.told("tests", 1).1, "interview-crm-tester.json");
    assert_eq!(plant.told("implement", 1).1, plant.told("plan", 1).1);
}

// Seen live: new interviews waited hours for the product manager's one place, held by another work's build.
#[test]
fn an_interview_is_drafted_in_the_product_managers_place_and_made_in_a_coders() {
    let mut plant = Plant::new("seated");
    let mut f = Factory::new(laid(include_str!("../flow.json"))).unwrap();
    f.place("interview", KEY, "interview").unwrap().note = Some("Keep track of who we talk to".into());
    // It reaches its seat with no product manager free.
    work(&mut f, "loop", &[("seat", 1)], &mut plant);
    let t = f.get(KEY).unwrap();
    assert_eq!((t.station.as_str(), t.evidence.last().unwrap().name.as_str()), ("interview", "seat"));
    f.record(KEY, None, vec![Evidence::new("handed", DONE).note("agreed")]).unwrap();
    for _ in 0..8 {
        work(&mut f, "loop", &[("seat", 1), ("product_manager", 1)], &mut plant);
    }
    // Drafted, it rests in stock with its journey on the traveler until a coder is free: nothing of it is in git, and
    // the product manager is done with it.
    assert_eq!(plant.steps(), ["interview", "interview", "specify"]);
    assert_eq!(at(&f, KEY), ("specs".into(), State::Finished));
    assert_eq!(verdicts(f.get(KEY).unwrap(), "seat").len(), 1);
    assert!(plant.told("specify", 1).0.contains("What was agreed with the person:\n\nagreed"), "{}", plant.told("specify", 1).0);
    let git = |args: &[&str]| String::from_utf8(std::process::Command::new("git").args(args).current_dir(plant.tmp.join("app")).output().unwrap().stdout).unwrap();
    assert_eq!((git(&["branch", "--list"]).lines().count(), git(&["status", "--porcelain"])), (1, String::new()));
    assert!(noted(f.get(KEY).unwrap(), "journey").starts_with("slug: crm\ntitle: A studio CRM\n"));
    for _ in 0..8 {
        work(&mut f, "loop", &[("coder", 1), ("ci", 1)], &mut plant);
    }
    // The build brings it into git.
    assert_eq!(f.get(KEY).unwrap().station, "landed");
    assert!(plant.tmp.join("app/.code_my_spec/journeys/crm.yml").exists());
}

#[test]
fn a_work_held_from_its_build_is_sent_back_to_its_interview_by_the_manager() {
    let mut plant = Plant::new("back");
    plant.turn("implement", 1, "verdict=blocked; note='the journey is wrong'");
    let mut f = Factory::new(laid(include_str!("../flow.json"))).unwrap();
    f.place("interview", KEY, "interview").unwrap();
    work(&mut f, "loop", &[("seat", 1)], &mut plant);
    f.record(KEY, None, vec![Evidence::new("handed", DONE).note("agreed")]).unwrap();
    for _ in 0..8 {
        work(&mut f, "loop", MAKERS, &mut plant);
    }
    assert_eq!(f.get(KEY).unwrap().station, "hold");
    // What the manager's `back` records: the hold is over, and the build ends for the interview.
    f.record(KEY, None, vec![Evidence::new("resolve", DONE).note("cities are not traded")]).unwrap();
    f.record(KEY, None, vec![Evidence::new("copy", "back").note("cities are not traded")]).unwrap();
    assert_eq!(f.get(KEY).unwrap().station, "interviews");
    // The seat is opened again, not passed over as already held.
    work(&mut f, "loop", &[("seat", 1)], &mut plant);
    let t = f.get(KEY).unwrap();
    assert_eq!((t.station.as_str(), verdicts(t, "seat").len()), ("interview", 2));
    f.record(KEY, None, vec![Evidence::new("handed", DONE).note("agreed again")]).unwrap();
    for _ in 0..8 {
        work(&mut f, "loop", MAKERS, &mut plant);
    }
    assert_eq!(f.get(KEY).unwrap().station, "landed");
}

#[test]
fn a_test_that_breaks_of_itself_goes_back_to_the_tester_before_the_builder_sees_it() {
    let mut plant = Plant::new("unsound");
    // First the test file does not load at all; then one test breaks of itself and the tester has also changed the app.
    plant.turn("tests", 1, "stage 1 'needs built/1'; stage 2 'needs built/2'; touch test/journeys/unloadable");
    plant.turn("tests", 2, "rm test/journeys/unloadable; stage 2 breaks; echo 'made to pass' > lib.txt");
    plant.turn("tests", 3, "stage 2 'needs built/2'");
    let f = plant.build();
    let t = f.get(KEY).unwrap();

    assert_eq!(plant.steps()[..12], ["interview", "specify", "copy", "kit", "plan", "review", "tests", "tests", "tests", "check", "tasks", "dispute"]);
    assert_eq!(verdicts(t, "tests"), ["again", "again", "done"]);
    assert_eq!(t.station, "landed");
    // A run that left no stage's failure in its report did not run the tests: the tester is told, with its end.
    let (second, _) = plant.told("tests", 2);
    assert!(second.contains("the tests did not run as tests") && second.contains("SyntaxError: the file does not load"), "{second}");
    // A test that breaks of itself is named with its first line, and only that stage is asked for again.
    let (third, _) = plant.told("tests", 3);
    assert!(third.contains("These tests fail the wrong way") && third.contains("- stage 2: TypeError: page.clickOn is not a function"), "{third}");
    assert!(third.contains("stage 2: finds") && !third.contains("stage 1: adds"), "{third}");
    // The tester writes only its tests: what it changed of the app was put back, and its note says so.
    assert!(third.contains("Refused: the tester changes only its tests, so these were put back as they were: lib.txt."), "{third}");
    // The builder was asked once, after the tests were sound.
    assert_eq!(plant.steps().iter().filter(|s| **s == "implement").count(), 1);
    assert!(plant.steps().iter().position(|s| *s == "implement") > plant.steps().iter().rposition(|s| *s == "tests"));
}

#[test]
fn tests_that_prove_less_than_their_stage_says_go_back_to_the_tester_by_number() {
    let mut plant = Plant::new("shallow");
    plant.turn("check", 1, "verdict=failed; note='Stage 2: the contact is found. The test only finds the search box; it must search and see the contact.'");
    plant.turn("tests", 2, "stage 2 'needs built/2'");
    let f = plant.build();
    let t = f.get(KEY).unwrap();
    assert_eq!(plant.steps()[6..11], ["tests", "check", "tests", "check", "tasks"]);
    assert_eq!((verdicts(t, "check"), t.station.as_str()), (vec!["failed".to_string(), "done".to_string()], "landed"));
    // Only the stage named is asked for again, with the reviewer's words; the reviewer is the one who read the plan.
    let (again, _) = plant.told("tests", 2);
    assert!(again.contains("it must search and see the contact") && again.contains("stage 2: finds") && !again.contains("stage 1: adds"), "{again}");
    assert_eq!(plant.told("check", 1).1, plant.told("review", 1).1);

    // Failed a third time, it is the manager's, and nobody has built to them.
    let mut plant = Plant::new("always-shallow");
    for n in 1..=3 {
        plant.turn("check", n, &format!("verdict=failed; note='nothing is proved, {n}'"));
        plant.turn("tests", n + 1, &format!("stage 1 'needs built/1'; stage 2 'needs built/2'; echo {n} > test/journeys/helper"));
    }
    let f = plant.build();
    let t = f.get(KEY).unwrap();
    assert_eq!((verdicts(t, "check"), t.station.as_str()), (vec!["failed".to_string(), "failed".into(), "unanswered".into()], HOLD));
    // No stage named: all of them are asked for again.
    let (again, _) = plant.told("tests", 2);
    assert!(again.contains("stage 1: adds") && again.contains("stage 2: finds"), "{again}");
    assert!(!plant.steps().contains(&"implement"));
}

#[test]
fn tests_that_never_come_sound_are_held_and_no_one_builds_to_them() {
    let mut plant = Plant::new("never-sound");
    for n in 1..=4 {
        plant.turn("tests", n, "stage 1 'needs built/1'; stage 2 breaks");
    }
    let f = plant.build();
    let t = f.get(KEY).unwrap();
    // The same failure three times running: the engine asks no fourth time, and it is the manager's, with the reason.
    assert_eq!(verdicts(t, "tests"), ["again", "again", "again"]);
    assert_eq!(t.station, HOLD);
    assert_eq!(t.evidence.iter().rev().find(|e| e.name == ARRIVED).unwrap().verdict, STUCK);
    assert!(noted(t, "tests").contains("- stage 2: TypeError"), "{}", noted(t, "tests"));
    assert!(!plant.steps().contains(&"implement"));

    // The manager puts it right and the work starts over: the seat is not asked again, its hand-in stands.
    let mut f = f;
    let seats = verdicts(f.get(KEY).unwrap(), "seat").len();
    f.record(KEY, None, vec![Evidence::new("resolve", DONE).note("fixed the justfile")]).unwrap();
    work(&mut f, "loop", &[("coder", 1)], &mut plant);
    let t = f.get(KEY).unwrap();
    assert_eq!((verdicts(t, "seat").len(), verdicts(t, "interview")), (seats, vec!["done".to_string()]));
}

#[test]
fn what_the_builder_changes_of_the_tests_is_put_back_and_recorded() {
    let mut plant = Plant::new("tampered");
    plant.turn("implement", 1, "mkdir -p built; touch built/1 built/2; echo weakened > test/journeys/s2.test");
    let f = plant.build();
    let t = f.get(KEY).unwrap();
    assert_eq!(t.station, "landed");
    assert_eq!(verdicts(t, "tampered"), ["put_back"]);
    assert_eq!(noted(t, "tampered"), "test/journeys/s2.test");
    assert!(t.evidence.iter().any(|e| e.name == "implement" && e.note.contains("Refused: the tester's tests are never the builder's to change, so these were put back as they were: test/journeys/s2.test.")));
    assert_eq!(std::fs::read_to_string(plant.tmp.join("app/test/journeys/s2.test")).unwrap(), "crm: stage 2 - it\nneeds built/2\n");
}

#[test]
fn a_dispute_the_tester_upholds_changes_the_test_and_the_builder_goes_on() {
    let mut plant = Plant::new("upheld");
    // Stage 2's test asks for what the plan does not. The builder builds to the plan, says so, and tries the test's file too.
    plant.turn("tests", 1, "stage 1 'needs built/1'; stage 2 'needs built/9'");
    plant.turn("implement", 1, "mkdir -p built; touch built/1 built/2; echo weakened > test/journeys/s2.test; verdict=disputed; note='stage 2: the plan says built/2, the test looks for built/9'");
    plant.turn("dispute", 1, "stage 2 'needs built/2'; verdict=upheld; note='stage 2 now looks for built/2'");
    let f = plant.build();
    let t = f.get(KEY).unwrap();

    assert_eq!(plant.steps()[9..], ["dispute", "implement", "dispute", "implement", "run", "certify", "demo", "promote", "ci"]);
    assert_eq!(verdicts(t, "implement"), ["disputed", "done"]);
    assert_eq!(verdicts(t, "ruling"), ["upheld"]);
    assert_eq!(t.station, "landed");
    // The tester is told the dispute in the builder's words, in the conversation it wrote the tests in.
    let (dispute, session) = plant.told("dispute", 1);
    assert!(dispute.contains("The builder disputes these tests, and says why:\n\nstage 2: the plan says built/2, the test looks for built/9"), "{dispute}");
    assert_eq!(session, plant.told("tests", 1).1);
    // The builder is told the ruling and what changed.
    let (again, _) = plant.told("implement", 2);
    assert!(again.contains("The tester upheld the dispute and changed test/journeys/s2.test. Its answer:\n\nstage 2 now looks for built/2"), "{again}");
    // What the builder did to the test was put back before the tester ever saw it, and is on the record.
    assert_eq!(verdicts(t, "tampered"), ["put_back"]);
    assert_eq!(noted(t, "tampered"), "test/journeys/s2.test");
    assert!(t.evidence.iter().any(|e| e.name == "implement" && e.note.contains("Refused: the tester's tests are never the builder's to change, so these were put back as they were: test/journeys/s2.test.")));
}

#[test]
fn a_correction_that_breaks_of_itself_goes_back_to_the_tester_not_to_the_builder() {
    let mut plant = Plant::new("correction");
    plant.turn("tests", 1, "stage 1 'needs built/1'; stage 2 'needs built/9'");
    plant.turn("implement", 1, "mkdir -p built; touch built/1 built/2; verdict=disputed; note='stage 2: the plan says built/2'");
    plant.turn("dispute", 1, "stage 2 breaks; verdict=upheld; note='rewritten'");
    plant.turn("dispute", 2, "stage 2 'needs built/2'; verdict=upheld; note='rewritten again'");
    let f = plant.build();
    let t = f.get(KEY).unwrap();
    assert_eq!(verdicts(t, "dispute"), ["done", "again", "done"]);
    assert_eq!(verdicts(t, "ruling"), ["upheld"]);
    assert_eq!(plant.steps().iter().filter(|s| **s == "implement").count(), 2);
    let (second, _) = plant.told("dispute", 2);
    assert!(second.contains("These tests fail the wrong way") && second.contains("- stage 2: TypeError: page.clickOn is not a function"), "{second}");
    assert_eq!(t.station, "landed");
}

#[test]
fn what_the_product_manager_cannot_settle_goes_back_to_the_seat() {
    let mut plant = Plant::new("unclear");
    plant.turn("specify", 1, "verdict=unclear; note='ask who may see a contact'");
    let f = plant.build();
    let t = f.get(KEY).unwrap();
    assert_eq!(verdicts(t, "specify"), ["unclear", "done"]);
    assert_eq!(verdicts(t, "handed"), ["done", "done"]);
    // What the seat handed in is all the product manager has of the talk.
    let (told, _) = plant.told("specify", 1);
    assert!(told.contains("What was agreed with the person:\n\nagreed"), "{told}");
    assert_eq!(t.station, "landed");
}

#[test]
fn a_dispute_the_tester_refuses_leaves_the_test_standing_and_disputes_run_out() {
    let mut plant = Plant::new("refused");
    plant.turn("implement", 1, "mkdir -p built; touch built/1; verdict=disputed; note='stage 2: too hard'");
    plant.turn("dispute", 1, "verdict=refused; note='stage 2 asserts the words of the plan'");
    plant.turn("implement", 2, "verdict=disputed; note='stage 2: still too hard'");
    plant.turn("dispute", 2, "verdict=refused; note='it still does'");
    plant.turn("implement", 3, "verdict=disputed; note='stage 2: I will not'");
    let f = plant.build();
    let t = f.get(KEY).unwrap();

    // Refused, the test is as it was and the builder is told why.
    assert_eq!(verdicts(t, "ruling"), ["refused", "refused"]);
    let (again, _) = plant.told("implement", 2);
    assert!(again.contains("The tester refused the dispute, and its tests stand. Its reason:\n\nstage 2 asserts the words of the plan"), "{again}");
    assert_eq!(std::fs::read_to_string(plant.tmp.join("app-crm/test/journeys/s2.test")).unwrap(), "crm: stage 2 - it\nneeds built/2\n");
    // Two disputes are answered (the step is passed once before the build, with nothing disputed). A third is not sent to the tester: the two cannot settle it, so it is held.
    assert_eq!(verdicts(t, "implement"), ["disputed", "disputed", "deadlocked"]);
    assert_eq!(plant.steps().iter().filter(|s| **s == "dispute").count(), 3);
    assert_eq!(t.station, HOLD);
    assert!(noted(t, "implement").contains("after 2 disputes already answered:\n\nstage 2: I will not"), "{}", noted(t, "implement"));
}

#[test]
fn a_dispute_the_tester_will_not_rule_on_is_closed_by_the_managers_release() {
    let mut plant = Plant::new("misrouted");
    plant.turn("implement", 1, "verdict=disputed; note='stage 2: too hard'");
    plant.turn("dispute", 1, "verdict=misrouted; note='this is another work'");
    let mut f = plant.build();
    assert_eq!(f.get(KEY).unwrap().station, HOLD);

    f.record(KEY, None, vec![Evidence::new("resolve", DONE).note("released")]).unwrap();
    work(&mut f, "loop", &[("product_manager", 1), ("coder", 1)], &mut plant);
    assert_eq!(verdicts(f.get(KEY).unwrap(), "dispute"), ["done", "misrouted", "done"]);
    // The tester is not asked again.
    assert!(verdicts(f.get(KEY).unwrap(), "ruling").is_empty());
    assert_ne!(f.get(KEY).unwrap().station, HOLD);
}

#[test]
fn a_build_that_still_fails_after_three_fix_rounds_is_held_with_what_was_tried() {
    let mut plant = Plant::new("spent");
    for n in 1..=4 {
        plant.turn("implement", n, &format!("mkdir -p built; touch built/1; echo try{n} >> lib.txt; note='tried the form a way, {n}'"));
    }
    let f = plant.build();
    let t = f.get(KEY).unwrap();

    // The build, three fix rounds, and then no fifth turn: the work is held.
    assert_eq!(plant.steps()[10..], ["implement", "run", "implement", "run", "implement", "run", "implement", "run", "implement"]);
    assert_eq!(verdicts(t, "implement"), ["done", "done", "done", "done", "spent"]);
    assert_eq!(t.station, HOLD);
    // Each fix round is told which stages fail and the first lines of each, not the run's output.
    let (first, session) = plant.told("implement", 2);
    assert!(first.contains("The run step ended `failed`:\n\n1 of 2 stages fail:\n- stage 2: Error: expect(locator).toBeVisible() failed | Locator: getByText('built/2')\n\nThis is fix round 1 of 3."), "{first}");
    assert!(!first.contains("a wall of output"), "{first}");
    assert_eq!(session, plant.told("plan", 1).1);
    assert!(session.contains(&t.key), "works built side by side must not share a conversation: {session}");
    // What the manager is given at hold: what still fails, and what each turn said it did.
    let held = noted(t, "implement");
    assert!(held.starts_with("The tests still fail after 3 fix rounds.\n\n1 of 2 stages fail:\n- stage 2:"), "{held}");
    assert!(held.contains("4. (done) tried the form a way, 4"), "{held}");
}

#[test]
fn a_plan_that_leaves_out_what_was_asked_goes_back_to_the_planner_and_is_held_if_it_is_not_put_right() {
    let mut plant = Plant::new("review");
    plant.turn("review", 1, "verdict=failed; note='They said the first person gives their name; no form in the plan asks for it'");
    let f = plant.build();
    let t = f.get(KEY).unwrap();
    assert_eq!(plant.steps()[4..8], ["plan", "review", "plan", "review"]);
    assert_eq!(verdicts(t, "review"), ["failed", "done"]);
    assert_eq!(t.station, "landed");
    // The planner is told what the check found, and the check is its own conversation.
    let (again, session) = plant.told("plan", 2);
    assert!(again.contains("The review step ended `failed`:\n\nThey said the first person gives their name"), "{again}");
    assert_eq!(session, plant.told("plan", 1).1);
    assert_eq!(plant.told("review", 1).1, "interview-crm-reviewer.json");

    let mut plant = Plant::new("review-held");
    for n in 1..=3 {
        plant.turn("review", n, "verdict=failed; note='still no name'");
    }
    let f = plant.build();
    let t = f.get(KEY).unwrap();
    assert_eq!(verdicts(t, "review"), ["failed", "failed", "unanswered"]);
    assert_eq!(t.station, HOLD);
    assert!(!plant.steps().contains(&"tests"));
}

#[test]
fn a_work_red_in_ci_is_repaired_by_the_builder_who_made_it() {
    let mut plant = Plant::new("red");
    // The builder's transcript is where Claude keeps it; the tester's is gone, and its session's id still says which.
    let transcript = plant.tmp.join("claude/projects/app/interview-crm-product_manager.jsonl");
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    std::fs::write(&transcript, "").unwrap();
    let mut f = plant.build();
    let pointer = |f: &Factory, name: &str| f.get(KEY).unwrap().evidence.iter().rev().find(|e| e.name == name).unwrap().pointer.clone();
    assert_eq!(pointer(&f, "implement"), transcript.to_string_lossy());
    assert_eq!(pointer(&f, "tests"), "interview-crm-tester");

    // CI is red on what merged: it rests with the triaged bugs, and is not planned or tested again.
    f.place("interview", KEY, "ci").unwrap();
    f.record(KEY, None, vec![Evidence::new("ci", "red").note("PayTest: expected 200, got 500")]).unwrap();
    assert_eq!(f.get(KEY).unwrap().station, "triaged");
    let before = plant.steps().len();
    for _ in 0..4 {
        work(&mut f, "loop", MAKERS, &mut plant);
    }
    assert_eq!(plant.steps()[before..], ["copy", "implement", "run", "certify", "promote", "ci"]);
    assert_eq!(f.get(KEY).unwrap().station, "landed");
    let (brief, session) = plant.told("implement", 2);
    assert!(brief.contains("The ci step ended `red`:\n\nPayTest: expected 200, got 500"), "{brief}");
    assert_eq!(session, plant.told("implement", 1).1);
}

#[test]
fn a_journey_waits_for_the_ones_it_names_and_one_that_cannot_be_used_is_asked_for_again() {
    let mut plant = Plant::new("kit-full");
    let journey = |after: &str| format!("note='```yaml\\nslug: crm\\ntitle: A studio CRM\\nafter: [{after}]\\nstages:\\n  - id: a\\n    name: adds\\n    done_when: the contact is listed\\n  - id: b\\n    name: finds\\n    done_when: the contact is found\\n```'");
    plant.turn("specify", 1, "note='I wrote the journey.'");
    plant.turn("specify", 2, &journey("iron, bronze"));
    // Bronze is on main already.
    let app = plant.tmp.join("app");
    std::fs::create_dir_all(app.join(".code_my_spec/journeys")).unwrap();
    std::fs::write(app.join(".code_my_spec/journeys/bronze.yml"), "slug: bronze\n").unwrap();
    assert!(std::process::Command::new("sh").args(["-ec", "git add -A && git commit -q -m bronze"]).current_dir(&app).status().unwrap().success());

    let mut f = plant.build();
    assert!(plant.told("specify", 2).0.starts_with("The journey in your note cannot be used: its `slug` must be `crm`."), "{}", plant.told("specify", 2).0);
    assert_eq!(f.get(KEY).unwrap().needs(), ["iron"]);
    assert_eq!(at(&f, KEY), ("specs".into(), State::Finished));
    assert!(noted(f.get(KEY).unwrap(), "specify").contains("once these have landed: iron."));
    // Iron lands, and it is built, with the journey in git as it was handed in, without its fence.
    f.place("interview", "iron", "landed").unwrap();
    f.record("iron", None, vec![Evidence::new("landed", DONE)]).unwrap();
    for _ in 0..8 {
        work(&mut f, "loop", MAKERS, &mut plant);
    }
    assert_eq!(f.get(KEY).unwrap().station, "landed");
    let file = std::fs::read_to_string(app.join(".code_my_spec/journeys/crm.yml")).unwrap();
    assert!(file.starts_with("slug: crm\n") && file.ends_with("done_when: the contact is found\n"), "{file}");
}

#[test]
fn an_app_without_the_steps_is_given_them_and_keeps_its_own_tests() {
    let mut plant = Plant::new("kit");
    let app = plant.tmp.join("app");
    assert!(std::process::Command::new("sh").args(["-ec", "git rm -rq .claude/skills/specify && git commit -q -m bare"]).current_dir(&app).status().unwrap().success());
    let f = plant.build();

    // The steps are copied in and land with the work; nothing of the app's own is touched, and no agent is spent.
    assert_eq!(plant.steps(), SOUND);
    assert_eq!(f.get(KEY).unwrap().station, "landed");
    assert!(app.join(".claude/skills/plan/references/review.md").is_file() && app.join(".claude/skills/tasks/references/tests.md").is_file() && app.join(".claude/skills/ash-coder/SKILL.md").is_file() && !app.join("playwright.config.ts").exists());
    assert_eq!(plant.told("kit", 1).0, "");
}

#[test]
fn a_step_that_says_done_without_its_file_is_asked_for_it_once_more() {
    let mut plant = Plant::new("evidence");
    plant.turn("plan", 1, ":");
    let f = plant.build();
    assert_eq!(f.get(KEY).unwrap().station, "landed");
    assert!(plant.told("plan", 2).0.contains("`.code_my_spec/plan.md` is not there"));
}

#[test]
fn the_journey_steps_a_walk_imports_are_the_testers_and_stay_with_it() {
    let mut plant = Plant::new("support");
    plant.turn(
        "tests",
        1,
        "stage 1 'needs built/1'; stage 2 'needs built/2'; mkdir -p test/support/journeys/journey_steps lib; echo steps > test/support/journeys/journey_steps/crm.ex; echo 'made to pass' > lib/crm.ex",
    );
    let f = plant.build();
    let t = f.get(KEY).unwrap();

    assert_eq!(t.station, "landed");
    let app = plant.tmp.join("app");
    assert!(app.join("test/journeys/s1.test").exists());
    assert_eq!(std::fs::read_to_string(app.join("test/support/journeys/journey_steps/crm.ex")).unwrap(), "steps\n");
    assert!(!app.join("lib/crm.ex").exists());
    assert!(noted(t, "part").ends_with("so these were put back as they were: lib/crm.ex."), "{}", noted(t, "part"));
}
