//! `cms-step` as the harness runs it: one process a step, the traveler's evidence carried between them.
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A story going through its steps, keeping what each left as the harness would.
struct Story {
    app: PathBuf,
    alloy: PathBuf,
    evidence: Vec<Value>,
    station: &'static str,
    kind: &'static str,
    /// Where the agents' logs are kept (`CMS_STEP_LOGS`), if anywhere.
    logs: Option<PathBuf>,
}

impl Story {
    fn step(&mut self, name: &str, actor: &str) -> Value {
        let work = json!({"step": {"name": name, "actor": actor}, "traveler": {"kind": self.kind, "key": "pay", "station": self.station, "version": 1, "note": "cards only, no cash", "evidence": self.evidence}});
        let said = self.run(&work);
        // As the factory keeps it: each piece stamped with the station it was recorded at.
        let mut new = said["evidence"].as_array().cloned().unwrap_or_default();
        if !said["verdict"].is_null() {
            new.push(json!({"name": name, "verdict": said["verdict"], "note": said["note"]}));
        }
        new.iter_mut().for_each(|e| e["station"] = json!(self.station));
        self.evidence.extend(new);
        said
    }

    /// `cms-step` given `work`, as either of the harness's hooks gives it.
    fn run(&self, work: &Value) -> Value {
        let mut command = Command::new(env!("CARGO_BIN_EXE_cms-step"));
        match &self.logs {
            Some(logs) => command.env("CMS_STEP_LOGS", logs),
            None => command.env_remove("CMS_STEP_LOGS"),
        };
        let mut child = command
            .args(["--repo", self.app.to_str().unwrap(), "--prompts", concat!(env!("CARGO_MANIFEST_DIR"), "/prompts"), "--ci", "none", "--project-id", "p-1"])
            .env("ALLOY_BIN", &self.alloy)
            // The machine's places for heavy steps are the machine's: a test waits on none of them.
            .env("TMPDIR", self.alloy.parent().unwrap())
            .env("FACTORY_SERVER", "https://server.example")
            .env("FACTORY_TOKEN", "sekrit")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(work.to_string().as_bytes()).unwrap();
        serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap()
    }
}

/// The note of an agent's step whose alloy runs `script` and exits 1, and the folder its log is kept in, if `logs`.
fn failed_note(name: &str, script: &str, logs: bool) -> (String, PathBuf) {
    let tmp = std::env::temp_dir().join(format!("cms-step-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (app, dir, alloy) = (tmp.join("app"), tmp.join("logs"), tmp.join("alloy"));
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&dir).unwrap();
    run(&app, "git", &["init", "-q", "-b", "main"]);
    std::fs::write(&alloy, format!("#!/bin/sh\ncat > /dev/null\n{script}\nexit 1\n")).unwrap();
    run(&tmp, "chmod", &["+x", "alloy"]);
    let mut story = Story { app, alloy, evidence: vec![], station: "build", kind: "story", logs: logs.then(|| dir.clone()) };
    let said = story.step("work", "coder");
    assert_eq!(said["verdict"], "error", "{said}");
    (said["note"].as_str().unwrap().to_string(), dir)
}

/// The one log kept in `dir`.
fn only_log(dir: &Path) -> PathBuf {
    let logs: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()).collect();
    assert_eq!(logs.len(), 1, "{logs:?}");
    logs[0].clone()
}

#[test]
fn a_failed_agents_note_has_what_it_wrote_on_stderr_and_no_token() {
    let (note, _) = failed_note("stderr", "echo \"no such model, token $FACTORY_TOKEN\" >&2", false);
    assert!(note.contains("exit status: 1") && note.contains("no such model"), "{note}");
    assert!(!note.contains("sekrit"), "{note}");
}

#[test]
fn a_failed_agents_note_names_its_log() {
    let (note, dir) = failed_note("log", "echo 'no such model' >&2", true);
    let log = only_log(&dir);
    assert!(note.contains("exit status: 1") && note.contains("no such model") && note.contains(log.to_str().unwrap()), "{note}");
    assert_eq!(std::fs::read_to_string(log).unwrap(), "no such model\n");
}

#[test]
fn an_agents_kill_by_name_is_refused() {
    let (note, _) = failed_note("pkill", "pkill -f no-such-thing-at-all; exit 1", true);
    assert!(note.contains("Refused") && note.contains("kill <pid>"), "{note}");
}

#[test]
fn a_failed_agent_that_wrote_nothing_is_said_to_have() {
    let (note, _) = failed_note("silent", "", false);
    assert!(note.contains("exit status: 1") && note.contains("printed nothing"), "{note}");
}

#[test]
fn a_failed_agents_long_stderr_is_cut_to_its_end() {
    let (note, dir) = failed_note("long", "echo first >&2; yes noise | head -n 100000 >&2; echo 'the end' >&2", true);
    assert!(note.contains("the end") && !note.contains("first") && note.chars().count() < 5000, "{note}");
    let log = std::fs::read_to_string(only_log(&dir)).unwrap();
    assert!(log.starts_with("first\n") && log.ends_with("noise\nthe end\n") && log.lines().count() == 100_002);
}

#[test]
fn a_story_goes_from_a_fresh_copy_to_landed_one_process_a_step() {
    let tmp = std::env::temp_dir().join(format!("cms-step-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let app = tmp.join("app");
    std::fs::create_dir_all(&app).unwrap();
    run(&app, "git", &["init", "-q", "-b", "main"]);
    run(&app, "git", &["config", "user.name", "t"]);
    run(&app, "git", &["config", "user.email", "t@example.com"]);
    std::fs::create_dir_all(app.join("stories")).unwrap();
    // The project keeps a structure file, so it has an architect and its stories are planned.
    std::fs::create_dir_all(app.join(".code_my_spec/architecture")).unwrap();
    std::fs::write(app.join(".code_my_spec/architecture/structure.json"), "{}").unwrap();
    std::fs::write(app.join("stories/pay.yml"), "title: pay by card\ncriteria:\n  - a good card pays\n  - a bad card is refused\n").unwrap();
    std::fs::write(app.join("justfile"), "copy-setup:\n    true\nrun dir:\n    for t in test/*; do test -f built/`basename $t` || exit 1; done\ncertify dir:\n    test -f pay.txt\n").unwrap();
    run(&app, "git", &["add", "-A"]);
    run(&app, "git", &["commit", "-q", "-m", "start"]);
    // The agents, stood in for. Each keeps the brief it was given. QA writes the test it is asked for (the second
    // one passing already, the first time); the coder builds what every test wants, and in the end touches a test. Both commit.
    let alloy = tmp.join("alloy");
    std::fs::write(
        &alloy,
        format!(
            r#"#!/bin/sh
echo "$*" >> {0}/args
while [ "$1" != --prompts ]; do shift; done
cat "$2"/*.md >> {0}/briefs
[ -f "$2"/mcp.json ] && cat "$2"/mcp.json > {0}/mcp.json; echo "$FACTORY_TOKEN" > {0}/token; echo "$AGENT_BROWSER_SESSION" > {0}/browser
step=`basename "$2"/*.md .md`
while [ "$1" != --cwd ]; do shift; done
cwd="$2"
while [ "$1" != --session ]; do shift; done
echo "$2" >> {0}/sessions; touch "$2"
cd "$cwd" && cat > /dev/null && mkdir -p test built
case $step in
  message) echo '{{"verdict": "done", "note": "built", "pointer": "pay"}}'; exit 0 ;;
  specify)
    if [ ! -f named ]; then touch named; echo "test \"pay: criterion 1\"" > test/c1
    elif [ ! -f seen ]; then touch seen built/c1 built/c2; echo "test \"pay: criterion 2\"" > test/c2
    else rm -f built/c1 built/c2; fi ;;
  *) for t in test/c*; do [ -f "$t" ] && touch built/`basename $t`; done; echo pays >> pay.txt; [ -f test/c2 ] && echo weakened >> test/c1 ;;
esac
git add -A && git commit -q -m work
if [ $step = resolve ]; then echo '{{"verdict": "tap_out", "note": "built"}}'; elif [ $step = interview ]; then echo '{{"verdict": "asked", "note": "one round"}}'; else echo '{{"verdict": "done", "note": "built"}}'; fi
"#,
            tmp.display()
        ),
    )
    .unwrap();
    run(&tmp, "chmod", &["+x", "alloy"]);
    let mut story = Story { app: app.clone(), alloy, evidence: vec![], station: "build", kind: "story", logs: None };

    // A step that needs the copy before one is made says so.
    assert!(story.step("certify", "recipe")["note"].as_str().unwrap().contains("no step has made one"));
    story.evidence.clear();

    // A story with nothing to build yet is not built.
    let stub = story.run(&json!({"step": {"name": "copy", "actor": "copy"}, "traveler": {"kind": "story", "key": "refund", "station": "build", "version": 1, "evidence": []}}));
    assert_eq!(stub["verdict"], "refused", "{stub}");
    assert!(stub["note"].as_str().unwrap().contains("refund is a stub on main"), "{stub}");

    assert_eq!(story.step("copy", "copy")["verdict"], "done");
    let copy = PathBuf::from(story.evidence[0]["pointer"].as_str().unwrap());
    // Certify fails until the coder has done the work, in the copy and nowhere else.
    let first = story.step("certify", "recipe");
    assert_eq!(first["verdict"], "failed", "{first}");
    // QA writes every criterion's test in one turn. One left with no test sends it back for that one.
    let unnamed = story.step("specify", "qa");
    assert_eq!((&unnamed["verdict"], &unnamed["evidence"][1]["pointer"]), (&json!("again"), &json!("1,2")), "{unnamed}");
    assert!(unnamed["note"].as_str().unwrap().contains("No test names criterion 2."), "{unnamed}");
    // New tests that all pass already assert nothing new: QA is sent back to the same criteria.
    let again = story.step("specify", "qa");
    assert_eq!((&again["verdict"], &again["evidence"][1]["pointer"]), (&json!("again"), &json!("1,2")), "{again}");
    assert_eq!(story.step("specify", "qa")["evidence"][1], json!({"name": "part", "verdict": "red", "note": story.evidence.last().unwrap()["note"], "pointer": "1,2"}));
    assert_eq!(story.step("work", "coder"), json!({"verdict": "done", "note": "built"}));
    assert_eq!(story.step("run", "recipe")["verdict"], "done");
    // Every criterion has its test: QA has nothing to write.
    assert_eq!(story.step("specify", "qa"), json!({"verdict": "done", "note": "every criterion has its test"}));
    assert!(copy.join("pay.txt").exists() && !app.join("pay.txt").exists());
    assert_eq!(story.step("certify", "recipe")["verdict"], "done");
    // A person's decision is not this command's to make.
    assert_eq!(story.step("approve", "owner"), json!({}));

    // The reviewer is shown facts beside its brief: what changed, and the tests changed since QA wrote them.
    assert_eq!(story.step("review", "reviewer")["verdict"], "done");
    // The manager, with the work at hold, taps out: it messages support and leaves its step unfinished, so the work waits.
    story.station = "hold";
    let tapped = story.step("resolve", "manager");
    assert_eq!(tapped, json!({"messages": [{"from": "manager", "to": "support", "text": "About the work `pay`: built"}]}));
    // Support's answer comes to the manager as a message; the manager says, naming the work, that it can go on.
    let answer = json!({"id": "m-2", "from": "support", "to": "manager", "text": "restart the walk server"});
    let read = story.run(&json!({"message": answer}));
    assert_eq!(read, json!({"evidence": [{"key": "pay", "name": "resolve", "verdict": "done", "note": "built"}]}));
    // A chat that asked is answered too, or it waits on a reply that never comes.
    let asked = story.run(&json!({"message": {"id": "m-3", "from": "chat", "to": "manager", "text": "is pay stuck?"}}));
    assert_eq!(asked["messages"], json!([{"text": "built"}]));
    // That word is a note on the work, and the next agent on the line is told it: line agents get no messages.
    story.evidence.push(json!({"name": "resolve", "verdict": "done", "note": "the walk server is restarted; carry on", "station": "hold"}));
    story.station = "build";
    assert_eq!(story.step("work", "coder")["verdict"], "done");
    assert!(std::fs::read_to_string(tmp.join("briefs")).unwrap().contains("The manager sent this work back to you with a note:\n\nthe walk server is restarted; carry on"));

    // The work's agents share one browser session, named for the work.
    assert_eq!(std::fs::read_to_string(tmp.join("browser")).unwrap().trim(), "pay");
    // Each kind of agent carries its own conversation for the work, and is told the work's own text once.
    let kept = app.join(".git/factory/sessions");
    assert!(kept.join("story-pay-coder.json").exists() && kept.join("story-pay-qa.json").exists());

    let landed = story.step("promote", "merge");
    assert_eq!(landed["verdict"], "done", "{landed}");
    assert_eq!(landed["evidence"][0]["name"], "landed");
    assert_eq!(landed["evidence"][0]["pointer"], run(&app, "git", &["rev-parse", "HEAD"]));
    assert!(app.join("pay.txt").exists());
    assert!(!copy.exists(), "the copy was left behind");
    assert_eq!(story.step("ci", "wait")["verdict"], "done");
    assert!(kept.join("manager.json").exists() && kept.join("story-pay-coder.json").exists(), "red CI sends the work back to the agents who did it, so they are kept past the merge");

    // The same story at another station is another workflow: its own brief, and its own branch.
    story.station = "plan";
    story.evidence.clear();
    assert_eq!(story.step("copy", "copy")["verdict"], "done");
    assert_eq!(run(&copy, "git", &["rev-parse", "--abbrev-ref", "HEAD"]), "plan/pay");
    assert_eq!(story.step("plan", "architect")["verdict"], "done");
    // The architect is one conversation for the project, kept from work to work.
    assert!(kept.join("architect.json").exists());

    // The product manager asks the person a round with the server's tool and says so: nothing is said of the step,
    // so the work waits. The answers come as a message about the work, read under the same brief; then the step is done.
    story.station = "specify";
    story.kind = "personas";
    story.evidence.clear();
    assert_eq!(story.step("copy", "copy")["verdict"], "done");
    assert_eq!(story.step("interview", "product_manager"), json!({}));
    let answers = json!({"id": "answers-pay-1", "from": "chat", "to": "product_manager", "work": "pay", "text": "Is that right? Yes."});
    let read = story.run(&json!({"message": answers}));
    assert_eq!(read, json!({"evidence": [{"key": "pay", "name": "interview", "verdict": "done", "note": "built"}]}));

    // A story's order walks every station. This story is specified on main already, so its specify station
    // has nothing to do: the copy step says so, and no agent is asked.
    story.kind = "story";
    story.evidence.clear();
    let asked = std::fs::read_to_string(tmp.join("args")).unwrap().lines().count();
    let copied = story.step("copy", "copy");
    assert!(copied["evidence"].as_array().unwrap().iter().any(|e| e["name"] == "settled"), "{copied}");
    assert_eq!(story.step("interview", "product_manager"), json!({"verdict": "done", "note": "main already has it"}));
    assert_eq!(story.step("promote", "merge")["note"], "main already has it");
    assert_eq!(std::fs::read_to_string(tmp.join("args")).unwrap().lines().count(), asked);

    // Run by a signed-in plant, an agent has the server's tools for the project: the token is in its environment
    // and never in the file.
    let mcp: Value = serde_json::from_str(&std::fs::read_to_string(tmp.join("mcp.json")).unwrap()).unwrap();
    assert_eq!(mcp["mcpServers"]["codemyspec"], json!({"url": "${FACTORY_SERVER}/mcp/harness", "headers": {"Authorization": "Bearer ${FACTORY_TOKEN}", "X-Project-ID": "p-1"}}));
    assert_eq!(std::fs::read_to_string(tmp.join("token")).unwrap().trim(), "sekrit");

    // What each agent was told: its workflow's own brief, then this work's own file and what failed before it.
    let briefs = std::fs::read_to_string(tmp.join("briefs")).unwrap();
    assert!(briefs.contains("You are the coder on one story in this checkout."), "{briefs}");
    assert!(briefs.contains("The certify step ended `failed`"), "{briefs}");
    assert!(briefs.contains("Its own file, `stories/pay.yml`, and no other's:\n\ntitle: pay by card"), "{briefs}");
    assert!(briefs.contains("The main branch is `main`"), "{briefs}");
    assert!(briefs.contains("What was asked for, in the words of whoever asked:\n\ncards only, no cash\n\n"), "{briefs}");
    assert!(briefs.contains("What changed:\n") && briefs.contains("Tests changed after QA last wrote them:\n"), "{briefs}");
    assert!(briefs.contains("A message has come for you, from support:\n\nrestart the walk server\n\nIf this settles a work you left waiting at its `resolve` step"), "{briefs}");
    // Only a role with tools of the server's is given any, and only its own.
    let args = std::fs::read_to_string(tmp.join("args")).unwrap();
    assert!(args.lines().filter(|l| l.contains("--mcp-tools")).all(|l| l.contains("/sessions/manager.json") || l.contains("/sessions/product_manager.json")), "{args}");
    assert!(args.contains("--mcp-tools list_queue,run_script,tool_docs"), "{args}");
    assert!(args.contains("--mcp-tools ask_questions,list_questions,wait_for_questions,list_queue,run_script,tool_docs"), "{args}");
    assert!(briefs.contains("A message has come for you, from chat:\n\nIs that right? Yes.") && briefs.contains("It is about the work `pay`, and you are in that work's copy."), "{briefs}");
    assert!(briefs.contains("Write one test for each criterion below") && briefs.contains("criterion 1: a good card pays\ncriterion 2: a bad card is refused"), "{briefs}");
    assert!(briefs.contains("The new tests all pass already."), "{briefs}");
    assert!(briefs.contains("architect") && briefs.matches("This work is `pay`. Its own file").count() == 6 && briefs.matches("This work is `pay`, as before.").count() == 3, "{briefs}");
}

/// A project whose copy holds `story` as a story file, committed, taken through the merge step as the product manager's work.
/// Returns what the step said, and the main copy.
fn lands(story: &str) -> (Value, PathBuf) {
    let tmp = std::env::temp_dir().join(format!("cms-step-stub-{}-{}", std::process::id(), story.len()));
    let _ = std::fs::remove_dir_all(&tmp);
    let app = tmp.join("app");
    std::fs::create_dir_all(&app).unwrap();
    run(&app, "git", &["init", "-q", "-b", "main"]);
    run(&app, "git", &["config", "user.name", "t"]);
    run(&app, "git", &["config", "user.email", "t@example.com"]);
    std::fs::write(app.join("justfile"), "copy-setup:\n    true\n").unwrap();
    run(&app, "git", &["add", "-A"]);
    run(&app, "git", &["commit", "-q", "-m", "start"]);
    let mut work = Story { app: app.clone(), alloy: tmp.join("alloy"), evidence: vec![], station: "specify", kind: "personas", logs: None };
    assert_eq!(work.step("copy", "copy")["verdict"], "done");
    let copy = PathBuf::from(work.evidence[0]["pointer"].as_str().unwrap());
    std::fs::create_dir_all(copy.join(".code_my_spec/stories")).unwrap();
    std::fs::write(copy.join(".code_my_spec/stories/pay.yml"), story).unwrap();
    run(&copy, "git", &["config", "user.name", "t"]);
    run(&copy, "git", &["config", "user.email", "t@example.com"]);
    run(&copy, "git", &["add", "-A"]);
    run(&copy, "git", &["commit", "-q", "-m", "story"]);
    (work.step("promote", "merge"), app)
}

#[test]
fn a_stub_story_lands_through_the_merge_step() {
    for rules in ["rules: []\n", ""] {
        let (said, app) = lands(&format!("title: pay by card\nstory_id: st1\n{rules}"));
        assert_eq!(said["verdict"], "done", "{rules:?}: {said}");
        assert!(app.join(".code_my_spec/stories/pay.yml").exists(), "{rules:?}: the story did not land");
    }
}

#[test]
fn a_story_with_no_title_is_refused_by_the_merge_step() {
    let (said, app) = lands("story_id: st1\nrules: []\n");
    assert_eq!(said["verdict"], "refused", "{said}");
    assert!(said["note"].as_str().unwrap().contains("needs a `title:`"), "{said}");
    assert!(!app.join(".code_my_spec/stories/pay.yml").exists());
}

#[test]
fn with_no_runner_named_the_agent_runs_in_this_process() {
    let tmp = std::env::temp_dir().join(format!("cms-step-linked-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let (app, logs, fake) = (tmp.join("app"), tmp.join("logs"), tmp.join("claude"));
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&logs).unwrap();
    run(&app, "git", &["init", "-q", "-b", "main"]);
    // Claude's stand-in: one answer, the verdict.
    std::fs::write(&fake, "#!/bin/sh\ncat > /dev/null\necho '{\"type\":\"result\",\"is_error\":false,\"session_id\":\"s\",\"usage\":{\"input_tokens\":1,\"output_tokens\":1},\"structured_output\":{\"stop_reason\":\"tool_use\",\"text\":\"\",\"tool_calls\":[{\"call_id\":\"c1\",\"name\":\"verdict\",\"arguments\":{\"verdict\":\"done\",\"note\":\"wrote it\"}}]}}'\n").unwrap();
    run(&tmp, "chmod", &["+x", "claude"]);
    let work = json!({"step": {"name": "work", "actor": "coder"}, "traveler": {"kind": "story", "key": "pay", "station": "build", "version": 1, "note": "cards only", "evidence": []}});
    let mut child = Command::new(env!("CARGO_BIN_EXE_cms-step"))
        .args(["--repo", app.to_str().unwrap(), "--prompts", concat!(env!("CARGO_MANIFEST_DIR"), "/prompts"), "--ci", "none"])
        .env_remove("LINEHAND_BIN")
        .env_remove("ALLOY_BIN")
        .env_remove("FACTORY_SERVER")
        .env_remove("FACTORY_TOKEN")
        .env("LINEHAND_CLAUDE_BIN", &fake)
        .env("CMS_STEP_LOGS", &logs)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(work.to_string().as_bytes()).unwrap();
    let said: Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(said["verdict"], "done", "{said}");
    assert_eq!(said["note"], "wrote it", "{said}");
    // What the agent did is in the step's log, as it is when a program runs it.
    assert!(std::fs::read_to_string(only_log(&logs)).unwrap().starts_with("verdict "));
    let _ = std::fs::remove_dir_all(&tmp);
}
