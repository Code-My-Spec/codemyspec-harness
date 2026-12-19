# Domains, resources and actions

## Deciding where code belongs

For each criterion, decide:

- **Surface**: the screen or endpoint the person uses. A LiveView or a controller.
- **Action**: what the person is doing, named for it (`:complete`, `:invite_member`), on the resource that holds the record. One criterion is usually one action, or one rule on an action that is there.
- **Domain**: the group of resources the action's resource belongs to (`MyApp.Tasks`). The domain is the only public way in.

Add to what is there before adding beside it: a validation before a new action,
an action before a new resource, a resource before a new domain. A domain per
criterion scatters one subject across many modules.

## Naming and files

- Domain: `<App>.<Domain>` in `lib/<app>/<domain>.ex`.
- Resource: `<App>.<Domain>.<Resource>` in `lib/<app>/<domain>/<resource>.ex`.
- Every domain is listed in `config :<app>, ash_domains: [...]`.

## A resource

```elixir
defmodule MyApp.Tasks.Task do
  use Ash.Resource,
    domain: MyApp.Tasks,
    data_layer: AshPostgres.DataLayer,
    authorizers: [Ash.Policy.Authorizer]

  postgres do
    table "tasks"
    repo MyApp.Repo
  end

  attributes do
    uuid_primary_key :id
    attribute :title, :string, allow_nil?: false, public?: true
    attribute :done_at, :utc_datetime_usec
    timestamps()
  end

  relationships do
    belongs_to :owner, MyApp.Accounts.User, allow_nil?: false
  end

  actions do
    defaults [:read, :destroy]

    create :create do
      accept [:title]
      change relate_actor(:owner)
    end

    update :complete do
      accept []
      change set_attribute(:done_at, &DateTime.utc_now/0)
    end
  end

  policies do
    policy action_type(:create) do
      authorize_if actor_present()
    end

    policy action_type([:read, :update, :destroy]) do
      authorize_if relates_to_actor_via(:owner)
    end
  end
end
```

## The code interface

Define each action a caller uses on the domain, and call only that:

```elixir
defmodule MyApp.Tasks do
  use Ash.Domain, extensions: [AshPhoenix]

  resources do
    resource MyApp.Tasks.Task do
      define :create_task, action: :create
      define :list_tasks, action: :read
      define :complete_task, action: :complete
    end
  end
end
```

```elixir
{:ok, task} = MyApp.Tasks.create_task(%{title: "Buy milk"}, actor: user)
tasks = MyApp.Tasks.list_tasks!(actor: user)
```

Always pass `actor:` (or `scope:`, where the app has an `Ash.Scope`). A call
with no actor is a call nobody is allowed to make: a create or update is
refused as `Forbidden` (or `Invalid` where the action has `relate_actor`), and
a read is filtered, so it returns no rows. `authorize?: false` is for seeds and
test setup only, never for a page.

A page asks the code interface for what it shows, not `Ash.Query` or
`Ash.get!`: `define :get_task, action: :read, get_by: [:id]` for one record, and
the call's `load:` and `query: [filter: ..., sort: ..., limit: ...]` options for
related data, calculations and lists. Whether to show a button is
`MyApp.Tasks.can_complete_task?(user, task)`, which every `define` gets.

## Actions

- Name an action for what the person does (`:complete`, `:archive`), not `:update` with a flag. Ash 3 accepts no attribute unless the action lists it in `accept`; list only what the person may set, and take everything else as an `argument` or set it in a `change`.
- A `validate` only checks; a `change` sets values. Do not add a validation an attribute's `allow_nil?` or `constraints` already make, unless the criterion names its message.
- Updates and destroys run atomically by default. Write a counter as `change atomic_update(:count, expr(count + 1))` and a time as `expr(now())`. Add `require_atomic? false` only when a hook must read the loaded record, and say why in a comment.
- Records related through the form (a task's tags, an order's lines) arrive as an `argument` and are written with `change manage_relationship(:tags, type: :append_and_remove)`, never by a second call from the page.
- Unique values are an `identities` entry (`identity :unique_email, [:email]`); codegen writes the unique index. Add `eager_check?: true` where a form should say "taken" before submit.
- Work in the same transaction goes in `Ash.Changeset.before_action`/`after_action` hooks inside a change module; a call to the outside world goes in `before_transaction`/`after_transaction`.
- A LiveView told of a change is a `pub_sub` notifier on the resource (`Ash.Notifier.PubSub`), sent after the commit, at most once. Another resource reacting to the action is a signal (`emit`, Ash 3.36 and later). A side effect that must happen is a background job (`packages.md`, ash_oban).

## Policies

- Reads are filtered, not refused: a person not allowed sees fewer rows, or `NotFound` for one. Set `access_type :strict` on a policy only where the criterion says the person is told they may not.
- In one policy, `authorize_if` lines are alternatives: the first that decides wins. For "admin and owner", use `forbid_unless` for the first, or two policies, which must all pass.
- `bypass` is for admins only. A field only some may see is a `field_policies` entry, not a check in the template.
- Sign-in's own reads and writes pass through a `bypass AshAuthentication.Checks.AshAuthenticationInteraction` that the installer writes on the user resource; leave it there.

## Rules

| Belongs | Where | Never |
|---|---|---|
| What a field must be | attribute options, `validations`, a `validate` on the action | a check in the LiveView |
| What happens on an action | `change` on the action | a function wrapping the action that does more |
| Who may do it | `policies` | an `if` on the user in the page or the caller |
| Which rows a person sees | a policy filter, or the resource's multitenancy | a `where` added by the caller |
| A derived value | `calculations` (`calculate :full_name, :string, expr(...)`), loaded with `load:` | computing it in the template |
| A count, sum or "has any" over related rows | `aggregates` (`count :open_tasks, :tasks do filter expr(is_nil(done_at)) end`) | `Enum.count` over a loaded list, or `Ash.count!` in a domain function |
| A feature a package already does (state machine, soft delete, audit trail, jobs, money, API, admin) | the package (`packages.md`) | a hand-rolled status field, `deleted_at` filter, history table or GenServer |

## Migrations

1. Change the resource.
2. `mix ash.codegen <short_name_of_the_change>`.
3. Read the migration it wrote in `priv/repo/migrations/`; edit it only to move data.
4. `mix ash.migrate`.
5. Commit the resource, the migration and `priv/resource_snapshots/` together.

`mix ash.codegen --check` exits non-zero when a resource has changes with no
migration, and when a `_dev` migration is left. Certify runs it. While trying
shapes, `mix ash.codegen --dev` writes `_dev` migrations (run `mix ash.migrate`
after it, it does not migrate); the final named run replaces them with one.

A unique column is an identity, a foreign key's `on_delete` is a `references`
entry in the `postgres` block, and a rule the database must hold is a
`check_constraints` entry; codegen writes all three. A tenant migration (schema
multitenancy) runs with `mix ash_postgres.migrate --tenants`, not
`mix ash.migrate`.
