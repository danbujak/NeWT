<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type ProjectionInput, type ProjectionScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import Chart from './Chart.svelte';
	import { ends, type Pan } from './pan.ts';
	import Details from './Details.svelte';
	import { projectionLines, projectionOption } from './charts.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';

	// The projection chart and its fields (spec 030). The core works out every
	// figure; this sends the typed fields to it and shows what comes back. The
	// series and milestones it draws are entered on Targets.

	let {
		addSeries,
		onready,
		titled = true
	}: {
		addSeries: () => void;
		/** Called once the first answer is on screen, so its height is known. */
		onready?: () => void;
		/** `false` where a heading above already names the chart. */
		titled?: boolean;
	} = $props();

	const ranges = [
		['1', '1Y'],
		['3', '3Y'],
		['5', '5Y'],
		['10', '10Y'],
		['20', '20Y']
	] as const;

	let range = $state('5');
	let screen = $state<ProjectionScreen | null>(null);
	/** The answer for the most years: what the chart pans through. */
	let widest = $state<ProjectionScreen | null>(null);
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

	onMount(async () => {
		await load(null);
		onready?.();
	});
	onDataChanged(() => load(null));

	const MOST = '20';

	/** The answer to pan through, and the one for the picked years. */
	async function ask(typed: ProjectionInput | null) {
		const wide = range === MOST ? null : commands.projectionScreen(MOST, typed);
		const picked = commands.projectionScreen(range, typed);
		const [all, next] = await Promise.all([wide, picked]);
		return [all ?? next, next] as const;
	}

	/** `typed` previews the fields; `null` reads the saved ones. */
	async function load(typed: ProjectionInput | null) {
		const mine = ++sent;
		try {
			const [all, next] = await ask(typed);
			if (mine !== sent) return;
			// The currency was switched under these fields: take the stored ones.
			if (typed && next.display_currency !== shownIn) return load(null);
			screen = next;
			widest = all;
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
			if (field === 'birth_year') details = true;
		} else error = message;
	}

	/** The fields to draw: an empty one keeps its saved figure until a new one
	 * is typed. */
	function drawn(): ProjectionInput {
		const next = { ...input! };
		for (const key of Object.keys(next) as (keyof ProjectionInput)[]) {
			if (!next[key].trim()) next[key] = shown?.[key] ?? '';
		}
		return next;
	}

	function preview() {
		if (input) load(drawn());
	}

	/** On leaving a field. An emptied Growth or Saving gets its figure back;
	 * an emptied Target or Birth year is removed. */
	function save(key: keyof ProjectionInput) {
		if (!input) return;
		if (!input[key].trim()) {
			if (key === 'growth' || key === 'saving') {
				input[key] = shown?.[key] ?? '';
				preview();
				return;
			}
			load({ ...drawn(), [key]: '' });
		}
		const typed = drawn();
		typed[key] = input[key];
		const currency = shownIn;
		saving = saving.then(async () => {
			try {
				await commands.saveProjection(typed, shown ?? typed, currency);
				shown = typed;
			} catch (e) {
				fail(e);
				// The fields that were accepted are stored all the same.
				const stored = await commands.projectionScreen(range, null).catch(() => null);
				if (stored && stored.display_currency === currency) shown = stored.input;
			}
		});
	}

	/** Switches a line on or off, then reads the chart again. */
	function toggle(key: string, shown: boolean) {
		saving = saving.then(async () => {
			try {
				await commands.showLine(key, shown);
				// A refused field and its message stay; only the rest is read again.
				if (!fieldError) await load(null);
				else [widest, screen] = await ask(accepted);
			} catch (e) {
				error = screenError(e).message;
			}
		});
	}

	function pickRange(key: string) {
		range = key;
		if (accepted) load({ ...accepted });
	}

	const chart = $derived(screen?.chart ?? null);
	const panned = $derived(widest?.chart ?? chart);
	/** What is left out of the drawn chart, or why there is none. */
	const note = $derived((chart && widest?.note) || screen?.note);

	/** The top of the amount axis where the chart was last drawn or moved to. */
	let shownTop = $state<number>();
	/** Opens on the picked years; dragging goes further back and ahead. */
	const pan = $derived.by((): Pan | undefined => {
		const all = panned;
		if (!chart || !all || (chart.from === all.from && chart.to === all.to)) return undefined;
		const lines = [
			...[all.actual, all.trend, all.saving, all.coast].map((points) => ({ joined: true, points })),
			{ joined: false, points: all.goals },
			...all.series.map((s) => ({ joined: true, points: s.points }))
		];
		return {
			key: `${chart.from} ${chart.to} ${screen?.display_currency}`,
			from: chart.from,
			to: chart.to,
			follows: false,
			fit: (from, to) => {
				const fitted = ends(lines, from, to);
				// With nothing above zero to scale by, the target does.
				fitted.max ??= all.target ? Number(all.target.amount) * 1.05 : undefined;
				shownTop = fitted.max;
				return fitted;
			}
		};
	});
	const targetAbove = $derived(
		pan ? Number(chart?.target?.amount ?? 0) > (shownTop ?? Infinity) : !!chart?.target_above
	);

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
					onchange={() => save(key)}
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

{#snippet swatch(key: string, color: number | null | undefined)}
	{const built = $derived(projectionLines.find((l) => l.key === key))}
	<i
		class={{ diamond: key === 'goals', dashes: key === 'trend' }}
		style="--mark:var({color ? `--s-type-${color}` : (built?.color ?? '--ink')})"
	></i>
{/snippet}

{#if screen && input}
	{#if titled}<h2>Projection</h2>{/if}
	<p class="sub">Your milestones and series from Targets, beside your net worth.</p>

	{#if note}<p class="note" role="status">{note}</p>{/if}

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
		<div>
			<dt>Reach target, trendline</dt>
			<dd>{reach(screen.reach_trend)}</dd>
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
				{@render field('birth_year', 'Birth year', '')}
			</div>
			<p class="muted">Trend = a curve fitted to your whole history. It ignores the fields above.</p>
			<p class="muted">Inflation is not included.</p>
		</Details>
	</div>

	{#if chart}
		<div class="card">
			<div class="head">
				<div class="legend" role="group" aria-label="Lines shown">
					{#each chart.legend as line (line.key)}
						<button
							type="button"
							class={{ off: !line.shown }}
							aria-pressed={line.shown}
							onclick={() => toggle(line.key, !line.shown)}
							>{@render swatch(line.key, line.color)}{line.name}</button
						>
					{/each}
				</div>
				<div class="seg" role="group" aria-label="Years ahead">
					{#each ranges as [key, label] (key)}
						<button type="button" aria-pressed={range === key} onclick={() => pickRange(key)}
							>{label}</button
						>
					{/each}
				</div>
			</div>
			<Chart
				option={(r) => projectionOption(panned ?? chart, r)}
				label="Net worth by year, actual and projected"
				height={420}
				{pan}
			/>
			{#if targetAbove}<p class="muted">The target is above the chart.</p>{/if}
			<button class="btn" type="button" onclick={addSeries}>+ Add series</button>
		</div>
	{/if}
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
	.head {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
		gap: 16px;
		margin-bottom: 8px;
	}
	.head .seg {
		flex-shrink: 0;
	}
	.about {
		margin: 10px 0 16px;
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.legend button {
		border: 1px solid var(--line);
		border-radius: 16px;
		background: var(--bg);
		padding: 4px 12px;
		font-size: 13px;
		cursor: pointer;
	}
	.legend i.diamond {
		width: 8px;
		height: 8px;
		margin: 0 9px 0 3px;
		transform: rotate(45deg);
	}
	.legend button.off {
		color: var(--ink2);
		text-decoration: line-through;
	}
	.legend button.off i {
		opacity: 0.35;
	}
	.legend i {
		display: inline-block;
		width: 14px;
		height: 4px;
		margin-right: 6px;
		vertical-align: middle;
		background: var(--mark);
	}
	.legend i.dashes {
		background: linear-gradient(90deg, var(--mark) 60%, transparent 0) 0 0 / 7px;
	}
</style>
