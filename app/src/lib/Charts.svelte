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
	/** Each card's own range, by card key; a card not listed shows All. */
	let cardRanges = $state<Record<string, string>>(
		untrack(() => (show && !netWorthLink && asked ? { [show]: asked } : {}))
	);
	/** The core's answer for each range a card is set to. */
	let answers = $state<Record<string, DashboardScreen>>({});
	/** The cards' ranges as `answers` has them: a card keeps drawing these
	 * until a newly picked range arrives. */
	let shownRanges = $state<Record<string, string>>({});
	/** The All answer: it has every card, and everything that isn't a card. */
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
			const picked = { ...cardRanges };
			const wanted = [...new Set(['all', ...Object.values(picked)])];
			const next = await Promise.all(
				wanted.map((r) => commands.chartsScreen(range, r, currency))
			);
			if (mine !== sent) return;
			answers = Object.fromEntries(wanted.map((r, i) => [r, next[i]]));
			screen = next[0];
			shownRanges = picked;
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

	function pickCardRange(card: string, key: string) {
		cardRanges[card] = key;
		load();
	}

	const noExtra = {
		yoy: null,
		appreciation: null,
		allocation_pie: null,
		allocation_time: null
	};

	/** The cards in order, each with what it draws over its own range. */
	const cards = $derived.by(() => {
		if (!screen) return [];
		const all = screen;
		const at = (key: string) => answers[shownRanges[key] ?? 'all'] ?? all;
		const trends = all.trends.map((t) => {
			const found = at(t.key).trends.find((x) => x.key === t.key);
			return {
				key: t.key,
				title: t.title,
				trends: found ? [found] : [],
				extra: noExtra,
				empty: !found
			};
		});
		const extras = (
			[
				['yoy', 'yoy', 'Year-over-year growth'],
				['appreciation', 'appreciation', 'Assets and appreciation'],
				['allocation-pie', 'allocation_pie', 'Allocation by class'],
				['allocation-time', 'allocation_time', 'Allocation over time']
			] as const
		)
			.filter(([, field]) => all.extra_charts[field])
			.map(([key, field, title]) => {
				const found = at(key).extra_charts[field];
				return {
					key,
					title,
					trends: [],
					extra: { ...noExtra, [field]: found },
					empty: !found
				};
			});
		return [...trends, ...extras];
	});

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

{#snippet rangeSwitch(card: string, title: string)}
	<div class="seg" role="group" aria-label="{title} time range">
		{#each ranges as [key, label] (key)}
			<button
				type="button"
				aria-pressed={(cardRanges[card] ?? 'all') === key}
				onclick={() => pickCardRange(card, key)}>{label}</button
			>
		{/each}
	</div>
{/snippet}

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

		{#if cards.length > 0}
			<h2>Trends</h2>
			{#each cards as card (card.key)}
				{#if card.empty}
					<div class="card" data-chart={card.key}>
						<div class="head">
							<h3>{card.title}</h3>
							{@render rangeSwitch(card.key, card.title)}
						</div>
						<p class="muted">Nothing in this range.</p>
					</div>
				{:else}
					<TrendCards trends={card.trends} extra={card.extra} tools={rangeSwitch} full />
				{/if}
			{/each}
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
		margin: 24px 0 14px;
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	h3 {
		margin: 0 0 2px;
		font-size: 16px;
	}
</style>
