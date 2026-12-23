<script lang="ts">
	import { tick, untrack } from 'svelte';
	import {
		commands,
		type GoalCell,
		type GoalColumn,
		type GoalColumnKind,
		type GoalsScreen,
		type SetForm
	} from './bindings.ts';
	import { fieldErrors } from './api.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';

	// The goals table (spec 029): every goal set as a column, edited in place.
	// The core checks and adds up every figure.

	let {
		screen,
		onchange,
		locked = false,
		editing = $bindable(false)
	}: {
		screen: GoalsScreen;
		onchange: () => Promise<void> | void;
		/** The buckets are being edited, so the goals can't be. */
		locked?: boolean;
		editing?: boolean;
	} = $props();

	/** A set being edited. `key` and `at` stay put while its date is typed. */
	type Draft = { key: string; at: string; form: SetForm };
	type Shown = {
		key: string;
		kind: GoalColumnKind;
		date: string;
		source: string;
		/** Its place in `screen.columns`, or -1 for a set not saved yet. */
		index: number;
		draft: Draft | null;
	};

	holdCurrency(() => editing);

	let drafts = $state<Draft[]>([]);
	let deleted = $state<string[]>([]);
	let rentNow = $state('');
	/** What editing started from: a figure left like this stays as stored. */
	let was: { sets: SetForm[]; rent: string; currency: string } = { sets: [], rent: '', currency: '' };
	let errors = $state<Record<string, string>>({});
	/** True while a write is running, so a double click can't send it twice. */
	let busy = $state(false);
	let adding = $state(false);
	let newDate = $state('');
	let addError = $state<string | null>(null);
	let made = 0;
	let scroller: HTMLElement | undefined;

	/** What a set stores, with a field for every bucket. */
	function formFor(was: string, date: string, found?: SetForm): SetForm {
		return {
			was,
			date,
			net_worth_target: found?.net_worth_target ?? '',
			rent_target: found?.rent_target ?? '',
			rent_actual: found?.rent_actual ?? '',
			buckets: screen.buckets.map((b) => ({
				bucket_id: b.id,
				target: found?.buckets.find((t) => t.bucket_id === b.id)?.target ?? '',
				actual: found?.buckets.find((t) => t.bucket_id === b.id)?.actual ?? ''
			}))
		};
	}

	function start() {
		drafts = screen.sets.map((s) => ({ key: s.was, at: s.date, form: formFor(s.was, s.date, s) }));
		deleted = [];
		rentNow = screen.rent_now;
		was = $state.snapshot({ sets: screen.sets, rent: screen.rent_now, currency: screen.currency });
		errors = {};
		editing = true;
		// Inputs widen the columns, so put today back in view.
		void tick().then(() => scroller && showToday(scroller));
	}

	function stop() {
		editing = false;
		adding = false;
		addError = null;
		errors = {};
	}

	async function add(event: SubmitEvent) {
		event.preventDefault();
		if (!newDate) {
			addError = 'Pick a date';
			return;
		}
		const dates = editing ? drafts.map((d) => d.form.date) : screen.sets.map((s) => s.date);
		if (dates.includes(newDate)) {
			addError = `There is already a goal set for ${newDate}`;
			return;
		}
		if (!editing) start();
		const key = `new-${++made}`;
		drafts.push({ key, at: newDate, form: formFor('', newDate) });
		adding = false;
		addError = null;
		newDate = '';
		await tick();
		document.getElementById(`set-${key}`)?.scrollIntoView?.({ block: 'nearest', inline: 'center' });
	}

	function remove(draft: Draft) {
		if (draft.form.was) deleted.push(draft.form.was);
		drafts = drafts.filter((d) => d.key !== draft.key);
		errors = {};
	}

	async function save() {
		if (busy) return;
		busy = true;
		try {
			await commands.saveGoals($state.snapshot({ sets: drafts.map((d) => d.form), deleted, rent_now: rentNow, currency: was.currency, shown: was.sets, shown_rent: was.rent }));
			await onchange();
			stop();
		} catch (e) {
			errors = fieldErrors(e);
		} finally {
			busy = false;
		}
	}

	const shown = $derived.by((): Shown[] => {
		const of = (c: GoalColumn, index: number, draft: Draft | null): Shown => ({
			key: c.kind === 'today' ? 'today' : c.date,
			kind: c.kind,
			date: c.date,
			source: c.source,
			index,
			draft
		});
		if (!editing) return screen.columns.map((c, i) => of(c, i, null));
		const sets = drafts.map((d): Shown => {
			const index = screen.columns.findIndex((c) => c.kind !== 'today' && c.date === d.form.was);
			if (index >= 0) return { ...of(screen.columns[index], index, d), key: d.key };
			const kind = d.at < screen.today ? 'past' : 'future';
			return { key: d.key, kind, date: d.at, source: '', index: -1, draft: d };
		});
		sets.sort((a, b) => (a.draft!.at > b.draft!.at ? -1 : 1));
		const today = screen.columns.findIndex((c) => c.kind === 'today');
		return [
			...sets.filter((s) => s.kind === 'future'),
			of(screen.columns[today], today, null),
			...sets.filter((s) => s.kind === 'past')
		];
	});

	const span = (kind: GoalColumnKind) => (kind === 'past' ? 3 : kind === 'today' ? 1 : 2);
	const negative = (text: string) => text.startsWith('-');
	const gapClass = (text: string) => text && (negative(text) ? 'down' : 'up');
	const empty: GoalCell = { target: '', amount: '', gap: '' };
	const cellOf = (cells: GoalCell[], s: Shown) => cells[s.index] ?? empty;
	/** Where a set's figure for a bucket is in its form. */
	const place = (s: Shown, id: string) => s.draft!.form.buckets.findIndex((b) => b.bucket_id === id);
	/** The set's number in what is sent, as the core's errors name it. */
	const sentAs = (s: Shown) => drafts.findIndex((d) => d.key === s.draft!.key);
	const invalid = (field: string) => (errors[field] ? 'true' : undefined);
	const byBucket = (s: Shown) => s.draft!.form.buckets.some((b) => b.target.trim() !== '');

	/** Each refusal, naming the set and field it is about. */
	const refusals = $derived(
		Object.entries(errors).map(([field, message]) => {
			const [, i, what, id] = /^sets\.(\d+)\.(\w+)(?:\.(.+))?$/.exec(field) ?? [];
			const set = drafts[Number(i)];
			if (!set) return field === 'rent_now' ? `Rent today: ${message}` : message;
			const bucket = screen.buckets.find((b) => b.id === id)?.name;
			const name =
				bucket ?? { net_worth_target: 'Net worth', rent_target: 'Rent', rent_actual: 'Rent' }[what];
			return `${set.form.date}${name ? `, ${name}` : ''}: ${message}`;
		})
	);

	/** Opens with the next set, today and what has passed in view. */
	function showToday(node: HTMLElement) {
		const columns = node.querySelectorAll<HTMLElement>('th[data-kind]');
		const today = [...columns].findIndex((c) => c.dataset.kind === 'today');
		const first = columns[Math.max(today - 1, 0)];
		const label = node.querySelector<HTMLElement>('th.name');
		if (first && label) node.scrollLeft = first.offsetLeft - label.offsetWidth;
	}
</script>

{#snippet money(value: string, set: (v: string) => void, label: string, field: string, hint = '')}
	<span class="money">
		<input
			type="text"
			inputmode="decimal"
			aria-label={label}
			aria-invalid={invalid(field)}
			placeholder={hint}
			{value}
			oninput={(e) => set(e.currentTarget.value)}
		/>
	</span>
{/snippet}

<div class="card">
	<div class="tools">
		{#if editing}
			<button class="btn pri" type="button" disabled={busy} onclick={save}>Save</button>
			<button class="btn" type="button" disabled={busy} onclick={stop}>Cancel</button>
		{:else}
			<button class="btn" type="button" disabled={locked} onclick={start}>Edit</button>
		{/if}
		{#if adding}
			<form class="add" onsubmit={add} aria-label="Add a goal set">
				<label>Date <input type="date" bind:value={newDate} /></label>
				<button class="btn" type="submit">Add</button>
				<button class="btn" type="button" onclick={() => (adding = false)}>Close</button>
			</form>
		{:else}
			<button class="btn" type="button" disabled={locked} onclick={() => (adding = true)}
				>Add goal set</button
			>
		{/if}
		<span class="muted">{screen.currency}</span>
	</div>
	{#if addError && adding}<p class="err" role="alert">{addError}</p>{/if}
	{#each refusals as refusal, i (i)}<p class="err" role="alert">{refusal}</p>{/each}
	{#if editing && deleted.length > 0}
		<p role="status">
			Save deletes the goal {deleted.length === 1 ? 'set' : 'sets'} for {deleted.join(', ')}.
		</p>
	{/if}
	{#if screen.sets.length === 0 && !editing}<p class="muted">No goal sets yet.</p>{/if}

	<div class="scroll" {@attach (node: HTMLElement) => {
		scroller = node;
		untrack(() => showToday(node));
	}}>
		<table aria-label="Goals">
			<thead>
				<tr>
					<th class="name"></th>
					{#each shown as s (s.key)}
						<th class="set" colspan={span(s.kind)} data-kind={s.kind} id={`set-${s.key}`}>
							{#if s.kind === 'today'}
								Today
							{:else if s.draft}
								<input
									type="date"
									aria-label={`Date of the ${s.draft.at} goal set`}
									aria-invalid={invalid(`sets.${sentAs(s)}.date`)}
									bind:value={s.draft.form.date}
								/>
								<button
									class="link"
									type="button"
									aria-label={`Delete the ${s.draft.at} goal set`}
									onclick={() => remove(s.draft!)}>Delete</button
								>
							{:else}
								{s.date}
							{/if}
							{#if s.source}<span class="muted source">{s.source}</span>{/if}
						</th>
					{/each}
				</tr>
				<tr>
					<th class="name">Bucket</th>
					{#each shown as s (s.key)}
						{#if s.kind === 'today'}
							<th class="n edge">Actual</th>
						{:else}
							<th class="n edge">Target</th>
							{#if s.kind === 'past'}<th class="n">Actual</th>{/if}
							<th class="n">Gap</th>
						{/if}
					{/each}
				</tr>
			</thead>
			<tbody>
				{#each screen.rows as row, i (i)}
					<tr class={{ tot: row.kind === 'group' || row.kind === 'net_worth' }}>
						<th class={['name', { indented: row.indented }]} scope="row"
							>{row.label}
							{#if row.share}<span class="muted share">{row.share} of net worth</span>{/if}</th
						>
						{#each shown as s (s.key)}
							{const cell = $derived(cellOf(row.cells, s))}
							{#if s.kind !== 'today'}
								<td class="n edge">
									{#if s.draft && row.kind === 'bucket'}
										{const at = $derived(place(s, row.bucket_id))}
										{@render money(
											s.draft.form.buckets[at].target,
											(v) => (s.draft!.form.buckets[at].target = v),
											`${row.label} target, ${s.draft.at}`,
											`sets.${sentAs(s)}.buckets.${row.bucket_id}`
										)}
									{:else if s.draft && row.kind === 'net_worth' && !byBucket(s)}
										{@render money(
											s.draft.form.net_worth_target,
											(v) => (s.draft!.form.net_worth_target = v),
											`Net worth target, ${s.draft.at}`,
											`sets.${sentAs(s)}.net_worth_target`
										)}
									{:else}
										{cell.target}
										{#if cell.target_share}<span class="muted share">{cell.target_share}</span>{/if}
									{/if}
								</td>
							{/if}
							{#if s.kind !== 'future'}
								<td class={['n', { edge: s.kind === 'today', down: negative(cell.amount) }]}>
									{#if s.draft && s.kind === 'past' && row.kind === 'bucket'}
										{const at = $derived(place(s, row.bucket_id))}
										{@render money(
											s.draft.form.buckets[at].actual,
											(v) => (s.draft!.form.buckets[at].actual = v),
											`${row.label} actual, ${s.draft.at}`,
											`sets.${sentAs(s)}.actuals.${row.bucket_id}`,
											cell.amount
										)}
									{:else}
										{cell.amount}
									{/if}
								</td>
							{/if}
							{#if s.kind !== 'today'}
								<td class={['n', gapClass(cell.gap)]}>{cell.gap}</td>
							{/if}
						{/each}
					</tr>
				{/each}
				<tr class="space" aria-hidden="true">
					<td colspan={1 + shown.reduce((n, s) => n + span(s.kind), 0)}></td>
				</tr>
				<tr class="tot">
					<th class="name" scope="row">Yearly income</th>
					{#each shown as s (s.key)}<td class="edge" colspan={span(s.kind)}></td>{/each}
				</tr>
				{#each screen.income as row, i (i)}
					<tr class={{ tot: row.kind === 'total' }}>
						<th class="name wrap" scope="row">{row.label}</th>
						{#each shown as s (s.key)}
							{const cell = $derived(cellOf(row.cells, s))}
							{#if s.kind !== 'today'}
								<td class="n edge">
									{#if s.draft && row.kind === 'rent'}
										{@render money(
											s.draft.form.rent_target,
											(v) => (s.draft!.form.rent_target = v),
											`Net rental income target, ${s.draft.at}`,
											`sets.${sentAs(s)}.rent_target`
										)}
									{:else}
										{cell.target}
									{/if}
								</td>
							{/if}
							{#if s.kind !== 'future'}
								<td class={['n', { edge: s.kind === 'today', down: negative(cell.amount) }]}>
									{#if editing && s.kind === 'today' && row.kind === 'rent'}
										{@render money(
											rentNow,
											(v) => (rentNow = v),
											'Net rental income today',
											'rent_now'
										)}
									{:else if s.draft && row.kind === 'rent'}
										{@render money(
											s.draft.form.rent_actual,
											(v) => (s.draft!.form.rent_actual = v),
											`Net rental income actual, ${s.draft.at}`,
											`sets.${sentAs(s)}.rent_actual`
										)}
									{:else}
										{cell.amount}
									{/if}
								</td>
							{/if}
							{#if s.kind !== 'today'}
								<td class={['n', gapClass(cell.gap)]}>{cell.gap}</td>
							{/if}
						{/each}
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
</div>

<style>
	.tools,
	.add {
		display: flex;
		align-items: center;
		gap: 12px;
		flex-wrap: wrap;
	}
	.tools {
		margin-bottom: 8px;
	}
	.scroll {
		overflow-x: auto;
		position: relative;
	}
	table {
		width: auto;
		min-width: 100%;
	}
	th.set {
		text-align: center;
	}
	/* Each set starts after a line and some room, to tell them apart. */
	th.set,
	td.edge,
	th.edge {
		border-left: 2px solid var(--line);
		padding-left: 32px;
	}
	tr.space td {
		height: 32px;
		border-left: 0;
	}
	td.n {
		white-space: nowrap;
	}
	.name {
		position: sticky;
		left: 0;
		z-index: 1;
		background: var(--bg);
		text-align: left;
		white-space: nowrap;
		font-weight: 400;
	}
	.name.wrap {
		white-space: normal;
		min-width: 200px;
		max-width: 260px;
	}
	thead th.name {
		font-weight: 600;
	}
	tr.tot td,
	tr.tot th {
		background: var(--panel);
		font-weight: 600;
	}
	.indented {
		padding-left: 24px;
	}
	.source,
	.share {
		display: block;
		font-size: 13px;
		font-weight: 400;
	}
	.money {
		position: relative;
		display: inline-block;
	}
	/* The empty alternative keeps the sign out of the field's name. */
	.money::before {
		content: '$';
		content: '$' / '';
		position: absolute;
		left: 8px;
		top: 50%;
		transform: translateY(-50%);
		pointer-events: none;
	}
	.money input {
		width: 7.5em;
		min-height: 0;
		padding-block: 4px;
		padding-right: 8px;
		box-sizing: border-box;
		padding-left: 20px;
		text-align: right;
	}
</style>
