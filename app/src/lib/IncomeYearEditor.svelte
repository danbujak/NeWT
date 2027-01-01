<script lang="ts">
	import { onMount, tick } from 'svelte';
	import {
		commands,
		type IncomeEditor,
		type IncomeLineInput,
		type IncomeSectionTotal
	} from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';
	import IncomeCategories from './IncomeCategories.svelte';
	import Details from './Details.svelte';

	// Every category of one year on one page (spec 036). The core reads,
	// checks, totals and saves what is typed.

	let { year, onclose }: { year: number; onclose: () => void } = $props();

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
		open: boolean;
	}

	let editor = $state<IncomeEditor | null>(null);
	let rows = $state<Row[]>([]);
	let totals = $state<IncomeSectionTotal[]>([]);
	let error = $state<string | null>(null);
	/** The row and field a save was refused for. */
	let invalid = $state<{ key: number; field: string } | null>(null);
	/** The categories panel, and the type to add one to. */
	let choosing = $state<{ adding: string | null } | null>(null);
	let saving = $state(false);
	let keys = 0;
	let loads = 0;
	let sums = 0;

	const filled = (line: IncomeLineInput) => line.id !== '' || line.amount.trim() !== '';
	const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
	const sent = () => $state.snapshot(rows.map((r) => r.line).filter(filled)) as IncomeLineInput[];

	/** The rows as loaded: anything typed since makes the page unsaved. */
	let loaded = $state<IncomeLineInput[]>([]);
	const dirty = $derived(
		!same(
			rows.map((r) => r.line),
			loaded
		)
	);
	holdUnsaved(() => dirty);
	// The totals are in the display currency, and a reload would lose what is typed.
	holdCurrency(() => dirty);

	onMount(() => load());
	// With something typed, the lines stay as opened, so that Save still refuses
	// a year changed elsewhere.
	onDataChanged(() => (dirty ? total() : load()));

	const blank = (category_id: string, currency: string): IncomeLineInput => ({
		id: '',
		date: '',
		category_id,
		amount: '',
		currency,
		source: '',
		note: '',
		whole_year: true
	});

	const usualCurrency = (from: IncomeEditor, category: string) =>
		from.previous.find((p) => p.category_id === category)?.currency ?? 'CAD';

	const row = (line: IncomeLineInput): Row => ({ key: ++keys, line: { ...line }, open: false });

	/** A blank row for each category without a row. */
	function blanks(from: IncomeEditor) {
		return from.categories
			.filter(({ form }) => !rows.some((r) => r.line.category_id === form.id))
			.map(({ form }) => blank(form.id, usualCurrency(from, form.id)));
	}

	/** Every stored line, and a blank row for each category without one. */
	function show(next: IncomeEditor) {
		rows = next.lines.map(row);
		rows.push(...blanks(next).map(row));
		loaded = $state.snapshot(rows.map((r) => r.line)) as IncomeLineInput[];
		editor = next;
		totals = next.totals;
	}

	async function load() {
		const mine = ++loads;
		try {
			let next = await commands.incomeYearEditor(year);
			if (next.categories.length === 0) {
				await commands.addStarterCategories();
				next = await commands.incomeYearEditor(year);
			}
			if (mine !== loads) return;
			show(next);
			error = null;
		} catch (e) {
			if (mine === loads) error = screenError(e).message;
		}
	}

	/** After a category change. What is typed stays, and so do the lines as
	 * opened, which Save checks against. */
	async function reload() {
		if (!dirty) return load();
		const mine = ++loads;
		try {
			const next = await commands.incomeYearEditor(year);
			if (mine !== loads) return;
			const added = blanks(next);
			rows.push(...added.map(row));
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

	function addPayment(category: string) {
		const last = rows.findLast((r) => r.line.category_id === category)!;
		const line = blank(category, last.line.currency);
		line.whole_year = false;
		line.date = editor!.payment_date;
		rows.splice(rows.indexOf(last) + 1, 0, row(line));
	}

	/** A line marked as a payment needs a date to start from. */
	function markWhole(line: IncomeLineInput) {
		if (!line.whole_year && !line.date) line.date = editor!.payment_date;
		void total();
	}

	async function save() {
		if (saving) return;
		saving = true;
		const order = rows.filter((r) => filled(r.line));
		try {
			await commands.saveIncomeYearLines(year, sent(), $state.snapshot(editor!.lines));
			onclose();
		} catch (e) {
			const { field, message } = screenError(e);
			error = message;
			const [at, name] = (field ?? '').split('.');
			const refused = name ? order[Number(at)] : undefined;
			invalid = refused ? { key: refused.key, field: name } : null;
			if (refused && name !== 'amount' && name !== 'currency') refused.open = true;
		} finally {
			saving = false;
		}
	}

	const bad = (r: Row, field: string) =>
		invalid?.key === r.key && invalid.field === field ? 'true' : undefined;
</script>

{#snippet cells(r: Row, name: string)}
	<td>
		{#if !r.line.whole_year}
			<input
				type="date"
				aria-label={`${name} date`}
				aria-invalid={bad(r, 'date')}
				bind:value={r.line.date}
				onchange={total}
			/>
		{/if}
	</td>
	<td class="n">
		<input
			class="amount"
			type="text"
			inputmode="decimal"
			aria-label={`${name} ${year}`}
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

{#snippet more(r: Row, name: string)}
	<button
		class="link"
		type="button"
		aria-label={`More for ${name}`}
		aria-expanded={r.open}
		onclick={() => (r.open = !r.open)}>More</button
	>
{/snippet}

{#snippet details(r: Row, name: string)}
	{#if r.open}
		<tr class="details">
			<td></td>
			<td colspan="5">
				<div class="extra">
					<label class="check"
						><input
							type="checkbox"
							bind:checked={r.line.whole_year}
							onchange={() => markWhole(r.line)}
						/> Whole year total</label
					>
					<label class="f">Source <input type="text" bind:value={r.line.source} /></label>
					<label class="f">Note <input type="text" bind:value={r.line.note} /></label>
					<button class="link" type="button" onclick={() => addPayment(r.line.category_id)}
						>+ Add another payment to {name}</button
					>
				</div>
			</td>
		</tr>
	{/if}
{/snippet}

<div class="top">
	<h1>{year} income</h1>
	<div class="actions">
		<button
			class="btn"
			type="button"
			disabled={choosing !== null}
			onclick={() => (choosing = { adding: null })}>Edit categories</button
		>
		<button class="btn pri" type="button" disabled={saving || !editor || choosing !== null} onclick={save}>Save</button>
		<button class="btn cancel" type="button" disabled={choosing !== null} onclick={onclose}
			>Cancel</button
		>
	</div>
</div>

{#if error}<p class="alert" role="alert">{error}</p>{/if}

{#if editor}
	{#if editor.typed}
		<p class="note" role="status">
			The Years table keeps {year}'s typed totals. These entries feed Money flow only.
		</p>
	{/if}
	<p class="muted">
		Enter each amount once: income before tax under Income, then where it went. Type a minus for
		money back.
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
		<p>Enter one total per category. Empty boxes are left out. Set CAD or USD on each row.</p>
		<p>The {editor.previous_year} column is there to compare.</p>
		<p>After Save, open Money flow and pick {year} to see the diagram.</p>
	</Details>

	{#if choosing}
		<IncomeCategories
			screen={editor}
			adding={choosing.adding}
			addOnly={dirty}
			onchange={reload}
			onclose={closeCategories}
		/>
	{/if}

	<!-- Still while categories are edited or a save is on its way. -->
	<div class="card scroll" inert={choosing !== null || saving}>
		<table aria-label={`${year} income`}>
			<thead>
				<tr>
					<th>Category</th>
					<th>Date</th>
					<th class="n">{year}</th>
					<th>Currency</th>
					<th class="n">{editor.previous_year}</th>
					<th></th>
				</tr>
			</thead>
			<tbody>
				{#each editor.types as type (type.value)}
					<tr class="grp">
						<td colspan="2">{type.label}</td>
						<td class="n">{totals.find((t) => t.kind === type.value)?.text ?? ''}</td>
						<td colspan="3"></td>
					</tr>
					{#if help[type.value]}
						<tr>
							<td class="help" colspan="6">{help[type.value]}</td>
						</tr>
					{/if}
					{#each editor.categories.filter((c) => c.form.kind === type.value) as c (c.form.id)}
						{const own = $derived(rows.filter((r) => r.line.category_id === c.form.id))}
						{const before = $derived(editor!.previous.find((p) => p.category_id === c.form.id)?.text ?? '')}
						{#if own.length === 1}
							<tr>
								<td class="ind">{c.form.name}</td>
								{@render cells(own[0], c.form.name)}
								<td class="n before">{before}</td>
								<td class="n">{@render more(own[0], c.form.name)}</td>
							</tr>
							{@render details(own[0], c.form.name)}
						{:else}
							<tr>
								<td class="ind">{c.form.name}</td>
								<td colspan="3">
									<button class="link" type="button" onclick={() => addPayment(c.form.id)}
										>+ Add another payment</button
									>
								</td>
								<td class="n before">{before}</td>
								<td></td>
							</tr>
							{#each own as r, i (r.key)}
								{const name = $derived(`${c.form.name} ${i + 1}`)}
								<tr>
									<td></td>
									{@render cells(r, name)}
									<td></td>
									<td class="n">{@render more(r, name)}</td>
								</tr>
								{@render details(r, name)}
							{/each}
						{/if}
					{/each}
					<tr>
						<td colspan="6">
							<button
								class="link"
								type="button"
								aria-label={`Add a ${type.label} category`}
								onclick={() => (choosing = { adding: type.value })}>+ Add a category</button
							>
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
{/if}

<style>
	td {
		vertical-align: middle;
		padding: 5px 10px;
	}
	.amount {
		text-align: right;
		width: 9em;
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
	.extra {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 18px;
		align-items: flex-end;
	}
	.extra .check {
		margin: 0 0 8px;
	}
</style>
