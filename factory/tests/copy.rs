//! The copy code against real git and real `just`, in throwaway repositories.
use cms_line::copy::*;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(dir: &Path, program: &str, args: &[&str]) -> String {
    let out = Command::new(program).args(args).current_dir(dir).output().unwrap();
    assert!(out.status.success(), "{program} {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(dir: &Path, path: &str, content: &str) {
    let file = dir.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, content).unwrap();
}

fn commit(dir: &Path, message: &str) {
    run(dir, "git", &["add", "-A"]);
    run(dir, "git", &["-c", "user.name=t", "-c", "user.email=t@example.com", "commit", "-q", "-m", message]);
}

const JUSTFILE: &str = "copy-setup:\n    touch .set-up\n    echo setup >> ../setups\ncopy-teardown:\n    echo torn >> ../teardowns\ncertify dir:\n    test ! -f broken\n    echo ok > {{dir}}/result\n";

/// A project with a remote: `<tmp>/app` on branch main, pushing to `<tmp>/remote.git`.
fn project(name: &str) -> PathBuf {
    let tmp = std::env::temp_dir().join(format!("cms-line-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let app = tmp.join("app");
    std::fs::create_dir_all(&app).unwrap();
    run(&tmp, "git", &["init", "-q", "--bare", "remote.git"]);
    run(&app, "git", &["init", "-q", "-b", "main"]);
    run(&app, "git", &["config", "user.name", "t"]);
    run(&app, "git", &["config", "user.email", "t@example.com"]);
    write(&app, "justfile", JUSTFILE);
    write(&app, ".gitignore", ".set-up\n");
    write(&app, "stories/pay.yml", "title: pay\n");
    commit(&app, "start");
    run(&app, "git", &["remote", "add", "origin", "../remote.git"]);
    run(&app, "git", &["push", "-q", "origin", "main:dev"]);
    app
}

fn push() -> Push {
    Push::default()
}

fn lines(path: PathBuf) -> usize {
    std::fs::read_to_string(path).map(|s| s.lines().count()).unwrap_or(0)
}

#[test]
fn a_copy_is_made_once_set_up_and_found_again() {
    let app = project("own");
    let made = own(&app, "story", "pay", ".", &push());
    assert_eq!(made.verdict, "done", "{}", made.note);
    let copy = PathBuf::from(&made.pointer);
    assert_eq!(copy, root(&app, "pay"));
    assert!(copy.join(".set-up").exists());
    assert_eq!(run(&copy, "git", &["rev-parse", "--abbrev-ref", "HEAD"]), "story/pay");

    // Asked again, as a visit back from hold asks: the same copy, not set up a second time.
    assert_eq!(own(&app, "story", "pay", ".", &push()), made);
    assert_eq!(lines(app.parent().unwrap().join("setups")), 1);

    // Main moved: the copy found again takes it in, and is set up again for what main brought.
    write(&app, "lib.txt", "from main\n");
    commit(&app, "main moves");
    assert_eq!(own(&app, "story", "pay", ".", &push()).verdict, "done");
    assert!(copy.join("lib.txt").exists());
    assert_eq!(lines(app.parent().unwrap().join("setups")), 2);
}

#[test]
fn a_copy_whose_setup_fails_is_taken_away_and_one_cut_short_is_made_afresh() {
    let app = project("setup");
    write(&app, "justfile", "copy-setup:\n    echo no database >&2\n    exit 3\n");
    commit(&app, "a setup that fails");
    let failed = own(&app, "story", "pay", ".", &push());
    assert_eq!(failed.verdict, "error");
    assert!(failed.note.contains("`just copy-setup` failed") && failed.note.contains("no database"), "{}", failed.note);
    assert!(!root(&app, "pay").exists(), "a half-made copy was left");
    assert!(run(&app, "git", &["branch", "--list", "story/pay"]).is_empty());

    // No recipe at all is said in so many words.
    write(&app, "justfile", "other:\n    true\n");
    commit(&app, "no setup recipe");
    assert!(own(&app, "story", "pay", ".", &push()).note.contains("this project has no copy-setup recipe"));

    // Cut short by a restart: the worktree is there, its mark too. It is not reused.
    write(&app, "justfile", JUSTFILE);
    commit(&app, "setup works");
    let copy = root(&app, "pay");
    run(&app, "git", &["worktree", "add", "-q", "-b", "story/pay", copy.to_str().unwrap()]);
    let common = PathBuf::from(run(&app, "git", &["rev-parse", "--path-format=absolute", "--git-common-dir"]));
    std::fs::create_dir_all(common.join("factory")).unwrap();
    std::fs::write(common.join("factory/pay.copying"), "").unwrap();
    assert!(!copy.join(".set-up").exists());
    assert_eq!(own(&app, "story", "pay", ".", &push()).verdict, "done");
    assert!(copy.join(".set-up").exists());
}

#[test]
fn a_copy_that_conflicts_with_main_is_kept_for_its_agent_to_merge() {
    let app = project("conflict");
    let copy = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    write(&copy, "page.txt", "the work's\n");
    commit(&copy, "work");
    write(&app, "page.txt", "main's\n");
    commit(&app, "main");

    let found = own(&app, "story", "pay", ".", &push());
    assert_eq!(found.verdict, "conflicted");
    assert!(found.note.contains("conflicting files: page.txt"), "{}", found.note);
    assert!(run(&copy, "git", &["status", "--short"]).is_empty(), "the failed merge was not aborted");
}

#[test]
fn certify_checks_what_would_land_and_keeps_what_it_found_by_tree() {
    let app = project("certify");
    let copy = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    let passed = certify(&copy, ".");
    assert_eq!(passed.verdict, "done", "{}", passed.note);
    assert_eq!(std::fs::read_to_string(Path::new(&passed.pointer).join("result")).unwrap().trim(), "ok");

    // Main breaks it: certify merges main first, so the failure is found before landing.
    write(&app, "broken", "");
    commit(&app, "main breaks certify");
    let failed = certify(&copy, ".");
    assert_eq!(failed.verdict, "failed");
    assert_ne!(failed.pointer, passed.pointer, "a different tree keeps its results apart");

    // A project with no demo has none, and that is no failure.
    assert_eq!(demo(&copy, ".").verdict, "done");
}

#[test]
fn a_recipe_stopped_from_outside_is_run_again_and_never_counts_as_passed() {
    let app = project("stopped");
    let told = "echo '[notice] SIGTERM received - shutting down'";
    write(&app, "justfile", &format!("once dir:\n    echo ran >> ../once\n    @date +%N > {{{{dir}}}}/$(wc -l < ../once | tr -d ' ').json\n    @test $(wc -l < ../once) -gt 1 || {told}\nalways dir:\n    echo ran >> ../always\n    @{told}\nslow dir:\n    echo ran >> ../slow\n    @{told}\n    @echo 'ci: the journey step timed out after 600s and was killed'; exit 124\n"));
    commit(&app, "recipes");
    assert_eq!(recipe(&app, ".", "once").verdict, "done");
    assert_eq!(lines(app.join("../once")), 2);
    // What the stopped run left is gone, and so is the last run's when it is run again at the same tree.
    let left = |out: &Outcome| std::fs::read_dir(&out.pointer).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect::<Vec<_>>();
    assert_eq!(left(&recipe(&app, ".", "once")), ["3.json"]);
    let out = recipe(&app, ".", "always");
    assert_eq!((out.verdict.as_str(), lines(app.join("../always"))), ("failed", 3));
    assert!(out.note.contains("stopped from outside"), "{}", out.note);
    // Its own time limit is no outsider: it failed, once.
    let out = recipe(&app, ".", "slow");
    assert_eq!((out.verdict.as_str(), lines(app.join("../slow"))), ("failed", 1));
}

#[test]
fn a_work_lands_as_one_merge_is_pushed_and_its_copy_is_taken_away() {
    let app = project("promote");
    let copy = PathBuf::from(own(&app, "journey", "bid", ".", &push()).pointer);
    write(&copy, "bid.txt", "bids\n");
    // A story file the work changed, and one it added: neither is its to land.
    write(&copy, "stories/pay.yml", "title: changed by the coder\n");
    write(&copy, ".code_my_spec/journeys/new.yml", "title: invented\n");
    commit(&copy, "bidding");

    let landed = promote(&copy, "bid", &push(), &["Demo-Approved: bid".to_string()], false);
    assert_eq!((landed.verdict.as_str(), landed.note.as_str()), ("done", ""));
    assert_eq!(run(&app, "git", &["rev-parse", "HEAD"]), landed.pointer);
    assert!(app.join("bid.txt").exists());
    assert_eq!(std::fs::read_to_string(app.join("stories/pay.yml")).unwrap(), "title: pay\n");
    assert!(!app.join(".code_my_spec/journeys/new.yml").exists());
    let message = run(&app, "git", &["log", "-1", "--format=%B"]);
    assert!(message.starts_with("Merge bid") && message.contains("Demo-Approved: bid"), "{message}");
    assert_eq!(run(&app, "git", &["rev-list", "--parents", "-1", "HEAD"]).split(' ').count(), 3, "not a merge commit");
    assert_eq!(run(&app, "git", &["ls-remote", "origin", "dev"]).split_whitespace().next(), Some(landed.pointer.as_str()));

    let gone = remove(&app, "journey", "bid", ".");
    assert_eq!((gone.verdict.as_str(), gone.note.as_str()), ("done", ""));
    assert!(!copy.exists());
    assert!(run(&app, "git", &["branch", "--list", "journey/bid"]).is_empty());
    assert_eq!(lines(app.parent().unwrap().join("teardowns")), 1);

    // A folder left where the copy was is not the copy: a red after landing is fixed in a fresh one.
    std::fs::create_dir_all(copy.join("_build")).unwrap();
    let again = own(&app, "journey", "bid", ".", &push());
    assert_eq!((again.verdict.as_str(), again.note.as_str()), ("done", ""));
    assert!(copy.join("bid.txt").exists());
}

#[test]
fn the_product_managers_own_work_lands_its_story_files() {
    let app = project("product");
    let copy = PathBuf::from(own(&app, "specify", "pay", ".", &push()).pointer);
    write(&copy, "stories/pay.yml", "title: pay by card\n");
    commit(&copy, "specified");
    // Its plan is its own paper: it stays on the branch, so the next work's plan never meets it on main.
    write(&copy, ".code_my_spec/plan.md", "pay's plan\n");
    commit(&copy, "planned");
    assert_eq!(promote(&copy, "pay", &push(), &[], true).verdict, "done");
    assert_eq!(std::fs::read_to_string(app.join("stories/pay.yml")).unwrap(), "title: pay by card\n");
    assert!(!app.join(".code_my_spec/plan.md").exists());
}

#[test]
fn a_work_that_does_not_merge_is_sent_back_and_a_blocked_main_copy_is_not_the_works_fault() {
    let app = project("refused");
    let copy = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    write(&copy, "page.txt", "the work's\n");
    commit(&copy, "work");
    write(&app, "page.txt", "main's\n");
    commit(&app, "main");
    let before = run(&app, "git", &["rev-parse", "HEAD"]);

    let refused = promote(&copy, "pay", &push(), &[], false);
    assert_eq!(refused.verdict, "refused");
    assert!(refused.note.contains("Merge the main copy's branch into yours"), "{}", refused.note);
    assert_eq!(run(&app, "git", &["rev-parse", "HEAD"]), before);
    assert!(run(&app, "git", &["status", "--short"]).is_empty(), "the main copy was left mid-merge");

    // Something staged in the main copy stops every merge there: the coder cannot fix that.
    write(&app, "left.txt", "staged by a stop\n");
    run(&app, "git", &["add", "left.txt"]);
    let blocked = promote(&copy, "pay", &push(), &[], false);
    assert_eq!(blocked.verdict, "conflicted");
    assert!(blocked.note.contains("blocked on the main copy, not on this work") && blocked.note.contains("left.txt"), "{}", blocked.note);
}

#[test]
fn a_push_that_fails_never_holds_the_landing() {
    let app = project("push");
    let copy = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    write(&copy, "pay.txt", "pays\n");
    commit(&copy, "work");
    run(&app, "git", &["remote", "set-url", "--push", "origin", "/nowhere/at/all.git"]);

    let landed = promote(&copy, "pay", &push(), &[], false);
    assert_eq!(landed.verdict, "done");
    assert!(landed.note.starts_with("Landed, but the push to origin dev failed"), "{}", landed.note);
    assert!(app.join("pay.txt").exists());
}

#[test]
fn story_files_are_told_from_other_files() {
    for path in ["stories/pay.yml", ".code_my_spec/stories/pay.yml", ".code_my_spec/journeys/bid.yml", "apps/web/stories/pay.yml"] {
        assert!(is_story_file(path), "{path}");
    }
    for path in ["stories/deep/pay.yml", "stories/pay.md", "journeys/bid.yml", "lib/stories.yml", "pay.yml"] {
        assert!(!is_story_file(path), "{path}");
    }
}

#[test]
fn a_storys_latch_is_the_one_change_to_its_file_that_lands() {
    let app = project("latch");
    write(&app, "justfile", &format!("{JUSTFILE}\nlatch what name:\n    echo 'latched: true' >> stories/{{{{name}}}}.yml\n"));
    commit(&app, "a latch recipe");
    let copy = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    latch(&copy, ".", "pay");
    assert_eq!(run(&copy, "git", &["log", "-1", "--format=%s"]), "latch pay");
    // The coder changes the story file too: that is not its to land, and the latch is.
    write(&copy, "stories/pay.yml", "title: changed by the coder\nlatched: true\n");
    write(&copy, "pay.txt", "pays\n");
    commit(&copy, "built");

    assert_eq!(promote(&copy, "pay", &push(), &[], false).verdict, "done");
    assert_eq!(std::fs::read_to_string(app.join("stories/pay.yml")).unwrap(), "title: pay\nlatched: true\n");
    // A project with no latch recipe, or a work with no story file, is left as it is.
    latch(&app, ".", "nothing");
}

// One request read off `stream` (its head and body), answered with `reply` as JSON.
fn serve(stream: &mut std::net::TcpStream, reply: &str) -> String {
    use std::io::{Read, Write};
    let (mut seen, mut chunk) = (vec![], [0u8; 4096]);
    loop {
        let n = stream.read(&mut chunk).unwrap();
        seen.extend_from_slice(&chunk[..n]);
        let text = String::from_utf8_lossy(&seen).to_string();
        let Some((head, body)) = text.split_once("\r\n\r\n") else { continue };
        let length: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ").map(|n| n.trim().parse().unwrap())).unwrap_or(0);
        // curl waits for a go-ahead before a large body.
        if head.contains("Expect: 100-continue") && body.is_empty() && n > 0 && length > 0 {
            stream.write_all(b"HTTP/1.1 100 Continue\r\n\r\n").unwrap();
        }
        if body.len() >= length {
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}", reply.len()).unwrap();
            return text;
        }
    }
}

#[test]
fn what_a_recipe_left_as_evidence_is_sent_to_the_server_and_deleted() {
    let tmp = std::env::temp_dir().join(format!("cms-upload-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let dir = tmp.join(".code_my_spec/evidence");
    std::fs::create_dir_all(dir.join("g1")).unwrap();
    std::fs::write(dir.join("g1.sarif"), "{\"version\": \"2.1.0\"}").unwrap();
    std::fs::write(dir.join("g1/shot.png"), "png").unwrap();
    std::fs::write(dir.join("notes.txt"), "not evidence").unwrap();

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let server = format!("http://{}", listener.local_addr().unwrap());
    let put = format!("{server}/bucket/g1/shot.png");
    let book = std::thread::spawn(move || {
        let reply = serde_json::json!({ "stored": [{ "name": "g1.sarif", "guid": "g1" }], "refused": [], "puts": { "g1/shot.png": put } }).to_string();
        let posted = serve(&mut listener.accept().unwrap().0, &reply);
        let sent = serve(&mut listener.accept().unwrap().0, "");
        (posted, sent)
    });
    cms_line::copy::upload(&tmp, ".", &server, "the-token", "p1");
    let (posted, sent) = book.join().unwrap();

    assert!(posted.starts_with("POST /api/evidence ") && posted.contains("Authorization: Bearer the-token"), "{posted}");
    let body: serde_json::Value = serde_json::from_str(posted.split_once("\r\n\r\n").unwrap().1).unwrap();
    assert_eq!(body, serde_json::json!({ "project_id": "p1", "files": [{ "name": "g1.sarif", "content": "{\"version\": \"2.1.0\"}" }], "screenshots": ["g1/shot.png"] }));
    // The picture goes where the server signed for it, with no credential.
    assert!(sent.starts_with("PUT /bucket/g1/shot.png ") && sent.ends_with("png") && !sent.contains("Authorization"), "{sent}");
    assert!(!dir.join("g1.sarif").exists() && !dir.join("g1/shot.png").exists() && dir.join("notes.txt").exists());
}

#[test]
fn a_demo_shows_something_only_with_a_picture_or_a_recording_in_its_folder() {
    let tmp = std::env::temp_dir().join(format!("cms-shows-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(tmp.join("videos")).unwrap();
    std::fs::write(tmp.join("demo.sarif"), "{}").unwrap();
    assert!(!cms_line::copy::shows(&tmp));
    std::fs::write(tmp.join("videos/stage-1.webm"), "x").unwrap();
    assert!(cms_line::copy::shows(&tmp));
}

#[test]
fn a_turn_that_may_change_nothing_leaves_the_checkout_as_it_found_it() {
    let app = project("as-found");
    let app = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    write(&app, "notes.txt", "there before the turn\n");
    let before = cms_line::copy::dirty(&app);
    write(&app, "stories/pay.yml", "title: pay, rewritten in passing\n");
    write(&app, "lib/fix.ex", "a fix written where it does not belong\n");
    let mut undone = cms_line::copy::left_as_found(&app, &before);
    undone.sort();
    assert_eq!(undone, ["lib/fix.ex", "stories/pay.yml"]);
    assert_eq!(std::fs::read_to_string(app.join("stories/pay.yml")).unwrap(), "title: pay\n");
    assert!(!app.join("lib/fix.ex").exists());
    // What was already uncommitted before the turn is not this turn's, and stays.
    assert_eq!(std::fs::read_to_string(app.join("notes.txt")).unwrap(), "there before the turn\n");
}

#[test]
fn story_files_changed_since_a_commit_are_put_back_and_nothing_else_is() {
    let app = project("put-back");
    let app = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    let since = head(&app);
    write(&app, "stories/pay.yml", "title: pay, as the manager would have it\n");
    write(&app, "lib/fix.ex", "fixed\n");
    commit(&app, "committed by the manager");
    write(&app, "stories/new.yml", "title: made up\n");
    write(&app, ".code_my_spec/journeys/buy.yml", "title: uncommitted\n");
    let mut undone = put_back(&app, &since, "main");
    undone.sort();
    assert_eq!(undone, [".code_my_spec/journeys/buy.yml", "stories/new.yml", "stories/pay.yml"]);
    assert_eq!(std::fs::read_to_string(app.join("stories/pay.yml")).unwrap(), "title: pay\n");
    assert!(!app.join("stories/new.yml").exists() && !app.join(".code_my_spec/journeys/buy.yml").exists());
    assert_eq!(std::fs::read_to_string(app.join("lib/fix.ex")).unwrap(), "fixed\n");
    assert!(run(&app, "git", &["status", "--porcelain"]).is_empty());
    assert!(put_back(&app, &head(&app), "main").is_empty());
}

#[test]
fn what_a_turn_changed_in_anothers_folder_is_put_back_committed_or_not() {
    let app = project("keep-as");
    let app = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    write(&app, "test/journeys/pay.spec.ts", "the tester's test\n");
    write(&app, "test/journeys/steps.ts", "the tester's helper\n");
    commit(&app, "the tester's tests");
    let before = head(&app);
    // The builder's turn: one test weakened and committed, one deleted, one of its own added there, and its real work.
    write(&app, "test/journeys/pay.spec.ts", "weakened\n");
    write(&app, "lib/pay.ex", "built\n");
    commit(&app, "built");
    std::fs::remove_file(app.join("test/journeys/steps.ts")).unwrap();
    write(&app, "test/journeys/easy.spec.ts", "a test of the builder's own\n");
    let theirs: Vec<String> = changed(&app, &before).into_iter().filter(|path| path.starts_with("test/journeys/")).collect();
    assert_eq!(theirs, ["test/journeys/pay.spec.ts", "test/journeys/steps.ts", "test/journeys/easy.spec.ts"]);
    keep_as(&app, &before, &theirs, "The tester's tests put back");
    assert_eq!(std::fs::read_to_string(app.join("test/journeys/pay.spec.ts")).unwrap(), "the tester's test\n");
    assert_eq!(std::fs::read_to_string(app.join("test/journeys/steps.ts")).unwrap(), "the tester's helper\n");
    assert!(!app.join("test/journeys/easy.spec.ts").exists());
    // The work itself stays, nothing is left uncommitted, and the folder is as it was.
    assert_eq!(std::fs::read_to_string(app.join("lib/pay.ex")).unwrap(), "built\n");
    assert!(run(&app, "git", &["status", "--porcelain"]).is_empty());
    assert!(run(&app, "git", &["diff", "--name-only", &before, "--", "test/journeys"]).is_empty());

    // What a tester left uncommitted in its own folder is committed for it.
    write(&app, "test/journeys/pay.spec.ts", "corrected\n");
    commit_under(&app, "test/journeys", "The tester's tests, as it left them");
    assert!(run(&app, "git", &["status", "--porcelain"]).is_empty());
    assert_eq!(run(&app, "git", &["show", "HEAD:test/journeys/pay.spec.ts"]), "corrected");
}

#[test]
fn what_main_brought_in_is_not_the_turns_and_a_change_to_it_goes_back_to_mains() {
    let app = project("keep-as-merge");
    write(&app, "test/journeys/old.ts", "one\n\n\n\nfive\n");
    write(&app, "test/journeys/river.ts", "flaky\n");
    write(&app, "test/journeys/both.ts", "line\n");
    commit(&app, "tests");
    let copy = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    let read = |path: &str| std::fs::read_to_string(copy.join(path)).unwrap();
    write(&copy, "test/journeys/pay.ts", "mine\n");
    write(&copy, "test/journeys/old.ts", "one, by the tester\n\n\n\nfive\n");
    write(&copy, "test/journeys/both.ts", "line, by the tester\n");
    commit(&copy, "the tester's");
    let before = head(&copy);
    // Another work lands meanwhile: a walk of its own, a test put right, and one this work's tester changed too.
    write(&app, "test/journeys/iron.ts", "iron\n");
    write(&app, "test/journeys/river.ts", "sound\n");
    write(&app, "test/journeys/old.ts", "one\n\n\n\nfive, by main\n");
    write(&app, "test/journeys/both.ts", "line, by main\n");
    commit(&app, "landed meanwhile");
    let merged = Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@example.com", "merge", "-q", "main"]).current_dir(&copy).status().unwrap();
    assert!(!merged.success(), "both.ts conflicts");
    write(&copy, "test/journeys/both.ts", "line, by both\n");
    commit(&copy, "merge main");
    assert!(changed(&copy, &before).is_empty(), "{:?}", changed(&copy, &before));
    // The turn's own changes are still seen, and go back to what main brought.
    write(&copy, "test/journeys/river.ts", "weakened\n");
    std::fs::remove_file(copy.join("test/journeys/iron.ts")).unwrap();
    write(&copy, "test/journeys/pay.ts", "weakened\n");
    commit(&copy, "weakened");
    let touched = changed(&copy, &before);
    assert_eq!(touched, ["test/journeys/iron.ts", "test/journeys/pay.ts", "test/journeys/river.ts"]);
    keep_as(&copy, &before, &touched, "put back");
    assert_eq!([read("test/journeys/iron.ts"), read("test/journeys/river.ts"), read("test/journeys/pay.ts")], ["iron\n", "sound\n", "mine\n"]);
    assert_eq!([read("test/journeys/old.ts"), read("test/journeys/both.ts")], ["one, by the tester\n\n\n\nfive, by main\n", "line, by both\n"]);
    assert_eq!(run(&app, "git", &["diff", "--name-only", "main...story/pay"]).lines().collect::<Vec<_>>(), ["test/journeys/both.ts", "test/journeys/old.ts", "test/journeys/pay.ts"]);
}

#[test]
fn a_message_names_its_work_by_its_id_or_the_end_of_it() {
    let app = project("named");
    own(&app, "interview", "interview-3cf112aa", ".", &push());
    own(&app, "interview", "interview-9efacd96", ".", &push());
    let said = |text: &str| named(&app, text);
    assert_eq!(said("Please release Gods (3cf112aa)."), Some("interview-3cf112aa".into()));
    assert_eq!(said("interview-9efacd96 is ready"), Some("interview-9efacd96".into()));
    assert_eq!([said("How is the queue?"), said("3cf112aa waits on 9efacd96"), said("an interview")], [None, None, None]);
}

#[test]
fn a_story_file_that_main_brought_in_is_not_put_back() {
    let app = project("put-back-merge");
    let copy = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    let since = head(&copy);
    write(&app, "stories/pay.yml", "title: pay, as main has it now\n");
    commit(&app, "landed meanwhile");
    run(&copy, "git", &["-c", "user.name=t", "-c", "user.email=t@example.com", "merge", "-q", "main"]);
    assert!(put_back(&copy, &since, "main").is_empty());
    assert_eq!(std::fs::read_to_string(copy.join("stories/pay.yml")).unwrap(), "title: pay, as main has it now\n");
}

#[test]
fn a_work_landed_again_with_nothing_new_gets_a_commit_of_its_own_so_ci_runs_again() {
    let app = project("land-again");
    let copy = PathBuf::from(own(&app, "story", "pay", ".", &push()).pointer);
    write(&copy, "lib/pay.ex", "paid\n");
    commit(&copy, "pay");
    let first = promote(&copy, "pay", &push(), &[], false);
    let again = promote(&copy, "pay", &push(), &[], false);
    assert_eq!((first.verdict.as_str(), again.verdict.as_str()), ("done", "done"));
    assert_ne!(first.pointer, again.pointer);
    assert_eq!(run(&app, "git", &["log", "-1", "--format=%s"]), "Run CI again for pay");
    assert!(run(&app, "git", &["diff", "--stat", &first.pointer, &again.pointer]).is_empty());
}
