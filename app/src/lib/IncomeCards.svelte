<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { IncomeChartYear } from './bindings.ts';
	import { growthBars, growthSourceOption, incomeByYearOption, incomeLines } from './charts.ts';
	import Chart from './Chart.svelte';
	import { followClick } from './chartLinks.ts';
	import { panColumns, type Pan } from './pan.ts';

	// The two income charts (spec 036): small on the Income screen, where each
	// leads to itself at full size on the Charts screen (spec 030).

	type Props = {
		/** Oldest first. */
		years: IncomeChartYear[];
		/** Full size: tall charts with a table. */
		full?: boolean;
		/** Where a card's title leads; a click on the card goes there too. */
		href?: (key: string) => string;
		goto?: (path: string) => void;
		/** Controls beside a card's title. */
		tools?: Snippet<[key: string, title: string]>;
		/** Each card's range ('1y', '3y', '5y'); one not listed shows every year. */
		ranges?: Record<string, string>;
		/** A chart goes back to the latest years when this changes. */
		currency?: string;
	};
	let { years, full = false, href, goto, tools, ranges = {}, currency = '' }: Props = $props();

	const cards = $derived(
		[
			{ key: 'income-by-year', title: 'Income by year', lines: incomeLines, option: incomeByYearOption },
			{
				key: 'income-growth',
				title: 'Where net worth growth came from',
				lines: growthBars,
				option: growthSourceOption
			}
		].filter((card) => years.some((y) => card.lines.some((line) => y[line.key])))
	);

	const shownYears: Record<string, number> = { '1y': 1, '3y': 3, '5y': 5 };

	function pan(key: string): Pan | undefined {
		const range = ranges[key];
		return range && shownYears[range]
			? panColumns(years.length, shownYears[range], `${range} ${currency}`)
			: undefined;
	}
</script>

{#if cards.length > 0}
	<div class={['charts', { full }]}>
		{#each cards as card (card.key)}
			<!-- The title's link is the keyboard's way in. -->
			<!-- svelte-ignore a11y_click_events_have_key_events -->
			<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
			<section
				class={['card', { clickable: href }]}
				aria-label={card.title}
				data-chart={card.key}
				onclick={href && goto
					? (e: MouseEvent) => followClick(e, () => goto(href(card.key)))
					: undefined}
			>
				<div class="head">
					<h3>
						{#if href}<a href={href(card.key)} title="Show full size">{card.title}</a
							>{:else}{card.title}{/if}
					</h3>
					{@render tools?.(card.key, card.title)}
				</div>
				<ul class="key">
					{#each card.lines as line (line.key)}
						<li><i style="background:var({line.color})"></i>{line.name}</li>
					{/each}
				</ul>
				<Chart
					label={card.title}
					option={(resolve) => card.option(years, resolve, full)}
					height={full ? 420 : 220}
					pan={pan(card.key)}
				/>
				{#if full}
					<details>
						<summary>Show as a table</summary>
						<div class="scroll">
							<table>
								<thead>
									<tr>
										<th>Year</th>
										{#each card.lines as line (line.key)}<th class="n">{line.name}</th>{/each}
									</tr>
								</thead>
								<tbody>
									{#each [...years].reverse() as y (y.year)}
										<tr>
											<td>{y.year}{y.so_far ? ' so far' : ''}</td>
											{#each card.lines as line (line.key)}<td class="n"
													>{y[line.key]?.text.replace(/^(-?)/, '$1$') ?? '—'}
													{#if line.share && y[line.share]}<span class="muted">{y[line.share]}</span
														>{/if}</td
												>{/each}
										</tr>
									{/each}
								</tbody>
							</table>
						</div>
					</details>
				{/if}
			</section>
		{/each}
	</div>
{/if}

<style>
	.charts {
		display: grid;
		gap: 16px;
		margin-bottom: 16px;
		grid-template-columns: repeat(auto-fit, minmax(360px, 1fr));
	}
	.charts.full {
		grid-template-columns: minmax(0, 1fr);
	}
	.card {
		margin: 0;
		min-width: 0;
	}
	.clickable {
		cursor: pointer;
	}
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
		margin-bottom: 8px;
	}
	h3 {
		margin: 0;
		font-size: 17px;
	}
	h3 a {
		color: inherit;
		text-decoration: none;
	}
	h3 a:hover,
	h3 a:focus-visible {
		text-decoration: underline;
	}
	.key {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		margin: 0;
		padding: 0;
		list-style: none;
		color: var(--ink2);
		font-size: 14px;
	}
	.key i {
		display: inline-block;
		width: 10px;
		height: 10px;
		border-radius: 3px;
		margin-right: 5px;
	}
</style>
