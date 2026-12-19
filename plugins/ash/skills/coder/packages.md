# Ash packages

Before hand-rolling one of these features, use the package. Versions are hex's
latest stable as of 2026-12-10; take the one the project's `mix.lock` has, or
the latest when adding it. Once a package is in `deps/`, its own
`usage-rules.md` (where it ships one) and its hexdocs guides are the rules for
it, ahead of this file. Where each line here comes from is in `sources.md`.

**Adding one.** `mix igniter.install <package> --yes` adds the dependency and
runs the package's installer where it ships one ("installer" below); where it
ships none, it only adds the dependency, and the package's getting-started
guide says what to put in the resource. Then `mix ash.codegen <name>` for any
table it adds, as for any resource change. Add a package only when a criterion
needs it (`technical_strategy.md` in the elixir coder skill).

**Browser preview.** "Server-only" marks a package that needs an outside
service or serves requests, which the browser preview (Popcorn wasm with
PGlite) cannot do; "untested" means no one has tried it there yet. A NIF
compiles into the bundle but fails when called. Each package adds to the
download, so add only what a criterion needs.

## Already in an Ash project

- **ash** 3.41.0 ([docs](https://hexdocs.pm/ash)): resources, actions, policies, code interfaces, calculations, aggregates, notifiers, signals, multitenancy. Usage rules: yes. Browser: runs.
- **ash_postgres** 2.16.0 ([docs](https://hexdocs.pm/ash_postgres)): the Postgres data layer and its codegen. Installer; usage rules: yes. Browser: runs, over PGlite.
- **ash_phoenix** 2.3.26 ([docs](https://hexdocs.pm/ash_phoenix)): `AshPhoenix.Form`, `form_to_*` code interfaces, `mix ash_phoenix.gen.live`. Installer; usage rules: yes. Browser: runs (tested 2026-12-11).
- **ash_authentication** 4.15.4 and **ash_authentication_phoenix** 2.17.4 ([docs](https://hexdocs.pm/ash_authentication), [docs](https://hexdocs.pm/ash_authentication_phoenix)): sign-in (password, magic link, API key, OAuth) with its pages. Reach for it for any sign-in; never `phx.gen.auth` in an Ash app. Installers; usage rules: ash_authentication only. Both require `bcrypt_elixir`, a NIF that cannot be called in the browser. Browser: the password strategy of ash_authentication 5.0.0-rc.22 runs with a hash provider that calls bcryptjs in the page, and its hashes verify on the server and the reverse (tested 2026-12-11); the other strategies and ash_authentication_phoenix need the server. Use the newest release, release candidates included: 4.x requires assent below 0.3.0, which carries a Hex security advisory that only the 5.0 line (assent 0.4.0) clears. 5.x needs a primary read action on the token resource and two more hash-provider callbacks (`minimum_entropy/0`, `deterministic?/0`).
- **simple_sat** 0.1.4 or **picosat_elixir** 0.2.3: the policy solver Ash needs, one or the other. picosat is faster and a NIF (server-only, and fails to compile on a path with a space); simple_sat is plain Elixir and runs in the browser. `scaffold.md` says how to switch.
- **igniter** 0.9.0 ([docs](https://hexdocs.pm/igniter)): the installers and generators; dev and test only.

## Reach for one before writing it yourself

- **ash_state_machine** 0.3.1 ([docs](https://hexdocs.pm/ash_state_machine)): a status with allowed transitions (`draft -> published -> archived`), each transition an action. Reach for it when a criterion says what may follow what. Not for a plain flag with no transitions. Installer. Browser: runs (tested 2026-12-11).
- **ash_archival** 2.0.5 ([docs](https://hexdocs.pm/ash_archival)): soft delete. Destroys set `archived_at` and reads hide archived rows. Reach for it when "deleted" things must be kept or restored. Not when a row must really go (personal data erasure). No installer. Browser: runs (tested 2026-12-11).
- **ash_paper_trail** 0.8.1 ([docs](https://hexdocs.pm/ash_paper_trail)): a version table per resource, of snapshots or changes, with the actor. Reach for it for "history", "who changed this", an audit trail. Not for rebuilding state from events (ash_events). No installer. Browser: runs (tested 2026-12-11).
- **ash_events** 0.8.2 ([docs](https://hexdocs.pm/ash_events)): one event log for many resources, with replay. Reach for it when the log is the record and must be replayable. Not for a plain change history (ash_paper_trail). Requires ash_postgres and `bcrypt_elixir`. Browser: runs (tested 2026-12-11); the bcrypt NIF sits unused. Installer; usage rules: yes.
- **ash_oban** 0.10.3 ([docs](https://hexdocs.pm/ash_oban)): runs an action in the background, on a schedule, or when rows match a condition ("trigger"). Reach for it for anything that must happen later or must not be lost (emails, retries, nightly jobs). Not for an at-most-once broadcast (a `pub_sub` notifier) or work that must finish inside the request. Installs Oban too; needs a Postgres connection: server-only. Installer; usage rules: yes.
- **ash_money** 0.2.8 ([docs](https://hexdocs.pm/ash_money)): a `Money` type (amount and currency) with Postgres storage, over `ex_money`. Reach for it for any price, balance or payment amount. Not for a unitless number. Installer; usage rules: yes. Browser: runs (tested 2026-12-11), but its locale data adds about 2.6 MB compressed to the download.
- **ash_double_entry** 1.1.1 ([docs](https://hexdocs.pm/ash_double_entry)): accounts, transfers and balances for a ledger, over ash_money. Reach for it when money moves between accounts and balances must reconcile. Its own README says most apps do not need it. Installer. Browser: runs (tested 2026-12-11).
- **ash_cloak** 0.5.0 ([docs](https://hexdocs.pm/ash_cloak)): encrypts chosen attributes at rest, with a Cloak vault you supply. Reach for it for tokens, secrets and sensitive personal fields. Set `encrypt_nil?: false` where a nil must stay queryable. No installer. Browser: untested.
- **ash_slug** 0.3.0 ([docs](https://hexdocs.pm/ash_slug)): a slug from another attribute, as a change. Reach for it for URL slugs. No installer. Browser: runs (tested 2026-12-11); adds about 0.4 MB compressed.
- **ash_rate_limiter** 2.0.1 ([docs](https://hexdocs.pm/ash_rate_limiter)): limits how often an action may run, with Hammer. Reach for it for sign-in, invites and public endpoints. Installer. Browser: untested.
- **reactor** 1.0.8 ([docs](https://hexdocs.pm/reactor)): a saga of steps with undo, run concurrently where they allow; Ash actions can be steps. Reach for it when one request spans several resources or outside services that must all succeed or be undone. Not for a single action's hooks. Installer; usage rules: yes. `reactor_req`, `reactor_file` and `reactor_process` add HTTP, file and process steps. Browser: reactor and `Ash.Reactor` run (tested 2026-12-11).

## APIs, admin and tooling

- **ash_json_api** 1.8.0 ([docs](https://hexdocs.pm/ash_json_api)): a JSON:API endpoint (and OpenAPI) from the code interface's actions. Reach for it when a criterion asks for a REST API. Installer; usage rules: yes. Server-only in practice (it is a Phoenix endpoint).
- **ash_graphql** 1.13.1 ([docs](https://hexdocs.pm/ash_graphql)): a GraphQL API over Absinthe. Reach for it when a criterion asks for GraphQL. Installer; usage rules: yes. Server-only in practice.
- **ash_typescript** 0.20.0 ([docs](https://hexdocs.pm/ash_typescript)): typed TypeScript clients for chosen actions. Reach for it when a JS front end calls the app. Needs ash 3.40.1 or later. Installer; usage rules: yes.
- **ash_admin** 1.5.1 ([docs](https://hexdocs.pm/ash_admin)): a LiveView admin over every resource. Reach for it for an internal operator page; never as the product's own UI. Installer.
- **ash_csv** 0.9.10 ([docs](https://hexdocs.pm/ash_csv)): a data layer over a CSV file. Reach for it to read a fixed file as a resource. Not for importing uploads into Postgres (a generic action does that). Browser: runs (tested 2026-12-11), but the file lives in memory and is lost on reload.
- **ash_sqlite** 0.3.1 ([docs](https://hexdocs.pm/ash_sqlite)): the SQLite data layer. Not in a Postgres project. Its driver is a NIF: server-only.
- **ash_ops** 0.3.0 ([docs](https://hexdocs.pm/ash_ops)): actions as mix tasks, for operators.
- **opentelemetry_ash** 0.1.4 and **ash_appsignal** 0.2.6: tracing; only when the project already exports traces.
- **usage_rules** 1.3.1 ([docs](https://hexdocs.pm/usage_rules)): gathers packages' usage rules into `AGENTS.md`/`CLAUDE.md`, configured in `mix.exs` (`usage_rules: [file: "AGENTS.md", usage_rules: [{~r/^ash/, link: :markdown}]]`) and run with `mix usage_rules.sync`. `link: :markdown` writes a link to `deps/<package>/usage-rules.md` instead of copying it, which keeps a generated app's files short; inlining is its default. `mix usage_rules.search_docs` searches the installed packages' hexdocs. Dev only. A project without it reads `deps/<package>/usage-rules.md` directly.

## Not used here

- **ash_ai** 1.5.6: LLM features and an MCP server. Not a dependency of a CodeMySpec app.
- **ash_mysql**, **ash_storage**: in the ash-project org but not on hex.
- Third-party packages (ash_pagify, ash_backpex, ash_geo, ash_rbac and others): only when a criterion needs one and its own docs check out; record the choice as `technical_strategy.md` says.
