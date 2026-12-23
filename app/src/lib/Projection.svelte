<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type ProjectionInput, type ProjectionScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import Chart from './Chart.svelte';
	import Details from './Details.svelte';
	import SeriesPanel from './SeriesPanel.svelte';
	import { projectionLines, projectionOption } from './charts.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';

	// The Projection screen (spec 030). The core works out every figure; this
	// screen sends the typed fields to it and shows what comes back.

	const ranges = [
		['1', '1Y'],
		['3', '3Y'],
		['5', '5Y'],
		['10', '10Y'],
		['20', '20Y']
	] as const;

	let range = $state('5');
	let screen = $state<ProjectionScreen | null>(null);
	let input = $state<ProjectionInput | null>(null);
	let fieldError = $state<{ field: string; message: string } | null>(null);
	let error = $state<string | null>(null);
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;
	/** The last typed fields the core accepted, for the range switch. */
	let accepted: ProjectionInput | null = null;
	let details = $state(false);
	/** The fields as loaded or last saved: what is left unchanged stays as stored. */
	let shown: ProjectionInput | null = null;
	/** The currency the fields were loaded in. */
	let shownIn = '';

	// A refused field keeps the switch still, so its text and reason stay.
	holdCurrency(() => fieldError !== null);
	/** Writes run one after another, so they can't land out of order. */
	let saving: Promise<unknown> = Promise.resolve();

	onMount(() => load(null));
	onDataChanged(() => load(null));

	/** `typed` previews the fields; `null` reads the saved ones. */
	async function load(typed: ProjectionInput | null) {
		const mine = ++sent;
		try {
			const next = await commands.projectionScreen(range, typed);
			if (mine !== sent) return;
			// The currency was switched under these fields: take the stored ones.
			if (typed && next.display_currency !== shownIn) return load(null);
			screen = next;
			accepted = next.input;
			if (!typed) {
				input = { ...next.input };
				shown = { ...next.input };
				shownIn = next.display_currency;
			}
			fieldError = null;
			error = null;
		} catch (e) {
			if (mine !== sent) return;
			fail(e);
		}
	}

	function fail(e: unknown) {
		const { field, message } = screenError(e);
		if (field && input && field in input) {
			fieldError = { field, message };
			// The message sits beside its field, so that has to be showing.
			if (field.startsWith('plan_') || field === 'birth_year') details = true;
		} else error = message;
	}

	function preview() {
		if (input) load({ ...input });
	}

	function save() {
		if (!input) return;
		const typed = { ...input };
		const currency = shownIn;
		saving = saving.then(async () => {
			try {
				await commands.saveProjection(typed, shown ?? typed, currency);
				shown = typed;
			} catch (e) {
				fail(e);
			}
		});
	}

	/** After a series is written; the typed fields are saved first. */
	async function reload() {
		await saving;
		// A refused field and its message stay; only the rest is read again.
		if (!fieldError) return load(null);
		const next = await commands.projectionScreen(range, accepted);
		screen = next;
	}

	function pickRange(key: string) {
		range = key;
		if (accepted) load({ ...accepted });
	}

	const chart = $derived(screen?.chart ?? null);
	const reach = (text: string | null | undefined) =>
		text ?? (screen?.today_value && !input?.target.trim() ? 'Type a target' : '—');
</script>

{#snippet field(key: keyof ProjectionInput, label: string, unit: '$' | '%' | '')}
	{#if input}
		<div class="field">
			<label for={`projection-${key}`}>{label}</label>
			<span class={["box", { money: unit === '$' }]}>
				<input
					id={`projection-${key}`}
					type="text"
					inputmode="decimal"
					bind:value={input[key]}
					aria-invalid={fieldError?.field === key ? 'true' : undefined}
					oninput={preview}
					onchange={save}
				/>
				{#if unit === '%'}<span aria-hidden="true">%</span>{/if}
			</span>
			{#if fieldError?.field === key}<span class="err" role="alert">{fieldError.message}</span>{/if}
		</div>
	{/if}
{/snippet}

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if screen && input}
	<div class="top">
		<h1>Projection</h1>
		<div class="seg" role="group" aria-label="Years ahead">
			{#each ranges as [key, label] (key)}
				<button type="button" aria-pressed={range === key} onclick={() => pickRange(key)}
					>{label}</button
				>
			{/each}
		</div>
	</div>

	{#if screen.note}<p class="note" role="status">{screen.note}</p>{/if}

	<dl class="stats">
		<div>
			<dt>Today</dt>
			<dd>
				{screen.today_value
					? `${screen.today_value.text} ${screen.today_value.currency}`
					: 'Unavailable'}
			</dd>
		</div>
		<div>
			<dt>Reach target, still saving</dt>
			<dd>{reach(screen.reach_saving)}</dd>
		</div>
		<div>
			<dt>Reach target, coasting</dt>
			<dd>{reach(screen.reach_coast)}</dd>
		</div>
	</dl>

	<div class="fields">
		{@render field('target', 'Target', '$')}
		{@render field('saving', 'Saving per year', '$')}
		{@render field('growth', 'Growth per year', '%')}
	</div>

	<div class="about">
		<Details bind:open={details}>
			{#snippet summary()}
				<span class="muted">Coast = you stop saving today and your money just grows.</span>
			{/snippet}
			<div class="fields">
				{@render field('plan_year', 'Original plan from', '')}
				{@render field('plan_amount', 'Starting with', '$')}
				{@render field('plan_saving', 'Plan saving per year', '$')}
				{@render field('plan_growth', 'Plan growth per year', '%')}
				{@render field('birth_year', 'Birth year', '')}
			</div>
			<p class="muted">Inflation is not included.</p>
		</Details>
	</div>

	<SeriesPanel series={screen.series} currency={screen.display_currency} changed={reload}>
		{#if chart}
			<div class="card">
				<div class="legend">
					{#each projectionLines as line (line.key)}
						{#if chart[line.key].length > 0}
							<span><i style="background:var({line.color})"></i>{line.name}</span>
						{/if}
					{/each}
					{#if chart.target}
						<span><i style="background:var(--ink)"></i>Target {chart.target.text}</span>
					{/if}
					{#each chart.series as line, n (n)}
						<span><i style="background:var(--s-type-{line.color})"></i>{line.name}</span>
					{/each}
				</div>
				<Chart
					option={(r) => projectionOption(chart, r)}
					label="Net worth by year, actual and projected"
					height={420}
				/>
				{#if chart.target_above}<p class="muted">The target is above the chart.</p>{/if}
			</div>
		{/if}
	</SeriesPanel>
{/if}

<style>
	.stats {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		margin: 0 0 18px;
	}
	.stats div {
		background: var(--panel);
		border-radius: 12px;
		padding: 12px 18px;
		min-width: 220px;
	}
	.stats dt {
		color: var(--ink2);
		font-size: 14px;
	}
	.stats dd {
		margin: 0;
		font-size: 26px;
		font-weight: 800;
	}
	.fields {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-start;
	}
	.field label {
		font-size: 13px;
		color: var(--ink2);
	}
	.box {
		display: flex;
		align-items: center;
		gap: 4px;
		position: relative;
	}
	.box input {
		width: 160px;
	}
	/* The empty alternative keeps the sign out of the field's name. */
	.money::before {
		content: '$';
		content: '$' / '';
		position: absolute;
		left: 10px;
		pointer-events: none;
	}
	.money input {
		padding-left: 24px;
	}
	.about {
		margin: 10px 0 16px;
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 14px;
		font-size: 13px;
		color: var(--ink2);
		margin-bottom: 6px;
	}
	.legend i {
		display: inline-block;
		width: 14px;
		height: 4px;
		margin-right: 6px;
		vertical-align: middle;
	}
</style>
