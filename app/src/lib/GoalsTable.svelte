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

	// The goals table (spec 029): every goal set as a column, each edited in place
	// on its own. The core checks and adds up every figure.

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

	/** The goal set being edited. Only one column is edited at a time. */
	let draft = $state<Draft | null>(null);
	/** Today's column is being edited. */
	let today = $state(false);
	/** Delete was clicked, and waits for a second click. */
	let deleting = $state(false);
	let rentNow = $state('');
	/** What editing started from: a figure left like this stays as stored. */
	let was: { sets: SetForm[]; rent: string; currency: string } = { sets: [], rent: '', currency: '' };
	let errors = $state<Record<string, string>>({});
	/** The table as it would be once saved, and the date the edited set had then. */
	let preview = $state<{ screen: GoalsScreen; date: string } | null>(null);
	/** Counts the previews asked for, so an answer to an older one is ignored. */
	let previewSent = 0;
	/** What Save would send before anything is typed: nothing to work out yet. */
	let untouched: string | null = null;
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

	/** Starts editing one column: a goal set, or today's. */
	function start(next: Draft | null) {
		draft = next;
		adding = false;
		addError = null;
		today = !next;
		deleting = false;
		rentNow = screen.rent_now;
		was = $state.snapshot({ sets: screen.sets, rent: screen.rent_now, currency: screen.currency });
		errors = {};
		clearPreview();
		untouched = JSON.stringify(sending());
		editing = true;
	}

	function edit(date: string) {
		const found = screen.sets.find((s) => s.date === date);
		if (found) start({ key: found.was, at: found.date, form: formFor(found.was, found.date, found) });
	}

	function stop() {
		draft = null;
		today = false;
		deleting = false;
		editing = false;
		errors = {};
		clearPreview();
	}

	async function add(event: SubmitEvent) {
		event.preventDefault();
		if (editing || locked) return;
		if (!newDate) {
			addError = 'Pick a date';
			return;
		}
		if (screen.sets.some((s) => s.date === newDate)) {
			addError = `There is already a milestone for ${newDate}`;
			return;
		}
		const key = `new-${++made}`;
		start({ key, at: newDate, form: formFor('', newDate) });
		newDate = '';
		await tick();
		document.getElementById(`set-${key}`)?.scrollIntoView?.({ block: 'nearest', inline: 'center' });
	}

	function clearPreview() {
		previewSent++;
		preview = null;
	}

	/** What Save sends: the column being edited, or its set's deletion. */
	const sending = (remove = false) =>
		$state.snapshot({
			sets: draft && !remove ? [draft.form] : [],
			deleted: draft && remove ? [draft.form.was] : [],
			rent_now: today ? rentNow : was.rent,
			currency: was.currency,
			shown: was.sets,
			shown_rent: was.rent
		});

	/** Asks the core for the figures as typed. A half-typed one keeps the last. */
	async function recheck(typed: ReturnType<typeof sending>) {
		const mine = ++previewSent;
		try {
			const next = await commands.previewGoals(typed);
			if (mine === previewSent) preview = { screen: next, date: typed.sets[0]?.date ?? '' };
		} catch {
			// Save says what is wrong.
		}
	}

	$effect(() => {
		if (!draft && !today) return;
		// A reload while editing needs new figures too.
		void screen;
		const typed = sending();
		if (JSON.stringify(typed) === untouched) return;
		// Once something is typed, going back to it needs working out too.
		untouched = null;
		untrack(() => recheck(typed));
	});

	/** The table to read figures from. */
	const live = $derived(preview?.screen ?? screen);
	/** A column's place in `live`, or -1 when it has none there. */
	const liveIndex = (s: Shown) => {
		const date = s.draft ? (preview?.date ?? s.draft.at) : s.date;
		return live.columns.findIndex((c) =>
			s.kind === 'today' ? c.kind === 'today' : c.kind !== 'today' && c.date === date
		);
	};

	/** Writes the column being edited, or deletes its set. Others are left alone. */
	async function write(remove = false) {
		if (busy) return;
		busy = true;
		try {
			await commands.saveGoals(sending(remove));
			await onchange();
			stop();
		} catch (e) {
			deleting = false;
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
		const columns = screen.columns.map((c, i) => {
			const own = c.kind !== 'today' && c.date === draft?.form.was ? draft : null;
			return own ? { ...of(c, i, own), key: own.key } : of(c, i, null);
		});
		// A new set, or one that a reload no longer has, still needs its column.
		if (draft && !columns.some((c) => c.draft)) {
			const at = draft.at;
			const kind = at < screen.today ? 'past' : 'future';
			// The columns run from the newest date to the oldest.
			// A set dated today is still to come, so it goes before Today.
			const found = columns.findIndex((c) =>
				c.kind === 'today' ? kind === 'future' : c.date < at
			);
			columns.splice(found < 0 ? columns.length : found, 0, {
				key: draft.key,
				kind,
				date: at,
				source: '',
				index: -1,
				draft
			});
		}
		return columns;
	});

	/** The earliest goal set dated today or later. The columns run newest first. */
	const next = $derived(shown.findLast((s) => s.kind === 'future')?.key);
	/** How a column is shaded: passed, today and next, or as it is. */
	const tone = (s: Shown) =>
		s.kind === 'past' ? 'past' : s.kind === 'today' || s.key === next ? 'now' : '';

	const span = (kind: GoalColumnKind) => (kind === 'past' ? 3 : kind === 'today' ? 1 : 2);
	const negative = (text: string) => text.startsWith('-');
	const gapClass = (text: string) => text && (negative(text) ? 'down' : 'up');
	const empty: GoalCell = { target: '', amount: '', gap: '' };
	const cellOf = (cells: GoalCell[], s: Shown) => cells[liveIndex(s)] ?? empty;
	/** A bucket's stored or snapshot actual, not what is being typed. */
	const savedAmount = (bucket: string, s: Shown) =>
		screen.rows.find((r) => r.bucket_id === bucket)?.cells[s.index]?.amount ?? '';
	/** Where a set's figure for a bucket is in its form. */
	const place = (s: Shown, id: string) => s.draft!.form.buckets.findIndex((b) => b.bucket_id === id);
	const invalid = (field: string) => (errors[field] ? 'true' : undefined);
	const byBucket = (s: Shown) => s.draft!.form.buckets.some((b) => b.target.trim() !== '');

	/** Each refusal, naming the set and field it is about. */
	const refusals = $derived(
		Object.entries(errors).map(([field, message]) => {
			const [, i, what, id] = /^sets\.(\d+)\.(\w+)(?:\.(.+))?$/.exec(field) ?? [];
			const set = i === undefined ? null : draft;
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

<!-- The room that sets one date's columns apart from the next. -->
{#snippet space(tag: 'td' | 'th')}
	<svelte:element this={tag} class="between" aria-hidden="true"></svelte:element>
{/snippet}

<div class="card">
	<div class="tools">
		{#if adding}
			<form class="add" onsubmit={add} aria-label="Add a milestone">
				<label>Date <input type="date" bind:value={newDate} /></label>
				<button class="btn pri" type="submit">Add</button>
				<button class="btn" type="button" onclick={() => (adding = false)}>Close</button>
			</form>
		{:else}
			<button
				class="btn"
				type="button"
				disabled={locked || editing}
				onclick={() => (adding = true)}
				>Add milestone</button
			>
		{/if}
		<span class="muted">{screen.currency}</span>
	</div>
	{#if addError && adding}<p class="err" role="alert">{addError}</p>{/if}
	{#each refusals as refusal, i (i)}<p class="err" role="alert">{refusal}</p>{/each}
	{#if screen.sets.length === 0 && !editing}<p class="muted">No milestones yet.</p>{/if}

	<div class="scroll" {@attach (node: HTMLElement) => {
		scroller = node;
		untrack(() => showToday(node));
	}}>
		<table aria-label="Milestones">
			<thead>
				<tr>
					<th class="name"></th>
					{#each shown as s (s.key)}
						{@render space('th')}
						<th class={['set', tone(s)]} colspan={span(s.kind)} data-kind={s.kind} id={`set-${s.key}`}>
							{#if s.kind === 'today'}
								Today
							{:else if s.draft}
								<input
									type="date"
									aria-label={`Date of the ${s.draft.at} milestone`}
									aria-invalid={invalid('sets.0.date')}
									bind:value={s.draft.form.date}
								/>
							{:else}
								{s.date}
							{/if}
							{#if s.source}<span class="muted source">{s.source}</span>{/if}
							<span class="buttons">
								{#if s.kind === 'today' ? today : s.draft}
									{#if deleting}
										<span>Delete this milestone?</span>
										<button
											class="btn danger"
											type="button"
											disabled={busy}
											onclick={() => write(true)}>Delete</button
										>
										<button class="btn cancel" type="button" onclick={() => (deleting = false)}>Keep</button>
									{:else}
										<button class="btn pri" type="button" disabled={busy} onclick={() => write()}
											>Save</button
										>
										<button class="btn cancel" type="button" disabled={busy} onclick={stop}>Cancel</button>
										{#if s.draft?.form.was}
											<button
												class="btn danger"
												type="button"
												aria-label={`Delete the ${s.draft.at} milestone`}
												onclick={() => (deleting = true)}>Delete</button
											>
										{/if}
									{/if}
								{:else}
									<button
										class="btn"
										type="button"
										disabled={locked || editing}
										aria-label={s.kind === 'today' ? 'Edit today' : `Edit the ${s.date} milestone`}
										onclick={() => (s.kind === 'today' ? start(null) : edit(s.date))}>Edit</button
									>
								{/if}
							</span>
						</th>
					{/each}
				</tr>
				<tr>
					<th class="name">Bucket</th>
					{#each shown as s (s.key)}
						{@render space('th')}
						{#if s.kind === 'today'}
							<th class={['n', 'edge', tone(s)]}>Actual</th>
						{:else}
							<th class={['n', 'edge', tone(s)]}>Target</th>
							{#if s.kind === 'past'}<th class={['n', tone(s)]}>Actual</th>{/if}
							<th class={['n', tone(s)]}>Gap</th>
						{/if}
					{/each}
				</tr>
			</thead>
			<tbody>
				{#each live.rows as row, i (i)}
					<tr class={{ tot: row.kind === 'group' || row.kind === 'net_worth' }}>
						<th class={['name', { indented: row.indented }]} scope="row"
							>{row.label}
							{#if row.share}<span class="muted share">{row.share} of net worth</span>{/if}</th
						>
						{#each shown as s (s.key)}
							{const cell = $derived(cellOf(row.cells, s))}
							{@render space('td')}
							{#if s.kind !== 'today'}
								<td class={['n', 'edge', tone(s)]}>
									{#if s.draft && row.kind === 'bucket'}
										{const at = $derived(place(s, row.bucket_id))}
										{@render money(
											s.draft.form.buckets[at].target,
											(v) => (s.draft!.form.buckets[at].target = v),
											`${row.label} target, ${s.draft.at}`,
											`sets.0.buckets.${row.bucket_id}`
										)}
									{:else if s.draft && row.kind === 'net_worth' && !byBucket(s)}
										{@render money(
											s.draft.form.net_worth_target,
											(v) => (s.draft!.form.net_worth_target = v),
											`Net worth target, ${s.draft.at}`,
											`sets.0.net_worth_target`
										)}
									{:else}
										{cell.target}
										{#if cell.target_share}<span class="muted share">{cell.target_share}</span>{/if}
									{/if}
								</td>
							{/if}
							{#if s.kind !== 'future'}
								<td class={['n', tone(s), { edge: s.kind === 'today', down: negative(cell.amount) }]}>
									{#if s.draft && s.kind === 'past' && row.kind === 'bucket'}
										{const at = $derived(place(s, row.bucket_id))}
										{@render money(
											s.draft.form.buckets[at].actual,
											(v) => (s.draft!.form.buckets[at].actual = v),
											`${row.label} actual, ${s.draft.at}`,
											`sets.0.actuals.${row.bucket_id}`,
											savedAmount(row.bucket_id, s)
										)}
									{:else}
										{cell.amount}
									{/if}
								</td>
							{/if}
							{#if s.kind !== 'today'}
								<td class={['n', tone(s), gapClass(cell.gap)]}>{cell.gap}</td>
							{/if}
						{/each}
					</tr>
				{/each}
				<tr class="space" aria-hidden="true">
					<td class="name"></td>
					{#each shown as s (s.key)}
						{@render space('td')}
						<td class={['edge', tone(s)]} colspan={span(s.kind)}></td>
					{/each}
				</tr>
				<tr class="tot">
					<th class="name" scope="row">Yearly income</th>
					{#each shown as s (s.key)}
						{@render space('td')}
						<td class={['edge', tone(s)]} colspan={span(s.kind)}></td>
					{/each}
				</tr>
				{#each live.income as row, i (i)}
					<tr class={{ tot: row.kind === 'total' }}>
						<th class="name wrap" scope="row">{row.label}</th>
						{#each shown as s (s.key)}
							{const cell = $derived(cellOf(row.cells, s))}
							{@render space('td')}
							{#if s.kind !== 'today'}
								<td class={['n', 'edge', tone(s)]}>
									{#if s.draft && row.kind === 'rent'}
										{@render money(
											s.draft.form.rent_target,
											(v) => (s.draft!.form.rent_target = v),
											`Net rental income target, ${s.draft.at}`,
											`sets.0.rent_target`
										)}
									{:else}
										{cell.target}
									{/if}
								</td>
							{/if}
							{#if s.kind !== 'future'}
								<td class={['n', tone(s), { edge: s.kind === 'today', down: negative(cell.amount) }]}>
									{#if today && s.kind === 'today' && row.kind === 'rent'}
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
											`sets.0.rent_actual`
										)}
									{:else}
										{cell.amount}
									{/if}
								</td>
							{/if}
							{#if s.kind !== 'today'}
								<td class={['n', tone(s), gapClass(cell.gap)]}>{cell.gap}</td>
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
	/* Separate borders, so each date's columns can be a box of their own. */
	table {
		width: auto;
		min-width: 100%;
		border-collapse: separate;
		border-spacing: 0;
	}
	th.set {
		text-align: center;
		vertical-align: top;
		background: var(--panel);
		color: var(--ink);
		font-size: 16px;
		font-weight: 700;
		border-top: 2px solid var(--edge);
		border-radius: 12px 12px 0 0;
	}
	table {
		--past: light-dark(
			color-mix(in srgb, var(--ink2) 9%, var(--bg)),
			color-mix(in srgb, var(--ink2) 6%, var(--bg))
		);
		--past-strong: light-dark(
			color-mix(in srgb, var(--ink2) 15%, var(--bg)),
			color-mix(in srgb, var(--ink2) 11%, var(--bg))
		);
		--edge: color-mix(in srgb, var(--ink2) 55%, var(--bg));
	}
	/* The box around one date: its left and right sides, and the bottom. */
	th.set,
	th.edge,
	td.edge {
		border-left: 2px solid var(--edge);
	}
	th.set,
	thead tr:last-child th:not(.name):has(+ .between),
	thead tr:last-child th:last-child,
	tbody td:not(.name):has(+ .between),
	tbody td:last-child {
		border-right: 2px solid var(--edge);
	}
	tbody tr:last-child td {
		border-bottom: 2px solid var(--edge);
	}
	tbody tr:last-child td.edge {
		border-bottom-left-radius: 12px;
	}
	tbody tr:last-child td:not(.name):has(+ .between),
	tbody tr:last-child td:last-child {
		border-bottom-right-radius: 12px;
	}
	.between,
	tbody tr:last-child td.between {
		width: 20px;
		min-width: 20px;
		padding: 0;
		border: 0;
		background: none;
	}
	/* Passed dates are greyed a little; today and the next date stand out. */
	thead th.past,
	tbody td.past {
		background: var(--past);
	}
	tbody td.past:not(.up, .down) {
		color: color-mix(in srgb, var(--ink) 45%, var(--ink2));
	}
	thead th.set.past,
	tbody tr.tot td.past:not(.between) {
		background: var(--past-strong);
	}
	thead th.set.past {
		color: var(--ink2);
	}
	thead th.now,
	tbody td.now {
		--edge: var(--accent);
		background: color-mix(in srgb, var(--accent) 7%, var(--bg));
	}
	tbody tr.tot td.now:not(.between) {
		background: color-mix(in srgb, var(--accent) 14%, var(--bg));
	}
	thead th.set.now {
		background: var(--pri-bg);
		color: var(--pri-ink);
	}
	tr.space td {
		height: 32px;
	}
	.buttons {
		display: flex;
		justify-content: center;
		align-items: center;
		flex-wrap: wrap;
		gap: 8px;
		margin-top: 6px;
		font-size: 14px;
		font-weight: 500;
	}
	.buttons .btn {
		min-height: 32px;
		padding: 3px 12px;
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
	tr.tot td:not(.between),
	tr.tot th:not(.between) {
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
