<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { DashboardScreen } from './bindings.ts';
	import Chart from './Chart.svelte';
	import { followClick } from './chartLinks.ts';
	import {
		appreciationOption,
		classColor,
		classHistoryOption,
		classPieOption,
		trendOption,
		yoyOption
	} from './charts.ts';
	import type { Pan } from './pan.ts';

	// The Trends cards (specs 011 and 024): small in the dashboard's carousel,
	// full size on the Charts screen (spec 030). Each card carries its key in
	// `data-chart`, so one screen can lead to the same card on the other.

	type Props = {
		/** Controls beside a card's title (its time range on the Charts screen). */
		tools?: Snippet<[key: string, title: string]>;
		trends: DashboardScreen['trends'];
		extra: DashboardScreen['extra_charts'];
		/** Full size: tall charts with legends. */
		full?: boolean;
		/** Where a card's title leads; a click on the card goes there too. */
		href?: (key: string) => string;
		goto?: (path: string) => void;
		/** Which cards can be moved left and right, by card key. */
		pans?: Record<string, Pan | undefined>;
	};
	let { tools, trends, extra, full = false, href, goto, pans = {} }: Props = $props();

	const height = $derived(full ? 420 : 220);
	const yoy = $derived(extra.yoy);
	const app = $derived(extra.appreciation);
	const pie = $derived(extra.allocation_pie);
	const hist = $derived(extra.allocation_time);

	function card(key: string) {
		return {
			class: ['card', { clickable: href }],
			'data-chart': key,
			onclick: href && goto ? (e: MouseEvent) => followClick(e, () => goto(href(key))) : undefined
		};
	}
</script>

{#snippet title(key: string, text: string)}
	<div class="head">
		<h3>{#if href}<a href={href(key)} title="Show full size">{text}</a>{:else}{text}{/if}</h3>
		{@render tools?.(key, text)}
	</div>
{/snippet}

{#each trends as t (t.key)}
	<div {...card(t.key)}>
		{@render title(t.key, t.title)}
		<div class="muted">
			{#if t.latest}
				{t.latest.text} {t.latest.currency} now
			{:else}
				Net worth change since the snapshot before
			{/if}
		</div>
		<Chart option={(r) => trendOption(t, r)} label="{t.title} over time" {height} pan={pans[t.key]} />
	</div>
{/each}
{#if yoy}
	<div {...card('yoy')}>
		{@render title('yoy', 'Year-over-year growth')}
		<div class="muted">{yoy.summary}</div>
		<Chart
			option={(r) => yoyOption(yoy, r)}
			label="Year-over-year growth at each snapshot"
			{height}
			pan={pans.yoy}
		/>
		<details>
			<summary>Show as a table</summary>
			<table>
				<tbody>
					{#each [...yoy.bars].reverse() as b (b.date)}
						<tr>
							<td>{b.date}</td>
							<td class="n">{b.text}</td>
							<td class="n muted">{b.change.text} {b.change.currency}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</details>
	</div>
{/if}
{#if app}
	<div {...card('appreciation')}>
		{@render title('appreciation', 'Assets and appreciation')}
		<div class="muted">{app.summary}</div>
		<Chart
			option={(r) => appreciationOption(app, r)}
			label="Cost basis and appreciation over time"
			{height}
			pan={pans.appreciation}
		/>
		{#if full}
			<div class="legend">
				<span><i class="dot" style="background:var(--s-oth)"></i>Cost basis</span>
				<span><i class="dot" style="background:var(--s-veh)"></i>Appreciation</span>
			</div>
		{/if}
		<details>
			<summary>Show as a table</summary>
			<div class="scroll">
				<table>
					<thead>
						<tr>
							<th>Date</th>
							<th class="n">Cost basis</th>
							<th class="n">Appreciation</th>
							<th class="n">Together</th>
						</tr>
					</thead>
					<tbody>
						{#each [...app.points].reverse() as p (p.date)}
							<tr>
								<td>{p.date}</td>
								<td class="n">{p.book_value.text}</td>
								<td class="n">{p.appreciation.text}</td>
								<td class="n">{p.total.text}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</details>
	</div>
{/if}
{#if pie}
	<div {...card('allocation-pie')}>
		<h3>
			{#if href}<a href={href('allocation-pie')} title="Show full size">Allocation by class</a>{:else}Allocation by class{/if}
		</h3>
		{#if pie.missing_rate}
			<p class="muted">{pie.missing_rate}</p>
		{:else}
			<div class="muted">{pie.excluded ?? 'Today, by top-level asset class'}</div>
			<Chart
				option={(r) => classPieOption(pie, r)}
				label="Allocation by asset class today"
				{height}
			/>
			{#if full}
				<div class="legend">
					{#each pie.slices as s, i (i)}
						<span><i class="dot" style="background:{classColor(s.color_index)}"></i>{s.label}</span>
					{/each}
				</div>
			{/if}
			<details>
				<summary>Show as a table</summary>
				<table>
					<tbody>
						{#each pie.slices as s, i (i)}
							<tr>
								<td><i class="dot" style="background:{classColor(s.color_index)}"></i>{s.label}</td>
								<td class="n">{s.amount.text} {s.amount.currency}</td>
								<td class="n">{s.share_text}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</details>
		{/if}
	</div>
{/if}
{#if hist}
	<div {...card('allocation-time')}>
		{@render title('allocation-time', 'Allocation over time')}
		<div class="muted">{hist.summary}</div>
		<Chart
			option={(r) => classHistoryOption(hist, r)}
			label="Allocation by asset class at each snapshot"
			{height}
			pan={pans['allocation-time']}
		/>
		{#if full}
			<div class="legend">
				{#each hist.classes as c, i (i)}
					<span><i class="dot" style="background:{classColor(c.color_index)}"></i>{c.label}</span>
				{/each}
			</div>
		{/if}
		{#if hist.columns.some((c) => c.estimated)}
			<div class="muted">≈ Estimate</div>
		{/if}
		<details>
			<summary>Show as a table</summary>
			<div class="scroll">
				<table>
					<thead>
						<tr>
							<th>Date</th>
							{#each hist.classes as c, i (i)}<th class="n"
								><i class="dot" style="background:{classColor(c.color_index)}"></i>{c.label}</th
							>{/each}
						</tr>
					</thead>
					<tbody>
						{#each [...hist.columns].reverse() as col (col.date)}
							<tr>
								<td>{col.estimated ? '≈ ' : ''}{col.date}</td>
								{#each col.share_texts as t, i (i)}<td class="n"
								>{t} <span class="muted">{col.amounts[i].text} {col.amounts[i].currency}</span></td
							>{/each}
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</details>
	</div>
{/if}

<style>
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
	h3 :global(a) {
		color: inherit;
		text-decoration: none;
	}
	h3 :global(a:hover),
	h3 :global(a:focus-visible) {
		text-decoration: underline;
	}
	.clickable {
		cursor: pointer;
	}
	.dot {
		display: inline-block;
		width: 10px;
		height: 10px;
		border-radius: 3px;
		margin-right: 8px;
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 14px;
		font-size: 13px;
		color: var(--ink2);
		margin: 6px 0 10px;
	}
</style>
