<script lang="ts">
	import { onMount, tick } from 'svelte';
	import { commands, type SeriesInput, type SeriesScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';

	// The series on the Targets screen (spec 033): one section each, typed ones
	// closed until asked for, and the form that adds or changes one.

	/** Opens with the new series form, when Charts sent us here to add one. */
	let { adding = false }: { adding?: boolean } = $props();

	type Kind = 'points' | 'steady' | 'rising';
	const kinds: [Kind, string, string][] = [
		['points', 'Typed points', 'Dates and values you type in'],
		['steady', 'Steady saving', 'A starting amount, the same saving every year, growth'],
		['rising', 'Rising saving', 'Like steady, but the saving goes up each year']
	];

	let screen = $state<SeriesScreen | null>(null);
	/** The open form: a new series, or one being edited. */
	let form = $state<SeriesInput | null>(null);
	let kind = $state<Kind>('points');
	/** The form as it was opened, so untouched values are kept as stored. */
	let opened: SeriesInput = { id: '', name: '', points: [], plan: null };
	let failed = $state<{ field?: string | null; message: string } | null>(null);
	let deleting = $state<string | null>(null);
	let expanded = $state<string[]>([]);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let top: HTMLElement | undefined;
	let sent = 0;
	holdUnsaved(() => form !== null);
	holdCurrency(() => form !== null);
	onDataChanged(load);

	onMount(async () => {
		await load();
		if (adding) await add();
	});

	async function load() {
		const mine = ++sent;
		try {
			const next = await commands.seriesScreen();
			if (mine !== sent) return;
			screen = next;
			error = null;
		} catch (e) {
			if (mine === sent) error = screenError(e).message;
		}
	}

	const blank = () => ({ id: '', date: '', value: '' });
	const blankPlan = () => ({ start: '', amount: '', saving: '', growth: '', raise: '' });

	function open(input: SeriesInput) {
		opened = input;
		form = {
			...input,
			points: input.points.map((p) => ({ ...p })),
			plan: input.plan ? { ...input.plan } : null
		};
		kind = !input.plan ? 'points' : input.plan.raise ? 'rising' : 'steady';
		failed = null;
		deleting = null;
	}

	/** Opens the form for a new series, above the sections. */
	export async function add() {
		if (form || !screen) return;
		open({ id: '', name: '', points: [blank()], plan: null });
		await tick();
		top?.scrollIntoView?.({ block: 'nearest' });
	}

	function pick(next: Kind) {
		kind = next;
		failed = null;
		if (form && next !== 'points') form.plan ??= blankPlan();
	}

	function close() {
		form = null;
		failed = null;
	}

	/** Runs one write and reloads; `false` when it was refused. */
	async function write(run: () => Promise<unknown>): Promise<boolean> {
		if (busy) return false;
		busy = true;
		try {
			await run();
			error = null;
			await load();
			return true;
		} catch (e) {
			const { field, message } = screenError(e);
			// A form's refusal sits in the form; a delete's doesn't.
			if (form && !deleting) failed = { field, message };
			else error = message;
			return false;
		} finally {
			busy = false;
		}
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (!form || !screen) return;
		const typed = $state.snapshot(form);
		if (kind === 'points') typed.plan = null;
		else {
			typed.points = [];
			typed.plan ??= blankPlan();
			if (kind === 'steady') typed.plan.raise = '';
		}
		const currency = screen.display_currency;
		if (await write(() => commands.saveSeries(typed, $state.snapshot(opened), currency))) close();
	}

	async function remove(id: string) {
		if (await write(() => commands.deleteSeries(id))) deleting = null;
	}

	function toggle(id: string) {
		expanded = expanded.includes(id) ? expanded.filter((x) => x !== id) : [...expanded, id];
	}

	const invalid = (field: string) => (failed?.field === field ? 'true' : undefined);
	/** A new series can be any kind; an existing one stays typed or calculated. */
	const choices = $derived(
		kinds.filter(([k]) => !form?.id || (k === 'points') === !opened.plan)
	);
</script>

{#snippet dot(color: number)}
	<i style="background:var(--s-type-{color})" aria-hidden="true"></i>
{/snippet}

{#snippet money(label: string, value: string, set: (v: string) => void, field: string)}
	<label>
		{label}
		<span class="money">
			<input
				type="text"
				inputmode="decimal"
				{value}
				oninput={(e) => set(e.currentTarget.value)}
				aria-invalid={invalid(field)}
			/>
		</span>
	</label>
{/snippet}

{#snippet percent(label: string, value: string, set: (v: string) => void, field: string)}
	<label>
		{label}
		<span class="percent">
			<input
				type="text"
				inputmode="decimal"
				{value}
				oninput={(e) => set(e.currentTarget.value)}
				aria-invalid={invalid(field)}
			/>
		</span>
	</label>
{/snippet}

{#snippet editor()}
	{#if form && screen}
		<form class="editor" onsubmit={save} aria-label={form.id ? 'Edit series' : 'New series'}>
			{#if choices.length > 1}
				<fieldset>
					<legend>{form.id ? 'Saving' : 'Kind of series'}</legend>
					{#each choices as [key, name, about] (key)}
						<label class={['kind', { picked: kind === key }]}>
							<input type="radio" name="kind" checked={kind === key} onchange={() => pick(key)} />
							<b>{name}</b>
							<small>{about}</small>
						</label>
					{/each}
				</fieldset>
			{/if}
			<label>
				Name
				<input type="text" bind:value={form.name} aria-invalid={invalid('name')} />
			</label>
			{#if kind === 'points'}
				{#each form.points as point, i (i)}
					<div class="row">
						<label>
							Date
							<input type="date" bind:value={point.date} aria-invalid={invalid(`points.${i}.date`)} />
						</label>
						{@render money(
							`Value (${screen.display_currency})`,
							point.value,
							(v) => (point.value = v),
							`points.${i}.value`
						)}
						<button
							class="btn"
							type="button"
							aria-label={`Remove point ${i + 1}`}
							onclick={() => form?.points.splice(i, 1)}>Remove</button
						>
					</div>
				{/each}
			{:else if form.plan}
				{const plan = $derived(form.plan)}
				<div class="row">
					<label>
						Start date
						<input type="date" bind:value={plan.start} aria-invalid={invalid('plan.start')} />
					</label>
					{@render money(
						`Starting amount (${screen.display_currency})`,
						plan.amount,
						(v) => (plan.amount = v),
						'plan.amount'
					)}
					{@render money('Saving per year', plan.saving, (v) => (plan.saving = v), 'plan.saving')}
					{@render percent('Growth per year', plan.growth, (v) => (plan.growth = v), 'plan.growth')}
					{#if kind === 'rising'}
						{@render percent(
							'Saving goes up each year by',
							plan.raise,
							(v) => (plan.raise = v),
							'plan.raise'
						)}
					{/if}
				</div>
			{/if}
			{#if failed}<p class="err" role="alert">{failed.message}</p>{/if}
			<div class="actions">
				{#if kind === 'points'}
					<button class="btn" type="button" onclick={() => form?.points.push(blank())}
						>+ Add point</button
					>
				{/if}
				<button class="btn pri" type="submit" disabled={busy}>Save</button>
				<button class="btn cancel" type="button" onclick={close}>Cancel</button>
			</div>
		</form>
	{/if}
{/snippet}

<div bind:this={top}>
	{#if error}<p class="alert" role="alert">{error}</p>{/if}
	{#if screen?.note}<p class="note" role="status">{screen.note}</p>{/if}
	{#if form && !form.id}{@render editor()}{/if}
</div>

{#each screen?.series ?? [] as s (s.id)}
	{const isOpen = $derived(expanded.includes(s.id) || form?.id === s.id)}
	<section class="card" aria-label={s.name}>
		<div class="head">
			{#if s.form.plan}
				<!-- A calculated series is its formula: there is nothing to open. -->
				<h2 class="title">{@render dot(s.color)}{s.name}</h2>
			{:else}
				<button
					class="title"
					type="button"
					aria-expanded={isOpen}
					disabled={form?.id === s.id}
					onclick={() => toggle(s.id)}
					><span aria-hidden="true">{isOpen ? '▾' : '▸'}</span>{@render dot(s.color)}{s.name}</button
				>
			{/if}
			<span class="muted summary">{s.summary}</span>
			{#if form?.id !== s.id}
				<div class="actions">
					<button class="btn" type="button" disabled={form !== null} onclick={() => open(s.form)}
						>{s.form.plan ? 'Edit' : 'Edit points'}</button
					>
					<button class="btn danger" type="button" onclick={() => (deleting = s.id)}>Delete</button>
				</div>
			{/if}
		</div>
		{#if deleting === s.id}
			<div class="confirm">
				<span>{s.form.plan ? 'Delete this series?' : 'Delete this series and its points?'}</span>
				<button class="btn danger" type="button" onclick={() => remove(s.id)}>Delete series</button>
				<button class="btn cancel" type="button" onclick={() => (deleting = null)}>Cancel</button>
			</div>
		{/if}
		{#if form?.id === s.id}
			{@render editor()}
		{:else if isOpen && !s.form.plan}
			{#if s.rows.length === 0}
				<p class="muted">No points yet.</p>
			{:else}
				<table>
					<thead>
						<tr><th>Date</th><th class="num">Value</th></tr>
					</thead>
					<tbody>
						{#each s.rows as row (row.date)}
							<tr>
								<td>{row.date}</td>
								<td class="num">{row.value ? `${row.value.text} ${row.value.currency}` : '—'}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			{/if}
		{/if}
	</section>
{/each}

<style>
	.head,
	.confirm,
	.row {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
		align-items: center;
	}
	.head {
		gap: 16px;
	}
	.head .actions {
		margin-left: auto;
	}
	.title {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		min-width: 220px;
		min-height: 44px;
		border: 0;
		background: none;
		padding: 0;
		font-size: 19px;
		font-weight: 700;
		text-align: left;
		cursor: pointer;
	}
	h2.title {
		margin: 0;
		cursor: default;
	}
	.title i {
		width: 12px;
		height: 12px;
		border-radius: 50%;
	}
	section {
		margin-bottom: 12px;
	}
	.confirm {
		margin-top: 10px;
	}
	.editor {
		display: flex;
		flex-direction: column;
		gap: 12px;
		align-items: flex-start;
		background: var(--panel);
		border-radius: 12px;
		padding: 16px 18px;
		margin: 10px 0 14px;
	}
	fieldset {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
		border: 0;
		padding: 0;
		margin: 0;
	}
	legend {
		font-size: 13px;
		color: var(--ink2);
		margin-bottom: 4px;
	}
	.editor label {
		display: flex;
		flex-direction: column;
		font-size: 13px;
		color: var(--ink2);
	}
	.editor label.kind {
		width: 240px;
		border: 2px solid var(--line);
		border-radius: 12px;
		background: var(--bg);
		padding: 10px 14px;
		cursor: pointer;
		position: relative;
	}
	.editor label.kind b {
		font-size: 16px;
		color: var(--ink);
	}
	.editor label.kind.picked {
		border-color: var(--pri-line);
		background: var(--pri-bg);
		color: var(--pri-ink);
	}
	.kind:focus-within {
		outline: 2px solid var(--accent);
	}
	.kind input {
		position: absolute;
		opacity: 0;
		pointer-events: none;
	}
	.editor input {
		width: 180px;
		font-size: 16px;
		color: var(--ink);
	}
	.editor .row {
		align-items: flex-end;
	}
	/* The empty alternative keeps the sign out of the field's name. */
	.money {
		position: relative;
		display: flex;
		align-items: center;
	}
	.money::before {
		content: '$';
		content: '$' / '';
		position: absolute;
		left: 10px;
		pointer-events: none;
		font-size: 16px;
		color: var(--ink);
	}
	.money input {
		padding-left: 24px;
	}
	.percent {
		display: flex;
		align-items: center;
		gap: 4px;
	}
	/* The empty alternative keeps the sign out of the field's name. */
	.percent::after {
		content: '%';
		content: '%' / '';
		font-size: 16px;
		color: var(--ink);
	}
	.editor .percent input {
		width: 90px;
	}
	.err {
		color: var(--down);
		margin: 0;
	}
	table {
		max-width: 520px;
		margin-top: 8px;
	}
	th.num,
	td.num {
		text-align: right;
	}
</style>
