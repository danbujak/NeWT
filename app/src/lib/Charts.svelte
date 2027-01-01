<script lang="ts">
	import { onMount, tick, untrack } from 'svelte';
	import { commands, type DashboardScreen, type IncomeScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import Details from './Details.svelte';
	import Fold from './Fold.svelte';
	import IncomeCards from './IncomeCards.svelte';
	import Projection from './Projection.svelte';
	import NetWorthChart from './NetWorthChart.svelte';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import TrendCards from './TrendCards.svelte';
	import { NET_WORTH } from './chartLinks.ts';
	import { panColumns, panDates, panNetWorth, type Pan } from './pan.ts';

	// The Charts screen: the projection (spec 030) and, under a rule, every
	// dashboard chart (specs 011 and 024) and income chart (spec 036) at full
	// size.

	let {
		goto,
		show = null,
		showRange = null
	}: {
		goto: (path: string) => void;
		/** The chart to scroll to, as a link from a small chart names it. */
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

	/** The sections closed on this computer, as remembered. */
	const CLOSED = 'charts-closed';
	function remembered(): string[] {
		try {
			const saved = JSON.parse(localStorage.getItem(CLOSED) ?? '[]');
			return Array.isArray(saved) ? saved : [];
		} catch {
			return [];
		}
	}
	/** The section a link's chart is in: open for this visit, without saving that. */
	const linked = untrack(() => {
		if (!show) return null;
		if (show === NET_WORTH) return 'net-worth';
		return show.startsWith('income-') ? 'income' : 'trends';
	});
	let closed = $state(remembered().filter((s) => s !== linked));

	function toggle(section: string) {
		const close = !closed.includes(section);
		const others = (list: string[]) => list.filter((s) => s !== section);
		closed = close ? [...closed, section] : others(closed);
		const saved = others(remembered());
		localStorage.setItem(CLOSED, JSON.stringify(close ? [...saved, section] : saved));
	}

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
	/** The large chart's range as `answers` has it. */
	let shownRange = $state('all');
	/** The All answer: it has every card, all of history in each, and
	 * everything that isn't a card. */
	let screen = $state<DashboardScreen | null>(null);
	let income = $state<IncomeScreen | null>(null);
	let ratesAsked = false;
	let error = $state<string | null>(null);
	// A closed projection is not drawn, so there is nothing to wait for.
	let projectionReady = $state(untrack(() => closed.includes('projection')));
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
			const large = range;
			const wanted = [...new Set(['all', large, ...Object.values(picked)])];
			// Income failing leaves the other charts working.
			const [nextIncome, ...next] = await Promise.all([
				commands.incomeScreen().catch((e) => screenError(e).message),
				...wanted.map((r) => commands.chartsScreen(r, r, currency))
			]);
			if (mine !== sent) return;
			const failed = typeof nextIncome === 'string' ? nextIncome : null;
			if (typeof nextIncome !== 'string') income = nextIncome;
			answers = Object.fromEntries(wanted.map((r, i) => [r, next[i]]));
			screen = next[0];
			shownRange = large;
			shownRanges = picked;
			error = failed;
			// Not waited for, so nothing waits on the network.
			if (income?.note && !ratesAsked) void fetchRates();
		} catch (e) {
			if (mine !== sent) return;
			error = screenError(e).message;
		}
	}

	/** The rates income lacks come from the Bank of Canada, once. */
	async function fetchRates() {
		ratesAsked = true;
		try {
			if ((await commands.fetchIncomeRates()).saved) await load();
		} catch {
			// The note naming the years without a rate stays.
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

	/** A chart goes back to the latest when this changes. */
	const panKey = (range: string) => `${range} ${screen?.display_currency}`;

	/** The large chart: all of history, opened on its range. */
	const netWorth = $derived.by(() => {
		const all = screen?.chart;
		if (!all) return null;
		return panNetWorth(all, answers[shownRange]?.chart ?? all, panKey(shownRange));
	});

	/** The cards in order, each with all of history and, when it has a range,
	 * the part of it to open on. */
	const cards = $derived.by(() => {
		if (!screen) return [];
		const all = screen;
		const at = (key: string) => answers[shownRanges[key] ?? 'all'] ?? all;
		const trends = all.trends.map((t) => {
			const range = shownRanges[t.key] ?? 'all';
			const found = at(t.key).trends.find((x) => x.key === t.key);
			let trend = t;
			let pan: Pan | undefined;
			if (found && range !== 'all') {
				if (t.kind === 'bars') {
					pan = panColumns(t.points.length, found.points.length, panKey(range));
				} else {
					const dated = panDates(t.points, found.points, panKey(range));
					trend = { ...t, points: dated.points };
					pan = dated.pan;
				}
			}
			return {
				key: t.key,
				title: t.title,
				trends: found ? [trend] : [],
				extra: noExtra,
				pans: { [t.key]: pan },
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
				const range = shownRanges[key] ?? 'all';
				const ranged = at(key).extra_charts;
				const extra: DashboardScreen['extra_charts'] = {
					...noExtra,
					[field]: all.extra_charts[field]
				};
				let pan: Pan | undefined;
				if (range !== 'all' && ranged[field]) {
					const { yoy, appreciation, allocation_time } = all.extra_charts;
					if (field === 'yoy' && yoy) {
						pan = panColumns(yoy.bars.length, ranged.yoy!.bars.length, panKey(range));
					} else if (field === 'allocation_time' && allocation_time) {
						const shown = ranged.allocation_time!.columns.length;
						pan = panColumns(allocation_time.columns.length, shown, panKey(range));
					} else if (field === 'appreciation' && appreciation) {
						const dated = panDates(appreciation.points, ranged.appreciation!.points, panKey(range));
						extra.appreciation = { ...appreciation, points: dated.points };
						pan = dated.pan;
					}
				}
				return { key, title, trends: [], extra, pans: { [key]: pan }, empty: !ranged[field] };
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

<Fold title="Projection" open={!closed.includes('projection')} ontoggle={() => toggle('projection')}>
	<Projection
		titled={false}
		addSeries={() => goto('/targets?add=1')}
		onready={() => (projectionReady = true)}
	/>
</Fold>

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
	{#if screen && netWorth && screen.has_entries}
		<Fold
			title="Net worth over time"
			open={!closed.includes('net-worth')}
			ontoggle={() => toggle('net-worth')}
		>
			<NetWorthChart
				titled={false}
				chart={netWorth.chart}
				pan={netWorth.pan}
				{range}
				onrange={pickRange}
				hoverValues={screen.hover_values}
				onhover={setHoverValues}
			/>
		</Fold>

		{#if cards.length > 0}
			<Fold title="Trends" open={!closed.includes('trends')} ontoggle={() => toggle('trends')}>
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
						<TrendCards
							trends={card.trends}
							extra={card.extra}
							pans={card.pans}
							tools={rangeSwitch}
							full
						/>
					{/if}
				{/each}
			</Fold>
		{/if}
	{/if}
	{#if income && income.charts.years.length > 0}
		<Fold title="Income" open={!closed.includes('income')} ontoggle={() => toggle('income')}>
			{#if income.note}<p class="note" role="status">{income.note}</p>{/if}
			<IncomeCards
				years={income.charts.years}
				ranges={shownRanges}
				currency={income.currency}
				tools={rangeSwitch}
				full
			/>
		</Fold>
	{/if}
</div>

<style>
	hr {
		border: 0;
		border-top: 2px solid var(--line);
		margin: 36px 0;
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
