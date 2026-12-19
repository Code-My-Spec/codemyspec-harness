---
name: elixir-qa
description: Gives QA what an Elixir project adds to the loop's rules: where an ExUnit test lives, how it is named and tagged, outside calls and flaky tests. Read it before writing a test in an Elixir project.
---

# Elixir, for QA

The loop's rules are in the qa skill. This is how they are kept in an Elixir
project.

- Tests are ExUnit, under `test/` of the work's project, in files ending `_test.exs`.
- The test's name carries `<id>: criterion N`. Tag it `@tag criterion: "<scenario id>"` when your first message gives the scenario's id.
- A journey stage is one test tagged `@tag stage: "<stage id>"`, in the journey's one file under `test/journeys/`, tagged `@moduletag journey: "<slug>"`, in the YAML's order.
- Run one file with `env -C <the work's directory> mix test <file>`, and see it fail for the reason the criterion names before you commit.
- Never use `Process.sleep`, `rescue`, `try` or `apply` in a test to get past something, because the project's credo checks refuse them and the reviewer is shown any change to those checks.

## Example

```elixir
@tag criterion: "6y7pe5xs"
test "task-title: criterion 1 saving a task with no title is refused", %{conn: conn} do
  # act and assert the way the framework's qa skill says
end
```

## Beside this file

- `cassettes.md`: when a test goes through code that calls an outside service, for recording the real answer and replaying it.
- `flakes.md`: when a test passes and fails on the same code.

Where the project's files and this one disagree, the project's files win.
