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

			{#if screen.causes.length === 0}<p class="muted">Nothing changed.</p>{/if}
			<ul class="causes">
				{#each screen.causes as cause (cause.label)}
					<li aria-label={cause.label}>
						<details>
							<summary>
								<span class="name">
									<b>{cause.label}</b>{#if cause.estimated}<span class="tag">estimate</span>{/if}
									<small>{cause.detail}</small>
								</span>
								<span class="track" aria-hidden="true">
									<i style:left="{screen.zero}%"></i>
									<em
										class={way(cause.amount.text)}
										style:left="{cause.bar_left}%"
										style:width="{cause.bar_width}%"
									></em>
								</span>
								<span class={['n', way(cause.amount.text)]}>{cause.amount.text}</span>
							</summary>
							<ul class="accounts">
								{#each cause.accounts as account (account.id)}
									<li>
										<a href="/accounts/{account.id}">{account.name}</a>
										<span class="n">{account.amount.text}</span>
									</li>
								{/each}
							</ul>
						</details>
					</li>
				{/each}
			</ul>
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
		color: var(--muted);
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
	summary,
	.accounts li {
		display: grid;
		grid-template-columns: minmax(12em, 22em) 1fr 9em;
		gap: 16px;
		align-items: center;
		padding: 8px 0;
	}
	summary {
		cursor: pointer;
	}
	/* The grid replaces the built-in marker, so draw one. */
	.name b::before {
		content: '▸ ';
	}
	details[open] .name b::before {
		content: '▾ ';
	}
	small {
		display: block;
		color: var(--muted);
	}
	.tag {
		margin-left: 6px;
		color: var(--muted);
		font-size: 0.85em;
	}
	.track {
		position: relative;
		height: 18px;
	}
	.track i {
		position: absolute;
		top: -10px;
		bottom: -10px;
		border-left: 1px dashed var(--line);
	}
	.track em {
		position: absolute;
		top: 0;
		bottom: 0;
		min-width: 2px;
		border-radius: 3px;
	}
	.track em.up {
		background: var(--up);
	}
	.track em.down {
		background: var(--down);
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
	.accounts li {
		grid-template-columns: 1fr 9em;
		padding: 3px 0 3px 18px;
		color: var(--muted);
	}
	@media (max-width: 700px) {
		summary {
			grid-template-columns: 1fr auto;
		}
		.track {
			display: none;
		}
	}
</style>
