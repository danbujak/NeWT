# Lesson 8: Svelte screens

Goes with: [spec 007](../specs/007-accounts-screens.md) (app shell and accounts screens), the UI half. Reading time: about 20 minutes. Before this: [lesson 7](07-how-the-ui-talks-to-rust.md) (how the UI talks to Rust).

## What you'll learn

- The three languages in a web page (HTML, CSS, JavaScript), and how a `.svelte` file holds all three.
- How SvelteKit turns folders into screens (routes), and what the layout does.
- Components and their props.
- Svelte's "runes": `$state`, `$derived`, `$effect` and `$props`, which make the page update itself when data changes.
- The template blocks: `{#if}`, `{#each}`, `{#key}`, `{#await}` and `{@render}`.
- How a form sends what you typed to the core and shows the core's message beside a field.
- How the UI is tested without the real core.

Lesson 7 covered everything up to `commands.saveAccount(...)` in `bindings.ts`. This lesson is about what happens on the screen around that call.

## 1. HTML, CSS and JavaScript

The Tauri window shows a web page, the same kind a browser shows. A web page is built from three languages:

- **HTML** says what is on the page: headings, paragraphs, tables, buttons, form fields. `<h1>Accounts</h1>` is a heading; `<input type="checkbox">` is a checkbox. Each piece is an **element**, and elements nest inside each other. The browser keeps the page as a tree of elements in memory, called the **DOM** (Document Object Model).
- **CSS** says how it looks: colours, spacing, fonts, layout. `.item.on { background: var(--accent); }` paints the selected sidebar item green. `var(--accent)` reads a variable defined once in [`app/src/app.css`](../../app/src/app.css), which is how the whole app shares the colours from the mockups.
- **JavaScript** (here TypeScript, JavaScript with types) is the code that runs in the page: it reacts to clicks, calls the core and changes the DOM.

Writing JavaScript that changes the DOM by hand ("find the third row, change its text") gets messy quickly. Svelte is a tool that lets you describe what the page *should* show for the current data, and it works out the DOM changes for you.

## 2. A `.svelte` file

A `.svelte` file is one **component**: a piece of the screen with its own code, markup and styles. Here is [`Amount.svelte`](../../app/src/lib/Amount.svelte), the smallest one:

```svelte
<script lang="ts">
	import type { Amount } from './bindings.ts';

	let { value, empty = 'unavailable' }: { value?: Amount | null; empty?: string } = $props();
</script>

{#if value}
	<span class="amt">{value.text} {value.currency}</span>
{:else}
	<span class="muted">{empty}</span>
{/if}
```

- `<script lang="ts">` holds TypeScript that runs when the component is created.
- Below it is the **markup**: HTML plus Svelte's own syntax. `{value.text}` inserts a value as text. Svelte escapes it, so a name containing `<b>` shows as those characters, not as bold.
- A `<style>` block (other components have one) holds CSS that applies **only to this component**. Svelte renames the classes behind the scenes so `.item` in the sidebar can't clash with `.item` anywhere else.

`Amount` shows `"1,234.50 CAD"`. Notice it does no formatting: `text` was already formatted by the core (lesson 7). The component only places it.

When you run `npm run build`, the Svelte compiler turns each `.svelte` file into plain JavaScript that builds and updates the DOM. No Svelte runs in the window, only its output.

## 3. Routes: folders become screens

SvelteKit is the framework around Svelte. It maps folders under [`app/src/routes/`](../../app/src/routes/) to addresses (URLs) in the app:

| Folder | Address | Screen |
| --- | --- | --- |
| `routes/+page.ts` | `/` | Sends you on to `/accounts` |
| `routes/accounts/+page.svelte` | `/accounts` | The accounts list |
| `routes/accounts/new/+page.svelte` | `/accounts/new` | Add an account |
| `routes/accounts/[id]/+page.svelte` | `/accounts/acc-1`, any id | One account |
| `routes/accounts/[id]/edit/+page.svelte` | `/accounts/acc-1/edit` | Edit an account |
| `routes/groups/+page.svelte` | `/groups` | Manage groups |

Files starting with `+` are SvelteKit's. A folder name in square brackets, `[id]`, is a **parameter**: it matches any value, and the page reads it as `page.params.id`. Clicking `<a href="/accounts/acc-1">` doesn't load a new page from anywhere; SvelteKit swaps the screen in place, which is why the app feels instant.

The page files stay tiny. [`routes/accounts/+page.svelte`](../../app/src/routes/accounts/+page.svelte) is three lines that show `<AccountsList />`. The real work is in components in [`app/src/lib/`](../../app/src/lib/), because components can be tested on their own and routes can't easily be. (`#lib/...` in an import is a shortcut to that folder, set in `package.json`.)

Two more special files:

- [`routes/+page.ts`](../../app/src/routes/+page.ts) has a `load` function that runs before the page shows. It calls `redirect(307, '/accounts')`, so the app opens on the accounts list until the dashboard exists. (307 is the web's code for "go there instead, for now".)
- [`routes/+layout.ts`](../../app/src/routes/+layout.ts) sets `ssr = false`. Websites often build pages on a server first ("server-side rendering"); NeWT has no server, so every page is built in the window. Together with `adapter-static` in [`vite.config.ts`](../../app/vite.config.ts), the build is a folder of plain files (`app/build/`) that Tauri loads.

## 4. The layout and `{@render}`

[`routes/+layout.svelte`](../../app/src/routes/+layout.svelte) wraps every screen:

```svelte
<script lang="ts">
	import '../app.css';
	import { page } from '$app/state';
	import Sidebar from '#lib/Sidebar.svelte';

	let { children } = $props();
</script>

<div class="app">
	<Sidebar path={page.url.pathname} />
	<main>
		{@render children()}
	</main>
</div>
```

`children` is the current page. `{@render children()}` says "put it here". So the sidebar is drawn once, and only the `<main>` part changes as you move between screens. The CSS in the same file makes `.app` a two-column grid: 220 pixels for the sidebar, the rest for the screen.

`page` comes from `$app/state`, SvelteKit's view of where you are. `page.url.pathname` is the current address, for example `/accounts/acc-1`, and the sidebar uses it to highlight Accounts.

## 5. Components and props

`<Sidebar path={page.url.pathname} />` uses a component the way you use an HTML element, and `path=` passes it a value. Values passed in are **props** (properties). The component receives them with `$props()`:

```ts
let { path }: { path: string } = $props();
```

The part after the colon is the TypeScript type: an object with a `path` that is a string. `let { path } = ...` is **destructuring**: take the `path` field out of the object into a variable of the same name. Defaults go in the same place: `empty = 'unavailable'` in `Amount`.

Props can be functions too. The edit page passes the form what to do afterwards:

```svelte
<AccountForm
	{id}
	onSaved={(saved) => goto(`/accounts/${saved}`)}
	onCancel={() => goto(`/accounts/${id}`)}
	onDeleted={() => goto('/accounts')}
/>
```

`{id}` is short for `id={id}`. `(saved) => goto(...)` is a small unnamed function (an **arrow function**); `goto` moves to another address. The backticks make a **template string**, where `${saved}` inserts a value. So the form doesn't know where it lives: the edit page and the new-account page give it different `onSaved` actions, and the same form works in both.

## 6. Runes: state that updates the page

This is the heart of Svelte. Here is the top of [`AccountsList.svelte`](../../app/src/lib/AccountsList.svelte), shortened:

```ts
let grouping = $state<Grouping>('type_institution');
let showClosed = $state(false);
let overview = $state<AccountsOverview | null>(null);
let error = $state<string | null>(null);

$effect(() => {
	load(grouping, showClosed);
});

const isEmpty = $derived(overview !== null && overview.sections.length === 0);
```

The words starting with `$` are **runes**, markers the Svelte compiler understands:

- **`$state(...)`** makes a variable that Svelte watches. When you assign to it (`grouping = 'group'`), every part of the markup that reads `grouping` is updated. That's the whole trick: you change data, never the DOM. `<Grouping>` and `<AccountsOverview | null>` are TypeScript types: `overview` starts as `null` (nothing loaded yet) and later holds what the core sent.
- **`$derived(...)`** is a value worked out from other state. `isEmpty` is recomputed whenever `overview` changes. You can't assign to it.
- **`$effect(() => { ... })`** runs code when the component appears, and again whenever any state it reads changes. This one reads `grouping` and `showClosed`, so clicking "Account group" or ticking "Show closed" calls `load` again, which asks the core again.
- **`$props()`** you've seen: the values passed in.

`load` is the one place the list talks to the core:

```ts
async function load(g: Grouping, closed: boolean) {
	try {
		const result = await commands.accountsOverview(DISPLAY_CURRENCY, g, closed);
		// Ignore an answer for settings that changed while it was coming.
		if (g === grouping && closed === showClosed) {
			overview = result;
			error = null;
		}
	} catch (e) {
		if (g === grouping && closed === showClosed) error = screenError(e).message;
	}
}
```

`async` and `await` (lesson 7) let the function wait for the core without freezing the window. The `if` guards against a real race: if you click two groupings quickly, two requests are in flight, and the first answer could arrive last. The function remembers which settings it asked for (`g`, `closed`) and drops an answer that no longer matches what's on screen.

## 7. Template blocks

Svelte's markup adds a few blocks to HTML. All of them are in the accounts screens:

- **`{#if ...} {:else if ...} {:else} {/if}`** shows one piece or another. The list shows "Loading…" until `overview` arrives, then the table, or the "No accounts yet" card when `isEmpty`.
- **`{#each list as item (key)}`** repeats a piece for every item:

  ```svelte
  {#each sub.accounts as a (a.id)}
  	<tr class={{ closed: a.closed_on }}>
  		<td><a href="/accounts/{a.id}"><b>{a.name}</b></a></td>
  		...
  	</tr>
  {/each}
  ```

  `(a.id)` is the **key**: it tells Svelte which row is which, so when the list changes it moves, adds or removes the right rows instead of rewriting them all. Use a value that identifies the item, like an id.
- **`{#key id} ... {/key}`** throws the inside away and builds it fresh when `id` changes. The account page wraps `<AccountDetail {id} />` in it, so going from one account to another starts with a clean screen and no leftovers from the previous account.
- **`{#await promise then value} ... {:catch} ... {/await}`** shows the result of a call when it arrives. The sidebar's footer uses it to show the version from `commands.appVersion()`, or "Could not reach the core".
- **`{@render children()}`** you saw in the layout.

Attributes can be live too:

- `class={{ closed: a.closed_on }}` adds the class `closed` only when the account is closed, which greys the row.
- `style:--c={typeColor(section.type_name)}` sets a CSS variable on the section row, so each account type gets its colour from the mockups.
- `aria-pressed={grouping === g.value}` marks which grouping button is on.

## 8. Events and two-way binding

Two ways the person's actions reach the code:

- **Events.** `onclick={() => (grouping = g.value)}` runs when the button is clicked. It sets the state; the `$effect` notices and reloads. `onsubmit={save}` on a `<form>` runs `save` when the form is submitted (pressing Save or Enter).
- **Binding.** `<input type="checkbox" bind:checked={showClosed} />` ties the checkbox and the variable together both ways: ticking the box sets `showClosed`, and setting `showClosed` ticks the box. Forms use `bind:value` the same way: `<input bind:value={input.name} />` keeps `input.name` equal to what's typed.

## 9. The account form

[`AccountForm.svelte`](../../app/src/lib/AccountForm.svelte) puts it together. Loading:

```ts
const [form, lists] = await Promise.all([
	commands.accountForm(accountId),
	commands.formChoices()
]);
input = form;
choices = lists;
```

`Promise.all` sends both requests and waits for both. The core fills in the form (blank for a new account, the saved values for an edit), and `choices` holds the lists for the dropdowns (types, tax treatments, groups, currencies). Every field is a string, as lesson 7 explained, so `bind:value` can hold exactly what was typed, including something invalid like `"12x"`. The core decides if it's valid.

Saving:

```ts
async function save(event: SubmitEvent) {
	event.preventDefault();
	if (!input) return;
	saving = true;
	try {
		const saved = await commands.saveAccount($state.snapshot(input));
		errors = {};
		onSaved(saved);
	} catch (e) {
		errors = fieldErrors(e);
	} finally {
		saving = false;
	}
}
```

- `event.preventDefault()` stops the browser's old built-in behaviour for forms, which is to reload the page.
- `$state.snapshot(input)` makes a plain copy of the state. Svelte wraps state objects so it can notice changes; the snapshot strips that wrapper before the value is turned into JSON.
- If the core refuses, `fieldErrors` turns its `ScreenError` into `{ name: "must not be empty" }`, and the markup shows it under the field:

  ```svelte
  <input type="text" bind:value={input.name} aria-invalid={errors.name ? 'true' : undefined} />
  {#if errors.name}<span class="err" role="alert">{errors.name}</span>{/if}
  ```

- `finally` runs whether it worked or not, so the Save button is enabled again either way.

One `$derived` shows the "no rules in the UI" line in practice:

```ts
const isLiability = $derived(
	choices?.types.find((t) => t.id === input?.type_id)?.category === 'liability'
);
```

The form shows the credit limit field only for debt types. It doesn't decide which types are debts: it reads `category` from the list the core sent. `?.` means "if this is `null`, stop and give `undefined`" instead of crashing.

## 10. Accessibility, and why tests care

`role="alert"`, `aria-invalid`, `aria-pressed`, `aria-label` and `<label>` around every input describe the page to screen readers and other assistive tools. They're attributes with no visible effect. They also make the page testable by what a person sees: a test can ask for "the checkbox labelled Show closed" or "the button named Account group" instead of a fragile path through the HTML. `$props.id()` in the form makes an id unique to that form, so the currency suggestion list (`<datalist>`) is tied to the right input even if two forms are on screen.

## 11. Testing the UI without the core

There are two kinds of UI test, both using a **fake core** with made-up data instead of the Rust side:

- **Component tests** (Vitest and Testing Library; `npm run test`) draw one component in a simulated page (jsdom, a DOM with no window). [`testing.ts`](../../app/src/lib/testing.ts) has `fakeCore`, which uses Tauri's `mockIPC` to answer each command from a table and records every call. [`AccountsList.test.ts`](../../app/src/lib/AccountsList.test.ts) checks both directions:

  ```ts
  const calls = fakeCore({ accounts_overview: overview });
  render(AccountsList);
  expect(await screen.findByText('Chequing')).toBeInTheDocument();
  expect(calls[0]).toEqual({
  	cmd: 'accounts_overview',
  	args: { displayCurrency: 'CAD', grouping: 'type_institution', showClosed: false }
  });
  ```

  what the screen asked for, and that what the core sent appears. Then it clicks "Account group" and the checkbox and checks the screen asked again with the new settings.
- **Flow tests** (Playwright; `npm run test:e2e`) run the built app in a real browser and walk through a task, such as opening an account, saving an entry with no amount, seeing "enter an amount", fixing it and seeing the new balance on the list. [`app/tests/accounts.spec.ts`](../../app/tests/accounts.spec.ts) has a small fake core that keeps entries in memory.

Neither tests the rules: those are tested in the core (lesson 7). The UI tests check that the screen asks the right question and shows the answer.

## Recap

- A `.svelte` file is one component: script, markup and scoped styles. Svelte compiles it to plain JavaScript.
- Folders under `routes/` are screens; `[id]` is a parameter; the layout draws the sidebar once around every screen.
- `$state` is data Svelte watches, `$derived` is worked out from it, `$effect` reruns when what it reads changes, `$props` is what was passed in. You change data; Svelte changes the page.
- `{#if}`, `{#each (key)}`, `{#key}`, `{#await}` and `{@render}` shape the markup; `bind:` ties inputs to state.
- The form sends strings, the core checks them, and the core's `ScreenError` lands beside its field.
- Tests use a fake core: component tests with Vitest, flow tests with Playwright.

## Exercise: change a screen and watch the tests

You need the repository and `npm install` in `app/` (lesson 2's exercise). Don't commit anything.

1. In `app/`, run `npm run test`. All tests pass.

2. In [`app/src/lib/AccountsList.svelte`](../../app/src/lib/AccountsList.svelte), change the checkbox's label from `Show closed` to `Include closed`. Before running the tests again, predict which test fails and why. Then run just that file: `npx vitest run src/lib/AccountsList.test.ts`. (The test asks for "the checkbox named Show closed", the way a person would look for it, so renaming the label is a visible change and the test says so.) Put the label back.

3. Add a derived value. Below `isEmpty`, add:

   ```ts
   const shown = $derived(
   	overview ? overview.sections.reduce((n, s) => n + s.subsections.length, 0) : 0
   );
   ```

   and next to the `Show closed` label, add `<span class="muted">({shown} groups)</span>`. (`reduce` walks a list and builds one value: here, a running count.)

4. Run the app with `npm run tauri dev`. Leave it running and save `AccountsList.svelte` again with a small change, for example a different word in the span: the window updates without restarting. Switch "Group by" and watch your count change. You never told it to update: it reads `overview`, which the `$effect` reloaded.

5. Click **Add account**, leave Name empty and press Save. "must not be empty" appears under Name. Find where that text comes from (search the Rust code for it). It's not in any `.svelte` file. Press Cancel; nothing was saved.

6. Stop the app (Ctrl+C in the terminal) and undo your changes: `git checkout app/src/lib/AccountsList.svelte`.
