# CodeMySpec software factory harness

This is the software factory that [CodeMySpec](https://codemyspec.com) runs, published as a worked example of building one on the open [factory](https://github.com/Code-My-Spec/factory) engine.

New to the idea? Read [what a software factory is](https://codemyspec.com/blog/software-factory).

The engine knows nothing about software. It moves work through stations and asks a command what happened at each step. Everything here is what turns that into a line that takes a person's request to tested, merged code: the line's layout, the step executor, the briefs each agent reads, and the rules for each stack.

It is an example to read and adapt. It is not a product you can install and run by itself: see "What it still needs" below.

## How the pieces fit

| Path | What it is |
|---|---|
| `factory/line.json` | The line: stations, workers, routings and workflows, read by the engine as its config. `flow.json` and `lean.json` are two other layouts of the same line. |
| `factory/src/bin/cms-step.rs` | The step executor, given to the engine's harness as its `perform` and `message` command. One process a step: it reads the step and the work on standard input and prints a verdict. |
| `factory/src/copy.rs` | The work's own git worktree and branch, the `just` recipes (run, certify, demo), the merge, and the evidence upload. |
| `factory/src/parts.rs`, `report.rs` | Which story criteria or journey stages still lack a test, and what a failed run's report says of each. |
| `factory/roles.json` | Which of the server's tools each role's agent may call. |
| `factory/prompts`, `factory/prompts-flow` | The brief for every agent step, as `<workflow>/<step>.md`. |
| `factory/scaffold-kit` | The skills an app is given when the line first takes it up. The entries are links into `plugins/`. |
| `factory/package` | How the Homebrew package is assembled, and the `workflow` command that runs one plant for each project. |
| `plugins/core` | The rules for every project whatever its language, and the evidence, structure and enforcer tools the recipes call. |
| `plugins/elixir`, `phoenix-web`, `phoenix-contexts`, `ash`, `rust`, `dioxus` | One plugin a stack: skills for each role, checks, and the list of files that keep tests honest. |
| `plugins/claude/directory/skills` | The five steps (specify, clarify, plan, tasks, implement) the scaffold kit links to. |

What the executor enforces rather than asks for is the part worth reading:

- A tester writes tests only in its own folder, and a builder never changes them. Either one's changes outside its lane are put back.
- New tests must fail, and fail because the thing is not built, before anyone builds to them.
- A builder gets a fixed number of fix rounds, and a dispute over a test is ruled on by what happened to the test, not by what was said.
- A step that judges or sorts leaves the checkout as it found it.
- A journey's demo that shows no picture or recording is not a demo.

## Build and test

```sh
cd factory
cargo build
cargo test
```

The engine is fetched from its public git repository at the revision `Cargo.lock` names. The tests stand in a shell script for the agent runner and need `git`, `just` and `curl` on the PATH. They need no server and no model.

## What it still needs

- **An agent runner.** Agent steps run `linehand step` (or whatever `LINEHAND_BIN` names; `ALLOY_BIN` is still read as a fallback) with `--prompts <dir> --cwd <dir> --max-turns <n> --unrestricted --tools <list>`, and optionally `--session`, `--model`, `--mcp-config` and `--mcp-tools`. It is given the work as JSON on standard input and must print `{"verdict", "note"}` as JSON. The runner is [linehand](https://github.com/Code-My-Spec/linehand) (MIT OR Apache-2.0), a Rust port of Alloy by Chris O'Halloran. It is a separate repository and is not included here. Any runner that keeps that contract will do.
- **The CodeMySpec server, optionally, for a signed-in plant.** It is used only when `FACTORY_SERVER` and `FACTORY_TOKEN` are set. With both set, the executor asks the server for a clone token (`/api/repo/clone_token`), sends it evidence (`/api/evidence`), and gives agents the server's MCP tools (`/mcp/harness`). The briefs name those tools (`ask_questions`, `create_queue_entry`, the issue tools). Without the two variables none of that is called, but the product manager's and manager's briefs assume the tools are there.
- **The engine's harness.** `harness serve` and `harness work` come from the [factory](https://github.com/Code-My-Spec/factory) repository.
- **Two Elixir libraries the Phoenix and Ash briefs name.** `client_utils` ([Code-My-Spec/client_utils](https://github.com/Code-My-Spec/client_utils), Apache-2.0) and the `mix cms_gen.*` generators ([Code-My-Spec/code_my_spec_generators](https://github.com/Code-My-Spec/code_my_spec_generators), MIT). Both are open source.
- **Tools on the machine.** `git`, `just`, `jq`, `curl`, and for browser walks `agent-browser`.

Agents are run with `--unrestricted`: they may run any command in the work's copy. Run a plant only on a machine and a repository where that is acceptable.

## What is not included

- The agent runner. It is open at [Code-My-Spec/linehand](https://github.com/Code-My-Spec/linehand).
- The CodeMySpec server: the order book, the interview questions, the issue tracker, evidence storage and sign-in.
- The hosting plugin (deploys, backups and secrets on CodeMySpec's servers). The Dioxus scaffold keeps its `Dockerfile`, `bin/server` and `bin/migrate`, but has no deploy config or workflows.
- Git history. This repository starts fresh.

The connector plugins for Claude, Codex and Antigravity are in [Code-My-Spec/plugins](https://github.com/Code-My-Spec/plugins).

## Licence

Apache-2.0. See `LICENSE` and `NOTICE`. Not affiliated with GitHub Spec Kit, whose five-step shape the flow line follows.
