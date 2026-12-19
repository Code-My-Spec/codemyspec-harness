# Where these rules come from

Checked 2026-12-10. `deps/<package>/...` is the file as shipped in the
package's hex release at the version named, so a project can read the same file
in its own `deps/` at its own version; the hexdocs page is the same text.
"House" marks a rule CodeMySpec keeps from running the loop on real apps, not
one the Ash docs state. Where a rule here and the installed package disagree,
the package wins; fix the rule.

## The coder skill and `resources.md`

| Rule | Source |
|---|---|
| Domain code interface is the only way in; no `Ash.get!`/`Ash.Query` in a page; `get_by:`, `load:`, `query:` options | ash 3.40.0 `deps/ash/usage-rules/code_interfaces.md`; [code interfaces](https://hexdocs.pm/ash/code-interfaces.html) |
| `can_<name>?` per `define` | ash 3.40.0 `deps/ash/documentation/topics/resources/code-interfaces.md` (Authorization functions) |
| `scope:` in place of `actor:`/`tenant:` | ash 3.40.0 `deps/ash/lib/ash/scope.ex`; `usage-rules/code_interfaces.md` |
| Specific actions, business logic in actions | ash 3.40.0 `deps/ash/usage-rules/code_structure.md`, `usage-rules/actions.md` |
| Ash 3 accepts no attributes unless listed in `accept` | ash 3.40.0 `deps/ash/documentation/dsls/DSL-Ash.Resource.md` (`default_accept`) |
| Validations check, changes set; no validation that repeats `allow_nil?`/`constraints` | ash 3.40.0 `deps/ash/usage-rules/actions.md` (Using Validations, Avoid redundant validations) |
| Updates atomic by default; `atomic_update`, `expr(now())`; `require_atomic? false` only for hooks reading the record | ash 3.40.0 `deps/ash/usage-rules/actions.md` (Atomic Changes, Using `require_atomic? false`) |
| `manage_relationship` with an argument; types | ash 3.40.0 `deps/ash/usage-rules/relationships.md` (Managing Relationships) |
| Identities, `eager_check?` | ash 3.40.0 `deps/ash/documentation/topics/resources/identities.md`; ash_postgres 2.16.0 `usage-rules/custom_indexes.md` (identities get unique indexes) |
| before/after_action inside the transaction, before/after_transaction outside | ash 3.40.0 `deps/ash/usage-rules/actions.md` |
| Notifiers after commit, at most once; `pub_sub` | ash 3.40.0 `deps/ash/documentation/topics/resources/notifiers.md`, `dsls/DSL-Ash.Notifier.PubSub.md` |
| Signals for other resources reacting; since 3.36 | ash 3.40.0 `deps/ash/usage-rules/signals.md`; `CHANGELOG.md` (v3.36.0, "introduce signals") |
| Must-happen effects belong in a job (Oban), not a notifier | ash 3.40.0 `deps/ash/documentation/topics/resources/notifiers.md` (When you really need an event to happen) |
| Reads filtered, not refused (`NotFound`/fewer rows); `access_type :strict` | ash 3.40.0 `deps/ash/documentation/topics/security/policies.md` (Read Actions and Filtering Behavior; Access Type) |
| `authorize_if` lines are OR; `forbid_unless` for AND; `bypass` for admins; `field_policies` | ash 3.40.0 `deps/ash/usage-rules/authorization.md` |
| No actor: create refused, read filtered; `Invalid` with `relate_actor` | policies.md above for reads; `Invalid` with `relate_actor`: house (seen on a real app) |
| `authorize?: false` for seeds and setup only | ash 3.40.0 `usage-rules/authorization.md` allows it for administrative actions; never in a page: house |
| Calculations and aggregates, loaded with `load:` | ash 3.40.0 `deps/ash/usage-rules/calculations.md`, `usage-rules/aggregates.md` |
| `mix ash.codegen <name>`, `--check`, `--dev`; `ash.migrate` | ash 3.40.0 `deps/ash/lib/mix/tasks/ash.codegen.ex`, `usage-rules/migrations.md`; ash_postgres 2.16.0 `usage-rules/migrations.md` (its "generate and run" for `--dev` is wrong: the generator does not migrate) |
| `references`, `check_constraints` | ash_postgres 2.16.0 `deps/ash_postgres/usage-rules/foreign_keys.md`, `check_constraints.md` |
| Tenant migrations: `mix ash_postgres.migrate --tenants`; `ash.setup` runs them, `ash.migrate` does not | ash_postgres 2.16.0 `lib/mix/tasks/ash_postgres.migrate.ex`, `lib/data_layer.ex` (setup); `documentation/topics/advanced/schema-based-multitenancy.md` |
| Read each package's `usage-rules.md` | ash 3.40.0 `deps/ash/documentation/topics/development/working-with-llms.md`; usage_rules 1.3.1 README |
| `mix usage_rules.sync` from `mix.exs` config, `link: :markdown`, `search_docs` | usage_rules 1.3.1 README and `lib/mix/tasks/` ([docs](https://hexdocs.pm/usage_rules)) |
| Generators `ash.gen.*` with `--yes` | ash 3.40.0 `deps/ash/usage-rules/generating_code.md`, `lib/mix/tasks/gen/`; `ash_phoenix.gen.live`: ash_phoenix 2.3.26 `lib/mix/tasks/ash_phoenix.gen.live.ex` |
| Multitenancy does not check that the actor belongs to the tenant; membership policy | house (the multitenancy guide leaves authorization to policies, `documentation/topics/advanced/multitenancy.md`) |

## `forms.md`

| Rule | Source |
|---|---|
| `form_to_<name>` with `extensions: [AshPhoenix]`; record first for updates; `define` args ignored for forms | ash_phoenix 2.3.26 `deps/ash_phoenix/usage-rules/form_integration.md`, `lib/transformers/add_form_code_interfaces.ex` |
| `to_form/1` needed; params key `"form"` | ash_phoenix 2.3.26 `lib/ash_phoenix/form/form.ex` (Access raises without `to_form`; `as:` defaults to `"form"`) |
| Nested forms from `manage_relationship`, `inputs_for`, `add_form`/`remove_form`; load before `for_update` | ash_phoenix 2.3.26 `usage-rules/nested_forms.md`, `usage-rules/best_practices.md` |
| Errors with no field need a flash | ash_phoenix 2.3.26 `usage-rules/error_handling.md` |

## `auth_and_accounts.md` and the qa skill

| Rule | Source |
|---|---|
| `mix igniter.install ash_authentication_phoenix`; `add_strategy` takes `password`, `magic_link`, `api_key` in 4.x | ash_authentication_phoenix 2.17.4 `documentation/tutorials/get-started.md`; ash_authentication 4.15.4 `lib/mix/tasks/ash_authentication.add_strategy.ex` |
| Session assigns `current_user`; installer writes no `on_mount`, LiveViews declare `LiveUserAuth` | ash_authentication_phoenix 2.17.4 `lib/ash_authentication_phoenix/live_session.ex`, `lib/mix/tasks/ash_authentication_phoenix.install.ex` |
| `bypass AshAuthentication.Checks.AshAuthenticationInteraction` | ash_authentication 4.15.4 `lib/mix/tasks/ash_authentication.install.ex`, `lib/ash_authentication/checks/ash_authentication_interaction.ex` |
| `TOKEN_SIGNING_SECRET` read at boot in prod | ash_authentication 4.15.4 `lib/mix/tasks/ash_authentication.install.ex` (runtime.exs); Kamal wiring: house |
| `store_in_session` in tests; needs a user from a sign-in/register action when token presence is required | ash_authentication 4.15.4 `documentation/topics/testing.md`, `lib/ash_authentication/plug/helpers.ex` |
| `bcrypt_elixir` is a required NIF dependency | hex.pm API, ash_authentication 4.15.4 and ash_authentication_phoenix 2.17.4 requirements; bcrypt_elixir builds with make |
| Generators with `Ash.Generator`; unique values per test | ash 3.40.0 `deps/ash/usage-rules/testing.md` |
| `Ash.Test.assert_has_error` | ash 3.40.0 `deps/ash/lib/ash/test.ex` |
| `disable_async?`, `missed_notifications: :ignore` in test config | ash 3.40.0 `deps/ash/documentation/topics/development/testing.md` |
| `Ash.can?` answers true where a policy only filters | ash 3.40.0 `deps/ash/lib/ash.ex` (`can?` sets `maybe_is: true`) |
| Never `authorize?: false` in a test of who may do it | house; Ash's `usage-rules/testing.md` suggests it where authorization is not the focus, and the qa skill says it does not win here |

## `scaffold.md`

| Rule | Source |
|---|---|
| `mix igniter.new <app> --with phx.new --install ash,ash_phoenix,...` | ash 3.40.0 `deps/ash/documentation/tutorials/get-started.md` (its command installs `ash,ash_phoenix`; ash_postgres and the auth packages are added here) |
| simple_sat in place of picosat_elixir | ash 3.40.0 `documentation/tutorials/get-started.md`; ash `mix.exs` (both optional); picosat on a path with a space: house |
| crux picks the solver at compile; recompile crux after switching | crux 0.1.5 `lib/crux/implementation.ex` |
| Browser preview runs Ash 3.40.1 and ash_postgres 2.16.0 with simple_sat | house, 2026-12-10 |
| Which extension packages run in the browser preview, and their download cost | house, 2026-12-11 |

## `packages.md`

Versions: hex.pm API (`https://hex.pm/api/packages/<name>`, `latest_stable_version`), 2026-12-10.
Purpose, installer and NIFs: each package's hex release tarball, at that version
(README, `documentation/tutorials/`, `lib/mix/tasks/<package>.install.ex`, and
the release's `requirements`). Docs: `https://hexdocs.pm/<package>`.

| Entry | Its own words, at the version listed |
|---|---|
| ash_state_machine | getting-started tutorial: `transition_state/1` in actions, `transitions` with `from`/`to`; ships `ash_state_machine.install` |
| ash_archival | `documentation/topics/how-does-ash-archival-work.md`: destroys set `archived_at`; no installer |
| ash_paper_trail | getting-started tutorial: version resource per resource, `:snapshot`/`:changes_only`, `belongs_to_actor`; no installer |
| ash_events | README: central event log, replay; requires ash_postgres and bcrypt_elixir (hex requirements) |
| ash_oban | `documentation/tutorials/getting-started-with-ash-oban.md`: background actions and triggers; installs Oban; requires postgrex |
| ash_money | `documentation/tutorials/getting-started-with-ash-money.md`: wraps ex_money; adds an AshPostgres extension |
| ash_double_entry | README: ledger accounts, transfers, balances; "only necessary for certain Ash applications"; ships an installer |
| ash_cloak | getting-started tutorial: encrypts attributes, any data layer; `encrypt_nil?` note |
| ash_slug | README: `change slugify(:text, into: :text_slug)` |
| ash_rate_limiter | README: Hammer-backed limits; `mix igniter.install ash_rate_limiter` |
| reactor | README: saga orchestrator with undo; ash 3.40.0 `documentation/dsls/DSL-Ash.Reactor.md` for Ash steps |
| ash_json_api, ash_graphql, ash_typescript, ash_admin | their getting-started guides / README; ash_typescript requires ash >= 3.40.1 (hex requirements) |
| ash_csv, ash_sqlite | getting-started tutorials; ash_sqlite's ecto_sqlite3 → exqlite is a NIF |
| usage_rules | README 1.3.1 |
| ash_ai | README 1.5.6; not used here by the project owner's choice |

"Reach for it when" and "not when" lines are house guidance built on the
purpose each package states; the packages' docs rarely say when not to use them.
