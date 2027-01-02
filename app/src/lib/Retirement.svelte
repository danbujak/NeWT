<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type LevelInput, type RetirementScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import Details from './Details.svelte';
	import RetirementIncomes from './RetirementIncomes.svelte';
	import RetirementSources from './RetirementSources.svelte';
	import Simulation from './Simulation.svelte';

	// The Retirement screen (spec 031). The core works out every figure; this
	// screen sends what is typed to it and shows what comes back.

	let screen = $state<RetirementScreen | null>(null);
	let error = $state<string | null>(null);
	/** The level being added (empty ID) or changed. */
	let editing = $state<LevelInput | null>(null);
	/** The level form as opened, and the currency it was opened in. */
	let opened: { level: LevelInput; currency: string } | null = null;
	let levelError = $state<{ field: string; message: string } | null>(null);
	let deleting = $state<string | null>(null);
	let editingSources = $state(false);
	/** Which way Setup was left is remembered on this computer. */
	const SETUP = 'retirement.setupOpen';
	let setupOpen = $state(localStorage.getItem(SETUP) === 'true');
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	holdCurrency(() => editing !== null);

	onMount(load);
	onDataChanged(load);

	async function load() {
		const mine = ++sent;
		try {
			const next = await commands.retirementScreen();
			if (mine !== sent) return;
			screen = next;
			error = null;
		} catch (e) {
			if (mine === sent) error = screenError(e).message;
		}
	}

	function edit(level: LevelInput) {
		editing = { ...level };
		opened = { level: { ...level }, currency: screen!.currency };
		levelError = null;
		deleting = null;
	}

	async function saveLevel(event: Event) {
		event.preventDefault();
		if (!editing) return;
		try {
			await commands.saveRetirementLevel({ ...editing }, opened!.level, opened!.currency);
			editing = null;
			await load();
		} catch (e) {
			const { field, message } = screenError(e);
			levelError = { field: field ?? '', message };
		}
	}

	async function remove(id: string) {
		try {
			await commands.deleteRetirementLevel(id);
			deleting = null;
			await load();
		} catch (e) {
			error = screenError(e).message;
		}
	}

	function toggleSetup(event: Event) {
		setupOpen = (event.currentTarget as HTMLDetailsElement).open;
		localStorage.setItem(SETUP, String(setupOpen));
	}

	async function sourcesDone() {
		editingSources = false;
		await load();
	}

	/** Status colours: cash only, covered some other way, not started. */
	const chip = (rank: number) => (rank === 0 ? 'full' : rank < 4 ? 'part' : 'none');
	const wayColor = (i: number) => `var(--w${i})`;
</script>

{#snippet levelForm()}
	{#if editing}
		<form class="level editor" onsubmit={saveLevel} aria-label={editing.id ? 'Edit level' : 'Add level'}>
			<label class="f">Name<input type="text" bind:value={editing.name} /></label>
			<label class="f"
				>Income a year<span class="money"
					><input
						type="text"
						inputmode="decimal"
						aria-invalid={levelError?.field === 'income' ? 'true' : undefined}
						bind:value={editing.income}
					/></span
				></label
			>
			<label class="f"
				>After tax a month<span class="money"
					><input
						type="text"
						inputmode="decimal"
						aria-invalid={levelError?.field === 'monthly' ? 'true' : undefined}
						bind:value={editing.monthly}
					/></span
				></label
			>
			{#if levelError}<span class="err" role="alert">{levelError.message}</span>{/if}
			<div class="actions">
				<button class="btn pri" type="submit">Save</button>
				<button class="btn cancel" type="button" onclick={() => (editing = null)}>Cancel</button>
			</div>
		</form>
	{/if}
{/snippet}

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if screen}
	<div class="top">
		<h1>Retirement</h1>
		<span class="muted">{screen.currency}</span>
	</div>

	{#if screen.missing_rate}<p class="note" role="status">{screen.missing_rate}</p>{/if}

	{#if screen.current}
		<div class="pair">
			<section class="card now" aria-label="Current retirement income">
				<h2>Current retirement income</h2>
				<div class="hero">{screen.current.yearly}<span> a year</span></div>
				<div class="permonth">{screen.current.monthly} a month before tax</div>
				<p class="muted">
					{#if screen.current.pensions}
						{screen.current.savings} from investments and real estate, keeping your home, plus {screen
							.current.pensions} from pensions and other income.
					{:else}
						From investments and real estate, keeping your home.
					{/if}
				</p>
				{#if screen.current.later}
					<p>With pensions from {screen.current.later.age}: {screen.current.later.yearly} a year.</p>
				{/if}
				<dl class="fourways">
					{#each screen.steps as step, i (step.name)}
						<div style="border-color:{wayColor(i)}">
							<dt>{step.name}</dt>
							<dd>{step.total}</dd>
						</div>
					{/each}
				</dl>
			</section>
			<section class="card" aria-label="Next Milestones">
				<h2>Next Milestones</h2>
				{#if screen.net_worth}<div class="muted">Today {screen.net_worth}</div>{/if}
				{#each screen.milestones as m (m.name)}
					<div class="milestone">
						<div><b>{m.name}</b><span>{m.required}</span></div>
						<div class="meter" role="img" aria-label={`${m.pct}% of the way`}>
							<div style="width:{m.pct}%"></div>
						</div>
					</div>
				{:else}
					<p class="muted">{screen.milestone_note}</p>
				{/each}
			</section>
		</div>
	{/if}

	<section class="card" aria-label="Income levels">
		<div class="head">
			<h2>Income levels</h2>
			<button
				class="btn add"
				type="button"
				aria-label="Add level"
				title="Add level"
				disabled={!!screen.missing_rate}
				onclick={() => edit({ id: '', name: '', income: '', monthly: '' })}>+</button
			>
		</div>
		<ul class="levels" aria-label="Levels">
			{#each screen.levels as level (level.id)}
				{#if editing?.id === level.id}
					<li>{@render levelForm()}</li>
				{:else}
					<li class={['level', { covered: level.status && level.rank < 4 }]} aria-label={level.name}>
						<div class="icons">
							<button
								type="button"
								aria-label={`Edit ${level.name}`}
								title="Edit"
								disabled={!!screen.missing_rate}
								onclick={() => edit(level.form)}>
								<svg viewBox="0 0 24 24" aria-hidden="true"
									><path d="M4 20h4L19 9l-4-4L4 16v4zM13.5 6.5l4 4" /></svg
								>
							</button>
							<button
								type="button"
								aria-label={`Delete ${level.name}`}
								title="Delete"
								onclick={() => (deleting = level.id)}
							>
								<svg viewBox="0 0 24 24" aria-hidden="true"
									><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13" /></svg
								>
							</button>
						</div>
						<div class="name">{level.name}</div>
						<div class="yearly">{level.income} <span>a year</span></div>
						{#if level.monthly}<div class="muted">{level.monthly} a month after tax</div>{/if}
						{#if level.status}<span class={['status', chip(level.rank)]}>{level.status}</span>{/if}
						{#if level.progress.length > 0}
							<div class="ways">
								{#each level.progress as way, i (way.name)}
									<span>{way.name}</span>
									<div
										class="meter"
										role="meter"
										aria-label={way.name}
										aria-valuemin="0"
										aria-valuemax="100"
										aria-valuenow={Number(way.pct)}
									>
										<div style="width:{way.pct}%;background:{wayColor(i)}"></div>
									</div>
									<span class="pct">{way.pct}%</span>
								{/each}
							</div>
						{/if}
						{#if deleting === level.id}
							<div class="confirm">
								<span>Delete this level?</span>
								<button class="btn danger" type="button" onclick={() => remove(level.id)}>Delete</button>
								<button class="btn cancel" type="button" onclick={() => (deleting = null)}>Cancel</button>
							</div>
						{/if}
					</li>
				{/if}
			{:else}
				{#if !editing}<li class="muted">No levels yet.</li>{/if}
			{/each}
			{#if editing && !editing.id}<li>{@render levelForm()}</li>{/if}
		</ul>
	</section>

	<Simulation version={screen} />

	<details class="card setup" open={setupOpen} ontoggle={toggleSetup}>
		<summary>
			<h2>Setup: sources, pensions, birth year, inflation</h2>
			{#if !setupOpen}
				{#if screen.moved.length > 0}
					<span class="note">Check the sources of: {screen.moved.join(', ')}.</span>
				{/if}
				{#if screen.incomes.length > 0 && !screen.birth_year}
					<span class="note">Add your birth year to count these.</span>
				{/if}
			{/if}
		</summary>
		<section aria-label="Sources">
			<div class="head">
				<h2>Sources</h2>
				{#if !editingSources}
					<button class="btn" type="button" onclick={() => (editingSources = true)}>Edit</button>
				{/if}
			</div>
			{#if screen.moved.length > 0}
				<div class="moved">
					<p class="note">Check the sources of: {screen.moved.join(', ')}.</p>
					<Details>
						Sources are now made of asset classes, so this money counts differently than it did by
						bucket. Choose Edit, pick each class's source, then Save.
						{#if screen.moved.includes('Unclassified')}
							Unclassified money needs an asset class first: give its account one on Accounts.
						{/if}
					</Details>
				</div>
			{/if}
			{#if editingSources}
				<RetirementSources {screen} done={sourcesDone} />
			{:else if screen.sources.length === 0}
				<p class="muted">No sources yet.</p>
			{:else}
				<div class="scroll">
					<table>
						<thead>
							<tr>
								<th>Sources</th>
								<th class="n">Values</th>
								<th class="barcol"></th>
								<th class="n">Total Rate</th>
								<th class="n">Cash Rate</th>
							</tr>
						</thead>
						<tbody>
							{#each screen.sources as s (s.id)}
								<tr>
									<td><b>{s.name}</b> <span class="muted">{s.note}</span></td>
									<td class="n">{s.value}</td>
									<td class="barcol"><div style="width:{s.bar_pct}%"></div></td>
									<td class="n">{s.total_rate}%</td>
									<td class="n">{s.cash_rate}%</td>
								</tr>
							{/each}
							<tr class="total">
								<td>Total</td>
								<td class="n">{screen.net_worth ?? ''}</td>
								<td colspan="3">
									{#if screen.unplaced}<span class="muted">{screen.unplaced} is in no source.</span>{/if}
								</td>
							</tr>
						</tbody>
					</table>
				</div>
			{/if}
		</section>

		<RetirementIncomes {screen} changed={load} />
	</details>
{/if}

<style>
	section,
	details {
		--w0: light-dark(#00633e, #1f8f62);
		--w1: light-dark(#00875a, #27ab78);
		--w2: light-dark(#00a86b, #3fd39a);
		--w3: light-dark(#5fc79b, #93e6c3);
		--before: light-dark(#d5ebe0, #1e3a2c);
	}
	.add {
		font-size: 22px;
		min-width: 44px;
		justify-content: center;
	}
	.levels {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(230px, 1fr));
		gap: 10px;
		list-style: none;
		padding: 0;
		margin: 0;
	}
	.level {
		position: relative;
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		height: 100%;
		border: 1px solid var(--line);
		border-radius: 14px;
		padding: 12px 14px;
	}
	.level.covered {
		background: var(--ok-bg);
		border-color: var(--fresh-bg);
	}
	.name {
		font-weight: 700;
		overflow-wrap: anywhere;
	}
	.yearly {
		font-size: 19px;
		font-weight: 800;
	}
	.yearly span {
		font-size: 13px;
		font-weight: 600;
		color: var(--ink2);
	}
	/* The bars sit at the bottom of every card in a row. */
	.ways {
		display: grid;
		grid-template-columns: auto 1fr auto;
		gap: 2px 8px;
		align-items: center;
		align-self: stretch;
		margin-top: auto;
		padding-top: 10px;
		font-size: 11px;
		color: var(--ink2);
	}
	.ways .meter {
		height: 6px;
		margin: 0;
		background: var(--before);
	}
	.pct {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
	.now .hero {
		font-size: 44px;
		font-weight: 800;
		line-height: 1.1;
	}
	.now .hero span {
		font-size: 18px;
		font-weight: 600;
		color: var(--ink2);
		margin-left: 8px;
	}
	.permonth {
		font-size: 18px;
		font-weight: 700;
		margin-top: 4px;
	}
	.now p {
		margin: 8px 0 0;
	}
	.status {
		display: inline-block;
		margin-top: 6px;
		padding: 2px 10px;
		border-radius: 99px;
		font-size: 13px;
		font-weight: 700;
	}
	.status.full {
		background: #00633e;
		color: #fff;
	}
	.status.part {
		background: var(--fresh-bg);
		color: var(--fresh-ink);
	}
	.status.none {
		background: var(--panel);
		color: var(--ink2);
	}
	/* Out of sight until the card is pointed at or has the focus. */
	.icons {
		position: absolute;
		top: 8px;
		right: 8px;
		display: flex;
		gap: 4px;
		opacity: 0;
	}
	.level:hover .icons,
	.level:focus-within .icons {
		opacity: 1;
	}
	@media (hover: none) {
		.icons {
			opacity: 1;
		}
	}
	.icons button {
		width: 30px;
		height: 30px;
		display: grid;
		place-items: center;
		padding: 0;
		background: var(--bg);
		border: 1px solid var(--line);
		border-radius: 6px;
		cursor: pointer;
	}
	.icons svg {
		width: 15px;
		height: 15px;
		fill: none;
		stroke: currentColor;
		stroke-width: 2;
	}
	.confirm {
		margin-top: 10px;
	}
	.editor {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	.editor input {
		width: 100%;
	}
	/* The empty alternative keeps the sign out of the field's name. */
	.money {
		position: relative;
		display: inline-block;
	}
	.money::before {
		content: '$';
		content: '$' / '';
		position: absolute;
		left: 10px;
		top: 50%;
		transform: translateY(-50%);
		pointer-events: none;
	}
	.money input {
		padding-left: 24px;
	}
	.pair {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 14px;
	}
	@media (max-width: 1100px) {
		.pair {
			grid-template-columns: 1fr;
			gap: 0;
		}
	}
	.fourways {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(90px, 1fr));
		gap: 12px;
		margin: 14px 0 0;
	}
	.fourways div {
		display: flex;
		flex-direction: column;
		border-left: 4px solid;
		padding-left: 10px;
	}
	.fourways dt {
		flex: 1;
		font-size: 13px;
		color: var(--ink2);
	}
	.fourways dd {
		margin: 0;
		font-weight: 800;
		font-variant-numeric: tabular-nums;
	}
	.setup summary {
		cursor: pointer;
	}
	.setup summary h2 {
		display: inline;
	}
	.setup summary .note {
		display: block;
		margin: 6px 0 0;
	}
	.setup[open] summary {
		margin-bottom: 14px;
	}
	.milestone {
		margin-top: 12px;
		font-size: 14px;
	}
	.milestone > div:first-child {
		display: flex;
		justify-content: space-between;
		gap: 12px;
	}
	.meter {
		height: 12px;
		margin-top: 4px;
		border-radius: 99px;
		background: var(--panel);
		overflow: hidden;
	}
	.meter div {
		height: 100%;
		background: var(--accent);
		border-radius: 99px;
	}
	.head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		margin-bottom: 8px;
	}
	.head h2 {
		margin: 0;
	}
	.barcol {
		width: 24%;
		min-width: 80px;
	}
	td.barcol div {
		height: 12px;
		margin-top: 6px;
		border-radius: 0 6px 6px 0;
		background: var(--s-type-5);
	}
	.total td {
		font-weight: 800;
	}
	.total .muted {
		font-weight: 400;
	}
</style>
