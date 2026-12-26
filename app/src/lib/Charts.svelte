<script lang="ts">
	import { onMount, tick, untrack } from 'svelte';
	import { commands, type DashboardScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import Details from './Details.svelte';
	import Projection from './Projection.svelte';
	import NetWorthChart from './NetWorthChart.svelte';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import TrendCards from './TrendCards.svelte';
	import { NET_WORTH } from './chartLinks.ts';

	// The Charts screen: the projection (spec 030) and, under a rule, every
	// dashboard chart at full size (specs 011 and 024).

	let {
		goto,
		show = null,
		showRange = null
	}: {
		goto: (path: string) => void;
		/** The chart to scroll to, as a dashboard link names it. */
		show?: string | null;
		/** The range that chart had on the dashboard. */
		showRange?: string | null;
	} = $props();

	const ranges = [
		['1y', '1Y'],
		['3y', '3Y'],
		['5y', '5Y'],
		['all', 'All']
	] as const;

	// The link only sets where the screen starts.
	const asked = untrack(() => ranges.find(([key]) => key === showRange)?.[0]);
	const netWorthLink = untrack(() => show === NET_WORTH);
	let range = $state<string>((netWorthLink && asked) || 'all');
	let trendsRange = $state<string>((!netWorthLink && asked) || 'all');
	let screen = $state<DashboardScreen | null>(null);
	let error = $state<string | null>(null);
	let projectionReady = $state(false);
	let scrolled = false;
	let charts = $state<HTMLDivElement>();
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	onMount(load);
	onDataChanged(load);

	// Scrolls to the linked chart once, when everything above it has its height.
	$effect(() => {
		if (scrolled || !show || !screen || !projectionReady) return;
		scrolled = true;
		tick().then(() => {
			const all = charts?.querySelectorAll<HTMLElement>('[data-chart]') ?? [];
			[...all].find((el) => el.dataset.chart === show)?.scrollIntoView?.({ block: 'start' });
		});
	});

	async function load() {
		const mine = ++sent;
		try {
			const currency = await commands.dashboardCurrency();
			const next = await commands.chartsScreen(range, trendsRange, currency);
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

	function pickTrendsRange(key: string) {
		trendsRange = key;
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

<Projection
	addSeries={() => goto('/targets?add=1')}
	onready={() => (projectionReady = true)}
/>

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
<div bind:this={charts}>
	{#if screen?.chart && screen.has_entries}
		<NetWorthChart
			chart={screen.chart}
			{range}
			onrange={pickRange}
			hoverValues={screen.hover_values}
			onhover={setHoverValues}
		/>

		<!-- Kept on a narrowed range, so an empty one can be switched back. -->
		{#if trendsRange !== 'all' || screen.chart_choices.some((c) => c.has_data)}
			<div class="top">
				<h2>Trends</h2>
				<div class="seg" role="group" aria-label="Trends time range">
					{#each ranges as [key, label] (key)}
						<button
							type="button"
							aria-pressed={trendsRange === key}
							onclick={() => pickTrendsRange(key)}>{label}</button
						>
					{/each}
				</div>
			</div>
			<TrendCards trends={screen.trends} extra={screen.extra_charts} full />
		{/if}
	{/if}
</div>

<style>
	hr {
		border: 0;
		border-top: 2px solid var(--line);
		margin: 36px 0;
	}
	h2 {
		margin: 0;
	}
	.top {
		align-items: center;
		margin: 24px 0 14px;
	}
</style>
