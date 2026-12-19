## Browser tests (executable specs)

A journey is a short list of stages, each one thing a person can check in a browser. Each journey is tested by walking it in a real browser with plain Playwright (`@playwright/test`, TypeScript). The tests are the specification in a form that runs: they are written from the plan before the app is built, by someone other than the builder, and the builder does not change them.

### Where they live and how they run

- One spec file a journey: `test/journeys/<journey id>.spec.ts`. Helpers shared by its tests go in `test/journeys/steps/`. Nothing else lives in `test/journeys/`, and nothing of the tests lives outside it.
- One `test` a stage, in the journey's order, named `"<journey id>: stage N - <the stage's name>"`, N counting from 1. The name is how a result is matched to its stage: keep it exact.
- Import `test` and `expect` from `../support/journey`, never from `@playwright/test`: that `test` empties the app before each test.
- Every test starts on an empty app and stands alone. What a stage starts on (an account, a signed-in person, a contact) it makes first, through the app's own pages, with a helper from `steps/`. Never reach into the database, never post to an address by hand, never build a session or a cookie.
- Run them with `bin/journeys` (all), `bin/journeys test/journeys/<journey id>.spec.ts` (one journey) or `bin/journeys -g "stage 3"` (one stage). It starts the app on a port and database of its own and stops it after. Never start the app yourself for a test run.

A stage's test, whole:

```ts
import { test, expect } from '../support/journey';
import { setUpStudio } from './steps/studio';

test('add-a-contact: stage 2 - Saved', async ({ page }) => {
  await setUpStudio(page); // through the app's own pages, ending on an assertion of the page it leaves you on
  await page.goto('/contacts/new');
  await page.getByLabel('Name').fill('Jo Lee');
  await page.getByLabel('Email').fill('jo@lee.test');
  await page.getByRole('button', { name: 'Save contact' }).click();
  await expect(page.getByRole('heading', { name: 'Jo Lee' })).toBeVisible();
  await expect(page.getByText('jo@lee.test')).toBeVisible();
});
```

### How a test finds things

- Find things the way a person does: `getByRole('button', { name: 'Save contact' })`, `getByRole('link', ...)`, `getByRole('heading', ...)`, `getByLabel('Email')`, `getByText(...)`. Never a CSS class, an id, an XPath or a test id.
- Use the plan's exact words for every name, label, heading and message.
- Where a page has several of the same control, narrow to the row or section first: `page.getByRole('row', { name: 'Rye Bakery' }).getByRole('button', { name: 'Delete contact' })`. Never `.first()`, `.nth()` or `.last()` to pick one of several.

### How a test checks things

- Where a page keeps hidden copies of a field until asked for (a second form behind a link), take the one a person sees: `page.getByLabel('Email').filter({ visible: true })`. `getByLabel` and `getByText` count hidden elements; `getByRole` does not.
- Web-first assertions only: `await expect(locator).toBeVisible()`, `toHaveText`, `toContainText`, `toHaveValue`, `toHaveCount`, `toBeHidden`, `await expect(page).toHaveURL(...)`. They keep looking until it is so, or fail after a few seconds.
- Never read the page once and judge what you read: no `textContent()`, `innerText()`, `allTextContents()`, `isVisible()`, `count()`, `page.content()` or `page.evaluate()` feeding an `expect` or an `if`. A page that has not caught up fails such a check, and the builder cannot fix your test.
- After anything that changes the page (a click that saves, signs in, deletes or goes somewhere), assert something only the new state shows, its heading or the saved row, before the next fill or click.
- Never click the link to the page you are already on. To start somewhere, `page.goto` its address.
- No fixed waits: no `waitForTimeout`, no sleeps, no `networkidle`. No longer timeouts on one call to get it past.
- No `test.only`, `test.skip`, `test.fixme` or `test.fail`, no retries, no `try`/`catch` around a step, no `if` that lets a test pass two ways.
- Assert what the stage says a person sees, and no more. A test that asks for something the plan does not say is wrong.

### Before the app is built

Run the tests once when you have written them. Every test must fail, and for one reason only: the page or control it looks for is not there yet (an assertion or a locator that timed out). A test that fails any other way (a `TypeError`, a `ReferenceError`, a file that does not load, an import that is not found, a connection refused) is broken, and is put right before anyone builds to it.

### What the app owes the tests

These are rules for the builder, and they are good for people too:

- Every field has a label, every button and link names what it acts on ("Save contact", "Delete note", never a bare "Save" or "Delete"), every page has one heading that says what it is, and an empty list says so in words.
- A form is not enabled until it will keep what is typed into it: a page that connects after it loads keeps its fields disabled until then.
- A message the plan gives is shown as text on the page.
- The address of something that is not there (deleted, or never made) shows a page that says so in words, such as "Contact not found", never the framework's error page.
- Never add to the app for a test's sake what a person would not want: no branch that runs only under test, no label or hidden text placed for one locator, no page reload or script put in to get past a test's timing. If a test is wrong, say which and why to whoever wrote it; do not bend the app, and do not touch the test.
