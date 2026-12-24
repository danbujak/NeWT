<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import {
		commands,
		type IncomeLineInput,
		type IncomeLineRow,
		type IncomeLinesScreen
	} from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import IncomeCategories from './IncomeCategories.svelte';
	import IncomeFlow from './IncomeFlow.svelte';
	import IncomeLineForm from './IncomeLineForm.svelte';

	// The Money flow view (spec 036): one year's lines. The core converts,
	// orders and checks them.

	let { busy = $bindable(false) }: { busy?: boolean } = $props();

	let screen = $state<IncomeLinesScreen | null>(null);
	let year = $state<number | null>(null);
	let error = $state<string | null>(null);
	let rateError = $state<string | null>(null);
	/** The line form, and how it was when editing started (`null` when new). */
	let editing = $state<{ form: IncomeLineInput; shown: IncomeLineInput | null } | null>(null);
	let formError = $state<{ field: string; message: string } | null>(null);
	let deleting = $state<IncomeLineRow | null>(null);
	let choosing = $state(false);
	let categoryOpen = $state(false);
	let saving = $state(false);
	let sent = 0;

	holdUnsaved(() => editing !== null);
	$effect(() => {
		busy = editing !== null || categoryOpen;
		return () => untrack(() => (busy = false));
	});

	onMount(() => load());
	onDataChanged(() => load());

	async function load(fetch = true) {
		const mine = ++sent;
		try {
			const next = await commands.incomeLinesScreen(year);
			if (mine !== sent) return;
			screen = next;
			year = next.year ?? null;
			error = null;
		} catch (e) {
			if (mine === sent) error = screenError(e).message;
			return;
		}
		// Not waited for, so no button waits on the network.
		if (fetch) void fetchRates();
	}

	/** A USD line may need a rate from the Bank of Canada. */
	async function fetchRates() {
		try {
			const result = await commands.fetchIncomeRates();
			rateError = result.error ?? null;
			if (result.saved) await load(false);
		} catch (e) {
			rateError = screenError(e).message;
		}
	}

	function pick(next: number) {
		year = next;
		deleting = null;
		load();
	}

	async function add() {
		try {
			if (screen!.categories.length === 0) {
				await commands.addStarterCategories();
				await load(false);
			}
			formError = null;
			deleting = null;
			editing = { form: { ...screen!.blank }, shown: null };
		} catch (e) {
			error = screenError(e).message;
		}
	}

	function edit(row: IncomeLineRow) {
		formError = null;
		deleting = null;
		editing = { form: { ...row.form }, shown: { ...row.form } };
	}

	async function save() {
		if (saving) return;
		saving = true;
		try {
			const { form, shown } = $state.snapshot(editing!);
			year = await commands.saveIncomeLine(form, shown);
			editing = null;
			await load();
		} catch (e) {
			const { field, message } = screenError(e);
			formError = { field: field ?? '', message };
		} finally {
			saving = false;
		}
	}

	async function remove() {
		try {
			await commands.deleteIncomeLine(deleting!.form.id);
			deleting = null;
			await load();
		} catch (e) {
			error = screenError(e).message;
		}
	}
</script>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if screen}
	<div class="top">
		{#if screen.years.length > 0}
			<div class="seg" role="group" aria-label="Year">
				{#each screen.years as each (each)}
					<button type="button" aria-pressed={each === screen.year} onclick={() => pick(each)}
						>{each}</button
					>
				{/each}
			</div>
		{/if}
		<div class="actions">
			<button class="btn pri" type="button" disabled={editing !== null} onclick={add}
				>Add a line</button
			>
			<button class="btn" type="button" aria-expanded={choosing} onclick={() => (choosing = true)}
				>Edit categories</button
			>
		</div>
	</div>

	{#if screen.note}<p class="note" role="status">{screen.note}</p>{/if}
	{#if rateError}<p class="note" role="status">{rateError}</p>{/if}

	{#if choosing}
		<IncomeCategories
			{screen}
			bind:open={categoryOpen}
			onchange={() => load(false)}
			onclose={() => (choosing = false)}
		/>
	{/if}

	{#if editing}
		<IncomeLineForm
			{screen}
			bind:form={editing.form}
			isNew={editing.shown === null}
			error={formError}
			{saving}
			onsave={save}
			oncancel={() => (editing = null)}
		/>
	{/if}

	{#if deleting}
		<div class="actions confirm" role="group" aria-label="Delete line">
			<span>Delete the {deleting.category} line of {deleting.amount} {deleting.currency}?</span>
			<button class="btn danger" type="button" onclick={remove}>Delete</button>
			<button class="btn cancel" type="button" onclick={() => (deleting = null)}>Cancel</button>
		</div>
	{/if}

	{#if screen.year == null}
		<p class="muted">No lines yet.</p>
	{:else}
		<IncomeFlow year={screen.year} flow={screen.flow ?? null} rental={screen.rental ?? null} />
		<div class="card scroll">
			<h2>Lines for {screen.year}</h2>
			<table aria-label={`Lines for ${screen.year}`}>
				<thead>
					<tr>
						<th>Category</th>
						<th>Type</th>
						<th class="n">Amount</th>
						<th>Currency</th>
						<th class="n">Rate</th>
						<th class="n">In {screen.currency}</th>
						<th>Date</th>
						<th>Source</th>
						<th>Note</th>
						<th></th>
					</tr>
				</thead>
				<tbody>
					{#each screen.rows as row (row.form.id)}
						<tr>
							<td>{row.category}</td>
							<td>{row.type_label}</td>
							<td class={['n', { neg: row.negative }]}>{row.amount}</td>
							<td>{row.currency}</td>
							<td class={['n', { muted: row.rate_muted }]}>{row.rate}</td>
							<td class={['n', { neg: row.negative }]}>{row.converted}</td>
							<td class="nowrap">{row.form.whole_year ? 'Whole year' : row.date}</td>
							<td>{row.source}</td>
							<td>{row.note}</td>
							<td class="n">
								<button
									class="link"
									type="button"
									disabled={editing !== null}
									aria-label={`Edit ${row.category} ${row.amount}`}
									onclick={() => edit(row)}>Edit</button
								>
								<button
									class="link remove"
									type="button"
									disabled={editing !== null}
									aria-label={`Delete ${row.category} ${row.amount}`}
									onclick={() => (deleting = row)}>Delete</button
								>
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
{/if}

<style>
	.confirm {
		margin-bottom: 14px;
	}
	td.neg,
	.remove {
		color: var(--down);
	}
	td.muted {
		font-size: inherit;
	}
</style>
