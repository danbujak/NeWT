<script lang="ts">
	import { untrack } from 'svelte';
	import Details from './Details.svelte';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { commands, type WhyScreen } from './bindings.ts';
	import { screenError } from './api.ts';

	// Why it changed (spec 041): the change in net worth between two dates,
	// split by cause. Every number, bar position included, is from the core.

	let { from = null, to = null }: { from?: string | null; to?: string | null } = $props();

	let picked = $state({ from: untrack(() => from), to: untrack(() => to) });
	let screen = $state<WhyScreen | null>(null);
	let loadError = $state<string | null>(null);

	load();

	onDataChanged(load);

	async function load() {
		try {
			screen = await commands.whyScreen(picked.from, picked.to, await commands.dashboardCurrency());
			loadError = null;
		} catch (e) {
			loadError = screenError(e).message;
		}
	}

	function pick(end: 'from' | 'to', date: string) {
		picked[end] = date;
		load();
	}

	const way = (text: string) => (/[1-9]/.test(text) ? (text.startsWith('-') ? 'down' : 'up') : '');
	const label = (date: string) => (screen && date === screen.today ? 'Today' : date);
</script>

<h1>Why it changed</h1>
<Details>
	NeWT stores balances, not each payment. Exchange rate, property and market prices are worked out
	first; money in and out is what is left.
</Details>

{#if loadError}<p class="alert" role="alert">{loadError}</p>{/if}

{#if screen}
	<div class="card">
		<div class="dates">
			{#if screen.from_choices.length > 0}
				<label
					>From
					<select
						value={screen.from ?? ''}
						onchange={(e) => pick('from', e.currentTarget.value)}
					>
						{#each screen.from_choices as date (date)}
							<option value={date}>{date}</option>
						{/each}
					</select>
				</label>
			{/if}
			<label
				>to
				<select value={screen.to} onchange={(e) => pick('to', e.currentTarget.value)}>
					{#each screen.to_choices as date (date)}
						<option value={date}>{label(date)}</option>
					{/each}
				</select>
			</label>
		</div>

		{#if screen.note}<p class="muted">{screen.note}</p>{/if}

		{#if !loadError && screen.start && screen.end && screen.change && screen.from}
			<dl class="ends">
				<div>
					<dt>{label(screen.from)}</dt>
					<dd>{screen.start.text}</dd>
				</div>
				<div>
					<dt>{label(screen.to)}</dt>
					<dd>{screen.end.text}</dd>
				</div>
				<div>
					<dt>Change ({screen.display_currency})</dt>
					<dd class={way(screen.change.text)}>{screen.change.text}</dd>
				</div>
			</dl>

			{#if screen.causes.length === 0}<p class="muted">Nothing changed.</p>{:else}
				{#snippet grid()}
					{#each screen?.ticks ?? [] as tick (tick.at)}
						<i class="grid" style:left="{tick.at}%"></i>
					{/each}
				{/snippet}
				<ul class="causes">
					<li class="row end">
						<span class="name"><b>Net worth, {label(screen.from)}</b></span>
						<span class="n">{screen.start.text}</span>
						<span class="track" aria-hidden="true">
							{@render grid()}
							<i class="mark" style:left="{screen.start_at}%"></i>
							<i class="join after" style:left="{screen.start_at}%"></i>
						</span>
					</li>
					{#each screen.causes as cause (cause.label)}
						<li aria-label={cause.label}>
							<details>
								<summary class="row">
									<span class="name">
										<b>{cause.label}</b>{#if cause.estimated}<span class="tag">estimate</span>{/if}
										<small>{cause.detail}</small>
									</span>
									<span class={['n', way(cause.amount.text)]}>{cause.amount.text}</span>
									<span class="track" aria-hidden="true">
										{@render grid()}
										<i class="join before" style:left="{cause.bar_from}%"></i>
										<em
											class={way(cause.amount.text)}
											style:left="{cause.bar_left}%"
											style:width="{cause.bar_width}%"
										></em>
										<i class="join after" style:left="{cause.bar_to}%"></i>
									</span>
								</summary>
								<ul class="accounts">
									{#each cause.accounts as account (account.id)}
										<li class="row">
											<a href="/accounts/{account.id}">{account.name}</a>
											<span class="n">{account.amount.text}</span>
											<span class="track" aria-hidden="true">
												{@render grid()}
												<i class="join through" style:left="{cause.bar_to}%"></i>
											</span>
										</li>
									{/each}
								</ul>
							</details>
						</li>
					{/each}
					<li class="row end">
						<span class="name"><b>Net worth, {label(screen.to)}</b></span>
						<span class="n">{screen.end.text}</span>
						<span class="track" aria-hidden="true">
							{@render grid()}
							<i class="join before" style:left="{screen.end_at}%"></i>
							<i class="mark" style:left="{screen.end_at}%"></i>
						</span>
					</li>
					<li class="row scale" aria-hidden="true">
						<span></span>
						<span></span>
						<span class="track">
							{#each screen.ticks as tick (tick.at)}
								<span style:left="{tick.at}%">{tick.label}</span>
							{/each}
						</span>
					</li>
				</ul>
			{/if}
		{/if}
	</div>
{/if}

<style>
	.dates {
		display: flex;
		gap: 12px;
		flex-wrap: wrap;
	}
	.ends {
		display: flex;
		gap: 36px;
		flex-wrap: wrap;
		padding-bottom: 14px;
		border-bottom: 1px solid var(--line);
	}
	.ends dt {
		color: var(--ink2);
		font-size: 12px;
	}
	.ends dd {
		margin: 0;
		font-size: 22px;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0;
	}
	/* Name, amount, then the bar, so a figure sits next to its cause. */
	.row {
		display: grid;
		grid-template-columns: minmax(9em, 20em) 8.5em minmax(220px, 1fr);
		column-gap: 16px;
		align-items: center;
	}
	.row > :not(.track) {
		padding: 8px 0;
	}
	summary {
		cursor: pointer;
	}
	/* Room for the first and last scale labels. */
	.causes {
		padding-right: 24px;
	}
	.end {
		border-bottom: 1px solid var(--line);
	}
	/* The grid replaces the built-in marker, so draw one. */
	summary .name b::before {
		content: '▸ ';
	}
	details[open] summary .name b::before {
		content: '▾ ';
	}
	small {
		display: block;
		color: var(--ink2);
	}
	.tag {
		margin-left: 6px;
		color: var(--ink2);
		font-size: 0.85em;
	}
	.track {
		position: relative;
		align-self: stretch;
		min-height: 36px;
	}
	.track i {
		position: absolute;
		top: 0;
		bottom: 0;
	}
	.track i.grid {
		border-left: 1px solid var(--line);
		opacity: 0.6;
	}
	/* The line that carries the running total from one bar to the next. */
	.track i.join {
		border-left: 2px solid var(--ink2);
		margin-left: -1px;
	}
	.track i.before {
		bottom: 50%;
	}
	.track i.after {
		top: 50%;
	}
	.track i.mark {
		top: calc(50% - 9px);
		bottom: calc(50% - 9px);
		border-left: 4px solid var(--ink2);
		margin-left: -2px;
	}
	.track em {
		position: absolute;
		top: calc(50% - 9px);
		height: 18px;
		min-width: 2px;
		border-radius: 3px;
	}
	.track em.up {
		background: var(--up);
	}
	.track em.down {
		background: var(--down);
	}
	.scale .track {
		container-type: inline-size;
		min-height: 22px;
		color: var(--ink2);
		font-size: 12px;
	}
	.scale .track span {
		position: absolute;
		top: 4px;
		transform: translateX(-50%);
		white-space: nowrap;
	}
	.n {
		text-align: right;
		font-variant-numeric: tabular-nums;
		white-space: nowrap;
	}
	.n.up,
	dd.up {
		color: var(--up);
	}
	.n.down,
	dd.down {
		color: var(--down);
	}
	/* Every other label where they would run into each other. */
	@container (max-width: 460px) {
		.scale .track span:nth-child(even) {
			display: none;
		}
	}
	.accounts .row {
		color: var(--ink2);
	}
	.accounts .row > :not(.track) {
		padding: 3px 0;
	}
	.accounts a {
		padding-left: 18px;
	}
	.accounts .track {
		min-height: 0;
	}
	@media (max-width: 700px) {
		.row {
			grid-template-columns: 1fr auto;
		}
		.track {
			display: none;
		}
	}
</style>
