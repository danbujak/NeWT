<script lang="ts">
	import { onMount, tick, untrack } from 'svelte';
	import {
		commands,
		type MilestoneCell,
		type MilestoneColumn,
		type MilestoneEdit,
		type MilestoneRow,
		type MilestonesScreen
	} from './bindings.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { fieldErrors, screenError } from './api.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';
	import Gauge from './Gauge.svelte';

	// The Net worth milestones section of Targets (spec 037): three columns a
	// milestone, edited one at a time. The core works out every amount; this
	// screen only shows them.

	let screen = $state<MilestonesScreen | null>(null);
	let error = $state<string | null>(null);
	let open = $state(false);
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	/** The milestone being edited, or added when `was` is empty. */
	let draft = $state<MilestoneEdit | null>(null);
	let errors = $state<Record<string, string>>({});
	/** Delete was clicked, and waits for a second click. */
	let deleting = $state(false);
	/** True while a write is running, so a double click can't send it twice. */
	let busy = $state(false);
	/** The table as it would be once saved, and the date the edited one has in it. */
	let preview = $state<{ screen: MilestonesScreen; date: string } | null>(null);
	let previewSent = 0;
	/** What Save would send before anything is typed: nothing to work out yet. */
	let untouched: string | null = null;

	const editing = $derived(draft !== null);
	const adding = $derived(draft !== null && draft.was === '');
	holdCurrency(() => editing);

	onMount(load);
	onDataChanged(load);

	async function load() {
		const mine = ++sent;
		try {
			const next = await commands.milestonesScreen();
			if (mine !== sent) return;
			// A table being edited stays up, so nothing typed is lost.
			if (draft && next.missing_rate) {
				error = next.missing_rate;
				return;
			}
			screen = next;
			error = null;
		} catch (e) {
			if (mine !== sent) return;
			if (!draft) screen = null;
			error = screenError(e).message;
		}
	}

	async function start(column?: MilestoneColumn) {
		if (!screen) return;
		draft = {
			was: column?.date ?? '',
			date: column?.date ?? '',
			net_worth: column?.net_worth ?? '',
			notes: column?.notes ?? '',
			currency: screen.currency,
			shown_net_worth: column?.net_worth ?? ''
		};
		errors = {};
		deleting = false;
		clearPreview();
		untouched = JSON.stringify($state.snapshot(draft));
		if (!column) {
			await tick();
			document.getElementById('new-date')?.focus();
		}
	}

	function stop() {
		draft = null;
		errors = {};
		deleting = false;
		clearPreview();
	}

	function clearPreview() {
		previewSent++;
		preview = null;
	}

	/** Asks the core for the figures as typed. A half-typed one keeps the last. */
	async function recheck(edit: MilestoneEdit) {
		const mine = ++previewSent;
		try {
			const next = await commands.previewMilestone(edit);
			// Without a rate there are no rows, which would take the fields away.
			if (mine === previewSent && !next.missing_rate) preview = { screen: next, date: edit.date };
		} catch {
			// Save says what is wrong.
		}
	}

	$effect(() => {
		if (!draft || !draft.was) return;
		// A reload while editing needs new figures too.
		void screen;
		const typed = $state.snapshot(draft);
		if (JSON.stringify(typed) === untouched) return;
		// Once something is typed, going back to it needs working out too.
		untouched = null;
		untrack(() => recheck(typed));
	});

	async function write(action: () => Promise<unknown>) {
		if (busy) return;
		busy = true;
		try {
			await action();
			stop();
			await load();
		} catch (e) {
			deleting = false;
			errors = fieldErrors(e);
		} finally {
			busy = false;
		}
	}

	function save(event?: SubmitEvent) {
		event?.preventDefault();
		if (!draft) return;
		const edit = $state.snapshot(draft);
		write(() => commands.saveMilestone(edit));
	}

	const remove = () => {
		const date = draft!.was;
		write(() => commands.deleteMilestone(date));
	};

	/** The table to read figures from. */
	const live = $derived(preview?.screen ?? screen);
	const isDraft = (c: MilestoneColumn) => draft?.was === c.date;
	/** A column as `live` has it, and its place there (-1 when it has none). */
	const liveIndex = (c: MilestoneColumn) => {
		const date = isDraft(c) && preview ? preview.date : c.date;
		return live?.columns.findIndex((o) => o.date === date) ?? -1;
	};
	const liveColumn = (c: MilestoneColumn) => live?.columns[liveIndex(c)] ?? c;
	const empty: MilestoneCell = { target: '', actual: '', gap: '', gauge: null, estimated: false, target_estimated: false };
	const estimated = $derived(live?.rows.some((r) => r.cells.some((c) => c.estimated || c.target_estimated)) ?? false);
	/** An estimated figure reads "≈ 1,200". */
	const figure = (text: string, estimated: boolean) => (estimated && text ? `≈ ${text}` : text);
	const cellOf = (row: MilestoneRow, c: MilestoneColumn) => row.cells[liveIndex(c)] ?? empty;

	const columns = $derived(screen?.columns ?? []);
	const noted = $derived(columns.some((c) => c.notes || isDraft(c)));

	// Over a milestone's target is beating it, so it is green (unlike Allocation,
	// where it means there is something to sell).
	const STATUS_CLASS = { far: 'down', near: 'near', on: 'up', over: 'up' } as const;
	/** Coloured only where it matters: the next milestone's classes, and what a
	 * passed one reached. */
	function gapClass(row: MilestoneRow, c: MilestoneColumn, cell: MilestoneCell) {
		if (!cell.gap) return '';
		if (cell.gauge) return ['gapped', STATUS_CLASS[cell.gauge.status]];
		if (row.kind === 'net_worth') {
			if (!cell.gap.startsWith('-')) return 'up';
			if (c.kind === 'past') return 'down';
			if (c.kind === 'next') return '';
		}
		return 'quiet';
	}

	/** The closed section's line. */
	const next = $derived.by(() => {
		const at = screen?.columns.findIndex((c) => c.kind === 'next') ?? -1;
		if (!screen || at < 0) return '';
		const worth = screen.rows.find((r) => r.kind === 'net_worth')?.cells[at]?.target;
		return `Next: ${screen.columns[at].date}${worth ? `, net worth ${worth}` : ''}`;
	});

	/** Opens with the next milestone beside the row names, so it and what has
	 * passed are in view. Later ones are to the left. */
	function showNext(node: HTMLElement) {
		const column = node.querySelector<HTMLElement>('th.set.next');
		const names = node.querySelector<HTMLElement>('th.name');
		if (column && names) node.scrollLeft = column.offsetLeft - names.offsetWidth - 16;
	}

	const negative = (text: string) => text.startsWith('-');
	const invalid = (field: string) => (errors[field] ? 'true' : undefined);
</script>

{#snippet netWorth(label: string, hint: string)}
	<span class="money">
		<input
			type="text"
			inputmode="decimal"
			aria-label={label}
			aria-invalid={invalid('net_worth')}
			placeholder={hint}
			bind:value={draft!.net_worth}
		/>
	</span>
{/snippet}

<!-- The room that sets one milestone's columns apart from the next. -->
{#snippet space(tag: 'td' | 'th')}
	<svelte:element this={tag} class="between" aria-hidden="true"></svelte:element>
{/snippet}

<section class="card section" aria-label="Net worth milestones">
	<div class="head">
		<button
			class="title"
			type="button"
			aria-expanded={open}
			disabled={editing}
			onclick={() => (open = !open)}
			><span aria-hidden="true">{open ? '▾' : '▸'}</span><span
				>Net worth milestones<small>A date and a net worth</small></span
			></button
		>
		<span class="muted">{next}</span>
	</div>

	{#if error}<p class="alert" role="alert">{error}</p>{/if}

	{#if open}
		{#if screen?.missing_rate}
			<p class="alert" role="alert">{screen.missing_rate}</p>
		{:else if screen}
			{#if adding}
				<form class="add" onsubmit={save} aria-label="Add a milestone">
					<label
						>Date <input
							id="new-date"
							type="date"
							aria-invalid={invalid('date')}
							bind:value={draft!.date}
						/></label
					>
					<span>Net worth {@render netWorth('Net worth', '')}</span>
					<label>Note <input type="text" bind:value={draft!.notes} /></label>
					<button class="btn pri" type="submit" disabled={busy}>Save</button>
					<button class="btn cancel" type="button" disabled={busy} onclick={stop}>Cancel</button>
				</form>
			{:else}
				<div class="tools">
					<button class="btn" type="button" disabled={editing} onclick={() => start()}
						>Add milestone</button
					>
					<span class="muted">{screen.currency}</span>
				</div>
			{/if}
			{#each Object.entries(errors) as [field, message] (field)}
				<p class="err" role="alert">
					{field === 'net_worth' ? 'Net worth: ' : field === 'date' ? 'Date: ' : ''}{message}
				</p>
			{/each}
			{#if !screen.has_targets}
				<p class="note">No targets set on <a href="/allocation">Allocation</a>.</p>
			{/if}

			{#if columns.length === 0}
				<p class="muted">No milestones yet.</p>
			{:else}
				<div class="scroll" {@attach (node: HTMLElement) => untrack(() => showNext(node))}>
					<table aria-label="Net worth milestones">
						<thead>
							<tr>
								<th class="name"></th>
								{#each columns as c (c.date)}
									{const shown = $derived(liveColumn(c))}
									{@render space('th')}
									<th class={['set', c.kind]} colspan="3">
										<span class="top-line">
											{#if isDraft(c)}
												<input
													type="date"
													aria-label={`Date of the ${c.date} milestone`}
													aria-invalid={invalid('date')}
													bind:value={draft!.date}
												/>
											{:else}
												<span class="date">{c.date}</span>
											{/if}
											<strong class="goal">{shown.target}</strong>
											{#if !isDraft(c)}
												<button
													class="btn edit"
													type="button"
													disabled={editing}
													aria-label={`Edit the ${c.date} milestone`}
													onclick={() => start(c)}>Edit</button
												>
											{/if}
										</span>
										<span class="progress" aria-hidden="true"
											><i style="--p:{shown.progress ?? 0}"></i></span
										>
										<span class="reached-line">
											<span>{shown.headline}</span>
											<span>{shown.change}</span>
										</span>
										{#if isDraft(c)}
											<span class="buttons">
											{#if deleting}
												<span
													>Delete this milestone{c.has_typed_targets
														? ' and its typed targets'
														: ''}?</span
												>
												<button class="btn danger" type="button" disabled={busy} onclick={remove}
													>Delete</button
												>
												<button class="btn cancel" type="button" onclick={() => (deleting = false)}
													>Keep</button
												>
											{:else}
												<button class="btn pri" type="button" disabled={busy} onclick={() => save()}
													>Save</button
												>
												<button class="btn cancel" type="button" disabled={busy} onclick={stop}
													>Cancel</button
												>
												<button
													class="btn danger"
													type="button"
													aria-label={`Delete the ${c.date} milestone`}
													onclick={() => (deleting = true)}>Delete</button
												>
											{/if}
											</span>
										{/if}
									</th>
								{/each}
							</tr>
							<tr>
								<th class="name"></th>
								{#each columns as c (c.date)}
									{@render space('th')}
									<th class={['n', 'edge', c.kind]}>Target</th>
									<th class={['n', c.kind]} title={liveColumn(c).source || null}>Actual</th>
									<th class={['n', c.kind]}>Gap</th>
								{/each}
							</tr>
						</thead>
						<tbody>
							{#each live?.rows ?? [] as row (row.id)}
								<tr class={{ tot: row.kind === 'net_worth' }}>
									<th class={['name', row.kind]} scope="row"
										>{row.label}
										{#if row.share}<span class="muted share">{row.share}</span>{/if}</th
									>
									{#each columns as c (c.date)}
										{const cell = $derived(cellOf(row, c))}
										{@render space('td')}
										<td class={['n', 'edge', c.kind]}>
											{#if isDraft(c) && row.kind === 'net_worth'}
												{@render netWorth(`Net worth target, ${c.date}`, c.bucket_sum)}
											{:else}
												{figure(cell.target, cell.target_estimated)}
											{/if}
										</td>
										<td class={['n', c.kind, { down: negative(cell.actual) }]}
											>{figure(cell.actual, cell.estimated)}</td
										>
										<td class={['n', c.kind, gapClass(row, c, cell)]}>
											{#if cell.gauge}
												<span class="gauge"><Gauge gauge={cell.gauge} overIsGood /></span>
											{/if}
											{#if cell.gauge}
												<span class="amount">{figure(cell.gap, cell.estimated)}</span>
											{:else}
												{figure(cell.gap, cell.estimated)}
											{/if}
										</td>
									{/each}
								</tr>
							{/each}
							{#if noted}
								<tr class="notes">
									<th class="name" scope="row">Note</th>
									{#each columns as c (c.date)}
										{@render space('td')}
										<td class={['edge', c.kind]} colspan="3">
											{#if isDraft(c)}
												<textarea rows="2" aria-label={`Note, ${c.date}`} bind:value={draft!.notes}
												></textarea>
											{:else}
												<span class="text">{c.notes}</span>
											{/if}
										</td>
									{/each}
								</tr>
							{/if}
						</tbody>
					</table>
				</div>
			{/if}

			{#if estimated}
				<p class="muted">≈ Estimate</p>
			{/if}

			{#if screen.earlier}
				<details class="earlier">
					<summary>Earlier typed targets <span class="muted">Read only</span></summary>
					{#if screen.earlier.rent_now}
						<p class="muted">Net rental income today: {screen.earlier.rent_now}</p>
					{/if}
					{#if screen.earlier.dates.length > 0}
						<div class="scroll">
							<table aria-label="Earlier typed targets">
								<thead>
									<tr>
										<th class="name"></th>
										{#each screen.earlier.dates as date (date)}
											<th class="n edge" colspan="2">{date}</th>
										{/each}
									</tr>
									<tr>
										<th class="name"></th>
										{#each screen.earlier.dates as date (date)}
											<th class="n edge">Target</th>
											<th class="n">Actual</th>
										{/each}
									</tr>
								</thead>
								<tbody>
									{#each screen.earlier.rows as row, i (i)}
										<tr class={{ tot: row.heading }}>
											<th class="name" scope="row">{row.label}</th>
											{#if row.heading}
												<td colspan={screen.earlier.dates.length * 2}></td>
											{:else}
												{#each row.cells as cell, j (j)}
													<td class="n edge">{cell.target}</td>
													<td class="n">{cell.actual}</td>
												{/each}
											{/if}
										</tr>
									{/each}
								</tbody>
							</table>
						</div>
					{/if}
				</details>
			{/if}
		{:else if !error}
			<p class="muted">Loading…</p>
		{/if}
	{/if}
</section>

<style>
	.card {
		margin-bottom: 12px;
	}
	.head,
	.tools,
	.add {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 12px;
	}
	.head {
		gap: 16px;
	}
	.head:not(:last-child),
	.tools,
	.add {
		margin-bottom: 12px;
	}
	.title {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		min-width: 220px;
		border: 0;
		background: none;
		padding: 0;
		font-size: 19px;
		font-weight: 700;
		text-align: left;
		cursor: pointer;
	}
	.title small {
		display: block;
		font-size: 13px;
		font-weight: 400;
		color: var(--ink2);
	}
	.scroll {
		overflow-x: auto;
		position: relative;
	}
	/* Separate borders, so each milestone's columns can be a box of their own. */
	table {
		width: auto;
		min-width: 100%;
		border-collapse: separate;
		border-spacing: 0;
		--past: light-dark(
			color-mix(in srgb, var(--ink2) 9%, var(--bg)),
			color-mix(in srgb, var(--ink2) 6%, var(--bg))
		);
		--edge: color-mix(in srgb, var(--ink2) 55%, var(--bg));
	}
	th.set {
		text-align: left;
		padding: 10px 14px;
		vertical-align: top;
		background: var(--panel);
		color: var(--ink);
		font-size: 16px;
		font-weight: 700;
		border-top: 2px solid var(--edge);
		border-radius: 12px 12px 0 0;
	}
	th.set.past {
		background: var(--past);
		color: var(--ink2);
	}
	th.set.next {
		background: var(--pri-bg);
		color: var(--pri-ink);
	}
	/* Passed milestones are greyed a little; the next one stands out. */
	thead th.past,
	tbody td.past {
		background: var(--past);
	}
	thead th.next:not(.set),
	tbody td.next {
		background: color-mix(in srgb, var(--accent) 9%, var(--bg));
	}
	th.set,
	th.edge,
	td.edge {
		border-left: 2px solid var(--edge);
	}
	th.set,
	table[aria-label='Net worth milestones'] thead tr:last-child th:not(.name):has(+ .between),
	table[aria-label='Net worth milestones'] thead tr:last-child th:last-child,
	tbody td:not(.name):has(+ .between),
	tbody td:last-child {
		border-right: 2px solid var(--edge);
	}
	tbody tr:last-child td {
		border-bottom: 2px solid var(--edge);
	}
	.between,
	tbody tr:last-child td.between {
		width: 16px;
		min-width: 16px;
		padding: 0;
		border: 0;
		background: none;
	}
	/* Every heading is the same three lines. */
	.top-line {
		display: flex;
		align-items: baseline;
		gap: 12px;
		white-space: nowrap;
	}
	.date {
		font-size: 14px;
		font-weight: 600;
	}
	.goal {
		color: var(--ink);
		font-size: 22px;
	}
	.edit {
		margin-left: auto;
		align-self: center;
		min-height: 28px;
		padding: 2px 10px;
		font-size: 13px;
	}
	.progress {
		display: block;
		height: 6px;
		margin: 8px 0 6px;
		border-radius: 3px;
		background: var(--line);
		overflow: hidden;
	}
	.progress i {
		display: block;
		height: 100%;
		width: calc(var(--p) * 100%);
		background: var(--up);
	}
	.reached-line {
		display: flex;
		justify-content: space-between;
		gap: 16px;
		min-height: 1.4em;
		white-space: nowrap;
		font-size: 13px;
		font-weight: 400;
	}
	.share {
		font-size: 13px;
		font-weight: 400;
		margin-left: 6px;
	}
	.buttons {
		display: flex;
		justify-content: flex-end;
		align-items: center;
		flex-wrap: wrap;
		gap: 8px;
		margin-top: 6px;
		font-size: 14px;
		font-weight: 500;
		color: var(--ink);
	}
	th.set.next .buttons span {
		color: var(--pri-ink);
	}
	.buttons .btn {
		min-height: 32px;
		padding: 3px 12px;
	}
	td.n {
		white-space: nowrap;
	}
	td.gapped {
		font-weight: 600;
	}
	td.near {
		color: var(--warn);
	}
	td.quiet {
		color: var(--ink2);
	}
	/* The bar's full run: half as much again past the target. */
	.gauge {
		display: inline-block;
		width: 135px;
		margin-right: 12px;
		text-align: left;
		vertical-align: middle;
	}
	/* One width, so the bars line up. */
	.amount {
		display: inline-block;
		min-width: 6em;
	}
	.name {
		position: sticky;
		left: 0;
		z-index: 1;
		background: var(--bg);
		text-align: left;
		white-space: nowrap;
		color: var(--ink);
		font-size: 14px;
		font-weight: 600;
	}
	.name.part {
		padding-left: 24px;
		font-weight: 400;
	}
	tr.tot td:not(.between),
	tr.tot th:not(.between) {
		background: var(--panel);
		font-weight: 600;
	}
	tr.tot td.next:not(.between) {
		background: color-mix(in srgb, var(--accent) 18%, var(--bg));
	}
	/* The note wraps within its milestone rather than widening it. */
	.notes .text {
		display: block;
		width: 0;
		min-width: 100%;
		white-space: pre-wrap;
		font-size: 14px;
	}
	textarea {
		width: 100%;
	}
	.add label {
		display: inline-flex;
		align-items: center;
		gap: 6px;
	}
	.earlier {
		margin-top: 16px;
	}
	.earlier summary {
		cursor: pointer;
		font-weight: 600;
		margin-bottom: 8px;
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
		color: var(--ink2);
	}
	.money input {
		width: 140px;
		padding-left: 20px;
		text-align: right;
	}
</style>
