//! One step of CodeMySpec's line, as the harness's `perform` command.
//!
//!   cms-step --repo <main copy> [--project .] [--prompts <dir>] [--remote origin] [--branch dev]
//!            [--ci none] [--tests test] [--guards test/support,*_helper.exs] [--project-id <id>] [--mcp /mcp/harness]
//!            [--journeys test/journeys[,more]] [--rounds 3] [--disputes 2] [--unsound 'TypeError|...']
//!
//! Reads `{"step": {"name", "actor"}, "traveler": {"kind", "key", "evidence"}}`
//! on standard input and prints `{"verdict", "note", "evidence"}`. The step's
//! actor says what kind of step it is:
//!
//! - `copy`: makes or finds the work's copy, on the branch `<workflow>/<key>`; leaves `copy` pointing at it.
//! - `recipe`: `just <step name> <folder>` in the copy (certify merges main first).
//! - `merge`: lands the copy on the main copy, leaves `landed` pointing at the
//!   merge commit, and takes the copy away.
//! - `wait`, `owner`: someone outside decides; nothing is said, so the step is
//!   not yet done. `--ci none` says a project with no CI is green.
//! - `qa`: an agent sent after one test, for the next part of the story or journey that has none; the tests
//!   are then run, and a test that passes already is sent back to it.
//! - `tester`, `builder`: the one who writes the tests and the one who builds to them. The tester writes every test
//!   under `--journeys` (with `test/journeys`, `test/support/journeys` too) and nothing outside it, and the run's report must show each failing the right way before
//!   anyone builds. The builder changes nothing under `--journeys`, is told which stages fail in a line each, and
//!   has `--rounds` fix rounds; past them the work is the manager's. It may end `disputed`, naming a test that is
//!   wrong: at a step named `dispute` the tester corrects the test or refuses, `--disputes` times a visit.
//! - anything else is an agent: `linehand step`, run in the copy. Run by a signed-in plant (FACTORY_SERVER and
//!   FACTORY_TOKEN in the environment), it is given the server's MCP tools for `--project-id`.

use cms_line::copy::{self, Outcome, Push};
use cms_line::parts;
use cms_line::report;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Command, Stdio};

fn main() {
    let mut said = step().unwrap_or_else(|why| json!({ "verdict": "error", "note": why }));
    if let Some(at) = TRANSCRIPT.get() {
        said["pointer"] = json!(at);
    }
    println!("{said}");
}

fn step() -> Result<Value, String> {
    let args: Vec<String> = std::env::args().collect();
    let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
    let repo = flag("--repo").ok_or("--repo <main copy> is missing")?;
    let repo = Path::new(&repo);
    let project = flag("--project").unwrap_or_else(|| ".".into());
    let push = Push { remote: flag("--remote").unwrap_or_else(|| "origin".into()), branch: flag("--branch").unwrap_or_else(|| "dev".into()) };

    let mut input = String::new();
    std::io::stdin().read_to_string(&mut input).map_err(|e| e.to_string())?;
    let work: Value = serde_json::from_str(&input).map_err(|e| format!("the work on standard input is not JSON: {e}"))?;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    if work["step"].is_null() && work["message"].is_object() {
        return message_for(repo, &project, &flag, &work);
    }
    let (name, actor) = (text(&work["step"]["name"]), text(&work["step"]["actor"]));
    // The steps that reach the remote carry the server's credential for a repo it hosts.
    if let (true, Ok(server), Ok(token), Some(id)) = (["copy", "merge"].contains(&actor.as_str()), std::env::var("FACTORY_SERVER"), std::env::var("FACTORY_TOKEN"), flag("--project-id")) {
        copy::sign_git(&server, &token, &id);
    }
    let (kind, key) = (text(&work["traveler"]["kind"]), text(&work["traveler"]["key"]));
    // One browser session a work, shared by its agents and its recipes: two works never drive one browser.
    std::env::set_var("AGENT_BROWSER_SESSION", &key);
    // The workflow the step is of: what the traveler's routing runs at the station it is at, or the hold's.
    // One traveler may be worked under several (a story is specified, planned, then built), each landing on its own.
    let line = cms_line::line();
    let station = text(&work["traveler"]["station"]);
    let workflow = workflow_of(&line, &work["traveler"]);
    // Written before the work has a copy: what is written goes on the traveler.
    let drafts = run_of(&line, &work["traveler"]).as_deref() == Some("draft");
    if name.is_empty() || key.is_empty() {
        return Err("the work names no step or no traveler".into());
    }
    let evidence = work["traveler"]["evidence"].as_array().cloned().unwrap_or_default();
    // The latest of a name: what a step left is found again by it.
    let latest = |name: &str| evidence.iter().rev().find(|e| e["name"] == name);
    // The step is named `copy` too, and its own record points nowhere: the one that points is wanted.
    let made = evidence.iter().rev().find(|e| e["name"] == "copy" && !text(&e["pointer"]).is_empty()).map(|e| text(&e["pointer"]));
    let here = || made.clone().ok_or(format!("the step {name} needs the work's copy, and no step has made one"));

    // Where the project's tests are, for finding which parts have one: `--tests test,spec`.
    let tests = flag("--tests").unwrap_or_else(|| "test".into());
    let dirs: Vec<&str> = tests.split(',').collect();
    // A workflow with a QA step is built test first, one part at a time.
    // The tester's own folder: only it writes there, and it writes nowhere else.
    let journeys = flag("--journeys").unwrap_or_else(|| "test/journeys".into());
    // `--journeys a,b`: where the tests share helpers kept in a folder of their own, that folder is the tester's too.
    // Under `test/journeys`, the steps and world a walk imports are kept in `test/support/journeys`: the tester's too.
    // It is not among the folders searched for tests: a step named there is no test of its part.
    let support = journeys.split(',').any(|dir| dir == "test/journeys").then_some("test/support/journeys");
    let theirs: Vec<String> = journeys.split(',').chain(support).map(|dir| if project == "." { dir.to_string() } else { format!("{project}/{dir}") }).collect();
    let is_theirs = |path: &String| theirs.iter().any(|dir| path.strip_prefix(dir.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/')));
    let number = |name: &str, default: usize| flag(name).and_then(|n| n.parse().ok()).unwrap_or(default);
    // Fix rounds, for the builder after a failed run and for the tester sent back; and disputes a visit.
    let (rounds, disputes) = (number("--rounds", 3), number("--disputes", 2));
    // What in a failed test's first lines says the test itself broke, whatever the app does.
    let unsound = flag("--unsound").unwrap_or_else(|| "TypeError|ReferenceError|SyntaxError|is not a function|is not defined|Cannot find module|does not load|ERR_CONNECTION_REFUSED|(CompileError)|(UndefinedFunctionError)|(TokenMissingError)|(FunctionClauseError)|(KeyError)|(MatchError)|(BadArityError)".into());
    let unsound: Vec<&str> = unsound.split('|').collect();
    // This visit: what was recorded since the work last came to rest here. Rounds are counted in it.
    let visit = &evidence[evidence.iter().rposition(|e| e["name"] == "arrived").map_or(0, |i| i + 1)..];
    let count = |name: &str, verdict: &str| visit.iter().filter(|e| e["name"] == name && e["verdict"] == verdict).count();
    let test_first = line.workflows.iter().any(|w| w.name == workflow && w.steps.iter().any(|s| s.actor == "qa"));

    // An agent lasts as long as its work: each kind of agent on a work carries on its own conversation from step
    // to step. The product manager, the architect and the project manager are each one conversation for the project,
    // carried from work to work.
    let sessions = copy::kept(repo).map(|dir| dir.join("sessions"));
    let built = line.workflows.iter().any(|w| w.steps.iter().any(|s| s.actor == "builder") && w.steps.iter().any(|s| s.name == name && s.actor == actor));
    let session = |actor: &str| {
        let dir = sessions.clone().ok()?;
        std::fs::create_dir_all(&dir).ok()?;
        Some(match actor {
            // Seen live: four works built side by side in one product manager conversation answered for each other.
            "product_manager" | "architect" | "manager" if !built => dir.join(format!("{actor}.json")),
            _ => dir.join(format!("{workflow}-{key}-{actor}.json")),
        })
    };

    let left = |as_name: &str, out: &Outcome| match out.pointer.is_empty() {
        true => json!([]),
        false => json!([{ "name": as_name, "verdict": out.verdict, "pointer": out.pointer }]),
    };
    let say = |out: &Outcome, evidence: Value| json!({ "verdict": out.verdict, "note": out.note, "evidence": evidence });

    // A station whose work main already has is passed through: its copy step said so, and every later step agrees.
    if actor != "copy" && evidence.iter().any(|e| e["name"] == "settled" && e["station"] == station.as_str()) {
        return Ok(json!({ "verdict": "done", "note": "main already has it" }));
    }
    match actor.as_str() {
        "copy" => {
            let out = copy::own(repo, &workflow, &key, &project, &push);
            // An order walks every station of its routing; one whose work is already on main has nothing to do there.
            let folder = Path::new(&out.pointer).join(&project);
            let settled = out.verdict == "done" && match workflow.as_str() {
                "specify" => parts::specified(&folder, &key),
                "plan" => parts::planned(&folder, &key),
                _ => false,
            };
            if settled {
                let mut evidence = left("copy", &out).as_array().cloned().unwrap_or_default();
                evidence.push(json!({ "name": "settled", "verdict": "done", "note": format!("{key} needs no {workflow}: main already has it") }));
                return Ok(say(&out, json!(evidence)));
            }
            // A stub is not built: the manager hears of it at hold, and the product manager from there.
            if workflow == "story" && out.verdict == "done" && !parts::specified(&folder, &key) {
                let note = format!("{key} is a stub on main: there is nothing to build until it is specified");
                return Ok(json!({ "verdict": "refused", "note": note, "evidence": left("copy", &out) }));
            }
            // The journey the product manager wrote is on the traveler: here it comes into git, with the build.
            if let Some(journey) = latest("journey").filter(|_| workflow == "interview" && out.verdict == "done") {
                let (file, written) = (folder.join(format!(".code_my_spec/journeys/{key}.yml")), text(&journey["note"]));
                if std::fs::read_to_string(&file).ok().as_deref() != Some(&written) {
                    let dir = file.parent().unwrap_or(&folder);
                    std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&file, &written)).map_err(|e| format!("{}: {e}", file.display()))?;
                    copy::commit_under(Path::new(&out.pointer), &dir.to_string_lossy(), "The journey, as agreed");
                }
            }
            // A story's build starts latched: certify fails until each enforced scenario has its test.
            if workflow == "story" && out.verdict == "done" {
                copy::latch(Path::new(&out.pointer), &project, &key);
            }
            Ok(say(&out, left("copy", &out)))
        }
        // The line brings its own tools and touches nothing of the app's: an app without the CodeMySpec steps is given
        // them, committed, and one that has them is passed through. The app's tests stay in the library it has.
        "kit" => {
            let root = here()?;
            if Path::new(&root).join(".claude/skills/specify").exists() {
                return Ok(json!({ "verdict": "done", "note": "the app already has the steps" }));
            }
            // `--kit a,b`: each folder is laid over the app's root. One may link to skills kept elsewhere (the
            // stack's plugin), so links are followed.
            // shortcut: an app is given the kit once, when it has no `.claude/skills/specify`; a kit that changes later does not reach it.
            let kit = flag("--kit").ok_or("--kit <dir> is missing, and this app does not have the steps")?;
            let sh = "for kit in \"$@\"; do cp -RL \"$kit\"/. .; done; git add -A; git diff --cached --quiet || git commit -q -m \"The steps and the stack's skills, as the line brings them\"";
            let dirs: Vec<&str> = kit.split(',').collect();
            match Command::new("sh").args(["-ec", sh, "kit"]).args(&dirs).current_dir(&root).status() {
                Ok(status) if status.success() => Ok(json!({ "verdict": "done", "note": "the steps were added to the app" })),
                _ => Err(format!("the steps at {kit} could not be added to {root}")),
            }
        }
        "recipe" => {
            let at = here()?;
            // Seen live: every plant's tests and browsers at once took the machine to a load of 38, and a page that
            // loaded in time on its own timed out. Held until this step's process ends.
            // shortcut: two at once on any machine, make it a setting when a machine needs another number.
            let _turn = turn(&std::env::temp_dir(), 2);
            // The recipe names the evidence it leaves by these: what it was run for, and one id for this run.
            let run = Command::new("uuidgen").output().map(|o| String::from_utf8_lossy(&o.stdout).trim().to_lowercase()).unwrap_or_default();
            std::env::set_var("EVIDENCE_CONTEXT", format!("{name}/{key}"));
            std::env::set_var("EVIDENCE_CORRELATION", run);
            let mut out = match name.as_str() {
                "certify" => copy::certify(Path::new(&at), &project),
                "demo" => copy::demo(Path::new(&at), &project),
                recipe => copy::recipe(Path::new(&at), &project, recipe),
            };
            // A journey is approved on what its owner can see: a demo that shows nothing is no demo.
            if name == "demo" && out.verdict == "done" && !copy::shows(Path::new(&out.pointer)) {
                out.verdict = "failed".into();
                out.note = "The demo left no picture or video. A journey's owner approves it on what the demo shows: make the project's `demo` recipe walk this journey in a browser and leave a screenshot of each stage, or a recording, in the folder it is given.".into();
            }
            // What the recipe found goes to the server, pass or fail.
            if let (Ok(server), Ok(token), Some(id)) = (std::env::var("FACTORY_SERVER"), std::env::var("FACTORY_TOKEN"), flag("--project-id")) {
                copy::upload(Path::new(&at), &project, &server, &token, &id);
            }
            // Green with a part still untested goes round again, to its test.
            let folder = Path::new(&at).join(&project);
            if let (true, "done", Some(parts)) = (test_first && name == "run", out.verdict.as_str(), parts::of(&folder, &key)) {
                if let Some(n) = parts.next(&folder, &key, &dirs) {
                    out.verdict = "more".into();
                    out.note = format!("{} {n} has no test yet", parts.word);
                }
            }
            Ok(say(&out, left(&format!("{name}_results"), &out)))
        }
        "merge" => {
            let at = here()?;
            // A demo its owner approved is on record in the main copy's history for good.
            let approved = latest("approve").is_some_and(|e| e["verdict"] == "done");
            let trailers = if approved { vec![format!("Demo-Approved: {key}")] } else { vec![] };
            // Story and journey files land only from the product manager's own workflows.
            let product = ["specify", "personas", "interview"].contains(&workflow.as_str());
            // What the product manager wrote lands only in the shape the server reads: sent back to be put right.
            let main = copy::landing(repo).map(|(_, branch)| branch).unwrap_or_else(|| "main".into());
            if let Some(wrong) = copy::misshapen(Path::new(&at), &main, parts::refused).filter(|_| product) {
                return Ok(json!({ "verdict": "refused", "note": format!("Nothing landed. Put these right, commit, and pass again:\n{wrong}") }));
            }
            let out = copy::promote(Path::new(&at), &key, &push, &trailers, product);
            if out.verdict != "done" {
                return Ok(say(&out, json!([])));
            }
            // Its agents' conversations are kept past the merge: red CI sends the work back to them.
            // shortcut: a month, by the file's age; longer when a work comes back later than that.
            let month = std::time::Duration::from_secs(30 * 24 * 3600);
            for file in sessions.iter().flat_map(std::fs::read_dir).flatten().flatten() {
                let age = file.metadata().and_then(|m| m.modified()).ok().and_then(|at| at.elapsed().ok());
                if age.is_some_and(|age| age > month) {
                    let _ = std::fs::remove_file(file.path());
                }
            }
            // Its browser goes with it; a machine without agent-browser has none to close.
            let _ = Command::new("agent-browser").args(["--session", &key, "close"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
            let gone = copy::remove(repo, &workflow, &key, &project);
            let note = [out.note.clone(), gone.note].iter().filter(|n| !n.is_empty()).cloned().collect::<Vec<_>>().join("\n");
            // The server gives a journey out only when its file is on main (one ordered after a work still open is checked again when that work ends): the product manager is told when that is.
            let told = match product {
                true => json!([{ "from": "manager", "to": "product_manager", "text": format!("Your work `{key}` has landed: what it wrote is on main now. Queue the journeys it wrote that are to be built (`create_queue_entry`, kind `journey`), in the order you meant: they are built in that order.") }]),
                false => json!([]),
            };
            Ok(json!({ "verdict": "done", "note": note, "evidence": left("landed", &out), "messages": told }))
        }
        "wait" if name == "ci" && flag("--ci").as_deref() == Some("none") => Ok(json!({ "verdict": "done", "note": "this project has no CI" })),
        // Decided outside: recorded on the traveler by whoever decides.
        "wait" | "owner" => Ok(json!({})),
        // A seat is worked from outside the plant: an agent that is talking to the person is told what the step
        // asks, does it in the copy, commits, and hands in how it ended. Each time the work waits it leaves the
        // brief as `seat` evidence, which is what the server's `wait_for_work` gives the agent.
        "seat" => {
            let prompts = flag("--prompts").ok_or("--prompts <dir> is missing, and this step is a seat's")?;
            // An interview is held before the work has a copy: the seat reads the main copy and changes nothing there.
            let own = made.is_some();
            let cwd = made.unwrap_or_else(|| repo.join(&project).to_string_lossy().to_string());
            let mut ends = vec!["done".to_string(), "stuck".to_string()];
            ends.extend(work["step"]["on"].as_object().into_iter().flat_map(|on| on.keys().cloned()));
            // Back at the start by the manager's hand, not sent to this seat: what was handed in before still stands.
            let sent = evidence.iter().rev().find(|e| !["copy", "kit", "seat", "handed"].contains(&e["name"].as_str().unwrap_or_default()));
            if sent.is_some_and(|e| (e["name"] == "arrived" && e["verdict"] != "back" && e["verdict"] != "unclear") || e["name"] == "resolve") && latest(&name).is_some_and(|e| e["verdict"] == "done") {
                return Ok(json!({ "verdict": "done", "note": text(&latest(&name).map(|e| e["note"].clone()).unwrap_or_default()) }));
            }
            let refused = match evidence.last().filter(|e| e["name"] == "handed") {
                None => None,
                Some(handed) => {
                    let (verdict, dirty) = (text(&handed["verdict"]), if own { copy::dirty(Path::new(&cwd)) } else { vec![] });
                    match () {
                        _ if !ends.contains(&verdict) => Some(format!("`{verdict}` is not a way this step can end.")),
                        _ if verdict == "stuck" => return Ok(json!({ "verdict": verdict, "note": text(&handed["note"]) })),
                        _ if !dirty.is_empty() => Some(format!("these are not committed: {}. Commit them with git.", dirty.join(", "))),
                        _ => return Ok(json!({ "verdict": verdict, "note": text(&handed["note"]) })),
                    }
                }
            };
            let brief = format!("{prompts}/{workflow}/{name}.md");
            let brief = std::fs::read_to_string(&brief).map_err(|e| format!("{brief}: {e}"))?;
            let main = copy::landing(repo).map(|(_, branch)| branch).unwrap_or_else(|| "main".into());
            let mut said = vec![];
            if let Some(why) = &refused {
                said.push(format!("Your last hand-in was refused: {why} Then hand in again."));
            }
            if let Some(note) = work["traveler"]["note"].as_str().filter(|note| !note.trim().is_empty()) {
                said.push(format!("What was asked for, in the words of whoever asked:\n\n{note}"));
            }
            said.push(brief);
            // The seat's own earlier briefs are not news to the agent: left in, a refusal repeats the brief.
            let news: Vec<Value> = evidence.iter().filter(|e| e["name"] != "seat" && e["name"] != "handed").cloned().collect();
            said.push(message(Path::new(&cwd), &key, &name, &main, &news, None));
            said.push(match own {
                true => format!("Work in `{cwd}`: change the files there, on the branch it is on, and commit with git."),
                false => format!("The app is in `{cwd}`: read it there, and change nothing in it."),
            });
            said.push(format!("The step can end: {}. `stuck` hands the work to the project's manager with your note.", ends.join(", ")));
            let verdict = if refused.is_some() { "refused" } else { "waiting" };
            Ok(json!({ "evidence": [{ "name": "seat", "verdict": verdict, "note": said.join("\n\n") }] }))
        }
        // QA said the part is already met, and its test passes: there is nothing for the coder to build.
        "coder" if evidence.iter().rev().find(|e| e["name"] != "part").is_some_and(|e| e["name"] == "specify" && e["verdict"] == "done") && latest("part").is_some_and(|e| e["verdict"] == "met") => {
            Ok(json!({ "verdict": "done", "note": "already met: nothing to build" }))
        }
        // The journey is the answer itself: no copy, no branch and no check until there is something to build.
        "product_manager" if drafts => {
            let prompts = flag("--prompts").ok_or("--prompts <dir> is missing, and this step is an agent's")?;
            let app = repo.join(&project);
            let cwd = app.to_string_lossy().to_string();
            let brief = format!("{prompts}/{workflow}/{name}.md");
            let brief = std::fs::read_to_string(&brief).map_err(|e| format!("{brief}: {e}"))?;
            // The app's own copy of the skill, or the line's for an app that has none yet.
            let kits = flag("--kit").unwrap_or_default();
            let skill = std::iter::once(app.clone()).chain(kits.split(',').map(Into::into)).map(|dir| dir.join(".claude/skills/specify")).find(|dir| dir.exists());
            let main = copy::landing(repo).map(|(_, branch)| branch).unwrap_or_else(|| "main".into());
            let asked = work["traveler"]["note"].as_str().unwrap_or_default();
            let mut ask = format!(
                "{brief}\n\nWhat was asked for, in the words of whoever asked:\n\n{asked}\n\n{}\n\nThe specify skill is at `{}`. The app is in `{cwd}`: read it there, and change nothing in it.",
                message(&app, &key, &name, &main, &evidence, session(&actor).as_deref()),
                skill.unwrap_or_default().display()
            );
            for _ in 0..2 {
                let found = copy::dirty(&app);
                let answer = agent(&input, &ask, &name, "read,bash", &cwd, session(&actor).as_deref(), &actor)?;
                copy::left_as_found(&app, &found);
                if answer["verdict"] != "done" {
                    return Ok(answer);
                }
                let written = unfenced(&text(&answer["note"]));
                match parts::journey(&written, &key) {
                    Ok(after) => {
                        // What is on main already is no longer needed of anyone.
                        let needs: Vec<String> = after.into_iter().filter(|key| !app.join(format!(".code_my_spec/journeys/{key}.yml")).exists()).collect();
                        let note = match needs.is_empty() {
                            true => "The journey is written. It can be built at once.".to_string(),
                            false => format!("The journey is written. It is built once these have landed: {}.", needs.join(", ")),
                        };
                        return Ok(json!({ "verdict": "done", "note": note, "evidence": [
                            { "name": "journey", "verdict": "done", "note": written },
                            { "name": factory::NEEDS, "verdict": "done", "pointer": needs.join(",") }
                        ] }));
                    }
                    Err(why) => ask = format!("The journey in your note cannot be used: {why}. Put it right, and call `verdict` with `done` again, your note the whole file and nothing else."),
                }
            }
            Ok(json!({ "verdict": "error", "note": format!("The product manager's journey could not be used, twice.\n\n{ask}") }))
        }
        // The builder disputes a test: the tester corrects it or refuses, and the work goes back to the builder.
        "tester" if name == "dispute" => {
            // The open dispute: the latest, if nothing has ruled on it since. Seen live: a dispute the tester would not
            // rule on came back to it after each of the manager's nine releases, so a release closes it too.
            let Some(dispute) = evidence.iter().rev().take_while(|e| e["name"] != "ruling" && e["name"] != "resolve").find(|e| e["verdict"] == "disputed") else {
                return Ok(json!({ "verdict": "done", "note": "nothing is disputed" }));
            };
            let prompts = flag("--prompts").ok_or("--prompts <dir> is missing, and this step is an agent's")?;
            let at = here()?;
            let root = Path::new(&at);
            // Sent back for a correction that itself breaks, it is told why; past the rounds it is the manager's.
            let again: Vec<&Value> = evidence.iter().rev().take_while(|e| e["verdict"] != "disputed").filter(|e| e["name"] == name.as_str() && e["verdict"] == "again").collect();
            if again.len() > rounds {
                return Ok(json!({ "verdict": "unsound", "note": format!("The tester's correction still breaks after being sent back {rounds} times. The last reason:\n\n{}", again.first().map(|e| text(&e["note"])).unwrap_or_default()) }));
            }
            let brief = format!("{prompts}/{workflow}/{name}.md");
            let brief = std::fs::read_to_string(&brief).map_err(|e| format!("{brief}: {e}"))?;
            let main = copy::landing(repo).map(|(_, branch)| branch).unwrap_or_else(|| "main".into());
            let why = again.first().map(|e| text(&e["note"]) + "\n\n").unwrap_or_default();
            let ask = format!("{why}The builder disputes these tests, and says why:\n\n{}", text(&dispute["note"]));
            let before = copy::head(root);
            let said = agent(&input, &format!("{brief}\n\n{}\n\n{ask}", message(root, &key, &name, &main, &[], session(&actor).as_deref())), &name, tools(&name), &at, session(&actor).as_deref(), &actor)?;
            let undone = tests_only(root, &before, &theirs, &is_theirs);
            // Anything but an answer to the dispute is an exception, and says so itself.
            if !["upheld", "refused", "done"].contains(&said["verdict"].as_str().unwrap_or_default()) {
                return Ok(said);
            }
            // The ruling is what happened to the tests, not what was said: changed is upheld, left alone is refused.
            let wrote: Vec<String> = copy::changed(root, &before).into_iter().filter(&is_theirs).collect();
            if wrote.is_empty() {
                let note = format!("The tester refused the dispute, and its tests stand. Its reason:\n\n{}{undone}", text(&said["note"]));
                return Ok(json!({ "verdict": "done", "note": note, "evidence": [{ "name": "ruling", "verdict": "refused", "note": note }] }));
            }
            // A corrected test must still not break of itself. The app is half built, so nothing else is asked of the run.
            let ran = copy::recipe(root, &project, "run");
            let failed = report::failures(Path::new(&ran.pointer), &key, "stage");
            let wrong = report::unsound(&failed, &unsound);
            if !wrong.is_empty() {
                return Ok(json!({ "verdict": "again", "note": format!("{WRONG_WAY}\n{}", report::compact(wrong, "stage")) }));
            }
            let note = format!("The tester upheld the dispute and changed {}. Its answer:\n\n{}{undone}", wrote.join(", "), text(&said["note"]));
            Ok(json!({ "verdict": "done", "note": note, "evidence": [
                { "name": "ruling", "verdict": "upheld", "note": note },
                { "name": "specified", "verdict": "done", "pointer": copy::head(root) }
            ] }))
        }
        "qa" | "tester" => {
            let tester = actor == "tester";
            let prompts = flag("--prompts").ok_or("--prompts <dir> is missing, and this step is an agent's")?;
            let at = here()?;
            let folder = Path::new(&at).join(&project);
            // The tester's folder is searched for tests wherever it is.
            let mut dirs = dirs.clone();
            if tester && !dirs.iter().any(|dir| journeys == *dir || journeys.starts_with(&format!("{dir}/"))) {
                dirs.push(&journeys);
            }
            let dirs = &dirs;
            // Seen live: a journey handed in without its stages crashed the loop. It is stopped, saying so.
            let Some(parts) = parts::of(&folder, &key) else {
                return Ok(json!({ "verdict": "empty", "note": format!("this {kind} has no parts to build; hand it in again with them") }));
            };
            // QA writes every missing test in one turn. Sent back, it is asked about the same parts.
            // Seen live: a test, a build and a suite run per stage took 59 of a 92 minute job, 26 stages one at a time.
            let again: Option<Vec<usize>> = latest("part").filter(|e| e["verdict"] == "again").map(|e| text(&e["pointer"]).split(',').filter_map(|n| n.parse().ok()).collect());
            let todo = again.clone().filter(|parts| !parts.is_empty()).unwrap_or_else(|| parts.missing(&folder, &key, dirs));
            if todo.is_empty() {
                return Ok(json!({ "verdict": "done", "note": format!("every {} has its test", parts.word) }));
            }
            let word = parts.word;
            // Sent back and sent back, the tests are not getting sound: the manager's, with the last reason.
            if tester && count(&name, "again") > rounds {
                let last = latest("part").map(|e| text(&e["note"])).unwrap_or_default();
                return Ok(json!({ "verdict": "unsound", "note": format!("The tests are still not sound after being sent back {rounds} times. The last reason:\n\n{last}") }));
            }
            let brief = format!("{prompts}/{workflow}/{name}.md");
            let brief = std::fs::read_to_string(&brief).map_err(|e| format!("{brief}: {e}"))?;
            let main = copy::landing(repo).map(|(_, branch)| branch).unwrap_or_else(|| "main".into());
            let list: Vec<String> = todo.iter().map(|n| format!("{word} {n}: {}", parts.texts[n - 1])).collect();
            let ask = format!(
                "Write one test for each {word} below, each with the text \"{key}: {word} N\" in its name, N being its number. \
                 Together they must fail against the code as it stands. If the code already meets every one of them, commit the honest tests and call `verdict` with `met` and why.\n\n{}",
                list.join("\n")
            );
            // Sent back, it is told why: its own last turn is the newest thing on the traveler, so nothing else says it.
            let why = again.and(latest("part")).map(|e| text(&e["note"]) + "\n\n").unwrap_or_default();
            let ask = why + &ask;
            let before = copy::head(Path::new(&at));
            let said = agent(&input, &format!("{brief}\n\n{}\n\n{ask}", message(Path::new(&at), &key, &name, &main, &evidence, session(&actor).as_deref())), &name, tools(&name), &at, session(&actor).as_deref(), &actor)?;
            let met = said["verdict"] == "met";
            let undone = if tester { tests_only(Path::new(&at), &before, &theirs, &is_theirs) } else { String::new() };
            // Where QA left its tests is kept, so a reviewer is shown what changed in them since.
            let head = Command::new("git").args(["rev-parse", "HEAD"]).current_dir(&at).output().ok().map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string()).unwrap_or_default();
            let numbers = |parts: &[usize]| parts.iter().map(usize::to_string).collect::<Vec<_>>().join(",");
            let sent = |verdict: &str, note: String, parts: &[usize]| {
                let note = note + &undone;
                json!({ "verdict": if verdict == "again" { "again" } else { "done" }, "note": note, "evidence": [
                    { "name": "specified", "verdict": "done", "pointer": head },
                    { "name": "part", "verdict": verdict, "note": note, "pointer": numbers(parts) }
                ] })
            };
            let part = |verdict: &str, note: String| sent(verdict, note, &todo);
            let named = parts.named(&folder, &key, dirs);
            let unnamed: Vec<usize> = todo.iter().copied().filter(|n| !named.contains(n)).collect();
            if !unnamed.is_empty() {
                return Ok(part("again", format!("No test names {word} {}. Write each with the text \"{key}: {word} N\" in its name, and commit with git.", numbers(&unnamed))));
            }
            // The system runs the tests itself: new tests that all pass assert nothing new, unless every part was already met.
            let ran = copy::recipe(Path::new(&at), &project, "run");
            // The tester's tests are proven sound before anyone builds to them: each fails, and fails the right way.
            if tester && ran.verdict != "done" {
                let failed = report::failures(Path::new(&ran.pointer), &key, word);
                if !failed.iter().any(|f| f.part.is_some()) {
                    return Ok(part("again", format!("The run failed and its report names no failing {word}'s test, so the tests did not run as tests: they could not be loaded, or the run broke before them. Put that right. The end of what the run printed:\n\n{}", ran.note)));
                }
                let wrong = report::unsound(&failed, &unsound);
                if !wrong.is_empty() {
                    let theirs: Vec<usize> = wrong.iter().filter_map(|f| f.part).collect();
                    return Ok(sent("again", format!("{WRONG_WAY}\n{}", report::compact(wrong, word)), &theirs));
                }
                let stages = failed.iter().filter(|f| f.part.is_some()).count();
                return Ok(part("red", format!("{stages} of {} {word}s have a test that fails because what it looks for is not built yet.", parts.texts.len())));
            }
            Ok(match (ran.verdict.as_str(), met) {
                ("done", true) => part("met", text(&said["note"])),
                ("done", false) => part(
                    "again",
                    format!("The new tests all pass already. Make them assert what is not built yet, or, if the code already meets every {word}, call `verdict` with `met` and why."),
                ),
                _ => part("red", ran.note),
            })
        }
        // The builder: one conversation with the steps before it, told what fails in a line each, and bounded.
        "builder" => {
            let prompts = flag("--prompts").ok_or("--prompts <dir> is missing, and this step is an agent's")?;
            let at = here()?;
            let root = Path::new(&at);
            let (word, all) = parts::of(&root.join(&project), &key).map_or(("stage", 0), |parts| (parts.word, parts.texts.len()));
            // A fix round is a turn that follows a failed run. What still fails is read from that run's report.
            let failed = count("run", "failed");
            let ran = visit.iter().rposition(|e| e["name"] == "run" && e["verdict"] == "failed");
            let found = latest("run_results").map(|e| report::failures(Path::new(&text(&e["pointer"])), &key, word)).filter(|found| !found.is_empty());
            let still = found.map(|found| {
                let parts = found.iter().filter(|f| f.part.is_some()).count();
                let others = match found.len() - parts {
                    0 => String::new(),
                    n => format!(", and {n} other tests"),
                };
                format!("{parts} of {all} {word}s fail{others}:\n{}", report::compact(&found, word))
            });
            let tried: Vec<String> = visit.iter().filter(|e| e["name"] == name.as_str()).enumerate().map(|(i, e)| format!("{}. ({}) {}", i + 1, text(&e["verdict"]), text(&e["note"]).chars().take(400).collect::<String>())).collect();
            let tried = format!("What each of the builder's turns said it did:\n{}", tried.join("\n"));
            if failed > rounds {
                let still = still.or(ran.map(|i| text(&visit[i]["note"]))).unwrap_or_default();
                return Ok(json!({ "verdict": "spent", "note": format!("The tests still fail after {rounds} fix rounds.\n\n{still}\n\n{tried}") }));
            }
            let role = "product_manager";
            let brief = format!("{prompts}/{workflow}/{name}.md");
            let brief = std::fs::read_to_string(&brief).map_err(|e| format!("{brief}: {e}"))?;
            let main = copy::landing(repo).map(|(_, branch)| branch).unwrap_or_else(|| "main".into());
            // The failed run's wall of output is not passed on: which stages fail, and the first lines of each.
            let mut told = evidence.clone();
            let from = evidence.len() - visit.len();
            if let (Some(i), Some(still)) = (ran, &still) {
                told[from + i]["note"] = json!(format!("{still}\n\nThis is fix round {failed} of {rounds}. Past the last, the work is taken off the builder."));
            }
            let said = message(root, &key, &name, &main, &told, session(role).as_deref());
            let before = copy::head(root);
            let mut answer = agent(&input, &format!("{brief}\n\n{said}"), &name, tools(&name), &at, session(role).as_deref(), role)?;
            let mut left = vec![];
            // Enforced, not asked: whatever the turn did under the tester's folder is undone.
            let touched: Vec<String> = copy::changed(root, &before).into_iter().filter(&is_theirs).collect();
            if !touched.is_empty() {
                copy::keep_as(root, &before, &touched, "The tester's tests put back: not the builder's to change");
                let note = format!("Refused: the tester's tests are never the builder's to change, so these were put back as they were: {}.", touched.join(", "));
                answer["note"] = json!(format!("{}\n\n{note}", text(&answer["note"])));
                left.push(json!({ "name": "tampered", "verdict": "put_back", "note": touched.join(", ") }));
            }
            // Disputes are bounded: one more than that and the two cannot settle it, so the manager does.
            if answer["verdict"] == "disputed" && count(&name, "disputed") >= disputes {
                answer["verdict"] = json!("deadlocked");
                answer["note"] = json!(format!("The builder disputes the tests again, after {disputes} disputes already answered:\n\n{}", text(&answer["note"])));
            }
            answer["evidence"] = json!(left);
            Ok(answer)
        }
        // An agent's brief is its workflow's own: `<prompts>/<workflow>/<step>.md`, with what this work is said after it.
        _ => {
            let prompts = flag("--prompts").ok_or("--prompts <dir> is missing, and this step is an agent's")?;
            let cwd = made.unwrap_or_else(|| repo.join(&project).to_string_lossy().to_string());
            let brief = format!("{prompts}/{workflow}/{name}.md");
            let brief = std::fs::read_to_string(&brief).map_err(|e| format!("{brief}: {e}"))?;
            let main = copy::landing(repo).map(|(_, branch)| branch).unwrap_or_else(|| "main".into());
            let mut said = message(Path::new(&cwd), &key, &name, &main, &evidence, session(&actor).as_deref());
            // What whoever ordered the work said of it, in their own words.
            if let Some(note) = work["traveler"]["note"].as_str().filter(|note| !note.trim().is_empty()) {
                said = format!("What was asked for, in the words of whoever asked:\n\n{note}\n\n{said}");
            }
            // Facts for a reviewer, never a rule: nothing in them fails a step.
            if actor == "reviewer" {
                let guards = flag("--guards").unwrap_or_default();
                said = [said, facts(Path::new(&cwd), &main, &guards, &dirs, &evidence)].join("\n\n");
            }
            let before = (station == factory::HOLD).then(|| copy::head(Path::new(&cwd)));
            // One who judges or sorts has a shell to look with, and leaves the checkout as it found it.
            let found = (tools(&name) == "read,bash").then(|| copy::dirty(Path::new(&cwd)));
            let mut answer = agent(&input, &format!("{brief}\n\n{said}"), &name, tools(&name), &cwd, session(&actor).as_deref(), &actor)?;
            // Done is what was left, not what was said: a step is asked once more for the file it makes.
            let makes = match (workflow.as_str(), name.as_str()) {
                ("interview", "specify") => Some(format!(".code_my_spec/journeys/{key}.yml")),
                ("interview", "plan") => Some(".code_my_spec/plan.md".to_string()),
                ("interview", "tasks") => Some(".code_my_spec/tasks.md".to_string()),
                _ => None,
            };
            let missing = |file: &String| !Path::new(&cwd).join(file).exists();
            if let Some(file) = makes.filter(|file| answer["verdict"] == "done" && missing(file)) {
                answer = agent(&input, &format!("You called `verdict` with `done`, but `{file}` is not there. Write it, commit it with git, and call `verdict` again."), &name, tools(&name), &cwd, session(&actor).as_deref(), &actor)?;
                if answer["verdict"] == "done" && missing(&file) {
                    answer = json!({ "verdict": "error", "note": format!("The step said done twice and never left `{file}`.") });
                }
            }
            let wrote = found.map(|before| copy::left_as_found(Path::new(&cwd), &before)).unwrap_or_default();
            if !wrote.is_empty() {
                answer["note"] = json!(format!("{}\n\nRefused: this step changes no file, so these were put back as they were: {}.", text(&answer["note"]), wrote.join(", ")));
            }
            // Seen live: with an interview stopped, the manager wrote the stories itself and they landed unconfirmed.
            let undone = before.map(|since| copy::put_back(Path::new(&cwd), &since, &main)).unwrap_or_default();
            if !undone.is_empty() {
                answer["note"] = json!(format!("{}\n\nRefused: story and journey files are never the manager's to change, so these were put back as they were: {}.", text(&answer["note"]), undone.join(", ")));
            }
            // Tests found to prove less than their stages say go back to the tester, by the stages named; all, if none is.
            // Seen live: a work passed 13 of 13 stages, three agreed parts not built, on tests that found only buttons.
            if let ("check", "failed", Some(parts)) = (name.as_str(), text(&answer["verdict"]).as_str(), parts::of(&Path::new(&cwd).join(&project), &key)) {
                let said = text(&answer["note"]).to_lowercase();
                let mut named: Vec<usize> = said.split(parts.word).skip(1).filter_map(|rest| rest.trim_start().split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).filter(|n| (1..=parts.texts.len()).contains(n)).collect();
                named.sort();
                named.dedup();
                let named = if named.is_empty() { (1..=parts.texts.len()).collect() } else { named };
                let note = "The reviewer finds that these tests would pass on an app that does not do what the stage says. Rewrite each to hold every claim it names.";
                answer["evidence"] = json!([{ "name": "part", "verdict": "again", "note": note, "pointer": named.iter().map(usize::to_string).collect::<Vec<_>>().join(",") }]);
            }
            // A plan, or tests, sent back twice and still failing the check is not being put right: the manager's.
            if workflow == "interview" && ["review", "check"].contains(&name.as_str()) && answer["verdict"] == "failed" && count(&name, "failed") >= 2 {
                answer["verdict"] = json!("unanswered");
            }
            // The manager taps out: it messages support and leaves its step unfinished, so the work waits where it
            // is. Support's answer comes to the manager as a message, and the manager then says what becomes of the work.
            match (station == factory::HOLD, answer["verdict"].as_str().unwrap_or_default()) {
                (true, verdict) if verdict != "done" => Ok(json!({ "messages": [{ "from": actor, "to": "support", "text": format!("About the work `{key}`: {}", text(&answer["note"])) }] })),
                // A round of questions is with the person: nothing is said, so the work waits, and the answers
                // come to the agent as a message.
                (false, "asked") => Ok(json!({})),
                _ => Ok(answer),
            }
        }
    }
}

const WRONG_WAY: &str = "These tests fail the wrong way: the test itself breaks, so it checks nothing of a page. Each must fail only because the page or control it looks for is not there yet. Put each right and commit:";

/// After a tester's turn: what it changed outside its own folder since `before` is put back, and what it left
/// uncommitted in its folder is committed. Gives what to add to its note, if anything was put back.
fn tests_only(root: &Path, before: &str, theirs: &[String], is_theirs: &dyn Fn(&String) -> bool) -> String {
    let outside: Vec<String> = copy::changed(root, before).into_iter().filter(|path| !is_theirs(path)).collect();
    copy::keep_as(root, before, &outside, "Put back: the tester changes only its tests");
    theirs.iter().for_each(|dir| copy::commit_under(root, dir, "The tester's tests, as it left them"));
    match outside.is_empty() {
        true => String::new(),
        false => format!("\n\nRefused: the tester changes only its tests, so these were put back as they were: {}.", outside.join(", ")),
    }
}

/// A file given as an answer, without the fence an agent may put round it.
fn unfenced(said: &str) -> String {
    let said = said.trim();
    let inside = said.strip_prefix("```").and_then(|rest| rest.split_once('\n')).and_then(|(_, rest)| rest.trim_end().strip_suffix("```"));
    format!("{}\n", inside.unwrap_or(said).trim_end())
}

/// The workflow the line runs where a traveler is.
fn run_of(line: &factory::Config, traveler: &Value) -> Option<String> {
    let (kind, station) = (traveler["kind"].as_str().unwrap_or_default(), traveler["station"].as_str().unwrap_or_default());
    match station == factory::HOLD {
        true => line.hold.run.clone(),
        false => line
            .routing(kind, traveler["version"].as_u64().unwrap_or(1) as u32)
            .and_then(|routing| routing.operations.iter().find(|op| op.at == station))
            .and_then(|op| op.run.clone()),
    }
}

/// The workflow a traveler is worked under where it is: whose briefs and conversations it goes by.
fn workflow_of(line: &factory::Config, traveler: &Value) -> String {
    let kind = traveler["kind"].as_str().unwrap_or_default();
    // An interview is drafted by the product manager, then made by the builders and, where CI is red on it, put
    // right by the same ones, with one set of briefs and conversations: all go by the work's own name.
    run_of(line, traveler).map(|run| if ["draft", "make", "repair"].contains(&run.as_str()) { kind.to_string() } else { run })
    .unwrap_or_else(|| kind.to_string())
}

/// A message for one of the plant's workers, as the harness's `message` hook: the role's agent reads it, in its
/// own lasting conversation, and answers. Messages are between roles, never to a work. A role that is answered
/// about a work it left waiting (the manager by support, the product manager by the person) says for itself
/// that the work's step is done, naming the work.
fn message_for(repo: &Path, project: &str, flag: &dyn Fn(&str) -> Option<String>, given: &Value) -> Result<Value, String> {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let message = &given["message"];
    // The server says which work a round of answers is for; any other message names its work in its words, if it has one.
    // Seen live: the manager, asked by a chat to put a held work right, had no shell to do it with, reached for one and crashed.
    let role = text(&message["to"]);
    let about = Some(text(&message["work"])).filter(|work| !work.is_empty()).or_else(|| copy::named(repo, &text(&message["text"])).filter(|_| role == "manager")).unwrap_or_default();
    let prompts = flag("--prompts").ok_or("--prompts <dir> is missing")?;
    let line = cms_line::line();
    let hold = line.hold.run.clone().unwrap_or_default();
    let brief = match role.as_str() {
        "support" => format!("{prompts}/answer/answer.md"),
        _ => format!("{prompts}/message/{role}.md"),
    };
    let brief = std::fs::read_to_string(&brief).map_err(|e| format!("{role} has no brief to read a message by: {brief}: {e}"))?;
    // The step a work waits at for this role: the manager's at hold, anyone else's round of questions.
    let step = if role == "manager" { hold.clone() } else { "interview".to_string() };
    let mut said = format!("A message has come for you, from {}:\n\n{}", text(&message["from"]), text(&message["text"]));
    if !about.is_empty() {
        said += &format!("\n\nIt is about the work `{about}`, and you are in that work's copy.");
    }
    if role != "support" {
        said += &format!(
            "\n\nIf this settles a work you left waiting at its `{step}` step, do what is left of that step and call `verdict` with `done`, \
             its `pointer` the work's id: the work then goes on. Call it with `asked` when you have asked the person another round, \
             and with `reply` to answer the sender and leave any work waiting."
        );
    }
    if role == "manager" {
        said += "\n\nA work held here is yours to move when you are asked to: `done` with its id as `pointer` sends it back to the step it \
                 stopped at, and `back` with its id as `pointer` sends a work held from its build back to its interview, to be talked \
                 through and specified again, your note saying what has to change.";
    }
    // The copy of the work it concerns, where there is one, is where the agent looks.
    let copy = Some(copy::root(repo, &about)).filter(|root| !about.is_empty() && root.exists());
    let in_copy = copy.is_some();
    let cwd = copy.unwrap_or_else(|| repo.join(project)).to_string_lossy().to_string();
    if role == "manager" && !in_copy {
        said += "\n\nThis message names no work that has a copy here, or more than one, so you can read files and nothing more: you have no shell this time.";
    }
    let sessions = copy::kept(repo).map(|dir| dir.join("sessions"))?;
    std::fs::create_dir_all(&sessions).map_err(|e| e.to_string())?;
    let input = json!({ "step": { "name": "message" }, "message": message }).to_string();
    // With no work's copy to be in, the manager is in the main copy, where a commit skips review: it only reads.
    let tools = match (role.as_str(), in_copy) {
        ("manager", true) => tools(&hold),
        ("manager", false) => "read",
        _ => tools("interview"),
    };
    let before = (role == "manager" && in_copy).then(|| copy::head(Path::new(&cwd)));
    let answer = agent(&input, &format!("{brief}\n\n{said}"), "message", tools, &cwd, Some(&sessions.join(format!("{role}.json"))), &role)?;
    let undone = before.map(|since| copy::put_back(Path::new(&cwd), &since, &copy::landing(repo).map(|(_, branch)| branch).unwrap_or_else(|| "main".into()))).unwrap_or_default();
    let mut note = text(&answer["note"]);
    if !undone.is_empty() {
        note += &format!("\n\nRefused: story and journey files are never the manager's to change, so these were put back as they were: {}.", undone.join(", "));
    }
    let key = [text(&answer["pointer"]), about].into_iter().find(|k| !k.is_empty());
    Ok(match (answer["verdict"].as_str().unwrap_or_default(), key) {
        ("nothing" | "asked", _) => json!({}),
        // Seen live: the answer went onto the work alone, and the chat that asked waited on a reply for an hour.
        ("done", Some(key)) if role == "manager" && message["from"] == "chat" => {
            json!({ "evidence": [{ "key": key, "name": step, "verdict": "done", "note": note }], "messages": [{ "text": note }] })
        }
        // Seen live: a journey was corrected after its hand-in, and nothing could send the work back to be specified again.
        ("back", Some(key)) if role == "manager" => {
            json!({ "evidence": [{ "key": key, "name": step, "verdict": "done", "note": note }, { "key": key, "name": "copy", "verdict": "back", "note": note }], "messages": [{ "text": note }] })
        }
        ("done", Some(key)) if role != "support" => json!({ "evidence": [{ "key": key, "name": step, "verdict": "done", "note": note }] }),
        _ => json!({ "messages": [{ "text": note }] }),
    })
}

// What each agent's step may use, as the old loop's workflow files gave them: one that judges or sorts changes nothing.
fn tools(step: &str) -> &'static str {
    match step {
        "review" | "check" | "triage" | "groom" => "read,bash",
        "interview" => "read,write,bash",
        _ => "read,edit,write,bash",
    }
}

/// The static review: what changed, changes to what keeps tests honest (`--guards`: paths, or `*suffix`),
/// tests changed after QA last wrote them, and the parts QA said were already met.
fn facts(copy: &Path, main: &str, guards: &str, tests: &[&str], evidence: &[Value]) -> String {
    let git = |args: &[&str]| Command::new("git").args(args).current_dir(copy).output().ok().map(|out| String::from_utf8_lossy(&out.stdout).trim_end().to_string()).unwrap_or_default();
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let mut facts = vec![];
    let stat = git(&["diff", "--stat", &format!("{main}...HEAD")]);
    if !stat.is_empty() {
        facts.push(format!("What changed:\n{stat}"));
    }
    let guarded: Vec<String> = git(&["diff", "--name-only", &format!("{main}...HEAD")])
        .lines()
        .filter(|path| guards.split(',').filter(|g| !g.is_empty()).any(|g| match g.strip_prefix('*') {
            Some(suffix) => path.ends_with(suffix),
            None => *path == g || path.starts_with(&format!("{g}/")),
        }))
        .map(|path| format!("- {path}"))
        .collect();
    if !guarded.is_empty() {
        facts.push(format!("Changes to the test boundary and its guards:\n{}\n\nA reviewer should look at each of these, since they are what keep tests honest.", guarded.join("\n")));
    }
    if let Some(at) = evidence.iter().rev().find(|e| e["name"] == "specified").map(|e| text(&e["pointer"])) {
        let changed = git(&[&["diff", "--stat", &at, "HEAD", "--"], tests].concat());
        if !changed.is_empty() {
            facts.push(format!("Tests changed after QA last wrote them:\n{changed}"));
        }
    }
    let named = |name: &str| evidence.iter().filter(|e| e["name"] == name).map(|e| format!("- {}: {}", text(&e["verdict"]), text(&e["note"]).lines().next().unwrap_or_default())).collect::<Vec<_>>();
    if !named("tampered").is_empty() {
        facts.push(format!("The builder changed the tester's tests, and the line put them back:\n{}", named("tampered").join("\n")));
    }
    let met: Vec<String> = evidence.iter().filter(|e| e["name"] == "part" && e["verdict"] == "met").map(|e| text(&e["note"])).collect();
    if !met.is_empty() {
        facts.push(format!("Criteria QA said were already met:\n{}", met.join("\n")));
    }
    facts.join("\n\n")
}

/// What the agent is told after its brief: what sent the work back to it, the work's own file so it never
/// goes looking among its neighbours', and how the brief's words map to this line's.
fn message(copy: &Path, key: &str, step: &str, main: &str, evidence: &[Value], session: Option<&Path>) -> String {
    let text = |value: &Value| value.as_str().unwrap_or_default().to_string();
    let mut said = vec![];
    // The latest thing that did not pass, if it is newer than this step's own last turn.
    let failed = evidence.iter().rev().take_while(|e| e["name"] != step).find(|e| {
        let verdict = text(&e["verdict"]);
        e["name"] != "arrived" && !verdict.is_empty() && verdict != "done" && !text(&e["note"]).is_empty()
    });
    // What the manager said of the work when it sent it back, if that is newer than this step's own last turn.
    let hold = cms_line::line().hold.run.unwrap_or_default();
    if let Some(e) = evidence.iter().rev().take_while(|e| e["name"] != step).find(|e| e["name"] == hold.as_str() && e["verdict"] == "done" && !text(&e["note"]).is_empty()) {
        said.push(format!("The manager sent this work back to you with a note:\n\n{}", text(&e["note"])));
    }
    if let Some(e) = evidence.iter().rev().find(|e| e["name"] == "interview" && e["verdict"] == "done" && !text(&e["note"]).is_empty()).filter(|_| step == "specify") {
        said.push(format!("What was agreed with the person:\n\n{}", text(&e["note"])));
    }
    if let Some(e) = failed {
        said.push(format!("The {} step ended `{}`:\n\n{}", text(&e["name"]), text(&e["verdict"]), text(&e["note"])));
    }
    // Seen live: agents shown criteria alone went to the story files for the story, and built a neighbour's.
    let own = [".code_my_spec/journeys", ".code_my_spec/stories", "stories", "issues"]
        .iter()
        .flat_map(|dir| ["yml", "md"].map(|ext| format!("{dir}/{key}.{ext}")))
        .find_map(|path| std::fs::read_to_string(copy.join(&path)).ok().map(|file| (path, file)));
    match own {
        // The work's own text, once: an agent carrying on has it.
        Some(_) if session.is_some_and(Path::exists) && !["product_manager", "architect", "manager"].iter().any(|a| session.is_some_and(|s| s.ends_with(format!("{a}.json")))) => said.push(format!("This work is `{key}`, as before.")),
        Some((path, file)) => said.push(format!("This work is `{key}`. Its own file, `{path}`, and no other's:\n\n{}", file.trim_end())),
        None => said.push(format!("This work is `{key}`.")),
    }
    said.push(format!(
        "The main branch is `{main}`: review and diff against it. You are in the work's own copy, on its own branch.\n\n\
         Where your brief says pass, that is the verdict `done`; fail is `failed` with your note. Never `git add -f` a path \
         .gitignore names."
    ));
    said.join("\n\n")
}

/// One of the machine's `most` places for a heavy step, waited for: the lock goes when the process does.
fn turn(dir: &Path, most: usize) -> Option<std::fs::File> {
    loop {
        for n in 0..most {
            let file = std::fs::File::create(dir.join(format!("cms-recipe-{n}.lock"))).ok()?;
            if file.try_lock().is_ok() {
                return Some(file);
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(2));
    }
}

// An agent's step: `linehand step` in the copy, given the same work, its answer passed on.
// One that stops without its verdict is asked for it once more, in the same conversation.
fn agent(input: &str, brief: &str, step: &str, tools: &str, cwd: &str, session: Option<&Path>, role: &str) -> Result<Value, String> {
    let said = match agent_once(input, brief, step, tools, cwd, session, role) {
        Err(why) if session.is_some() && (why.contains("without a verdict") || why.contains("gave no verdict")) => {
            agent_once(input, "You stopped before calling `verdict`. Change nothing more: call `verdict` now, for the step you were on.", step, tools, cwd, session, role)
        }
        said => said,
    }?;
    if let Some(at) = session.and_then(transcript) {
        let _ = TRANSCRIPT.set(at);
    }
    Ok(said)
}

/// The transcript of the agent this step spent, for the step's record on the traveler. A step is one process.
static TRANSCRIPT: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Claude's own transcript of the conversation kept in `session`: a file named for the session's id. The id alone
/// where there is no such file.
fn transcript(session: &Path) -> Option<String> {
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(session).ok()?).ok()?;
    let id = kept["provider"]["id"].as_str().or(kept["provider"]["agent"].as_str())?;
    let claude = std::env::var("CLAUDE_CONFIG_DIR").map(std::path::PathBuf::from).or_else(|_| std::env::var("HOME").map(|home| Path::new(&home).join(".claude"))).ok()?;
    let file = std::fs::read_dir(claude.join("projects")).into_iter().flatten().flatten().map(|dir| dir.path().join(format!("{id}.jsonl"))).find(|file| file.exists());
    Some(file.map_or(id.to_string(), |file| file.to_string_lossy().into_owned()))
}

fn agent_once(input: &str, brief: &str, step: &str, tools: &str, cwd: &str, session: Option<&Path>, role: &str) -> Result<Value, String> {
    // The agent runs in this process, through the linehand crate. LINEHAND_BIN (or ALLOY_BIN, its older name) runs
    // a `linehand` program instead: a stand-in for a test, or another build of the runner.
    let bin = std::env::var("LINEHAND_BIN").or_else(|_| std::env::var("ALLOY_BIN")).ok();
    // linehand reads the brief from a folder, by the step's name.
    let dir = std::env::temp_dir().join(format!("cms-step-{}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Seen live: an interview found no `ask_questions` among its tools, asked nothing, and its stubs landed unconfirmed.
    // A story is built only when the product manager orders it: nothing does so for it.
    // Seen live: asked to rework four landed journeys, it edited their files, was refused the queue, and stopped with nothing ordered.
    let brief = match role == "product_manager" {
        true => format!("{brief}\n\nWrite story stubs as above, but nothing orders a story for you: a journey is built whole, straight from its stages, and its stories stay written down as the record of what was asked. So put the rules a stage must keep (what is refused, what is never allowed) in that stage's `done_when`. Order a story to be specified and built on its own (`create_queue_entry` with kind `story` and its file's name, inside `run_script`) only when the person asks for that one thing by itself, or it is too involved to settle in its journey's one conversation. Most stories are never ordered. A journey is not ordered by its landing either, and the server gives one out only when its file is on main: you are told when this work has landed, and you queue each journey then (`create_queue_entry` with kind `journey` and its file's name), in the order they should be built, each `after` the one before. A journey that has landed is never built again under its own name: when a landed journey must change, write the change as a new journey file under a new name, holding the stages that change, and queue that."),
        false => brief.to_string(),
    };
    let brief = brief.as_str();
    let brief = match cms_line::role_tools(role).iter().any(|t| t == "run_script") {
        true => format!("{brief}\n\nThe server's tools your brief names that are not among your own (`ask_questions`, and the issue and queue tools) are called inside `run_script`; `tool_docs` shows each."),
        false => brief.to_string(),
    };
    std::fs::write(dir.join(format!("{step}.md")), brief).map_err(|e| e.to_string())?;
    // What the agent did, kept where whoever runs the line says: `<CMS_STEP_LOGS>/<step>-<pid>.log`.
    let log = std::env::var("CMS_STEP_LOGS").ok().map(|logs| Path::new(&logs).join(format!("{step}-{}.log", std::process::id())));
    let (file, log) = log
        .and_then(|path| match std::fs::File::create(&path) {
            Ok(file) => Some((file, path)),
            Err(e) => {
                eprintln!("{}: {e}", path.display());
                None
            }
        })
        .unzip();
    let to: Box<dyn Write + Send> = match file {
        Some(file) => Box::new(file),
        None => Box::new(std::io::stderr()),
    };
    // Seen live: four builders side by side, and one's `pkill -f 'mix test'` ended the others' runs.
    let shims = std::env::temp_dir().join("cms-step-shims");
    let _ = std::fs::create_dir_all(&shims);
    for name in ["pkill", "killall"] {
        use std::os::unix::fs::PermissionsExt;
        let refuse = "#!/bin/sh\necho 'Refused: other works are being built on this machine, and a kill by name ends their runs too. Stop only what you started, by its process id: kill <pid>.' >&2\nexit 1\n";
        let _ = std::fs::write(shims.join(name), refuse).and_then(|()| std::fs::set_permissions(shims.join(name), std::fs::Permissions::from_mode(0o755)));
    }
    std::env::set_var("PATH", format!("{}:{}", shims.display(), std::env::var("PATH").unwrap_or_default()));
    // The step may name its model; otherwise linehand's own.
    let model = serde_json::from_str::<Value>(input).ok().and_then(|work| work["step"]["model"].as_str().map(str::to_string)).filter(|model| !model.is_empty());
    let mut mcp: Option<(String, String)> = None;
    // A signed-in plant's agents have the server's own tools, as the plant: the harness gives the address and a
    // fresh token in the environment, and the file names them only as variables, so no token is written down.
    let allowed = cms_line::role_tools(role);
    if std::env::var("FACTORY_SERVER").is_ok() && std::env::var("FACTORY_TOKEN").is_ok() && !allowed.is_empty() {
        let args: Vec<String> = std::env::args().collect();
        let flag = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();
        let mut headers = json!({ "Authorization": "Bearer ${FACTORY_TOKEN}" });
        if let Some(project) = flag("--project-id") {
            headers["X-Project-ID"] = json!(project);
        }
        let url = format!("${{FACTORY_SERVER}}{}", flag("--mcp").unwrap_or_else(|| "/mcp/harness".into()));
        let config = dir.join("mcp.json");
        std::fs::write(&config, json!({ "mcpServers": { "codemyspec": { "url": url, "headers": headers } } }).to_string()).map_err(|e| e.to_string())?;
        mcp = Some((config.to_string_lossy().into_owned(), allowed.join(",")));
    }
    let Some(linehand) = bin else {
        let how = linehand::step::Step {
            prompts: dir.to_string_lossy().into_owned(),
            cwd: Some(cwd.to_string()),
            model,
            // 200 turns: 25 ran out before a coder changed a line.
            max_turns: 200,
            unrestricted: true,
            tools: tools.to_string(),
            session: session.map(|file| file.to_string_lossy().into_owned()),
            mcp_config: mcp.as_ref().map(|(config, _)| config.clone()),
            mcp_tools: mcp.map(|(_, only)| only),
            ..Default::default()
        };
        let mut to = to;
        let out = serde_json::from_str::<Value>(input).map_err(|e| format!("the work is not JSON: {e}")).and_then(|work| linehand::step::step(&how, &work, &mut to));
        let _ = std::fs::remove_dir_all(&dir);
        let kept = log.map(|path| format!(" (its log: {})", path.display())).unwrap_or_default();
        return out.map_err(|why| format!("linehand: {}{kept}", hide_secrets(&why)));
    };
    let mut command = Command::new(&linehand);
    command.args(["step", "--prompts", &dir.to_string_lossy(), "--cwd", cwd, "--max-turns", "200", "--unrestricted", "--tools", tools]);
    if let Some(file) = session {
        command.arg("--session").arg(file);
    }
    if let Some(model) = &model {
        command.args(["--model", model]);
    }
    if let Some((config, only)) = &mcp {
        command.arg("--mcp-config").arg(config).arg("--mcp-tools").arg(only);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{linehand}: {e}"))?;
    // Read as it is written: linehand would wait on a full pipe.
    let stderr = child.stderr.take();
    let wrote = std::thread::spawn(move || stderr.map(|from| pass_on(from, to)).unwrap_or_default());
    let _ = child.stdin.take().map(|mut stdin| stdin.write_all(input.as_bytes()));
    let out = child.wait_with_output().map_err(|e| format!("{linehand}: {e}"));
    let wrote = wrote.join().unwrap_or_default();
    let _ = std::fs::remove_dir_all(&dir);
    let out = out?;
    if !out.status.success() {
        let kept = log.map(|path| format!(" (its log: {})", path.display())).unwrap_or_default();
        // Hidden before it is cut, so no part of a secret is left at the cut.
        let said = match copy::tail(&hide_secrets(wrote.trim())) {
            end if end.is_empty() => "It printed nothing on stderr.".to_string(),
            end => format!("The end of its stderr:\n{end}"),
        };
        return Err(format!("{linehand} ended with {}{kept}. {said}", out.status));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("{linehand} did not print JSON: {e}"))
}

/// Copies all of `from` to `to`, and gives back its end. One that cannot be written to is read to its end all the same.
fn pass_on(mut from: impl Read, mut to: impl Write) -> String {
    const KEPT: usize = 64 * 1024;
    let mut end: Vec<u8> = vec![];
    let mut buf = [0u8; 8192];
    loop {
        match from.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let _ = to.write_all(&buf[..n]);
                end.extend_from_slice(&buf[..n]);
                end.drain(..end.len().saturating_sub(KEPT));
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&end).into_owned()
}

/// `text` without the values of the environment's secrets: a note goes to the server and to other agents.
fn hide_secrets(text: &str) -> String {
    let secret = |name: &str| ["TOKEN", "KEY", "SECRET", "PASSWORD"].iter().any(|word| name.to_uppercase().contains(word));
    let mut secrets: Vec<(String, String)> = std::env::vars_os()
        .filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
        .filter(|(name, value)| secret(name) && value.len() >= 6)
        .collect();
    // The longest first: one may begin with another.
    secrets.sort_by_key(|(_, value)| std::cmp::Reverse(value.len()));
    secrets.iter().fold(text.to_string(), |text, (name, value)| text.replace(value.as_str(), &format!("<{name}>")))
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_heavy_step_past_the_machines_places_waits_for_one() {
        let dir = std::env::temp_dir().join(format!("cms-turn-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (first, _second) = (super::turn(&dir, 2), super::turn(&dir, 2));
        let (told, hears) = std::sync::mpsc::channel();
        let at = dir.clone();
        std::thread::spawn(move || told.send(super::turn(&at, 2).is_some()));
        assert!(hears.recv_timeout(std::time::Duration::from_millis(300)).is_err(), "a third was let in");
        drop(first);
        assert!(hears.recv_timeout(std::time::Duration::from_secs(5)).unwrap());
    }
}
