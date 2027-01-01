<script lang="ts">
	import { onMount, tick } from 'svelte';
	import {
		commands,
		type IncomeEditor,
		type IncomeLineInput,
		type IncomeSectionInput,
		type IncomeSectionTotal
	} from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';
	import IncomeCategories from './IncomeCategories.svelte';
	import Details from './Details.svelte';

	// The income sections and, of the one picked, every category on one page
	// (spec 036). The core reads, checks, totals and saves what is typed.

	let {
		section = $bindable(null),
		adding = null,
		dirty = $bindable(false)
	}: {
		/** The ID of the section shown; `null` shows the latest. */
		section?: string | null;
		/** A year to offer a new section for, as the screen opens. */
		adding?: number | null;
		/** Something typed isn't saved. */
		dirty?: boolean;
	} = $props();

	/** What goes in each section, and where to find it. */
	const help: Record<string, string> = {
		income: 'Pay and bonus: your last pay statement of the year. Interest and gains: tax slips.',
		deductions: 'Tax and benefits: your last pay statement of the year.',
		saving: 'What you added to savings and investments: pay and account statements.',
		spending: "Each category's total: your budgeting app, or bank and card statements.",
		rental: 'Rent, expenses, tax and prepayments: your rental records.'
	};

	interface Row {
		key: number;
		line: IncomeLineInput;
		/** What the year before had, beside a stored row. */
		before: string | null;
		/** Removed, and sent empty so that the core deletes it. */
		gone: boolean;
	}

	let editor = $state<IncomeEditor | null>(null);
	let rows = $state<Row[]>([]);
	let totals = $state<IncomeSectionTotal[]>([]);
	let error = $state<string | null>(null);
	/** The section's name, period and whether it is counted, as typed. */
	let form = $state<IncomeSectionInput | null>(null);
	/** The new section being described, and the one to copy rows from. */
	let creating = $state<{ form: IncomeSectionInput; from: string } | null>(null);
	let createError = $state<string | null>(null);
	let deleting = $state(false);
	const year = $derived(editor?.year ?? new Date().getFullYear());
	/** The row and field a save was refused for. */
	let invalid = $state<{ key: number; field: string } | null>(null);
	/** The categories panel, and the type to add one to. */
	let choosing = $state<{ adding: string | null } | null>(null);
	let saving = $state(false);
	/** The rows to show of what's left, fixed when asked for, so that a row
	 * stays while it is being filled in. */
	let left = $state<number[] | null>(null);
	const onlyLeft = $derived(left !== null);
	let keys = 0;
	let loads = 0;
	let sums = 0;

	/** A row that says what it is for is kept without an amount, to fill in. */
	const described = (line: IncomeLineInput) =>
		line.source.trim() !== '' || line.note.trim() !== '';
	const filled = (line: IncomeLineInput) =>
		line.id !== '' || line.amount.trim() !== '' || described(line);
	const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
	const sent = () =>
		$state.snapshot(
			rows
				.filter((r) => !r.gone)
				.map((r) => r.line)
				.filter(filled)
		) as IncomeLineInput[];

	/** The rows as loaded: anything typed since makes the page unsaved. */
	let loaded = $state<IncomeLineInput[]>([]);
	const changed = $derived(
		!same(
			rows.map((r) => r.line),
			loaded
		) ||
			!same(form, editor?.section ?? null) ||
			rows.some((r) => r.gone)
	);
	$effect(() => {
		dirty = changed;
	});
	holdUnsaved(() => changed);
	// The totals are in the display currency, and a reload would lose what is typed.
	holdCurrency(() => changed);

	onMount(async () => {
		await load();
		if (adding !== null) startNew('', adding);
	});
	// With something typed, the lines stay as opened, so that Save still refuses
	// a year changed elsewhere.
	onDataChanged(() => (changed ? total() : load()));

	/** The period a row that covers the whole section has. */
	const period = () => ({
		from: form?.from ?? `${year}-01-01`,
		date: form?.to ?? `${year}-12-31`
	});

	const blank = (category_id: string, currency: string): IncomeLineInput => ({
		id: '',
		...period(),
		category_id,
		amount: '',
		currency,
		source: '',
		note: '',
		whole_year: true
	});

	const usualCurrency = (from: IncomeEditor, category: string) =>
		from.previous.find((p) => p.category_id === category)?.currency ?? 'CAD';

	const row = (line: IncomeLineInput, before: string | null = null): Row => ({
		key: ++keys,
		line: { ...line },
		before,
		gone: false
	});

	/** A blank row for each category without a row. */
	function blanks(from: IncomeEditor) {
		if (!from.section) return [];
		return from.categories
			.filter(({ form }) => !rows.some((r) => !r.gone && r.line.category_id === form.id))
			.map(({ form }) => blank(form.id, usualCurrency(from, form.id)));
	}

	/** Every stored line, and a blank row for each category without one. */
	function show(next: IncomeEditor) {
		// The rows are new ones, so a list of what was left no longer fits.
		left = null;
		invalid = null;
		deleting = false;
		form = next.section ? { ...next.section } : null;
		rows = next.lines.map((line, at) => row(line, next.before[at]));
		rows.push(...blanks(next).map((line) => row(line)));
		loaded = $state.snapshot(rows.map((r) => r.line)) as IncomeLineInput[];
		editor = next;
		totals = next.totals;
	}

	async function load(id = section) {
		const mine = ++loads;
		try {
			let next = await commands.incomeSectionEditor(id);
			if (next.section && next.categories.length === 0) {
				await commands.addStarterCategories();
				next = await commands.incomeSectionEditor(id);
			}
			if (mine !== loads) return;
			section = next.section?.id ?? null;
			show(next);
			error = null;
		} catch (e) {
			if (mine === loads) error = screenError(e).message;
		}
	}

	/** After a category change. What is typed stays, and so do the lines as
	 * opened, which Save checks against. */
	async function reload() {
		if (!changed) return load();
		const mine = ++loads;
		try {
			const next = await commands.incomeSectionEditor(section);
			if (mine !== loads) return;
			const added = blanks(next);
			rows.push(...added.map((line) => row(line)));
			loaded.push(...added);
			editor = { ...editor!, categories: next.categories, types: next.types };
			void total();
		} catch (e) {
			error = screenError(e).message;
		}
	}

	/** Closes the categories, back to the section they were opened from. */
	async function closeCategories() {
		const kind = choosing?.adding;
		choosing = null;
		const label = editor!.types.find((t) => t.value === kind)?.label;
		if (!label) return;
		await tick();
		document
			.querySelector(`[aria-label="Add a ${label} category"]`)
			?.scrollIntoView?.({ block: 'center' });
	}

	async function total() {
		const mine = ++sums;
		try {
			const next = await commands.incomeYearTotals(year, sent());
			if (mine === sums) totals = next;
		} catch (e) {
			error = screenError(e).message;
		}
	}

	function addRow(category: string) {
		const last = rows.findLast((r) => !r.gone && r.line.category_id === category)!;
		rows.splice(rows.indexOf(last) + 1, 0, row(blank(category, last.line.currency), ''));
	}

	function remove(r: Row) {
		const { category_id, currency } = r.line;
		if (r.line.id) {
			r.gone = true;
		} else rows.splice(rows.indexOf(r), 1);
		if (!rows.some((o) => !o.gone && o.line.category_id === category_id)) {
			rows.push(row(blank(category_id, currency)));
		}
		void total();
	}

	function showLeft() {
		left = left ? null : rows.filter((r) => !r.gone && todo(r)).map((r) => r.key);
	}

	/** Opens the form for a new section, copying the rows of `from`. */
	function startNew(from: string, of: number | null = null) {
		const offered = of ?? new Date().getFullYear();
		const name = of === null && editor?.sections.length ? '' : String(offered);
		creating = {
			form: {
				id: '',
				name,
				from: `${offered}-01-01`,
				to: `${offered}-12-31`,
				counted: true
			},
			from
		};
		createError = null;
	}

	async function create(event: Event) {
		event.preventDefault();
		if (saving || !creating) return;
		saving = true;
		try {
			const id = await commands.newIncomeSection(
				$state.snapshot(creating.form),
				creating.from || null
			);
			creating = null;
			await load(id);
		} catch (e) {
			createError = screenError(e).message;
		} finally {
			saving = false;
		}
	}

	async function removeSection() {
		if (saving || !section) return;
		saving = true;
		try {
			await commands.deleteIncomeSection(section);
			section = null;
			await load(null);
		} catch (e) {
			error = screenError(e).message;
			deleting = false;
		} finally {
			saving = false;
		}
	}

	/** Rows that cover the whole section follow its period. */
	function periodChanged() {
		for (const r of rows) {
			if (r.line.whole_year) Object.assign(r.line, period());
		}
	}

	/** Rows still to fill in, and how many there are to fill at all. */
	function progress(list: Row[]) {
		const counted = list.filter((r) => !r.gone && filled(r.line));
		return {
			of: counted.length,
			done: counted.filter((r) => r.line.amount.trim() !== '').length
		};
	}
	const todo = (r: Row) => filled(r.line) && r.line.amount.trim() === '';
	const ofKind = (kind: string) => {
		const ids = editor!.categories.filter((c) => c.form.kind === kind).map((c) => c.form.id);
		return rows.filter((r) => ids.includes(r.line.category_id));
	};

	/** A line marked as a payment needs a date to start from. */
	function markWhole(line: IncomeLineInput) {
		if (line.whole_year) Object.assign(line, period());
		void total();
	}

	async function save() {
		if (saving || !editor?.section || !form) return;
		saving = true;
		const order = rows.filter((r) => filled(r.line) && !r.gone);
		try {
			await commands.saveIncomeSectionLines(
				$state.snapshot(form),
				$state.snapshot(editor.section),
				$state.snapshot(order.map((r) => r.line)) as IncomeLineInput[],
				$state.snapshot(editor.lines)
			);
			error = null;
			await load();
		} catch (e) {
			const { field, message } = screenError(e);
			error = message;
			const [at, name] = (field ?? '').split('.');
			const refused = name ? order[Number(at)] : undefined;
			invalid = refused ? { key: refused.key, field: name } : null;
			// The refused row may be one that isn't among what's left.
			if (refused) left = null;
		} finally {
			saving = false;
		}
	}

	const bad = (r: Row, field: string) =>
		invalid?.key === r.key && invalid.field === field ? 'true' : undefined;
</script>

{#snippet cells(r: Row, name: string)}
	<td>
		<input
			class="source"
			type="text"
			aria-label={`${name} source`}
			bind:value={r.line.source}
		/>
	</td>
	<td>
		<input
			type="date"
			aria-label={`${name} from`}
			aria-invalid={bad(r, 'from')}
			disabled={r.line.whole_year}
			bind:value={r.line.from}
			onchange={total}
		/>
	</td>
	<td>
		<input
			type="date"
			aria-label={`${name} to`}
			aria-invalid={bad(r, 'date')}
			disabled={r.line.whole_year}
			bind:value={r.line.date}
			onchange={total}
		/>
	</td>
	<td class="tick">
		<input
			type="checkbox"
			aria-label={`${name} whole ${editor!.whole_year ? 'year' : 'period'}`}
			bind:checked={r.line.whole_year}
			onchange={() => markWhole(r.line)}
		/>
	</td>
	<td>
		<input
			class="what"
			type="text"
			title={r.line.note}
			aria-label={`${name} note`}
			bind:value={r.line.note}
		/>
	</td>
	<td class="n">
		<input
			class={['amount', { todo: todo(r) }]}
			
			type="text"
			inputmode="decimal"
			aria-label={`${name} amount`}
			aria-invalid={bad(r, 'amount')}
			bind:value={r.line.amount}
			oninput={total}
		/>
	</td>
	<td>
		<select
			aria-label={`${name} currency`}
			aria-invalid={bad(r, 'currency')}
			bind:value={r.line.currency}
			onchange={total}
		>
			<option>CAD</option>
			<option>USD</option>
		</select>
	</td>
{/snippet}

{#snippet cross(r: Row, name: string)}
	<button class="cross" type="button" aria-label={`Remove ${name}`} onclick={() => remove(r)}
		>×</button
	>
{/snippet}

<div class="sections">
	{#if editor?.sections.length}
		<div class="seg" role="group" aria-label="Section">
			{#each editor.sections as each (each.value)}
				<button
					type="button"
					aria-pressed={each.value === section}
					disabled={changed && each.value !== section}
					onclick={() => load(each.value)}>{each.label}</button
				>
			{/each}
		</div>
	{/if}
	{#if editor}
		<button class="btn pri" type="button" disabled={changed} onclick={() => startNew('')}
			>+ New section</button
		>
		{#if editor.sections.length}
			<button class="btn" type="button" disabled={changed} onclick={() => startNew(section ?? '')}
				>Copy from…</button
			>
		{/if}
	{/if}
</div>

{#if error}<p class="alert" role="alert">{error}</p>{/if}

{#if creating && editor}
	<form class="card fields" aria-label="New section" onsubmit={create}>
		<label>Section name <input type="text" bind:value={creating.form.name} placeholder="2026-Q1" /></label>
		<label>From <input type="date" bind:value={creating.form.from} /></label>
		<label>To <input type="date" bind:value={creating.form.to} /></label>
		<label
			>Copy from
			<select bind:value={creating.from}>
				<option value="">Nothing</option>
				{#each editor.sections as each (each.value)}
					<option value={each.value}>{each.label}</option>
				{/each}
			</select>
		</label>
		<button class="btn pri" type="submit" disabled={saving}>Create</button>
		<button class="btn cancel" type="button" onclick={() => (creating = null)}>Cancel</button>
		{#if createError}<span class="err" role="alert">{createError}</span>{/if}
	</form>
{/if}

{#if editor && !editor.section && !creating}
	<p class="muted">No income sections yet.</p>
{/if}

{#if editor?.section && form}
	<!-- Still while a new section is described, as making it reloads the page. -->
	<div inert={creating !== null}>
	<div class="top">
		<h2>{editor.section.name} income</h2>
		<div class="actions">
			<button
				class="btn"
				type="button"
				disabled={choosing !== null}
				onclick={() => (choosing = { adding: null })}>Edit categories</button
			>
			<button
				class="btn pri"
				type="button"
				disabled={saving || choosing !== null}
				onclick={save}>Save</button
			>
			<button
				class="btn cancel"
				type="button"
				disabled={choosing !== null}
				onclick={() => load()}>Cancel</button
			>
		</div>
	</div>
	<div class="fields">
		<label>Section name <input type="text" bind:value={form.name} /></label>
		<label>From <input type="date" bind:value={form.from} onchange={periodChanged} /></label>
		<label>To <input type="date" bind:value={form.to} onchange={periodChanged} /></label>
		<label
			><input type="checkbox" bind:checked={form.counted} /> Counts in Years and charts</label
		>
		<button class="btn danger" type="button" disabled={changed} onclick={() => (deleting = true)}
			>Delete section</button
		>
	</div>
	{#if editor.counted_by && !form.counted}
		<p class="note" role="status">{editor.counted_by} already counts these dates.</p>
	{/if}
	{#if deleting}
		<div class="actions confirm" role="group" aria-label="Delete section">
			<span>Delete {editor.section.name} and all its rows?</span>
			<button class="btn danger" type="button" disabled={saving} onclick={removeSection}
				>Delete</button
			>
			<button class="btn cancel" type="button" onclick={() => (deleting = false)}>Cancel</button>
		</div>
	{/if}
	{#if editor.typed}
		<p class="note" role="status">
			The Years table keeps {year}'s typed totals. These entries feed Money flow only.
		</p>
	{/if}
	<p class="muted">
		Enter each amount once: income before tax under Income, then where it went. Type a minus for
		money back, and 0 if there was nothing.
	</p>
	<Details>
		<p>Where it went is Deductions, Saving or Spending. Rental is separate.</p>
		<p>
			Stock pay: its full value under Income, its tax under Deductions, and what you keep under
			Saving.
		</p>
		<p>
			Money you put into savings or investments goes under Saving. Leave out other transfers between
			your own accounts, credit card payments, and investments rising or falling in value.
		</p>
		<p>
			A large "Left over" or "From savings" in Money flow usually means something is missing or
			counted twice.
		</p>
		<p>
			Use a row for each number you gather, and say what it is in Source and Note. A row with
			either is kept while its amount is empty, and is yellow until you fill it in.
		</p>
		{#if editor.compared}<p>The {editor.compared} column is there to compare.</p>{/if}
		<p>After Save, open Money flow and pick {editor.section.name} to see the diagram.</p>
	</Details>

	{#if choosing}
		<IncomeCategories
			screen={editor}
			adding={choosing.adding}
			addOnly={changed}
			onchange={reload}
			onclose={closeCategories}
		/>
	{/if}

	{const all = $derived(progress(rows))}
	<div class="progress">
		{#if all.of || left}
			<strong>{all.done} of {all.of} filled in</strong>
			<progress max={all.of} value={all.done} aria-label="Rows filled in"></progress>
			<button class="btn" type="button" aria-pressed={onlyLeft} onclick={showLeft}
				>{onlyLeft ? 'Show every row' : "Show only what's left"}</button
			>
		{/if}
	</div>

	<!-- Still while categories are edited or a save is on its way. -->
	<div class="card scroll" inert={choosing !== null || saving}>
		<table aria-label={`${editor.section.name} income`}>
			<thead>
				<tr>
					<th>Category</th>
					<th>Source</th>
					<th>From</th>
					<th>To</th>
					<th>{editor.whole_year ? 'Whole year' : 'Whole period'}</th>
					<th>Note</th>
					<th class="n">{editor.section.name}</th>
					<th>Currency</th>
					<th class="n">{editor.compared ?? ''}</th>
					<th></th>
				</tr>
			</thead>
			<tbody>
				{#each editor.types as type (type.value)}
					{const count = $derived(progress(ofKind(type.value)))}
					<tr class="grp">
						<td colspan="6">{type.label}</td>
						<td class="n">{totals.find((t) => t.kind === type.value)?.text ?? ''}</td>
						<td colspan="3" class="n count">{count.of ? `${count.done} of ${count.of} filled in` : ''}</td>
					</tr>
					{#if help[type.value] && !onlyLeft}
						<tr>
							<td class="help" colspan="10">{help[type.value]}</td>
						</tr>
					{/if}
					{#each editor.categories.filter((c) => c.form.kind === type.value) as c (c.form.id)}
						{const own = $derived(rows.filter((r) => !r.gone && r.line.category_id === c.form.id))}
						{const total_before = $derived(editor!.previous.find((p) => p.category_id === c.form.id)?.text ?? '')}
						{#each own as r, i (r.key)}
							{const name = $derived(own.length === 1 ? c.form.name : `${c.form.name} ${i + 1}`)}
							{#if !left || left.includes(r.key)}
								<tr class={{ first: i === 0 }}>
									<td class="ind">
										{#if i === 0 || onlyLeft}{c.form.name}{/if}
									</td>
									{@render cells(r, name)}
									<td class="n before">{r.before ?? (i === 0 ? total_before : '')}</td>
									<td class="n">{@render cross(r, name)}</td>
								</tr>
							{/if}
						{/each}
						{#if !onlyLeft}
							<tr class="adding">
								<td></td>
								<td colspan="9">
									<button
										class="link"
										type="button"
										aria-label={`Add a row to ${c.form.name}`}
										onclick={() => addRow(c.form.id)}>+ Add a row</button
									>
								</td>
							</tr>
						{/if}
					{/each}
					{#if !onlyLeft}
						<tr>
							<td colspan="10">
								<button
									class="link"
									type="button"
									aria-label={`Add a ${type.label} category`}
									onclick={() => (choosing = { adding: type.value })}>+ Add a category</button
								>
							</td>
						</tr>
					{/if}
				{/each}
			</tbody>
		</table>
	</div>
	</div>
{/if}

<style>
	td {
		vertical-align: middle;
		padding: 4px 6px;
	}
	/* A category and its rows read as one block. */
	tbody tr:not(.first, .grp) td {
		border-top: none;
		border-bottom: none;
	}
	.source {
		width: 7.5em;
	}
	.what {
		width: 100%;
		min-width: 9em;
	}
	.todo {
		background: var(--todo-bg);
		border-color: var(--warn);
	}
	input[type='date'] {
		width: 8.8em;
		font-size: 14px;
	}
	.adding td {
		padding-top: 0;
		font-size: 14px;
	}
	.progress {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 18px;
		align-items: center;
		margin-bottom: 12px;
	}
	.count {
		font-weight: 400;
		font-size: 13px;
		color: var(--ink2);
	}
	.amount {
		text-align: right;
		width: 7em;
	}
	input,
	select {
		min-height: 36px;
	}
	.help {
		color: var(--ink2);
		font-size: 14px;
	}
	.before {
		color: var(--ink2);
	}
	.tick {
		text-align: center;
	}
	.tick input {
		min-height: 0;
		width: 18px;
		height: 18px;
	}
	.cross {
		background: none;
		border: none;
		cursor: pointer;
		font-size: 22px;
		min-width: 32px;
		min-height: 36px;
		color: var(--ink2);
	}
	.cross:hover {
		color: var(--down);
	}
	input:disabled {
		color: var(--ink2);
		background: var(--panel);
	}
	.sections,
	.fields {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 14px;
		align-items: center;
		margin-bottom: 12px;
	}
	.sections .seg {
		flex-wrap: wrap;
	}
	.fields label {
		display: inline-flex;
		gap: 6px;
		align-items: center;
	}
	h2 {
		margin: 0;
	}
</style>
