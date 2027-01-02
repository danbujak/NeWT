<script lang="ts">
	import { onMount, tick, untrack } from 'svelte';
	import { commands, type IncomeScreen, type IncomeYearInput } from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import IncomeCharts from './IncomeCharts.svelte';
	import IncomeSummary from './IncomeSummary.svelte';
	import IncomeTable, { type Draft } from './IncomeTable.svelte';
	import IncomeSectionEditor from './IncomeSectionEditor.svelte';
	import IncomeNewEntry from './IncomeNewEntry.svelte';
	import MoneyFlow from './MoneyFlow.svelte';
	import type { FlowShow } from './charts.ts';

	let { goto }: { goto?: (path: string) => void } = $props();

	// The Income screen (spec 036). The core works out every figure; this
	// screen sends what is typed to it and shows what comes back.

	let view = $state<'years' | 'flow'>('years');
	/** What the Sankey view writes on its diagrams. */
	let flowShow = $state<FlowShow>('amounts');
	/** The entry picked in the card; `null` until one is. */
	let chosen = $state<string | null>(null);
	/** Whether the entries are shown for editing in place of the table. */
	let editing = $state(false);
	/** Whether the pop-up for a new entry is open. */
	let creating = $state(false);
	let editor = $state<ReturnType<typeof IncomeSectionEditor>>();
	let sectionDirty = $state(false);
	let editorBusy = $state(false);
	let saveAlert = $state<HTMLElement>();
	/** Whether the Sankey view's bank figures are being typed. */
	let bankEditing = $state(false);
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

	const typedDirty = $derived(
		draft !== null &&
			JSON.stringify(Object.values(draft)) !==
				JSON.stringify([...shown].sort((a, b) => Number(a.year) - Number(b.year)))
	);
	const dirty = $derived(sectionDirty || typedDirty);

	/** The one picked, else the latest finished year's. */
	const picked = $derived(
		screen?.entries.find((e) => e.id === chosen) ??
			screen?.entries.find((e) => e.id === screen?.summary_entry) ??
			screen?.entries[0]
	);
	/** The section picked; typed totals with no section have none. */
	const section = $derived(picked && !picked.id.startsWith('y:') ? picked.id : null);
	// Typed totals with no section have only themselves to edit.
	$effect(() => {
		if (editing && picked && section === null) untrack(() => draft ?? startTyped());
	});

	holdCurrency(() => draft !== null);
	holdUnsaved(() => typedDirty);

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
		leave();
		view = next;
		if (next === 'years') load();
	}

	function edit() {
		view = 'years';
		editing = true;
		// What is edited stays picked, even if it is renamed.
		chosen = picked?.id ?? null;
	}

	function pick(value: string) {
		if (value === 'typed') {
			if (!draft) startTyped();
			return;
		}
		cancelTyped();
		chosen = value;
	}

	/** Back to the overview, dropping anything not saved. */
	function leave() {
		cancelTyped();
		editing = false;
		sectionDirty = false;
		editorBusy = false;
	}

	/** Saves what is typed and goes back; stays if it is refused. */
	async function done() {
		if (draft) {
			if (typedDirty && !(await saveTyped())) return;
		} else if (editor && !(await editor.save())) return;
		leave();
		await load();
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

	function startTyped() {
		shown = screen!.columns.map((c) => copy(c.form));
		draft = Object.fromEntries(shown.map((f) => [f.year, copy(f)]));
		saveError = null;
	}

	function cancelTyped() {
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
		draft![year] = { year, usd_rate: '', figures: {} };
		adding = null;
	}

	async function saveTyped(): Promise<boolean> {
		if (saving) return false;
		saving = true;
		try {
			await commands.saveIncomeYears(
				Object.values($state.snapshot(draft!)) as IncomeYearInput[],
				shown
			);
			return true;
		} catch (e) {
			const { field, message } = screenError(e);
			saveError = { field: field ?? '', message };
			await tick();
			saveAlert?.scrollIntoView?.({ block: 'center' });
			return false;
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
		} catch (e) {
			saveError = { field: '', message: screenError(e).message };
		}
	}
</script>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#snippet totals()}
	{#if screen}
		{#if screen.currency !== 'CAD'}
			<p class="note" role="status">Boxes are in CAD; other rows are in {screen.currency}.</p>
		{/if}
		{#if saveError}<p class="alert" role="alert" bind:this={saveAlert}>{saveError.message}</p>{/if}
		{#if deleting !== null}
			<div class="actions confirm" role="group" aria-label="Delete typed figures">
				<span
					>Delete the typed figures for {deleting}? It is then worked out from its lines, or
					disappears if it has none. This happens now, not on Done.</span
				>
				<button class="btn danger" type="button" onclick={() => remove(deleting!)}>Delete</button>
				<button class="btn cancel" type="button" onclick={() => (deleting = null)}>Cancel</button>
			</div>
		{/if}
		{#if adding !== null}
			<form class="actions past" aria-label="Add a past year" onsubmit={addYear}>
				<label
					>Year
					<input type="text" inputmode="numeric" size="6" bind:value={adding} />
				</label>
				<button class="btn pri" type="submit">Add year</button>
				<button class="btn cancel" type="button" onclick={() => (adding = null)}>Cancel</button>
				{#if addError}<span class="err" role="alert">{addError}</span>{/if}
			</form>
		{:else}
			<button
				class="link past"
				type="button"
				onclick={() => {
					adding = '';
					addError = null;
				}}>+ Add a past year</button
			>
		{/if}
		{#if draft}
			<IncomeTable
				{screen}
				{draft}
				invalid={saveError?.field ?? ''}
				ondelete={(year) => (deleting = year)}
			/>
		{/if}
	{/if}
{/snippet}

{#if screen}
	<div class={['top', { stuck: editing }]}>
		<div class="title">
			<h1>Income</h1>
			<div class="seg" role="group" aria-label="View">
				<button
					type="button"
					aria-pressed={view === 'years'}
					disabled={bankEditing}
					onclick={() => show('years')}>Years</button
				>
				<button
					type="button"
					aria-pressed={view === 'flow'}
					disabled={bankEditing || dirty}
					onclick={() => show('flow')}>Sankey</button
				>
			</div>
		</div>
		<div class="actions">
			{#if editing}
				<button class="btn pri" type="button" disabled={saving || editorBusy} onclick={done}
					>Done</button
				>
				<button
					class="btn cancel"
					type="button"
					disabled={saving || editorBusy}
					onclick={() => {
						leave();
						load();
					}}>Cancel</button
				>
			{:else}
				<button
					class="btn pri"
					type="button"
					disabled={bankEditing}
					onclick={() => (creating = true)}>Add</button
				>
				<button class="btn" type="button" disabled={bankEditing} onclick={() => edit()}>Edit</button
				>
			{/if}
		</div>
	</div>

	{#if creating}
		<IncomeNewEntry
			onclose={() => (creating = false)}
			oncreated={async (id) => {
				creating = false;
				await load();
				chosen = id;
				edit();
			}}
		/>
	{/if}

	{#if picked}
		<IncomeSummary
			entries={screen.entries}
			picked={picked.id}
			typed={draft !== null}
			disabled={bankEditing || dirty || editorBusy || saving}
			typedTotals={editing}
			masked={view === 'flow' && flowShow !== 'amounts'}
			onpick={pick}
		/>
	{/if}

	{#if view === 'flow'}
		{#if section}
			{#key section}
				<MoneyFlow {section} bind:editing={bankEditing} bind:show={flowShow} />
			{/key}
		{:else}
			<p class="muted">
				{picked ? `No amounts entered for ${picked.name}.` : 'No amounts entered yet.'}
			</p>
		{/if}
	{:else}
		{#if screen.note}<p class="note" role="status">{screen.note}</p>{/if}
		{#if rateError}<p class="note" role="status">{rateError}</p>{/if}
		{#if editing}
			{#if draft}
				{@render totals()}
			{:else if section}
				{#key section}
					<IncomeSectionEditor
						bind:this={editor}
						{section}
						bind:dirty={sectionDirty}
						bind:busy={editorBusy}
						onchange={() => load()}
						ondeleted={() => {
							chosen = null;
							load();
						}}
					/>
				{/key}
			{:else}
				<p class="muted">No income entries yet. Press Cancel, then Add.</p>
			{/if}
		{:else}
			{#if screen.columns.length > 0}
				<IncomeCharts charts={screen.charts} {goto} />
				<IncomeTable {screen} draft={null} invalid="" ondelete={() => {}} />
			{:else}
				<p class="muted">No income yet.</p>
			{/if}
		{/if}
	{/if}
{/if}

<style>
	/* The switch sits by the title and the row hangs from the top, so nothing
	   the view adds or takes away on the right can move it. */
	.top {
		align-items: flex-start;
		background: var(--bg);
		padding: 8px 0;
		margin-top: -8px;
		margin-bottom: 10px;
	}
	.title {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px 20px;
	}
	.title h1 {
		margin: 0;
	}
	/* Done and Cancel stay in reach however far down the entries go. */
	.top.stuck {
		position: sticky;
		top: 0;
		z-index: 2;
	}
	.past {
		margin-bottom: 10px;
	}
	.confirm {
		margin-bottom: 14px;
	}
</style>
