//! A work's own copy of the repository: made beside the main copy, checked by
//! the project's recipes, merged into the main copy when the work is done, and
//! taken away. Ported from the Elixir loop's `Workflow.Checkout`; the notes
//! marked "seen live" are what that module learned the hard way.
//!
//! What a copy needs is the project's business: `just copy-setup`,
//! `copy-build`, `copy-teardown`, `certify`, `run` and `demo` are its recipes.

use std::path::{Path, PathBuf};
use std::process::Command;

/// How a step ended: a verdict for the routing, a note for whoever is next,
/// and a pointer to what it left (the copy's folder, a commit, a results folder).
#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub verdict: String,
    pub note: String,
    pub pointer: String,
}

fn outcome(verdict: &str, note: impl Into<String>, pointer: impl Into<String>) -> Outcome {
    Outcome { verdict: verdict.into(), note: note.into(), pointer: pointer.into() }
}

/// Where merged work is pushed.
#[derive(Debug, Clone)]
pub struct Push {
    pub remote: String,
    pub branch: String,
}

impl Default for Push {
    fn default() -> Push {
        Push { remote: "origin".into(), branch: "dev".into() }
    }
}

// Both streams together, trimmed: what a person would have seen.
fn sh(program: &str, dir: &Path, args: &[&str]) -> (String, bool) {
    match Command::new(program).args(args).current_dir(dir).output() {
        Ok(out) => {
            let said = [out.stdout, out.stderr].concat();
            (String::from_utf8_lossy(&said).trim().to_string(), out.status.success())
        }
        Err(why) => (format!("{program}: {why}"), false),
    }
}

// The credential for a repo the server hosts, given to git commands only: never in a remote's URL, a file or a log.
static AUTH: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();

/// Asks the server for the project's clone token (`POST <server>/api/repo/clone_token`, as the plant) and, where it
/// hosts the repo, has every git command here carry it. Any other answer means it does not host it (the
/// customer's own GitHub), and git runs as it always has.
pub fn sign_git(server: &str, bearer: &str, project: &str) {
    use std::io::Write;
    // The bearer goes to curl on its input, never in its arguments.
    let url = format!("{}/api/repo/clone_token", server.trim_end_matches('/'));
    let body = serde_json::json!({ "project_id": project }).to_string();
    let asked = Command::new("curl").args(["-sS", "-f", "-m", "20", "-X", "POST", "-H", "@-", "-d", &body, &url]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).spawn().and_then(|mut curl| {
        if let Some(mut input) = curl.stdin.take() {
            write!(input, "Authorization: Bearer {bearer}\nContent-Type: application/json\n")?;
        }
        curl.wait_with_output()
    });
    let Ok(answer) = asked else { return };
    let Ok(answer) = serde_json::from_slice::<serde_json::Value>(&answer.stdout) else { return };
    if let (Some(token), Some(clone_url)) = (answer["token"].as_str(), answer["clone_url"].as_str()) {
        let _ = AUTH.set(header(token, clone_url));
    }
}

/// Sends the server the evidence a recipe left in the copy's project (`.code_my_spec/evidence`: each `<guid>.sarif`,
/// and the pictures in its `<guid>/` folder), as the plant, then deletes what was sent. A failure is said on
/// standard error and the files are left: evidence never fails a step.
pub fn upload(root: &Path, project: &str, server: &str, bearer: &str, id: &str) {
    use std::io::Write;
    let dir = root.join(project).join(".code_my_spec/evidence");
    let mut under = vec![];
    walk(&dir, &mut under);
    let name = |path: &PathBuf| path.strip_prefix(&dir).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let (sarif, pictures): (Vec<PathBuf>, Vec<PathBuf>) = under.into_iter().filter(|p| name(p).ends_with(".sarif") || name(p).contains('/')).partition(|p| !name(p).contains('/'));
    if sarif.is_empty() && pictures.is_empty() {
        return;
    }
    let files: Vec<serde_json::Value> = sarif.iter().map(|p| serde_json::json!({ "name": name(p), "content": std::fs::read_to_string(p).unwrap_or_default() })).collect();
    let body = serde_json::json!({ "project_id": id, "files": files, "screenshots": pictures.iter().map(name).collect::<Vec<_>>() });
    let sent = dir.join("upload.json");
    let url = format!("{}/api/evidence", server.trim_end_matches('/'));
    let answer = std::fs::write(&sent, body.to_string()).and_then(|()| {
        let mut curl = Command::new("curl").args(["-sS", "-f", "-m", "120", "-X", "POST", "-H", "@-", "-d", &format!("@{}", sent.display()), &url]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn()?;
        if let Some(mut input) = curl.stdin.take() {
            write!(input, "Authorization: Bearer {bearer}\nContent-Type: application/json\n")?;
        }
        curl.wait_with_output()
    });
    let _ = std::fs::remove_file(&sent);
    let answer = match answer {
        Ok(out) if out.status.success() => serde_json::from_slice::<serde_json::Value>(&out.stdout).unwrap_or_default(),
        Ok(out) => return eprintln!("evidence not uploaded: {}", String::from_utf8_lossy(&out.stderr).trim()),
        Err(why) => return eprintln!("evidence not uploaded: {why}"),
    };
    // Each picture goes straight to where the server signed for it, with no credential.
    for picture in &pictures {
        let put = answer["puts"][name(picture)].as_str().map(|to| sh("curl", &dir, &["-sS", "-f", "-m", "120", "-T", &picture.to_string_lossy(), to]));
        if !matches!(put, Some((_, true))) {
            return eprintln!("evidence not uploaded: {} was not taken", name(picture));
        }
    }
    for refused in answer["refused"].as_array().into_iter().flatten() {
        eprintln!("evidence refused: {refused}");
    }
    for path in sarif.iter().chain(&pictures) {
        let _ = std::fs::remove_file(path);
    }
}

fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        match entry.path() {
            path if path.is_dir() => walk(&path, files),
            path => files.push(path),
        }
    }
}

// The header, scoped to the clone URL's host so no other remote is sent it; GitHub takes an installation token as basic auth.
fn header(token: &str, clone_url: &str) -> Vec<(String, String)> {
    let host = clone_url.split_once("://").map(|(scheme, rest)| format!("{scheme}://{}", rest.split('/').next().unwrap_or_default()));
    let key = host.filter(|h| h.starts_with("http")).map_or("http.extraHeader".to_string(), |h| format!("http.{h}/.extraHeader"));
    let pairs = [("GIT_CONFIG_COUNT", "1".to_string()), ("GIT_CONFIG_KEY_0", key), ("GIT_CONFIG_VALUE_0", format!("Authorization: Basic {}", base64(format!("x-access-token:{token}").as_bytes())))];
    pairs.into_iter().map(|(k, v)| (k.to_string(), v)).collect()
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..4 {
            out.push(if i <= chunk.len() { ABC[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

#[test]
fn a_hosted_repos_token_reaches_git_as_a_header_for_its_host_only() {
    assert_eq!(base64(b"x-access-token:abc"), "eC1hY2Nlc3MtdG9rZW46YWJj");
    assert_eq!((base64(b"a"), base64(b"ab")), ("YQ==".to_string(), "YWI=".to_string()));
    let env = header("abc", "https://github.com/acme/shop.git");
    assert_eq!(env[1].1, "http.https://github.com/.extraHeader");
    assert_eq!(env[2].1, "Authorization: Basic eC1hY2Nlc3MtdG9rZW46YWJj");
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    let auth = AUTH.get().cloned().unwrap_or_default();
    match Command::new("git").args(args).current_dir(dir).envs(auth).output() {
        Ok(out) if out.status.success() => Ok(String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).trim().to_string()),
        Ok(out) => Err(String::from_utf8_lossy(&[out.stdout, out.stderr].concat()).trim().to_string()),
        Err(why) => Err(format!("git: {why}")),
    }
}

/// The end of what a recipe printed: enough to act on, not a whole log.
pub fn tail(output: &str) -> String {
    let from = output.char_indices().rev().nth(3999).map(|(i, _)| i).unwrap_or(0);
    output[from..].to_string()
}

/// Where the copy for `id` beside `repo` is, or would be.
pub fn root(repo: &Path, id: &str) -> PathBuf {
    PathBuf::from(format!("{}-{id}", repo.display()))
}

/// The work `said` is about: the one with a copy here whose id, or the short end of it people write, is in the
/// words. None where they name no such work, or more than one.
pub fn named(repo: &Path, said: &str) -> Option<String> {
    let listed = git(repo, &["worktree", "list", "--porcelain"]).ok()?;
    // By the folder's name: git gives its real path, which may not be how `repo` was written.
    let prefix = format!("{}-", repo.file_name()?.to_string_lossy());
    let ids = listed.lines().filter_map(|line| line.strip_prefix("worktree ")?.rsplit('/').next()?.strip_prefix(&prefix));
    let mut about = ids.filter(|id| said.contains(id) || id.rsplit('-').next().is_some_and(|end| end.len() >= 8 && said.contains(end)));
    about.next().filter(|_| about.next().is_none()).map(String::from)
}

/// The main copy (the first worktree git lists, even when `repo` is a linked
/// one) and the branch it has checked out: work lands there.
pub fn landing(repo: &Path) -> Option<(PathBuf, String)> {
    let listed = git(repo, &["worktree", "list", "--porcelain"]).ok()?;
    let folder = PathBuf::from(listed.lines().next()?.strip_prefix("worktree ")?);
    let branch = git(&folder, &["rev-parse", "--abbrev-ref", "HEAD"]).ok()?;
    Some((folder, branch))
}

/// What is kept about copies, out of every working tree: `<git common dir>/factory`.
pub fn kept(repo: &Path) -> Result<PathBuf, String> {
    let common = git(repo, &["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
    let dir = Path::new(&common).join("factory");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    Ok(dir)
}

fn missing(out: &str, recipe: &str) -> bool {
    out.contains(&format!("does not contain recipe `{recipe}`"))
}

// Seen live: an app started from a fresh copy served no stylesheet, since a new
// worktree has no built assets. After copy-setup the project's own copy-build,
// where it has one, builds what its app serves.
fn copy_setup(here: &Path) -> Result<(), (String, String)> {
    let (out, ok) = sh("just", here, &["copy-setup"]);
    if !ok {
        return Err(("copy-setup".into(), out));
    }
    match sh("just", here, &["copy-build"]) {
        (_, true) => Ok(()),
        (out, false) if missing(&out, "copy-build") => Ok(()),
        (out, false) => Err(("copy-build".into(), out)),
    }
}

// Seen live: a story handed in again resumed a kept branch that had never merged
// main and ran the old justfile. Seen live: main brought a dependency bump and
// every check after the merge failed on stale deps, so a merge that moved the
// copy runs its copy-setup again.
fn merge_main(root: &Path, main: &str, project: &str) -> Result<(), String> {
    let out = git(root, &["merge", "--no-edit", main])?;
    if !out.contains("Already up to date") {
        let _ = copy_setup(&root.join(project));
    }
    Ok(())
}

// What a copy cut short left, its worktree and its branch, taken away so it is made afresh.
fn unmake(repo: &Path, root: &Path, branch: &str) {
    let _ = git(repo, &["worktree", "remove", "--force", &root.to_string_lossy()]);
    let _ = std::fs::remove_dir_all(root);
    let _ = git(repo, &["worktree", "prune"]);
    let _ = git(repo, &["branch", "-D", branch]);
}

// Seen live: a fix pushed to the remote for what stopped every new copy's setup
// never reached a new copy, the main copy following its remote only at a
// landing. A copy is cut from the main copy caught up; one that does not merge
// is left as it is, for the next landing to report.
fn catch_up(main_copy: &Path, push: &Push) {
    if git(main_copy, &["remote", "get-url", &push.remote]).is_err() {
        return;
    }
    let _ = git(main_copy, &["remote", "update", &push.remote]);
    if git(main_copy, &["merge", "--no-edit", &format!("{}/{}", push.remote, push.branch)]).is_err() {
        let _ = git(main_copy, &["merge", "--abort"]);
    }
}

/// Makes the copy for `id` beside `repo`, on a branch named `<kind>/<id>`, or
/// finds the one already there. `done` points at it. A new one is made
/// runnable by `just copy-setup` in `project`; where that fails the copy is
/// taken away again and the verdict is `error`, so a later try starts afresh
/// and never reuses a half-made one. One found there merges the main copy's
/// branch first; where that conflicts the merge is aborted and the verdict is
/// `conflicted`, the copy still there for the work's own agent to merge in.
///
/// Safe to ask again: coming back from hold is a new visit, and asks.
pub fn own(repo: &Path, kind: &str, id: &str, project: &str, push: &Push) -> Outcome {
    let root = root(repo, id);
    let branch = format!("{kind}/{id}");
    let mark = match kept(repo) {
        Ok(dir) => dir.join(format!("{id}.copying")),
        Err(why) => return outcome("error", why, ""),
    };
    let at = root.to_string_lossy().to_string();

    // Seen live: a folder left where a landed work's copy had been was taken for the copy, and its fix sent there.
    if root.join(".git").exists() && !mark.exists() {
        let Some((_, main)) = landing(repo) else { return outcome("done", "", at) };
        return match merge_main(&root, &main, project) {
            Ok(()) => outcome("done", "", at),
            Err(why) => {
                let files = git(&root, &["diff", "--name-only", "--diff-filter=U"]).unwrap_or_default();
                let _ = git(&root, &["merge", "--abort"]);
                let named = match files.is_empty() {
                    true => why,
                    false => format!("conflicting files: {}", files.lines().collect::<Vec<_>>().join(", ")),
                };
                outcome(
                    "conflicted",
                    format!("the merge of `{main}` into the work's branch conflicted ({named}). Merge `{main}` into your branch, resolve it keeping what both sides mean, and commit."),
                    at,
                )
            }
        };
    }

    // Seen live: a copy cut short by a restart was reused as finished. Marked
    // before it is begun, cleared once copy-setup passes.
    if mark.exists() {
        unmake(repo, &root, &branch);
    }
    if let Err(why) = std::fs::write(&mark, "") {
        return outcome("error", format!("{}: {why}", mark.display()), "");
    }
    if let Some((main_copy, _)) = landing(repo) {
        catch_up(&main_copy, push);
    }
    let add = ["worktree", "add", "-b", &branch, &at];
    if git(repo, &add).is_err() {
        // A branch left by a cut cut short: made afresh.
        unmake(repo, &root, &branch);
        if let Err(why) = git(repo, &add) {
            let _ = std::fs::remove_file(&mark);
            return outcome("error", format!("the copy could not be made: {why}"), "");
        }
    }
    match copy_setup(&root.join(project)) {
        Ok(()) => {
            let _ = std::fs::remove_file(&mark);
            outcome("done", "", at)
        }
        Err((recipe, out)) => {
            unmake(repo, &root, &branch);
            let _ = std::fs::remove_file(&mark);
            let none = if missing(&out, &recipe) { format!("this project has no {recipe} recipe. ") } else { String::new() };
            outcome("error", format!("{none}`just {recipe}` failed in {project}: {}", tail(&out)), "")
        }
    }
}

/// Runs `just <recipe> <folder>` in `project` of the copy and answers by its
/// exit: `done`, or `failed` with the end of what it printed. The folder is the
/// recipe's to leave files in (its SARIF, its screenshots) and is the pointer;
/// it is `<git common dir>/factory/analysis/<tree>/<recipe>`, so what was found
/// is kept by the tree it was found at, and it holds the last run there only.
pub fn recipe(root: &Path, project: &str, recipe: &str) -> Outcome {
    let folder = match (kept(root), git(root, &["rev-parse", "HEAD^{tree}"])) {
        (Ok(dir), Ok(tree)) => dir.join("analysis").join(tree).join(recipe),
        (Err(why), _) | (_, Err(why)) => return outcome("error", why, ""),
    };
    let at = folder.to_string_lossy().to_string();
    // Seen live: something else on the machine stopped every BEAM, a test run cut short that way exits 0, and two
    // works landed on demos that had shown half their journeys. Pass or fail, it says nothing: it is run again.
    // One the recipe's own time limit stopped says so, and has failed.
    // shortcut: known by what a BEAM prints, which a test config that logs warnings only hides; the lasting check is client_utils'.
    for _ in 0..3 {
        // Seen live: a flake's report stayed in the folder, and the next two runs at that tree, green on it, were read as failing on it.
        let _ = std::fs::remove_dir_all(&folder);
        if let Err(why) = std::fs::create_dir_all(&folder) {
            return outcome("error", format!("{}: {why}", folder.display()), "");
        }
        match sh("just", &root.join(project), &[recipe, &at]) {
            (out, _) if out.contains("SIGTERM received - shutting down") && !out.contains("timed out after") => eprintln!("{recipe} was stopped from outside; running it again"),
            (_, true) => return outcome("done", "", at),
            (out, false) => return outcome("failed", tail(&out), at),
        }
    }
    outcome("failed", format!("`just {recipe}` was stopped from outside three times (SIGTERM), so it never ran to its end. Nothing here says the work is wrong."), at)
}

/// Merges the main copy's branch into the copy, then runs the recipe certify
/// there: what is certified is what would land.
pub fn certify(root: &Path, project: &str) -> Outcome {
    let Some((_, main)) = landing(root) else { return outcome("error", "this copy has no main copy", "") };
    match merge_main(root, &main, project) {
        Ok(()) => recipe(root, project, "certify"),
        Err(conflict) => {
            let _ = git(root, &["merge", "--abort"]);
            outcome("failed", format!("Merging `{main}` conflicts: {conflict} Merge it, resolve, and commit."), "")
        }
    }
}

/// The project's demo, where it has one. A project with no `demo` recipe has
/// no demo: that is `done`, saying so, not a failure.
pub fn demo(root: &Path, project: &str) -> Outcome {
    match sh("just", &root.join(project), &["--show", "demo"]) {
        (_, true) => recipe(root, project, "demo"),
        _ => outcome("done", "this project has no demo recipe", ""),
    }
}

/// Whether `folder`, or any folder in it, holds a picture or a recording.
pub fn shows(folder: &Path) -> bool {
    let mut files = vec![];
    walk(folder, &mut files);
    files.iter().any(|f| matches!(f.extension().and_then(|e| e.to_str()), Some("png" | "jpg" | "jpeg" | "webp" | "gif" | "webm" | "mp4")))
}

// Story and journey files are the product manager's: a work is built from the
// one in the repository, and its merge keeps every one as the main copy has it,
// whatever the work did to it. Refusing them instead was tried and taken out:
// a work went promote refused, revert, review failed, restore, in a circle.
// Seen live: two works built side by side, and the second did not merge main for the first one's plan.
// A work's own papers stay on its branch: its merge keeps them as the main copy has them too.
fn left_out(main_copy: &Path, commit: &str, product: bool) -> Vec<String> {
    let paper = |name: &str| ["plan.md", "tasks.md", "request.md"].iter().any(|file| name.ends_with(&format!(".code_my_spec/{file}")));
    let names = git(main_copy, &["diff", "--name-only", &format!("HEAD...{commit}")]).unwrap_or_default();
    names.lines().filter(|name| paper(name) || (!product && is_story_file(name))).map(str::to_string).collect()
}

/// Whether `path` is a story or journey file: a `.yml` directly in a `stories`
/// folder, or in `.code_my_spec/stories` or `.code_my_spec/journeys`.
pub fn is_story_file(path: &str) -> bool {
    let Some((folder, file)) = path.rsplit_once('/') else { return false };
    file.ends_with(".yml") && (folder == "stories" || folder.ends_with("/stories") || folder.ends_with(".code_my_spec/journeys"))
}

/// The commit this copy is at.
pub fn head(root: &Path) -> String {
    git(root, &["rev-parse", "HEAD"]).unwrap_or_default()
}

/// Puts every story and journey file back as it was at `since`, committed or not, and says which: for a turn
/// by one who may not change them. A file made since is taken out. One that is now as `main` has it is left:
/// main was merged in, and that is not this turn's writing.
pub fn put_back(root: &Path, since: &str, main: &str) -> Vec<String> {
    let changed = [git(root, &["diff", "--name-only", since]), git(root, &["ls-files", "--others", "--exclude-standard"])];
    let paths: Vec<String> = changed.into_iter().flat_map(|out| out.unwrap_or_default().lines().map(String::from).collect::<Vec<_>>()).filter(|path| is_story_file(path)).filter(|path| git(root, &["cat-file", "-e", &format!("{main}:{path}")]).and_then(|_| git(root, &["diff", "--quiet", main, "--", path])).is_err()).collect();
    for path in &paths {
        if git(root, &["checkout", since, "--", path]).is_err() {
            let _ = std::fs::remove_file(root.join(path));
        }
        let _ = git(root, &["add", "-A", "--", path]);
    }
    // Only what was committed since needs a commit to undo it.
    let staged = git(root, &["diff", "--cached", "--name-only"]).unwrap_or_default();
    let staged: Vec<&str> = staged.lines().filter(|path| paths.iter().any(|p| p == path)).collect();
    if !staged.is_empty() {
        let _ = git(root, &[&["commit", "-q", "-m", "Story and journey files put back: not the manager's to change", "--"], &staged[..]].concat());
    }
    paths
}

// What the copy would hold had the turn since `since` done nothing but merge the main it merged, and the paths
// that merge conflicts in, which whoever merged had to write.
// Seen live: a builder merged main, every test main brought was taken for its own writing and undone, and the
// landing deleted another journey's walk from main.
fn untouched(root: &Path, since: &str) -> (String, Vec<String>) {
    let none = (since.to_string(), vec![]);
    let Some((_, main)) = landing(root) else { return none };
    // The newest main the copy holds: the remote's may be ahead of this machine's.
    let holds = [format!("{main}@{{upstream}}"), main].iter().filter_map(|main| git(root, &["merge-base", "HEAD", main]).ok()).reduce(|a, b| if git(root, &["merge-base", "--is-ancestor", &a, &b]).is_ok() { b } else { a });
    let Some(main) = holds.filter(|main| git(root, &["merge-base", "--is-ancestor", main, since]).is_err()) else { return none };
    // It ends with 1 where there are conflicts, and says the tree all the same.
    let Ok(out) = Command::new("git").args(["merge-tree", "--write-tree", "--name-only", "--no-messages", since, &main]).current_dir(root).output() else { return none };
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    let mut lines = said.lines().map(String::from);
    lines.next().filter(|tree| !tree.is_empty()).map_or(none, |tree| (tree, lines.collect()))
}

/// The paths a turn changed in `root` since the commit `since`, committed or not, new files among them. What
/// came with a merge of main is not the turn's.
pub fn changed(root: &Path, since: &str) -> Vec<String> {
    let (at, merged) = untouched(root, since);
    let changed = [git(root, &["diff", "--name-only", &at]), git(root, &["ls-files", "--others", "--exclude-standard"])];
    changed.into_iter().flat_map(|out| out.unwrap_or_default().lines().map(String::from).collect::<Vec<_>>()).filter(|path| !merged.contains(path)).collect()
}

/// Puts each of `paths` back as it was at the commit `since`, or as a main merged since has it, committed or not:
/// for a turn by one who may not change them. A file made since is taken out. What was committed since is undone by a commit saying `why`.
pub fn keep_as(root: &Path, since: &str, paths: &[String], why: &str) {
    let (at, _) = untouched(root, since);
    for path in paths {
        if git(root, &["checkout", &at, "--", path]).is_err() {
            let _ = git(root, &["rm", "-q", "-f", "--cached", "--ignore-unmatch", "--", path]);
            let _ = std::fs::remove_file(root.join(path));
        }
    }
    // Only what was committed since needs a commit to undo it.
    let staged = git(root, &["diff", "--cached", "--name-only"]).unwrap_or_default();
    let staged: Vec<&str> = staged.lines().filter(|path| paths.iter().any(|p| p == path)).collect();
    if !staged.is_empty() {
        let _ = git(root, &[&["commit", "-q", "-m", why, "--"], &staged[..]].concat());
    }
}

/// Commits what is left uncommitted under `folder`, so the commit `root` is at holds all of it.
pub fn commit_under(root: &Path, folder: &str, why: &str) {
    if git(root, &["add", "-A", "--", folder]).is_ok() {
        let _ = git(root, &["commit", "-q", "-m", why, "--", folder]);
    }
}

/// The paths with uncommitted changes in `root`, new files among them.
pub fn dirty(root: &Path) -> Vec<String> {
    let changed = [git(root, &["diff", "--name-only", "HEAD"]), git(root, &["ls-files", "--others", "--exclude-standard"])];
    changed.into_iter().flat_map(|out| out.unwrap_or_default().lines().map(String::from).collect::<Vec<_>>()).collect()
}

/// Puts back what a turn that may change nothing left uncommitted: every path dirty now that was not in `before`.
/// A changed file is restored and a new one removed. Gives what was put back.
/// Seen live: a triage turn wrote a fix into the main copy, and every merge after it was refused.
// shortcut: uncommitted changes only; a turn that commits is not undone. Upgrade when one is seen to.
pub fn left_as_found(root: &Path, before: &[String]) -> Vec<String> {
    let changed: Vec<String> = dirty(root).into_iter().filter(|path| !before.contains(path)).collect();
    for path in &changed {
        if git(root, &["checkout", "--", path]).is_err() {
            let _ = std::fs::remove_file(root.join(path));
        }
    }
    changed
}

/// Why the story and journey files this copy changed since `main` cannot land, each as `check` says, or nothing.
pub fn misshapen(root: &Path, main: &str, check: impl Fn(&str, &str) -> Option<String>) -> Option<String> {
    let changed = git(root, &["diff", "--name-only", "--diff-filter=d", &format!("{main}...HEAD")]).unwrap_or_default();
    let wrong: Vec<String> = changed
        .lines()
        .filter(|path| is_story_file(path))
        .filter_map(|path| check(path, &std::fs::read_to_string(root.join(path)).unwrap_or_default()))
        .collect();
    (!wrong.is_empty()).then(|| wrong.join("\n"))
}

// The merge, with `keep` left as the main copy has them: put back where it has
// the file, taken out where it has none. A conflict in any other file stands.
fn merge(main_copy: &Path, commit: &str, message: &[&str], keep: &[String]) -> Result<(), String> {
    if keep.is_empty() {
        return git(main_copy, &[&["merge", "--no-ff"], message, &[commit]].concat()).map(|_| ());
    }
    let merged = git(main_copy, &["merge", "--no-ff", "--no-commit", commit]);
    for path in keep {
        if git(main_copy, &["cat-file", "-e", &format!("HEAD:{path}")]).is_ok() {
            let _ = git(main_copy, &["checkout", "HEAD", "--", path]);
            relatch(main_copy, commit, path);
        } else {
            let _ = git(main_copy, &["rm", "-q", "-f", "--ignore-unmatch", "--", path]);
        }
    }
    match git(main_copy, &["diff", "--name-only", "--diff-filter=U"]) {
        Ok(unmerged) if unmerged.is_empty() => git(main_copy, &[&["commit", "-q"], message].concat()).map(|_| ()),
        _ => merged.and(Err("the merge was left with conflicts".into())),
    }
}

/// Latches a story's enforced scenarios in its copy as its build starts: the
/// project's own `just latch story <name>`, and the story file it changed
/// committed as `latch <name>`, so certify fails until each enforced scenario
/// has its test. Nothing for a story with no file here, a project with no such
/// recipe, or a story with nothing to latch.
pub fn latch(root: &Path, project: &str, name: &str) {
    let here = root.join(project);
    let Some(path) = [".code_my_spec/stories", "stories"].iter().map(|dir| format!("{dir}/{name}.yml")).find(|path| here.join(path).exists()) else { return };
    if !sh("just", &here, &["latch", "story", name]).1 {
        return;
    }
    if git(&here, &["status", "--porcelain", "--", &path]).is_ok_and(|changed| !changed.is_empty()) {
        let _ = git(&here, &["add", "--", &path]);
        let _ = git(&here, &["commit", "-q", "-m", &format!("latch {name}"), "--", &path]);
    }
}

// The one change to a story file a work lands: the latch put on it when its
// build started, as its own commit. That commit's change is made again on the
// main copy's file; where the file has since changed so that it does not
// apply, the main copy's stands unlatched.
fn relatch(main_copy: &Path, commit: &str, path: &str) {
    let name = Path::new(path).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let found = git(main_copy, &["log", "-1", "--format=%H", "--fixed-strings", &format!("--grep=latch {name}"), &format!("HEAD..{commit}"), "--", path]);
    let Some(sha) = found.ok().filter(|sha| !sha.is_empty()) else { return };
    let patch = std::env::temp_dir().join(format!("latch-{}-{sha}.patch", std::process::id()));
    if git(main_copy, &["diff", &format!("--output={}", patch.display()), &format!("{sha}^"), &sha, "--", path]).is_ok() {
        let _ = git(main_copy, &["apply", "--index", &patch.to_string_lossy()]);
    }
    let _ = std::fs::remove_file(patch);
}

/// Merges the copy's commit into the main copy as one merge commit, and pushes
/// it. `trailers` end the merge commit's message: a record no later commit can
/// take back (a journey's `Demo-Approved: <id>`). `product` is true for the
/// product manager's own works, the only ones whose story files land.
///
/// - `done`: landed, pointing at the merge commit. A push that failed is said
///   in the note and never holds the landing: the next push carries it.
/// - `refused`: it does not merge. The work's own coder can settle that in its
///   branch.
/// - `conflicted`: blocked on the main copy, not on this work. Nothing the
///   work's coder does changes it.
pub fn promote(root: &Path, id: &str, push: &Push, trailers: &[String], product: bool) -> Outcome {
    let Some((main_copy, _)) = landing(root) else { return outcome("error", "this copy has no main copy", "") };
    // The commit, not the branch: a detached checkout has no branch to name.
    let commit = match git(root, &["rev-parse", "HEAD"]) {
        Ok(commit) => commit,
        Err(why) => return outcome("error", why, ""),
    };
    // One merge at a time into the main copy: two works can finish together.
    let lock = match kept(&main_copy).and_then(|dir| std::fs::File::create(dir.join("main.lock")).map_err(|e| e.to_string())) {
        Ok(lock) => lock,
        Err(why) => return outcome("error", why, ""),
    };
    if let Err(why) = lock.lock() {
        return outcome("error", format!("the main copy's lock: {why}"), "");
    }
    let before = git(&main_copy, &["rev-parse", "HEAD"]).unwrap_or_default();
    let (remote, branch) = (push.remote.as_str(), push.branch.as_str());
    let has_remote = git(&main_copy, &["remote", "get-url", remote]).is_ok();

    // The remote branch's new commits come first, so the push after is a fast-forward.
    if has_remote {
        let _ = git(&main_copy, &["remote", "update", remote]);
        if let Err(why) = git(&main_copy, &["merge", "--no-edit", &format!("{remote}/{branch}")]) {
            // No such branch on the remote yet takes nothing; only a merge left in conflict is aborted.
            if git(&main_copy, &["merge", "--abort"]).is_ok() {
                return outcome("conflicted", format!("The main copy does not merge {remote} {branch}: {why}\n\nNothing was landed or pushed."), "");
            }
        }
    }
    // Seen live: two builds were sent back three times each over a removal a stop
    // left staged in the main copy, which no coder's branch can change.
    if let Ok(staged) = git(&main_copy, &["diff", "--cached", "--name-only"]) {
        if !staged.is_empty() {
            return outcome(
                "conflicted",
                format!(
                    "blocked on the main copy, not on this work: {} has changes staged and not committed ({}), so no merge into it can start. Commit or unstage them there.",
                    main_copy.display(),
                    staged.lines().collect::<Vec<_>>().join(", ")
                ),
                "",
            );
        }
    }

    let keep = left_out(&main_copy, &commit, product);
    let text = format!("Merge {id}\n\n{}", trailers.join("\n"));
    let message: Vec<&str> = if trailers.is_empty() { vec!["--no-edit"] } else { vec!["-m", &text] };
    match merge(&main_copy, &commit, &message, &keep) {
        Ok(()) => {
            // Landed before and back here with nothing new: CI was red for a reason outside the work. A commit
            // of its own gets CI run again, and a verdict to wait on; the old commit's stays red for good.
            if git(&main_copy, &["rev-parse", "HEAD"]).unwrap_or_default() == before && git(&main_copy, &["merge-base", "--is-ancestor", &commit, &before]).is_ok() {
                let _ = git(&main_copy, &["commit", "--allow-empty", "-q", "-m", &format!("Run CI again for {id}")]);
            }
            let landed = git(&main_copy, &["rev-parse", "HEAD"]).unwrap_or_default();
            let note = match has_remote.then(|| git(&main_copy, &["push", remote, &format!("HEAD:{branch}")])) {
                Some(Err(why)) => format!("Landed, but the push to {remote} {branch} failed: {why}"),
                _ => String::new(),
            };
            outcome("done", note, landed)
        }
        Err(why) => {
            let _ = git(&main_copy, &["merge", "--abort"]);
            let why: String = why.chars().take(400).collect();
            // Seen live: an approved journey stopped here, and every hand-in after it
            // stopped at the merge of main, so no agent could ever resolve it. Sent back.
            let over = match git(&main_copy, &["rev-parse", "HEAD"]).unwrap_or_default() != before {
                true => format!("over {remote} {branch}'s new commits, which the main copy now has"),
                false => "into the main copy".to_string(),
            };
            outcome("refused", format!("It does not merge {over} ({why}). Merge the main copy's branch into yours, resolve it keeping what both sides mean, and commit."), "")
        }
    }
}

/// Takes the copy for `id` away, with its branch, after the project's own
/// `just copy-teardown` there: what copy-setup made for it (a test database)
/// goes with it. A teardown that fails is said, and the copy is taken away all
/// the same, so none is ever stranded.
pub fn remove(repo: &Path, kind: &str, id: &str, project: &str) -> Outcome {
    let root = root(repo, id);
    let here = root.join(project);
    let note = match here.is_dir().then(|| sh("just", &here, &["copy-teardown"])) {
        Some((out, false)) => format!("`just copy-teardown` failed; the copy is removed anyway: {}", tail(&out)),
        _ => String::new(),
    };
    // From the main copy: a worktree cannot remove itself, and `repo` may be the copy.
    let main_copy = landing(repo).map(|(folder, _)| folder).unwrap_or_else(|| repo.to_path_buf());
    let _ = git(&main_copy, &["worktree", "remove", "--force", &root.to_string_lossy()]);
    let _ = git(&main_copy, &["worktree", "prune"]);
    let _ = git(&main_copy, &["branch", "-D", &format!("{kind}/{id}")]);
    outcome("done", note, "")
}
