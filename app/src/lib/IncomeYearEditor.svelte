<script lang="ts">
	import { onMount } from 'svelte';
	import {
		commands,
		type IncomeEditor,
		type IncomeLineInput,
		type IncomeSectionTotal
	} from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import IncomeCategories from './IncomeCategories.svelte';

	// Every category of one year on one page (spec 036). The core reads,
	// checks, totals and saves what is typed.

	let { year, onclose }: { year: number; onclose: () => void } = $props();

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
	const same = (a: IncomeLineInput, b: IncomeLineInput) => JSON.stringify(a) === JSON.stringify(b);
	const sent = () => $state.snapshot(rows.map((r) => r.line).filter(filled)) as IncomeLineInput[];

	const dirty = $derived.by(() => {
		if (!editor) return false;
		const now = rows.map((r) => r.line).filter(filled);
		return (
			now.length !== editor.lines.length ||
			now.some((line) => !editor!.lines.some((saved) => same(saved, line)))
		);
	});
	holdUnsaved(() => dirty);

	onMount(() => load());
	onDataChanged(() => load());

	const blank = (category_id: string, currency: string): IncomeLineInput => ({
		id: '',
		date: '',
		category_id,
		amount: '',
		currency,
		rate: '',
		source: '',
		note: '',
		whole_year: true
	});

	const usualCurrency = (from: IncomeEditor, category: string) =>
		from.previous.find((p) => p.category_id === category)?.currency ?? 'CAD';

	const row = (line: IncomeLineInput): Row => ({ key: ++keys, line: { ...line }, open: false });

	/** Keeps what is typed; lines left as they were take what is stored now. */
	function merge(next: IncomeEditor) {
		const old = editor?.lines ?? [];
		const kept = rows.filter((r) => {
			const known = next.categories.some((c) => c.form.id === r.line.category_id);
			return known && filled(r.line);
		});
		for (const r of kept) {
			const before = old.find((l) => l.id === r.line.id);
			const now = next.lines.find((l) => l.id === r.line.id);
			if (before && now && same(before, r.line)) r.line = { ...now };
		}
		const added = next.lines.filter((l) => !kept.some((r) => r.line.id === l.id)).map(row);
		rows = [...kept, ...added];
		for (const { form } of next.categories) {
			if (!rows.some((r) => r.line.category_id === form.id)) {
				rows.push(row(blank(form.id, usualCurrency(next, form.id))));
			}
		}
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
			merge(next);
			error = null;
			await total();
		} catch (e) {
			if (mine === loads) error = screenError(e).message;
		}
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
					<label class="f"
						>USD to CAD rate
						<input
							type="text"
							inputmode="decimal"
							aria-invalid={bad(r, 'rate')}
							bind:value={r.line.rate}
							oninput={total}
						/></label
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
		<button class="btn" type="button" onclick={() => (choosing = { adding: null })}
			>Edit categories</button
		>
		<button class="btn pri" type="button" disabled={saving || !editor} onclick={save}>Save</button>
		<button class="btn cancel" type="button" onclick={onclose}>Cancel</button>
	</div>
</div>

{#if error}<p class="alert" role="alert">{error}</p>{/if}

{#if editor}
	{#if editor.typed}
		<p class="note" role="status">
			The Years table keeps {year}'s typed totals. These entries feed Money flow only.
		</p>
	{/if}
	<p class="muted">Type a minus for money back. Empty boxes are left out.</p>

	{#if choosing}
		{#key choosing}
			<IncomeCategories
				screen={editor}
				adding={choosing.adding}
				onchange={load}
				onclose={() => (choosing = null)}
			/>
		{/key}
	{/if}

	<div class="card scroll">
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
