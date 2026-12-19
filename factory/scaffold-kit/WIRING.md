# Browser tests in the scaffold: plain Playwright

**For evals on other stacks only.** An app the line builds keeps the test library it came with (PhoenixTest, for a Phoenix app): the line's rules for a tester are in its briefs and name no library, it reads a stage's result from a CTRF or a SARIF report, and its `kit` step brings Spec Kit's steps (`spec-kit/`, `cms-step --kit`) and nothing else. What follows is the Playwright wiring the eval scaffold uses.

These files are the ones a scaffold ran with, with the hosted check off. `wiring/package-lock.json` goes to the app root beside `package.json`. `mix spex` stays in the recipes.

## What this folder holds

| File | Goes to | What it is |
|---|---|---|
| `wiring/AGENTS-browser-tests.md` | replaces the "Journey tests" section of the scaffold's `AGENTS.md` | The rules for the tests. Self-contained: no product names, so it can be published on its own. |
| `wiring/playwright.config.ts` | app root | One worker, no retries, `forbidOnly`, starts and stops the app (`webServer`), CTRF report, video when asked. |
| `wiring/package.json` | app root | `@playwright/test` only. Replaces the `playwright` entry in `assets/package.json`. |
| `wiring/bin/journeys` | `bin/journeys` | Picks the copy's port and database, builds assets, migrates, runs Playwright. |
| `wiring/test/support/journey.ts` | `test/support/` | The `test` the specs import: empties the app before each test. |
| `wiring/test/support/empty.sql` | `test/support/` | Truncates every table but the migrations'. |
| `wiring/test/support/ctrf-reporter.ts` | `test/support/` | Writes the run as CTRF JSON. 40 lines, no dependency. |
| `wiring/config-test.exs.snippet` | into `config/test.exs` | The app as the browser tests run it: a real pool, its own database, a server on its port. |
| `wiring/justfile.snippet` | replaces `run`, `certify`, `demo`, `ci`, `copy-setup`, `copy-teardown` | How the recipes call it. |

## Where things live, and whose they are

- `test/journeys/<journey id>.spec.ts` and `test/journeys/steps/*.ts`: the tester's. Nothing else is in that folder, so "the tests' folder" is one path and a line can guard it whole.
- `playwright.config.ts`, `package.json`, `bin/journeys`, `test/support/journey.ts`, `empty.sql`, `ctrf-reporter.ts`: the scaffold's. Neither the tester nor the builder should need to change them. A line that shows a reviewer changes to guarded paths should guard these (`--guards playwright.config.ts,bin/journeys,test/support`): a longer timeout or a retry there weakens every test.

## How the app runs for the tests

Today the journey tests run inside `mix test` and share the test's database transaction with the browser. Plain Playwright is another process and cannot. So:

- **Its own database.** `journeys_<folder name>`, beside the copy's unit-test database. Real commits, a normal connection pool (`config-test.exs.snippet`).
- **Its own port.** 4100 to 4899, worked out from the folder's name, so two copies run at once. `PORT` overrides it.
- **Started and stopped by Playwright.** `webServer` runs `mix phx.server` in the test environment, waits for it to answer and stops it at the end. Nobody starts the app by hand, and nothing is left running.
- **Emptied before every test.** `test/support/journey.ts` runs `RESET_CMD` (a `TRUNCATE` of every table, about 50 ms) before each test while the app keeps serving. So every stage's test stands alone, as today's do, and builds what it starts on through the pages. That costs seconds per stage in repeated setup, and buys two things the line needs: before the build every stage fails on its own account, and after a failed run every failing stage is named, not just the first of each journey.
- **One worker.** One database, so tests take turns.

## How the recipes and CI call it

`justfile.snippet` has them whole. In short: `run` and `certify` run the unit tests as now, then `bin/journeys --out <dir>`, which leaves `<dir>/journeys.ctrf.json`. `demo` is `bin/journeys --out <dir> --video`. `ci` installs Chromium and runs `bin/journeys`. `copy-setup` adds `npm ci`; `copy-teardown` drops the second database.

## The report a line reads

`<dir>/journeys.ctrf.json`, CTRF: `results.tests[]`, each with `name` (the test's title, so it carries `<journey id>: stage N`), `status` (`passed`, `failed`, `skipped`), and for a failure `message` and `trace`. A file that does not load leaves no test in the report and a non-zero exit, which is itself the signal that the tests did not run. Any tool that can write this file works the same way; nothing reads Playwright's own output.

## The demo

Playwright's own video: with `--video` every test records, and each stage's recording is `<dir>/playwright/<test>/video.webm`. No caption overlay and no pacing: the stage's name is the folder's. A failed test also keeps its trace (`trace.zip`), which shows every step, the page at each, and the network. If one film a journey is wanted, join the stage videos in order; that is not built here.

## What is removed from the scaffold

- The deps `phoenix_test` and `phoenix_test_playwright`, and `playwright` from `assets/package.json`.
- `test/support/journey_test_stage.ex` (stage captions, the wait for the live socket, the assets check).
- The `config :phoenix_test` blocks in `config/test.exs` and the `base_url` line in `test/test_helper.exs`.
- `CMS_JOURNEY_VIDEO_DIR` and `CMS_JOURNEY_PACE_MS`.
- The "Journey tests" section of `AGENTS.md`, with its list of which library calls raise. Its last point stays, as a rule for the app: a form is disabled until the page will keep what is typed.

## Not yet proven

- The hosted check: the run that proved these files had it off. Its image needs psql and Playwright's browser, and `bin/journeys` there writes no report folder.
- A page that connects after load can lose what is typed before it connects. Playwright waits for a field to be enabled, so the rule that forms stay disabled until connected is what makes this safe; an app that breaks the rule will fail at random.
