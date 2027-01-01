<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type IncomeLinesScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import IncomeFlow from './IncomeFlow.svelte';
	import Details from './Details.svelte';

	// The Money flow view (spec 036): one year's diagrams. Lines are edited on
	// the year editor.

	let {
		year = $bindable(null),
		onedit
	}: {
		year?: number | null;
		/** Opens a year's editor. */
		onedit: (year: number) => void;
	} = $props();

	let screen = $state<IncomeLinesScreen | null>(null);
	let error = $state<string | null>(null);
	let rateError = $state<string | null>(null);
	let sent = 0;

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
		load();
	}
</script>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if screen}
	{#if screen.years.length > 0}
		<div class="top">
			<div class="seg" role="group" aria-label="Year">
				{#each screen.years as each (each)}
					<button type="button" aria-pressed={each === screen.year} onclick={() => pick(each)}
						>{each}</button
					>
				{/each}
			</div>
			{#if screen.year != null}
				<button class="btn" type="button" onclick={() => onedit(screen!.year!)}
					>Edit {screen.year} amounts</button
				>
			{/if}
		</div>
	{/if}

	<p class="muted">Drawn from the amounts entered for each year.</p>
	<Details>
		<p>
			To add or change a year, use its Enter or Edit button on Years, type the amounts and Save.
		</p>
		<p>A year with only totals on Years has no diagram until its amounts are entered.</p>
	</Details>

	{#if screen.note}<p class="note" role="status">{screen.note}</p>{/if}
	{#if rateError}<p class="note" role="status">{rateError}</p>{/if}

	{#if screen.year == null}
		<p class="muted">No amounts entered yet.</p>
	{:else}
		<IncomeFlow year={screen.year} flow={screen.flow ?? null} rental={screen.rental ?? null} />
	{/if}
{/if}
