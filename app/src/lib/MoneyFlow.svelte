<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type IncomeLinesScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import IncomeFlow from './IncomeFlow.svelte';
	import Details from './Details.svelte';
	import BankChange from './BankChange.svelte';
	import type { FlowShow } from './charts.ts';

	// The Money flow view (spec 036): one section's diagrams. Lines are edited on
	// Details.

	let {
		section = $bindable(null),
		editing = $bindable(false),
		onedit,
		show = $bindable('amounts')
	}: {
		section?: string | null;
		/** Whether the bank figures are being typed. */
		editing?: boolean;
		/** Opens a section's editor. */
		onedit: (section: string) => void;
		/** What is written on the diagrams. */
		show?: FlowShow;
	} = $props();

	const shows: [FlowShow, string][] = [
		['amounts', 'Amounts'],
		['percent', 'Percent'],
		['hidden', 'Hidden']
	];
	let screen = $state<IncomeLinesScreen | null>(null);
	let error = $state<string | null>(null);
	let rateError = $state<string | null>(null);
	let sent = 0;

	onMount(() => load());
	onDataChanged(() => load());

	async function load(fetch = true) {
		const mine = ++sent;
		try {
			const next = await commands.incomeLinesScreen(section);
			if (mine !== sent) return;
			screen = next;
			section = next.section ?? section;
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

	function pick(next: string) {
		section = next;
		load();
	}
</script>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if screen}
	{#if screen.sections.length > 0}
		<div class="top picker">
			<div class="seg" role="group" aria-label="Section">
				{#each screen.sections as each (each.value)}
					<button
						type="button"
						aria-pressed={each.value === screen.section}
						disabled={editing}
						onclick={() => pick(each.value)}>{each.label}</button
					>
				{/each}
			</div>
			{#if screen.section != null}
				<button
					class="btn"
					type="button"
					disabled={editing}
					onclick={() => onedit(screen!.section!)}
					>Edit {screen.name} amounts</button
				>
			{/if}
		</div>
	{/if}

	<p class="muted">
		{show === 'percent'
			? 'Percentages are of the Income box, or of Rental income for rental.'
			: 'Drawn from the amounts entered in each section.'}
	</p>
	<Details>
		<p>To add or change amounts, press Edit beside the section, type them and Save.</p>
		<p>A year with only totals on Years has no diagram until its amounts are entered.</p>
	</Details>

	{#if screen.note}<p class="note" role="status">{screen.note}</p>{/if}
	{#if rateError}<p class="note" role="status">{rateError}</p>{/if}

	{#if screen.section == null}
		<p class="muted">No amounts entered yet.</p>
	{:else if !screen.flow && !screen.rental && !screen.note}
		<p class="muted">Nothing to draw for {screen.name} yet.</p>
	{:else}
		<!-- On its own line, so that it fits the narrowest window. -->
		<div class="seg figures" role="group" aria-label="Figures on the diagrams">
			{#each shows as [value, label] (value)}
				<button type="button" aria-pressed={show === value} disabled={editing}
					onclick={() => (show = value)}
					>{label}</button
				>
			{/each}
		</div>
		<IncomeFlow name={screen.name!} flow={screen.flow ?? null} rental={screen.rental ?? null} {show} />
		{#if screen.bank}
			{#key screen.section}
				<BankChange
					section={screen.section}
					bank={screen.bank}
					{show}
					bind:editing
					onsaved={load}
				/>
			{/key}
		{/if}
	{/if}
{/if}

<style>
	.picker {
		align-items: flex-start;
	}
	.picker .seg {
		flex-wrap: wrap;
	}
	.figures {
		margin-bottom: 12px;
	}
</style>
