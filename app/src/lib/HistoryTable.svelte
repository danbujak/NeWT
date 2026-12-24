<script lang="ts">
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { commands, type DeleteCheck, type HistoryScreen } from './bindings.ts';
	import { screenError } from './api.ts';

	// The History screen (spec 028): every balance entry of every account, a
	// column per account and a row per date. Select entries and delete them in
	// one go, with Undo. Closed accounts are hidden until asked for. Every other
	// rule is in the core.

	let screen = $state<HistoryScreen | null>(null);
	let loadError = $state<string | null>(null);
	let error = $state<string | null>(null);
	let selected = $state<string[]>([]);
	/** The worked-out consequences of deleting the selection, while confirming. */
	let check = $state<DeleteCheck | null>(null);
	/** The IDs just deleted, for Undo. */
	let undo = $state<string[] | null>(null);
	let showClosed = $state(false);
	/** The net worth column sticks just right of the date column. */
	let dateWidth = $state(0);
	let dateHeader = $state<HTMLElement>();

	// A change's mark and, for screen readers, what the mark says.
	const ICONS = { up: '▲', down: '▼', same: '=' };
	const WORDS = { up: 'up', down: 'down', same: 'no change' };

	/** Only the latest request may update the screen. */
	let latest = 0;

	load();

	// Entries may be gone and a delete warning out of date (the sidebar's panel).
	onDataChanged(async () => {
		check = null;
		await load();
		dropUnshown();
	});

	async function load() {
		const mine = ++latest;
		try {
			const next = await commands.historyScreen(await commands.dashboardCurrency());
			if (mine !== latest) return;
			screen = next;
			loadError = null;
		} catch (e) {
			const err = screenError(e);
			loadError = err.message;
		}
	}

	// The columns on screen, and the dates that have an entry in one of them.
	const columns = $derived(
		screen?.accounts
			.map((account, at) => ({ account, at }))
			.filter(({ account }) => showClosed || !account.closed) ?? []
	);
	const rows = $derived(
		screen?.rows
			.map((row) => ({
				date: row.date,
				snapshot: row.snapshot,
				netWorth: row.net_worth,
				// The charts draw these dates only (spec 011); the others can be
				// a half-entered check-in, so their totals are lighter.
				settled: row.snapshot || row.date === screen?.today,
				cells: columns.map(({ at }) => row.cells[at])
			}))
			.filter((row) => row.cells.some((c) => c.length > 0)) ?? []
	);

	// The date column is as wide as its widest row, so measure it once drawn.
	$effect(() => {
		if (rows.length > 0 && dateHeader) dateWidth = dateHeader.offsetWidth;
	});

	// Worked out once per load or selection, not per checkbox: the table holds
	// all of history, so it can be thousands of cells. Only entries on screen can
	// be selected.
	const picked = $derived(new Set(selected));
	const rowIds = $derived(rows.map((r) => r.cells.flat().map((c) => c.entry_id)));
	const columnIds = $derived(
		columns.map((_, col) => rows.flatMap((r) => r.cells[col].map((c) => c.entry_id)))
	);
	const rowState = $derived(rowIds.map(sel));
	const columnState = $derived(columnIds.map(sel));

	/** 'all', 'some' or 'none' of `ids` are selected. */
	function sel(ids: string[]): 'all' | 'some' | 'none' {
		const n = ids.filter((id) => picked.has(id)).length;
		return n === 0 ? 'none' : n === ids.length ? 'all' : 'some';
	}
	function toggle(ids: string[]) {
		check = null;
		if (sel(ids) === 'all') {
			const drop = new Set(ids);
			selected = selected.filter((id) => !drop.has(id));
		}
		else selected = [...new Set([...selected, ...ids])];
	}
	function clear() {
		check = null;
		selected = [];
	}
	/** Hiding columns also unselects them, so a delete never takes a hidden entry. */
	function closedToggled() {
		check = null;
		dropUnshown();
	}
	function dropUnshown() {
		const shown = new Set(rowIds.flat());
		selected = selected.filter((id) => shown.has(id));
	}

	async function startDelete() {
		error = null;
		undo = null;
		const wanted = selected;
		try {
			const next = await commands.checkDeleteEntries($state.snapshot(wanted), await commands.dashboardCurrency());
			// The selection moved on while the core was counting.
			if (wanted === selected) check = next;
		} catch (e) {
			error = screenError(e).message;
		}
	}

	async function confirmDelete() {
		try {
			const ids = await commands.deleteEntries($state.snapshot(selected));
			undo = ids;
			selected = [];
			check = null;
			error = null;
			await load();
		} catch (e) {
			error = screenError(e).message;
		}
	}

	async function undoDelete() {
		if (!undo) return;
		try {
			const wanted = undo.length;
			const restored = await commands.restoreEntries($state.snapshot(undo));
			undo = null;
			error =
				restored < wanted
					? `Put back ${restored} of ${wanted} entries. The others can't come back because their account was deleted or the date has a new entry.`
					: null;
			await load();
		} catch (e) {
			error = screenError(e).message;
		}
	}

	function entries(n: number): string {
		return `${n} ${n === 1 ? 'entry' : 'entries'}`;
	}
	function count(n: number, one: string, many: string): string {
		return `${n} ${n === 1 ? one : many}`;
	}
</script>

<h1>History</h1>

{#if loadError}<p class="alert" role="alert">{loadError}</p>{/if}

{#if screen}
	<div class="card">
		<div class="bar">
			<span>
				{count(rows.length, 'date', 'dates')} · {count(columns.length, 'account', 'accounts')}
			</span>
			<label class="muted"
				><input type="checkbox" bind:checked={showClosed} onchange={closedToggled} /> Show closed</label
			>
		</div>

		<div class="toolbar" role="toolbar" aria-label="Selection">
			<span aria-live="polite">{selected.length} selected</span>
			<button class="btn" type="button" disabled={selected.length === 0} onclick={clear}
				>Clear selection</button
			>
			<button
				class="btn danger"
				type="button"
				disabled={selected.length === 0}
				onclick={startDelete}>Delete selected</button
			>
		</div>

		{#if error}<p class="alert" role="alert">{error}</p>{/if}

		{#if check}
			<div class="confirm" role="group" aria-label="Confirm delete">
				<p>
					Delete {entries(check.entries)} on {count(check.dates, 'date', 'dates')} from
					{count(check.accounts, 'account', 'accounts')}? Other dates are kept.
				</p>
				{#if check.linked_to_snapshots > 0}
					<p>
						{check.linked_to_snapshots} are in imported snapshots. Importing again restores them.
					</p>
				{/if}
				{#if check.snapshots_changed.length > 0}
					<p>
						This changes the net worth of {count(check.snapshots_changed.length, 'snapshot', 'snapshots')}
						({check.snapshots_changed.join(', ')}): they fall back to an earlier balance.
					</p>
				{/if}
				{#each check.accounts_emptied as name (name)}
					<p>Account {name} would have no balance.</p>
				{/each}
				<button class="btn danger" type="button" onclick={confirmDelete}
					>Delete {entries(check.entries)}</button
				>
				<button class="btn cancel" type="button" onclick={() => (check = null)}>Cancel</button>
			</div>
		{/if}

		{#if undo}
			<p class="undo" role="status">
				Deleted {entries(undo.length)} ·
				<button class="link" type="button" onclick={undoDelete}>Undo</button>
			</p>
		{/if}

		{#if rows.length === 0}
			<p class="muted">
				{screen.rows.length === 0 ? 'No balances entered yet.' : 'Only closed accounts have balances.'}
			</p>
		{:else}
			<div class="scroll">
				<table class="history">
					<thead>
						<tr>
							<th class="date corner" bind:this={dateHeader}>Date</th>
							<th class="total corner" style:left={`${dateWidth}px`}>
								Net worth
								<div class="muted small">{screen.currency}</div>
							</th>
							{#each columns as { account }, col (account.id)}
								<th class="acct">
									<label class="pick">
										<input
											type="checkbox"
											aria-label={`Select all entries of ${account.name}`}
											checked={columnState[col] === 'all'}
											indeterminate={columnState[col] === 'some'}
											disabled={columnIds[col].length === 0}
											onchange={() => toggle(columnIds[col])}
										/>
										<span class="name" title={account.name}>{account.name}</span>
									</label>
									<div class="muted small">
										{[account.institution, account.number_hint ? `(${account.number_hint})` : null]
											.filter(Boolean)
											.join(' ')}
									</div>
									<div class="muted small">
										{account.currency}{account.closed ? ' · closed' : ''}
									</div>
								</th>
							{/each}
						</tr>
					</thead>
					<tbody>
						{#each rows as row, i (row.date)}
							<tr>
								<th class="date" scope="row">
									<label class="pick">
										<input
											type="checkbox"
											aria-label={`Select all entries on ${row.date}`}
											checked={rowState[i] === 'all'}
											indeterminate={rowState[i] === 'some'}
											onchange={() => toggle(rowIds[i])}
										/>
										<b>{row.date}</b>
									</label>
									{#if row.snapshot}<span class="tag">Snapshot</span>{/if}
								</th>
								<td
									class={['total', { light: !row.settled }]}
									style:left={`${dateWidth}px`}
									title={row.settled ? undefined : 'No snapshot on this date'}
								>
									{#if !row.netWorth}
										<span title="Missing exchange rate">Unavailable</span>
									{:else}
										<b>{row.netWorth}</b>
									{/if}
								</td>
								{#each row.cells as cells, col (columns[col].account.id)}
									<td class="n">
										{#each cells as cell (cell.entry_id)}
											<label class="cell">
												<input
													type="checkbox"
													aria-label={`Select ${columns[col].account.name} on ${row.date}`}
													checked={picked.has(cell.entry_id)}
													onchange={() => toggle([cell.entry_id])}
												/>
												<span>{cell.balance}</span>
												{#if cell.notes}<span class="mark" title={cell.notes}>✎</span>{/if}
											</label>
											{#each cell.changes as change, c (c)}
												<div class={['change', change.direction]}>
													<span aria-hidden="true">{ICONS[change.direction]}</span>
													<span class="sr-only">{WORDS[change.direction]}</span>
													{change.text}
												</div>
											{/each}
										{/each}
									</td>
								{/each}
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</div>
{/if}

<style>
	.bar,
	.toolbar {
		display: flex;
		gap: 12px;
		align-items: center;
		flex-wrap: wrap;
		margin-bottom: 8px;
	}
	.scroll {
		/* Keeps the screen-reader text inside the scrolling box. */
		position: relative;
		overflow: auto;
		max-height: calc(100vh - 320px);
		border: 1px solid var(--line, #ddd);
	}
	table.history {
		border-collapse: separate;
		border-spacing: 0;
	}
	table.history th,
	table.history td {
		padding: 4px 8px;
		white-space: nowrap;
		background: var(--bg, #fff);
		border-bottom: 1px solid var(--line, #eee);
	}
	table.history thead th {
		position: sticky;
		top: 0;
		z-index: 2;
		text-align: left;
	}
	table.history th.date,
	table.history td.total {
		position: sticky;
		left: 0;
		z-index: 1;
		text-align: left;
	}
	table.history th.corner {
		z-index: 3;
	}
	table.history td.total {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
	table.history .total {
		border-right: 1px solid var(--line, #ddd);
	}
	table.history td.total.light {
		color: var(--ink2);
	}
	td.total.light b {
		font-weight: normal;
	}
	.acct {
		min-width: 120px;
		max-width: 160px;
	}
	.name {
		overflow: hidden;
		text-overflow: ellipsis;
		display: inline-block;
		max-width: 120px;
		vertical-align: bottom;
	}
	.pick,
	.cell {
		display: inline-flex;
		gap: 6px;
		align-items: center;
	}
	.cell {
		display: flex;
	}
	/* The amount and its change start at the same place, past the checkbox. */
	table.history td.n {
		text-align: left;
	}
	.change {
		font-size: 0.8em;
		/* The checkbox's width and the gap after it. */
		padding-left: calc(13px / 0.8 + 6px / 0.8);
	}
	.cell input {
		width: 13px;
		margin: 0;
	}
	.sr-only {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
	}
	.mark,
	.tag {
		font-size: 0.75em;
		border: 1px solid currentColor;
		border-radius: 4px;
		padding: 0 4px;
		margin-left: 4px;
	}
	.small {
		font-size: 0.8em;
	}
</style>
