<script lang="ts">
	import {
		commands,
		type BehavingClass,
		type PlanForm,
		type SimulationScreen
	} from './bindings.ts';
	import { screenError } from './api.ts';
	import Chart from './Chart.svelte';
	import {
		simulationData,
		simulationLines,
		simulationOption,
		simulationTop,
		type Markets
	} from './charts.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';
	import Details from './Details.svelte';
	import type { Pan } from './pan.ts';
	import { runs } from './simulation.svelte.ts';

	// "Your plan" and "Simulation" on the Retirement screen (spec 048). The core
	// works out every figure; this sends what is typed and shows what comes back.

	let {
		version
	}: {
		/** Changes when the screen's other figures were read again. */
		version: unknown;
	} = $props();

	const CHOSEN = 'retirement.plan';
	const ranges = [
		[10, '10Y'],
		[20, '20Y'],
		[30, '30Y'],
		[0, 'All']
	] as const;

	let data = $state<SimulationScreen | null>(null);
	let form = $state<PlanForm | null>(null);
	/** The fields as loaded: what is left unchanged stays as stored. */
	let shown: PlanForm | null = null;
	let chosen = localStorage.getItem(CHOSEN) ?? '';
	let error = $state<string | null>(null);
	let fieldError = $state<{ field: string; message: string } | null>(null);
	let renaming = $state<string | null>(null);
	let deleting = $state(false);
	let deletingResult = $state<string | null>(null);
	let running = $state(false);
	let markets = $state<Markets>('random');
	let years = $state(0);
	let pick = $state<number | null>(null);
	let sent = 0;
	/** Writes run one after another, so they can't land out of order. */
	let saving: Promise<unknown> = Promise.resolve();

	holdCurrency(() => fieldError !== null || renaming !== null);

	$effect(() => {
		version;
		load();
	});

	async function load() {
		const mine = ++sent;
		try {
			const next = await commands.simulationScreen(chosen);
			if (mine !== sent) return;
			const same = form && shown && form.id === next.plan.id && data?.currency === next.currency;
			if (same) {
				// A field being typed in, or refused, keeps its text.
				const held = form as unknown as Record<string, unknown>;
				const before = shown as unknown as Record<string, unknown>;
				for (const [key, value] of Object.entries(next.plan)) {
					if (held[key] === before[key]) held[key] = value;
				}
			} else {
				form = { ...next.plan };
				fieldError = null;
			}
			shown = { ...next.plan };
			data = next;
			error = null;
		} catch (e) {
			if (mine === sent) error = screenError(e).message;
		}
	}

	/** Runs `write` after the ones before it, then reads the screen again. */
	function then(write: () => Promise<unknown>) {
		saving = saving.then(async () => {
			try {
				await write();
				await load();
			} catch (e) {
				const { field, message } = screenError(e);
				if (field && form && field in form) fieldError = { field, message };
				else error = message;
			}
		});
		return saving;
	}

	/**
	 * On leaving a field. Only that field is sent, so one that was refused
	 * doesn't hold back the others. What was typed and the currency it was
	 * typed in are taken now, before the writes ahead of this one are done.
	 */
	function save<K extends keyof PlanForm>(key: K, value: PlanForm[K] = form![key]) {
		const currency = data!.currency;
		return then(async () => {
			const before = { ...shown! };
			const typed = { ...before, [key]: value };
			const id = await commands.saveRetirementPlan(typed, before, currency);
			chosen = id;
			localStorage.setItem(CHOSEN, id);
			form!.id = id;
			shown = { ...typed, id };
			if (key === 'name') {
				form!.name = typed.name;
				renaming = null;
			}
			if (fieldError?.field === key) fieldError = null;
		});
	}

	function closeRename() {
		renaming = null;
		if (fieldError?.field === 'name') fieldError = null;
	}

	function choose(id: string) {
		saving = saving.then(async () => {
			chosen = id;
			localStorage.setItem(CHOSEN, id);
			closeRename();
			deleting = false;
			await load();
		});
	}

	function add() {
		closeRename();
		deleting = false;
		then(async () => {
			chosen = await commands.addRetirementPlan(form!.id);
			localStorage.setItem(CHOSEN, chosen);
		});
	}

	function rename(event: Event) {
		event.preventDefault();
		// The box stays open until the name is accepted.
		save('name', renaming!);
	}

	function remove() {
		deleting = false;
		then(async () => {
			await commands.deleteRetirementPlan(form!.id);
			delete runs[form!.id];
			chosen = '';
			localStorage.removeItem(CHOSEN);
		});
	}

	function behaves(row: BehavingClass, value: string) {
		then(() => commands.setClassBehaviour(row.id, value));
	}

	async function run() {
		await saving;
		// A refused field means the screen and the saved plan differ.
		if (!form || data?.missing || fieldError) return;
		running = true;
		const id = form.id;
		try {
			runs[id] = await commands.runRetirementSimulation(id);
			pick ??= runs[id].pick;
			error = null;
		} catch (e) {
			error = screenError(e).message;
		}
		running = false;
	}

	function keep() {
		then(() => commands.saveRetirementResult(result!.keep));
	}

	function removeResult(id: string) {
		deletingResult = null;
		then(() => commands.deleteRetirementResult(id));
	}

	const result = $derived.by(() => {
		const found = form ? runs[form.id] : undefined;
		// Figures in another currency than the screen's are not shown.
		return found && found.keep.currency === data?.currency ? found : null;
	});
	const changed = $derived(!!result && result.stamp !== data?.stamp);
	const picked = $derived(pick ?? result?.pick ?? 0);
	const pickedLine = $derived(result?.years.find((y) => y.year === picked));

	/** Opens on the picked width; dragging moves on through the ages. */
	const pan = $derived.by((): Pan | undefined => {
		const now = result;
		if (!now || !years || now.age + years >= now.last_age) return undefined;
		const lines = simulationData(now, markets, picked);
		return {
			key: `${years} ${markets} ${now.stamp}`,
			from: now.age,
			to: now.age + years,
			follows: false,
			fit: (from, to) => ({ max: simulationTop(lines, from, to) })
		};
	});

	const sure = (n: number, of: number) => `${n} of ${of}`;
</script>

{#snippet field(
	key: 'retire_age' | 'last_age' | 'must' | 'nice' | 'saving' | 'tax_rate' | 'lower_returns',
	label: string,
	unit: '$' | '%' | '% a year' | ''
)}
	{#if form}
		<div class="field">
			<label for={`plan-${key}`}>{label}</label>
			<span class={['box', { money: unit === '$', short: unit !== '$' }]}>
				<input
					id={`plan-${key}`}
					type="text"
					inputmode="decimal"
					bind:value={form[key]}
					aria-invalid={fieldError?.field === key ? 'true' : undefined}
					onchange={() => save(key)}
				/>
				{#if unit.startsWith('%')}<span aria-hidden="true">{unit}</span>{/if}
			</span>
			{#if fieldError?.field === key}<span class="err" role="alert">{fieldError.message}</span>{/if}
		</div>
	{/if}
{/snippet}

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if data && form}
	<section class="card" aria-label="Your plan">
		<div class="head">
			<h2>Your plan</h2>
			<div class="actions">
				{#if renaming !== null}
					<form class="actions" aria-label="Rename plan" onsubmit={rename}>
						<input type="text" aria-label="Plan name" bind:value={renaming} />
						<button class="btn pri" type="submit">Save</button>
						<button class="btn cancel" type="button" onclick={closeRename}>Cancel</button>
						{#if fieldError?.field === 'name'}<span class="err" role="alert">{fieldError.message}</span>{/if}
					</form>
				{:else if deleting}
					<span>Delete {form.name}?</span>
					<button class="btn danger" type="button" onclick={remove}>Delete</button>
					<button class="btn cancel" type="button" onclick={() => (deleting = false)}>Cancel</button>
				{:else if form.id}
					<button class="btn" type="button" onclick={() => (renaming = form!.name)}>Rename</button>
					<button class="btn danger" type="button" onclick={() => (deleting = true)}>Delete</button>
				{/if}
			</div>
		</div>
		<div class="plans">
			{#if data.plans.length > 0}
				<div class="seg" role="group" aria-label="Plans">
					{#each data.plans as p (p.id)}
						<button type="button" aria-pressed={p.id === form.id} onclick={() => choose(p.id)}
							>{p.name}</button
						>
					{/each}
				</div>
			{/if}
			<button class="btn" type="button" onclick={add}>+ Add plan</button>
		</div>

		<div class="fields">
			{@render field('retire_age', 'Retire at age', '')}
			{@render field('last_age', 'Money must last to age', '')}
			{@render field('must', 'Must-have spending a year', '$')}
			{@render field('nice', 'Nice-to-have a year', '$')}
			{@render field('saving', 'Saving a year until then', '$')}
			{@render field('tax_rate', 'Tax rate', '%')}
		</div>

		<div class="cut">
			<label><input type="checkbox" bind:checked={form.cut_on} onchange={() => save('cut_on')} /> Cut nice-to-have by</label>
			<input
				type="text"
				inputmode="decimal"
				aria-label="Cut by percent"
				aria-invalid={fieldError?.field === 'cut_by' ? 'true' : undefined}
				bind:value={form.cut_by}
				onchange={() => save('cut_by')}
			/>
			<span>% while savings are</span>
			<input
				type="text"
				inputmode="decimal"
				aria-label="Below their high by percent"
				aria-invalid={fieldError?.field === 'cut_below' ? 'true' : undefined}
				bind:value={form.cut_below}
				onchange={() => save('cut_below')}
			/>
			<span>% or more below their high</span>
			{#if fieldError?.field.startsWith('cut_')}<span class="err" role="alert">{fieldError.message}</span>{/if}
		</div>

		<div class="muted starts">
			{#if data.starts_from}Starts from {data.starts_from}: your net worth without your home.{/if}
			Spending is after tax, in today's dollars.
			{#if data.left_out.length > 0}Not counted: {data.left_out.join(', ')}.{/if}
		</div>
		<Details>
			<p>
				Random markets builds {result?.runs ?? '10,000'} futures from 5-year stretches of US history
				since 1928. Past markets retires you into each real starting year. Everything is in today's
				money, and the same inputs give the same answer.
			</p>
			<p>
				History of returns: Aswath Damodaran, NYU Stern. Non-US stocks are treated as US stocks. The
				past is no promise.
			</p>
		</Details>

		<details class="invested">
			<summary><h3>How your money is invested</h3><span class="muted">: {data.invested}</span></summary>
			<div class="scroll">
				<table>
					<thead>
						<tr><th>Asset class</th><th class="n">Today</th><th>Behaves like</th></tr>
					</thead>
					<tbody>
						{#each data.classes as c (c.id)}
							<tr>
								<td class={{ under: c.parent }}>{c.name}</td>
								<td class="n">{c.today}</td>
								<td>
									<select
										aria-label={`${c.name} behaves like`}
										value={c.behaves}
										onchange={(e) => behaves(c, e.currentTarget.value)}
									>
										{#if c.parent}<option value="">Same as {c.parent}</option>{/if}
										{#each data.choices as choice (choice.value)}
											<option value={choice.value}>{choice.name}</option>
										{/each}
									</select>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
			<div class="fields">
				<div class="field">
					<label for="plan-invested">Invested as</label>
					<select id="plan-invested" bind:value={form.invested_as} onchange={() => save('invested_as')}>
						<option value="today">Today's mix</option>
						<option value="targets">My targets</option>
					</select>
				</div>
				{@render field('lower_returns', 'Returns lower than history by', '% a year')}
			</div>
		</details>
	</section>

	<section class="card" aria-label="Simulation">
		<div class="head">
			<h2>Simulation{form.id ? `: ${form.name}` : ''}</h2>
			<div class="actions">
				<button class="btn" type="button" disabled={!result || changed || running || !!fieldError} onclick={keep}
					>Save result</button
				>
				<button class="btn pri run" type="button" disabled={!!data.missing || running || !!fieldError} onclick={run}
					>{running ? 'Running…' : 'Run'}</button
				>
			</div>
		</div>
		{#if data.missing}
			<p class="note" role="status">{data.missing}</p>
		{:else if changed}
			<p class="note" role="status">Changed since this run.</p>
		{/if}

		{#if result}
			<dl class="stats">
				<div>
					<dt>Random markets</dt>
					<dd class="big">{result.chance}</dd>
					<dd>of {result.runs} runs, the money lasts to {result.last_age}</dd>
				</div>
				<div>
					<dt>Past markets</dt>
					<dd class="big">{sure(result.past_lasted, result.past_total)}</dd>
					<dd>starting years, the money lasts to {result.last_age}</dd>
				</div>
				{#if result.cuts_on}
					<div>
						<dt>Without spending cuts</dt>
						<dd class="mid">{result.chance_without_cuts}</dd>
						<dd>
							random, and {sure(result.past_lasted_without_cuts, result.past_total)} past years
						</dd>
					</div>
					<div>
						<dt>What the cuts cost</dt>
						<dd class="mid">{result.cut_years} {result.cut_years === 1 ? 'year' : 'years'}</dd>
						<dd>
							of cuts in a typical run, {result.longest_cut} in a row at most.
							{#if result.out_at}When money runs out, typically at {result.out_at}.{/if}
						</dd>
					</div>
				{:else if result.out_at}
					<div>
						<dt>When money runs out</dt>
						<dd class="mid">{result.out_at}</dd>
						<dd>the typical age, in the runs where it does</dd>
					</div>
				{/if}
			</dl>

			<div class="head controls">
				<div class="seg" role="group" aria-label="Markets">
					<button type="button" aria-pressed={markets === 'random'} onclick={() => (markets = 'random')}
						>Random markets</button
					>
					<button type="button" aria-pressed={markets === 'past'} onclick={() => (markets = 'past')}
						>Past markets</button
					>
				</div>
				<div class="seg" role="group" aria-label="Years shown">
					{#each ranges as [n, label] (label)}
						<button type="button" aria-pressed={years === n} onclick={() => (years = n)}>{label}</button>
					{/each}
				</div>
			</div>
			<ul class="legend" aria-label="Lines">
				{#each simulationLines[markets] as line (line.key)}
					<li>
						<i style="background:var({line.color})"></i>
						{#if line.key === 'pick'}
							<label
								>{line.name}
								<select value={picked} onchange={(e) => (pick = Number(e.currentTarget.value))}>
									{#each result.years as y (y.year)}
										<option value={y.year}>{y.year}</option>
									{/each}
								</select></label
							>
							{#if pickedLine}
								<span
									>{pickedLine.ends}{pickedLine.covers
										? ` (history covers ${pickedLine.covers} years)`
										: ''}</span
								>
							{/if}
						{:else if line.key === 'best' || line.key === 'middle' || line.key === 'tenth' || line.key === 'worst'}
							{const past = $derived(result[line.key])}
							{line.name}{past ? `: ${past.year}, ${past.ends}` : ''}
						{:else}
							{line.name}
						{/if}
					</li>
				{/each}
			</ul>
			<Chart
				option={(r) => simulationOption(result, markets, picked, r)}
				label="Savings by age"
				height={340}
				{pan}
			/>

			<h3>Retirement age against spending a year</h3>
			<div class="scroll">
				<table class="grid">
					<thead>
						<tr>
							<th></th>
							{#each result.spending as s, i (i)}<th class="n">{s}</th>{/each}
						</tr>
					</thead>
					<tbody>
						{#each result.grid as row, i (i)}
							<tr>
								<th>Retire at {row.age}</th>
								{#each row.cells as cell, j (j)}
									<td class={['cell', cell.tone, { here: cell.here }]}>{cell.chance ?? '—'}</td>
								{/each}
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
			<p class="muted">
				Chance the money lasts to {result.last_age}, random markets{result.cuts_on
					? ', with your cutting rule'
					: ''}.
			</p>
		{/if}

		{#if data.saved.length > 0}
			<h3>Saved results</h3>
			<div class="scroll">
				<table aria-label="Saved results">
					<thead>
						<tr>
							<th>Date</th><th>Plan</th><th class="n">Savings then</th><th class="n">Random</th><th
								class="n">Without cuts</th
							><th></th>
						</tr>
					</thead>
					<tbody>
						{#each data.saved as s (s.id)}
							<tr>
								<td>{s.date}</td>
								<td>{s.plan}</td>
								<td class="n">{s.savings}</td>
								<td class="n">{s.chance}</td>
								<td class="n">{s.chance_without_cuts}</td>
								<td class="end">
									{#if deletingResult === s.id}
										<button class="btn danger" type="button" onclick={() => removeResult(s.id)}
											>Delete</button
										>
										<button class="btn cancel" type="button" onclick={() => (deletingResult = null)}
											>Cancel</button
										>
									{:else}
										<button
											class="trash"
											type="button"
											title="Delete"
											aria-label={`Delete result of ${s.date}, ${s.plan}`}
											onclick={() => (deletingResult = s.id)}
										>
											<svg viewBox="0 0 24 24" aria-hidden="true"
												><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" /></svg
											>
										</button>
									{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>
{/if}

<style>
	.head {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		align-items: center;
		gap: 12px;
		margin-bottom: 12px;
	}
	.head h2 {
		margin: 0;
	}
	h3 {
		font-size: 16px;
		margin: 18px 0 8px;
	}
	.plans {
		display: flex;
		flex-wrap: wrap;
		gap: 12px;
		align-items: center;
		margin-bottom: 14px;
	}
	.fields {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		align-items: flex-end;
	}
	.field label {
		display: block;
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
		width: 140px;
	}
	.box.short input {
		width: 80px;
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
	.cut {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin: 14px 0 10px;
	}
	.cut input[type='text'] {
		width: 64px;
	}
	.starts {
		margin-bottom: 2px;
	}
	.invested summary {
		cursor: pointer;
	}
	.invested summary h3 {
		display: inline;
	}
	.invested[open] summary span {
		display: none;
	}
	.invested .fields {
		margin-top: 12px;
	}
	td.under {
		padding-left: 24px;
	}
	.stats {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
		gap: 12px;
		margin: 0 0 16px;
	}
	.stats div {
		border: 1px solid var(--line);
		border-radius: 12px;
		padding: 10px 14px;
	}
	.stats dt {
		font-size: 13px;
		color: var(--ink2);
	}
	.stats dd {
		margin: 0;
		font-size: 14px;
	}
	.stats dd.big,
	.stats dd.mid {
		font-weight: 800;
		line-height: 1.2;
	}
	.stats dd.big {
		font-size: 34px;
	}
	.stats dd.mid {
		font-size: 26px;
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 6px 18px;
		align-items: center;
		list-style: none;
		padding: 0;
		margin: 0 0 6px;
		font-size: 13px;
		min-height: 36px;
	}
	.legend select {
		padding: 1px 4px;
		min-height: 0;
	}
	.legend i {
		display: inline-block;
		width: 14px;
		height: 4px;
		margin-right: 4px;
		vertical-align: middle;
	}
	.grid th,
	.grid td {
		text-align: right;
	}
	.grid tbody th {
		text-align: left;
		font-weight: 400;
	}
	.cell.good {
		background: var(--ok-bg);
	}
	.cell.warn {
		background: var(--todo-bg);
	}
	.cell.bad {
		background: var(--bad-bg);
	}
	.cell.here {
		outline: 2px solid var(--ink);
		outline-offset: -2px;
		font-weight: 800;
	}
	.end {
		text-align: right;
		white-space: nowrap;
	}
	.trash {
		width: 30px;
		height: 30px;
		display: inline-grid;
		place-items: center;
		padding: 0;
		background: var(--bg);
		border: 1px solid var(--line);
		border-radius: 6px;
		cursor: pointer;
	}
	.trash svg {
		width: 15px;
		height: 15px;
		fill: none;
		stroke: currentColor;
		stroke-width: 2;
	}
</style>
