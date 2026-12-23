<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type DashboardScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import Details from './Details.svelte';
	import Projection from './Projection.svelte';
	import NetWorthChart from './NetWorthChart.svelte';
	import { onDataChanged } from './dataChanged.svelte.ts';

	// The Charts screen: the projection (spec 030) and, under a rule, the other
	// charts. Net worth over time is the dashboard's chart (spec 011).

	let { goto }: { goto: (path: string) => void } = $props();

	let range = $state('all');
	let screen = $state<DashboardScreen | null>(null);
	let error = $state<string | null>(null);
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	onMount(load);
	onDataChanged(load);

	async function load() {
		const mine = ++sent;
		try {
			const currency = await commands.dashboardCurrency();
			const next = await commands.dashboardScreen(range, 'all', currency);
			if (mine !== sent) return;
			screen = next;
			error = null;
		} catch (e) {
			if (mine !== sent) return;
			error = screenError(e).message;
		}
	}

	function pickRange(key: string) {
		range = key;
		load();
	}

	let saving: Promise<unknown> = Promise.resolve();
	function setHoverValues(on: boolean) {
		if (!screen) return;
		screen.hover_values = on;
		saving = saving.then(async () => {
			let failed: string | null = null;
			try {
				await commands.setDashboardHoverValues(on);
			} catch (e) {
				failed = screenError(e).message;
			}
			await load();
			if (failed) error = failed;
		});
	}
</script>

<h1>Charts</h1>

<Projection addSeries={() => goto('/targets?add=1')} />

<hr />

{#if error}<p class="alert" role="alert">{error}</p>{/if}
{#if screen && screen.notes.length > 0}
	<div class="note" role="status">
		<Details>
			{#snippet summary()}Some figures are left out: no exchange rate.{/snippet}
			{#each screen?.notes ?? [] as note (note)}
				<p>{note}</p>
			{/each}
		</Details>
	</div>
{/if}
{#if screen?.chart && screen.has_entries}
	<NetWorthChart
		chart={screen.chart}
		{range}
		onrange={pickRange}
		hoverValues={screen.hover_values}
		onhover={setHoverValues}
	/>
{/if}

<style>
	hr {
		border: 0;
		border-top: 2px solid var(--line);
		margin: 36px 0;
	}
</style>
