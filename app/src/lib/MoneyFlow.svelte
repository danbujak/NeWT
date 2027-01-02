<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type IncomeLinesScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import IncomeFlow from './IncomeFlow.svelte';
	import BankChange from './BankChange.svelte';
	import type { FlowShow } from './charts.ts';

	// The Sankey view (spec 036): one section's diagrams. Lines are edited from
	// the Edit button above it.

	let {
		section,
		editing = $bindable(false),
		show = $bindable('amounts')
	}: {
		/** The entry drawn, picked in the card above. */
		section: string;
		/** Whether the bank figures are being typed. */
		editing?: boolean;
		/** What is written on the diagrams. */
		show?: FlowShow;
	} = $props();

	const shows: [FlowShow, string, string][] = [
		['amounts', 'Amounts', '$'],
		['percent', 'Percent', '%'],
		['hidden', 'Hidden', '✕']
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

</script>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if screen}
	{#if screen.note}<p class="note" role="status">{screen.note}</p>{/if}
	{#if rateError}<p class="note" role="status">{rateError}</p>{/if}

	{#if !screen.flow && !screen.rental}
		{#if !screen.note}<p class="muted">No amounts to draw for {screen.name} yet.</p>{/if}
	{:else}
		<IncomeFlow
			name={screen.name!}
			flow={screen.flow ?? null}
			rental={screen.rental ?? null}
			{show}
		>
			{#snippet tools()}
				<div class="seg small" role="group" aria-label="Figures on the diagrams">
					{#each shows as [value, label, sign] (value)}
						<button
							type="button"
							aria-label={label}
							title={label}
							aria-pressed={show === value}
							disabled={editing}
							onclick={() => (show = value)}>{sign}</button
						>
					{/each}
				</div>
			{/snippet}
		</IncomeFlow>
		{#if screen.bank}
			{#key section}
				<BankChange
					section={section}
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
	.small button {
		min-height: 30px;
		min-width: 34px;
		padding: 3px 9px;
		font-size: 14px;
	}
</style>
