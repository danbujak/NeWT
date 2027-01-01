<script lang="ts">
	import type { NetWorthChart } from './bindings.ts';
	import { typeColor } from './api.ts';
	import Chart from './Chart.svelte';
	import { netWorthOption } from './charts.ts';
	import type { Pan } from './pan.ts';

	// Net worth over time, stacked by type (spec 011). The dashboard and the
	// Charts screen both show it.

	let {
		chart,
		range,
		onrange,
		hoverValues,
		onhover,
		href,
		goto,
		pan,
		table = chart,
		titled = true
	}: {
		chart: NetWorthChart;
		range: string;
		onrange: (range: string) => void;
		hoverValues: boolean;
		onhover: (on: boolean) => void;
		/** Where the title and a click on the plot lead (the dashboard). */
		href?: string;
		goto?: (path: string) => void;
		pan?: Pan;
		/** What the table lists, when it isn't everything the chart can show. */
		table?: NetWorthChart;
		/** `false` where a heading above already names the chart. */
		titled?: boolean;
	} = $props();

	/** Where the pointer went down, to tell a drag from a click. */
	let downAt: { x: number; y: number } | null = null;

	function openFull(e: MouseEvent) {
		if (!href) return;
		// A drag moves the chart, and the bar under it is not a way in.
		if (downAt && Math.hypot(e.clientX - downAt.x, e.clientY - downAt.y) > 4) return;
		const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
		if (pan && e.clientY > box.bottom - 24) return;
		goto?.(href);
	}

	const ranges = [
		['1y', '1Y'],
		['3y', '3Y'],
		['5y', '5Y'],
		['all', 'All']
	] as const;
</script>

<div class="card" data-chart="net-worth">
	<div class="top">
		{#if titled}
			<h2>{#if href}<a {href} title="Show full size">Net worth over time</a>{:else}Net worth over time{/if}</h2>
		{:else}
			<span></span>
		{/if}
		<label class="switch">
			<input
				type="checkbox"
				role="switch"
				checked={hoverValues}
				onchange={(e) => onhover(e.currentTarget.checked)}
			/>
			Hover values
		</label>
		<div class="seg" role="group" aria-label="Time range">
			{#each ranges as [key, label] (key)}
				<button type="button" aria-pressed={range === key} onclick={() => onrange(key)}
					>{label}</button
				>
			{/each}
		</div>
	</div>
	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div
		class={{ clickable: href }}
		onpointerdowncapture={(e) => (downAt = { x: e.clientX, y: e.clientY })}
		onclick={openFull}
	>
		<Chart
			option={(r) => netWorthOption(chart, r, hoverValues)}
			label="Net worth over time, stacked by type"
			height={400}
			{pan}
		/>
	</div>
	<div class="legend">
		<span><i style="background:var(--ink)"></i>Net worth</span>
		{#each chart.types as t (t.name)}
			<span><i style="background:{typeColor(t.name)}"></i>{t.name}</span>
		{/each}
	</div>
	<details>
		<summary>Show as a table</summary>
		<div class="scroll">
			<table>
				<thead>
					<tr>
						<th>Date</th>
						<th class="n">Net worth</th>
						{#each table.types as t (t.name)}<th class="n">{t.name}</th>{/each}
					</tr>
				</thead>
				<tbody>
					{#each [...table.points].reverse() as p (p.date)}
						<tr>
							<td>{p.date}</td>
							<td class="n">{p.net_worth.text}</td>
							{#each p.by_type as a, i (i)}<td class="n">{a.text}</td>{/each}
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	</details>
</div>

<style>
	.switch {
		align-self: center;
		display: flex;
		align-items: center;
		gap: 8px;
		margin-left: auto;
		margin-right: 16px;
		font-size: 13px;
		cursor: pointer;
	}
	.switch input {
		appearance: none;
		position: relative;
		width: 32px;
		height: 18px;
		margin: 0;
		border-radius: 9px;
		background: light-dark(#7d8782, #64766d);
		cursor: inherit;
	}
	.switch input::after {
		content: '';
		position: absolute;
		top: 2px;
		left: 2px;
		width: 14px;
		height: 14px;
		border-radius: 50%;
		background: #fff;
		box-shadow: 0 1px 2px rgb(0 0 0 / 0.3);
		transition: left 0.15s;
	}
	.switch input:checked {
		background: var(--accent);
	}
	.switch input:checked::after {
		left: 16px;
	}
	/* High contrast drops backgrounds, so fall back to a plain checkbox. */
	@media (forced-colors: active) {
		.switch input {
			appearance: auto;
			width: auto;
			height: auto;
		}
		.switch input::after {
			display: none;
		}
	}
	h2 a {
		color: inherit;
		text-decoration: none;
	}
	h2 a:hover,
	h2 a:focus-visible {
		text-decoration: underline;
	}
	.clickable {
		cursor: pointer;
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 14px;
		font-size: 13px;
		color: var(--ink2);
		margin: 6px 0 10px;
	}
	.legend i {
		display: inline-block;
		width: 12px;
		height: 12px;
		border-radius: 3px;
		margin-right: 8px;
		vertical-align: -1px;
	}
</style>
