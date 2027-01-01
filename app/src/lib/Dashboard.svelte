<script lang="ts">
	import PlanDue from './PlanDue.svelte';
	import UntaxedCard from './UntaxedCard.svelte';
	import Details from './Details.svelte';
	import { onMount } from 'svelte';
	import { commands, type Amount as AmountT, type CompositionRow, type DashboardScreen } from './bindings.ts';
	import { accountsOfType, screenError, typeColor } from './api.ts';
	import { goto } from '$app/navigation';
	import Amount from './Amount.svelte';
	import Chart from './Chart.svelte';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import ChartChooser from './ChartChooser.svelte';
	import NetWorthChart from './NetWorthChart.svelte';
	import { panNetWorth } from './pan.ts';
	import { compositionOption } from './charts.ts';
	import TrendCards from './TrendCards.svelte';
	import { chartHref, NET_WORTH } from './chartLinks.ts';

	// The dashboard (spec 011): net worth today, what it is made of, how it
	// got here, and the trends. The core works out everything shown; this
	// screen maps it to cards and charts, and does no arithmetic on amounts.

	/** Opens the accounts behind a slice or row of What it's made of. */
	function openType(row: CompositionRow | undefined) {
		if (row) goto(rowLink(row));
	}

	function rowLink(row: CompositionRow): string {
		return accountsOfType(row.type_name, !!row.less_loans || row.partly_netted);
	}

	const ranges = [
		['1y', '1Y'],
		['3y', '3Y'],
		['5y', '5Y'],
		['all', 'All']
	] as const;

	let range = $state('all');
	/** The Trends cards' own range, apart from the large chart's. */
	let trendsRange = $state('all');
	let screen = $state<DashboardScreen | null>(null);
	/** The answer for All: the history the large chart pans through. */
	let history = $state<DashboardScreen | null>(null);
	let error = $state<string | null>(null);
	let car = $state<HTMLDivElement>();
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	onMount(load);

	onDataChanged(load);

	async function load() {
		const mine = ++sent;
		try {
			const currency = await commands.dashboardCurrency();
			const [all, next] = await Promise.all([
				range === 'all' ? null : commands.dashboardScreen('all', trendsRange, currency),
				commands.dashboardScreen(range, trendsRange, currency)
			]);
			if (mine !== sent) return;
			screen = next;
			history = all;
			error = null;
		} catch (e) {
			if (mine !== sent) return;
			error = screenError(e).message;
		}
	}

	/** Saves one after another, so quick ticks can't land out of order. */
	let saving: Promise<unknown> = Promise.resolve();
	function setHidden(hidden: string[]): Promise<boolean> {
		const next = saving.then(async () => {
			try {
				await commands.setDashboardHiddenCharts(hidden);
			} catch (e) {
				error = screenError(e).message;
				return false;
			}
			await load();
			return true;
		});
		saving = next;
		return next;
	}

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
			// Reload either way, so an older load still in flight can't put the
			// switch back, and a failed save shows what is stored.
			await load();
			if (failed) error = failed;
		});
	}

	function pickRange(key: string) {
		range = key;
		load();
	}

	function pickTrendsRange(key: string) {
		trendsRange = key;
		load();
	}

	function direction(a: AmountT | null | undefined): string {
		if (!a) return '';
		// A sign check on the core's text, not arithmetic.
		if (a.text.startsWith('+')) return 'up';
		if (a.text.startsWith('-')) return 'down';
		return '';
	}

	function scrollCards(sign: number) {
		if (!car) return;
		const card = car.querySelector('.card');
		const step = card ? card.getBoundingClientRect().width + 20 : 300;
		// At either end the row wraps round to the other (a pixel or two of
		// slack, because scroll positions can be fractions when zoomed).
		const end = car.scrollWidth - car.clientWidth;
		if (end > 0 && sign > 0 && car.scrollLeft >= end - 2) {
			car.scrollTo({ left: 0, behavior: 'smooth' });
		} else if (end > 0 && sign < 0 && car.scrollLeft <= 2) {
			car.scrollTo({ left: end, behavior: 'smooth' });
		} else {
			car.scrollBy({ left: sign * step, behavior: 'smooth' });
		}
	}

	function onCarKey(e: KeyboardEvent) {
		if (e.key === 'ArrowRight') {
			e.preventDefault();
			scrollCards(1);
		} else if (e.key === 'ArrowLeft') {
			e.preventDefault();
			scrollCards(-1);
		}
	}

	const composition = $derived(screen?.composition ?? null);
	const chart = $derived(screen?.chart ?? null);
	const notes = $derived((history ?? screen)?.notes ?? []);
	const netWorth = $derived.by(() => {
		const all = history?.chart ?? screen?.chart;
		if (!screen?.chart || !all) return null;
		return panNetWorth(all, screen.chart, `${screen.range} ${screen.display_currency}`);
	});
	const extra = $derived(screen?.extra_charts ?? null);
	/** Every card showing in the carousel, so an empty carousel can say so. */
	const cardCount = $derived(
		(screen?.trends.length ?? 0) +
			(extra ? [extra.yoy, extra.appreciation, extra.allocation_pie, extra.allocation_time].filter(Boolean).length : 0)
	);

	const growthRows = $derived(
		screen?.growth
			? ([
					['Since the snapshot before', screen.growth.since_previous],
					['Over the year before', screen.growth.over_year],
					['Per month, 2 years', screen.growth.per_month_2y],
					['Per month, all time', screen.growth.per_month_all_time]
				] as const)
			: []
	);
</script>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if screen}
	<div class="top">
		<div>
			<h1>{screen.title}</h1>
			<p class="sub">
				As of {screen.today}. {screen.last_snapshot
					? `Last snapshot ${screen.last_snapshot}.`
					: 'No snapshots yet.'}
			</p>
		</div>
	</div>

	{#if notes.length > 0}
		<div class="note" role="status">
			<Details>
				{#snippet summary()}Some figures are left out: no exchange rate.{/snippet}
				{#each notes as note (note)}
					<p>{note}</p>
				{/each}
			</Details>
		</div>
	{/if}

	<PlanDue />

	{#if !screen.has_accounts}
		<div class="card">
			<h2>No accounts yet</h2>
			
			<div class="actions">
				<a class="btn pri" href="/accounts/new">Add account</a>
				<a class="btn" href="/accounts">Accounts</a>
			</div>
		</div>
	{:else}
		<div class="hero">
			<div class="big card">
				<div class="l">Net worth today</div>
				<div class="v">
					{#if screen.net_worth}{screen.net_worth.text} <small>{screen.net_worth.currency}</small
						>{:else}<span class="muted">Unavailable</span>{/if}
				</div>
				<div class="l">Your share, after debts</div>
				{#if screen.since_last_snapshot}
					<p class="since">
						<span class={direction(screen.since_last_snapshot)}
							>{screen.since_last_snapshot.text} {screen.since_last_snapshot.currency}</span
						>
						since the last snapshot ({screen.last_snapshot}).
						{#if screen.last_snapshot !== screen.today}
							<a href="/why?from={screen.last_snapshot}">Why?</a>
						{/if}
					</p>
				{/if}
				{#if screen.growth}
					<h2 class="small">At the last snapshot</h2>
					<div class="mini">
						{#each growthRows as [label, value] (label)}
							<div>
								<span>{label}</span>
								{#if screen.growth.unavailable}
									<b class="muted">Unavailable</b>
								{:else if value}
									<b class={direction(value)}>{value.text} {value.currency}</b>
								{:else}
									<b class="muted">Not enough history</b>
								{/if}
							</div>
						{/each}
					</div>
				{:else}
					<p class="muted">Record a snapshot to track growth.</p>
				{/if}
			</div>

			<div class="card made">
				<h2>What it's made of</h2>
				{#if composition && screen.has_entries}
					<div class="splitin">
						<Chart
							option={(r) => compositionOption(composition, r)}
							label="Assets by type"
							height={190}
							onpick={(i) => openType(composition.rows.filter((r) => r.in_ring)[i])}
						/>
						<table class="types">
							<tbody>
								{#each composition.rows as row (row.type_name)}
									<tr
										class="pick"
										onclick={(e) => {
											// The link navigates by itself.
											if (!(e.target as Element).closest('a')) openType(row);
										}}
									>
										<td
											><i style="background:{typeColor(row.type_name)}"></i><a
												href={rowLink(row)}>{row.type_name}</a
											></td
										>
										<td class="n"
											><Amount value={row.value} />{#if row.less_loans}<div class="muted less">
													{row.less_loans.assets.text} less {row.less_loans.owed.text} owed
												</div>{/if}</td
										>
										<td class="n muted">{row.share ?? ''}</td>
									</tr>
								{/each}
								<tr class="tot">
									<td>Net worth</td>
									<td class="n"><Amount value={composition.net_worth} /></td>
									<td></td>
								</tr>
							</tbody>
						</table>
					</div>
				{:else if !composition}
					<p class="muted">Unavailable</p>
				{/if}
			</div>
		</div>

		{#if screen.untaxed}
			<UntaxedCard untaxed={screen.untaxed} />
		{/if}

		{#if !screen.has_entries}
			<div class="card">
				<p class="muted">
					No history yet. <a href="/accounts">Add balances</a>
				</p>
			</div>
		{:else if chart}
			<NetWorthChart
				chart={netWorth?.chart ?? chart}
				pan={netWorth?.pan}
				table={chart}
				{range}
				onrange={pickRange}
				hoverValues={screen.hover_values}
				onhover={setHoverValues}
				href={chartHref(NET_WORTH, range)}
				{goto}
			/>

			{#if screen.chart_choices.length > 0}
				<div class="top bar">
					<h2>Trends</h2>
					<div class="actions">
						<div class="seg" role="group" aria-label="Trends time range">
							{#each ranges as [key, label] (key)}
								<button
									type="button"
									aria-pressed={trendsRange === key}
									onclick={() => pickTrendsRange(key)}>{label}</button
								>
							{/each}
						</div>
						<ChartChooser choices={screen.chart_choices} onchange={setHidden} />
						{#if cardCount > 0}
							<button
								class="btn"
								type="button"
								aria-label="Previous charts"
								onclick={() => scrollCards(-1)}>‹</button
							>
							<button
								class="btn"
								type="button"
								aria-label="Next charts"
								onclick={() => scrollCards(1)}>›</button
							>
						{/if}
					</div>
				</div>
				{#if cardCount === 0}
					<p class="muted">
						{screen.chart_choices.every((c) => !c.shown)
							? 'No charts chosen.'
							: 'None of the chosen charts has data yet.'}
					</p>
				{:else}
					<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
					<div
						class="car"
						bind:this={car}
						tabindex="0"
						role="group"
						aria-label="Trend charts"
						onkeydown={onCarKey}
					>
						<TrendCards
							trends={screen.trends}
							extra={screen.extra_charts}
							href={(key) => chartHref(key, trendsRange)}
							{goto}
						/>
					</div>
				{/if}
			{/if}
		{/if}
	{/if}
{:else if !error}
	<p class="muted">Loading…</p>
{/if}

<style>
	.less {
		font-size: 12px;
	}
	tr.pick {
		cursor: pointer;
	}
	tr.pick:hover {
		background: color-mix(in srgb, var(--ink) 7%, transparent);
	}
	tr.pick a {
		color: inherit;
		text-decoration: none;
	}
	tr.pick a:focus-visible {
		text-decoration: underline;
	}
	.made :global([role='img'] path) {
		cursor: pointer;
	}
	.hero {
		display: grid;
		grid-template-columns: minmax(0, 1.1fr) minmax(0, 2fr);
		gap: 20px;
		margin: 18px 0 6px;
	}
	.big {
		background: var(--panel);
	}
	.big .v {
		font-size: clamp(32px, 3.4vw, 46px);
		font-weight: 800;
		line-height: 1.05;
		letter-spacing: -0.02em;
	}
	.big .v small {
		font-size: 0.45em;
		font-weight: 600;
	}
	.big .l {
		font-size: 14px;
		color: var(--ink2);
	}
	.since {
		margin: 10px 0 0;
		font-size: 14px;
	}
	h2.small {
		font-size: 14px;
		color: var(--ink2);
		margin: 18px 0 0;
		font-weight: 600;
	}
	.mini {
		display: grid;
		grid-template-columns: repeat(2, minmax(0, 1fr));
		gap: 10px 16px;
		margin-top: 10px;
		font-size: 13px;
	}
	.mini span {
		display: block;
		color: var(--ink2);
	}
	.mini b {
		font-size: 17px;
	}
	.made {
		margin: 0;
	}
	.splitin {
		display: grid;
		grid-template-columns: minmax(120px, 190px) minmax(0, 1fr);
		gap: 20px;
		align-items: center;
	}
	table.types td {
		padding: 7px 6px;
	}
	table.types i {
		display: inline-block;
		width: 12px;
		height: 12px;
		border-radius: 3px;
		margin-right: 8px;
		vertical-align: -1px;
	}
	table.types tr.tot td {
		font-weight: 700;
		border-bottom: 0;
		border-top: 2px solid var(--ink);
	}
	.bar {
		align-items: center;
	}
	.bar h2 {
		margin: 0;
	}
	.car {
		display: flex;
		gap: 20px;
		overflow-x: auto;
		scroll-snap-type: x mandatory;
		padding-bottom: 6px;
	}
	.car > :global(.card) {
		flex: 0 0 calc((100% - 40px) / 3);
		min-width: 260px;
		scroll-snap-align: start;
		margin-bottom: 0;
	}
	/* With the chat pane in a column of its own (spec 039) the screen is too
	   narrow for two cards side by side. */
	@media (min-width: 1280px) and (max-width: 1599px) {
		:global(.app.chatting) .hero {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	@media (max-width: 860px) {
		.hero {
			grid-template-columns: minmax(0, 1fr);
		}
		.splitin {
			grid-template-columns: minmax(0, 1fr);
		}
	}
</style>
