<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type IncomeScreen, type IncomeYearInput } from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import IncomeCharts from './IncomeCharts.svelte';
	import IncomeTable, { type Draft } from './IncomeTable.svelte';
	import IncomeYearEditor from './IncomeYearEditor.svelte';
	import MoneyFlow from './MoneyFlow.svelte';

	// The Income screen (spec 036). The core works out every figure; this
	// screen sends what is typed to it and shows what comes back.

	let view = $state<'years' | 'flow'>('years');
	/** The year picked on Money flow, kept while its editor is open. */
	let flowYear = $state<number | null>(null);
	/** The year whose editor is open. */
	let entering = $state<number | null>(null);
	let screen = $state<IncomeScreen | null>(null);
	let error = $state<string | null>(null);
	let rateError = $state<string | null>(null);
	/** The boxes by year while editing. */
	let draft = $state<Draft | null>(null);
	/** The forms as they were when editing started. */
	let shown: IncomeYearInput[] = [];
	let saveError = $state<{ field: string; message: string } | null>(null);
	let adding = $state<string | null>(null);
	let addError = $state<string | null>(null);
	let deleting = $state<number | null>(null);
	let saving = $state(false);
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	holdCurrency(() => draft !== null);
	holdUnsaved(() => draft !== null);

	onMount(() => load());
	onDataChanged(() => load());

	async function load(fetch = true) {
		const mine = ++sent;
		try {
			const next = await commands.incomeScreen();
			if (mine !== sent) return;
			screen = next;
			error = null;
			// Not waited for, so no button waits on the network.
			if (fetch) void fetchRates();
		} catch (e) {
			if (mine === sent) error = screenError(e).message;
		}
	}

	function show(next: 'years' | 'flow') {
		if (view === next) return;
		view = next;
		if (next === 'years') load();
	}

	/** Back from the year editor, whose lines change the worked-out years. */
	function closeEditor() {
		entering = null;
		load();
	}

	/** The rates lacking come from the Bank of Canada, once. */
	async function fetchRates() {
		try {
			const result = await commands.fetchIncomeRates();
			rateError = result.error ?? null;
			if (result.saved) await load(false);
		} catch (e) {
			rateError = screenError(e).message;
		}
	}

	const copy = (form: IncomeYearInput): IncomeYearInput => ({
		...form,
		figures: { ...form.figures }
	});

	function edit() {
		shown = screen!.columns.map((c) => copy(c.form));
		draft = Object.fromEntries(shown.map((f) => [f.year, copy(f)]));
		saveError = null;
	}

	function cancel() {
		draft = null;
		adding = null;
		deleting = null;
		saveError = null;
	}

	function addYear(event: Event) {
		event.preventDefault();
		const year = (adding ?? '').trim();
		if (!/^\d{4}$/.test(year)) {
			addError = 'Enter a year';
			return;
		}
		if (screen!.columns.some((c) => String(c.year) === year) || draft?.[year]) {
			addError = `${year} is already there`;
			return;
		}
		if (!draft) edit();
		draft![year] = { year, usd_rate: '', figures: {} };
		adding = null;
	}

	async function save() {
		if (saving) return;
		saving = true;
		try {
			await commands.saveIncomeYears(
				Object.values($state.snapshot(draft!)) as IncomeYearInput[],
				shown
			);
			cancel();
			await load();
		} catch (e) {
			const { field, message } = screenError(e);
			saveError = { field: field ?? '', message };
		} finally {
			saving = false;
		}
	}

	async function remove(year: number) {
		try {
			await commands.deleteIncomeFigures(year);
			deleting = null;
			// The year's boxes go too; the rest of what is typed stays.
			delete draft![String(year)];
			shown = shown.filter((f) => f.year !== String(year));
			await load();
			// A year with lines stays, worked out, and its rate can be typed.
			// Editing may have been cancelled meanwhile.
			if (!draft) return;
			const left = screen!.columns.find((c) => c.year === year);
			if (left) {
				draft[String(year)] = copy(left.form);
				shown.push(copy(left.form));
			}
			if (screen!.columns.length === 0 && Object.keys(draft).length === 0) cancel();
		} catch (e) {
			saveError = { field: '', message: screenError(e).message };
		}
	}
</script>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if entering !== null}
	<IncomeYearEditor year={entering} onclose={closeEditor} />
{:else if screen}
	<div class="top">
		<h1>Income</h1>
		<div class="seg" role="group" aria-label="View">
			<button
				type="button"
				aria-pressed={view === 'years'}
				onclick={() => show('years')}>Years</button
			>
			<button
				type="button"
				aria-pressed={view === 'flow'}
				disabled={draft !== null || adding !== null}
				onclick={() => show('flow')}>Money flow</button
			>
		</div>
		<div class="actions" hidden={view !== 'years'}>
			{#if adding !== null}
				<form class="actions" aria-label="Add a past year" onsubmit={addYear}>
					<label
						>Year
						<input type="text" inputmode="numeric" size="6" bind:value={adding} />
					</label>
					<button class="btn pri" type="submit">Add</button>
					<button class="btn cancel" type="button" onclick={() => (adding = null)}>Cancel</button>
					{#if addError}<span class="err" role="alert">{addError}</span>{/if}
				</form>
			{:else}
				<button
					class="btn"
					type="button"
					onclick={() => {
						adding = '';
						addError = null;
					}}>Add a past year</button
				>
			{/if}
			{#if !draft && adding === null}
				{#each screen.enter as { year, started }, i (year)}
					<button class={['btn', { pri: i === 0 }]} type="button" onclick={() => (entering = year)}
						>{started ? 'Edit' : 'Enter'} {year}</button
					>
				{/each}
			{/if}
			{#if draft}
				<button class="btn pri" type="button" disabled={saving} onclick={save}>Save</button>
				<button class="btn cancel" type="button" onclick={cancel}>Cancel</button>
			{:else if screen.columns.length > 0}
				<button class="btn" type="button" onclick={edit}>Edit typed totals</button>
			{/if}
		</div>
	</div>

	{#if view === 'flow'}
		<MoneyFlow bind:year={flowYear} onedit={(year) => (entering = year)} />
	{:else}
		{#if screen.note}<p class="note" role="status">{screen.note}</p>{/if}
		{#if rateError}<p class="note" role="status">{rateError}</p>{/if}
		{#if draft && screen.currency !== 'CAD'}
			<p class="note" role="status">Boxes are in CAD; other rows are in {screen.currency}.</p>
		{/if}
		{#if saveError}<p class="alert" role="alert">{saveError.message}</p>{/if}
		{#if deleting !== null}
			<div class="actions confirm" role="group" aria-label="Delete typed figures">
				<span
					>Delete the typed figures for {deleting}? It is then worked out from its lines, or
					disappears if it has none. This happens now, not on Save.</span
				>
				<button class="btn danger" type="button" onclick={() => remove(deleting!)}>Delete</button>
				<button class="btn cancel" type="button" onclick={() => (deleting = null)}>Cancel</button>
			</div>
		{/if}

		{#if screen.columns.length === 0 && !draft}
			<p class="muted">No income yet.</p>
		{:else}
			<IncomeCharts charts={screen.charts} />
			<IncomeTable
				{screen}
				{draft}
				invalid={saveError?.field ?? ''}
				ondelete={(year) => (deleting = year)}
				onenter={adding === null ? (year) => (entering = year) : undefined}
			/>
		{/if}
	{/if}
{/if}

<style>
	.actions[hidden] {
		display: none;
	}
	.confirm {
		margin-bottom: 14px;
	}
</style>
