<script lang="ts">
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { commands, type DeleteCheck, type HistoryScreen } from './bindings.ts';
	import { DISPLAY_CURRENCY, screenError } from './api.ts';

	// The History screen (spec 028): every balance entry of every account, a
	// column per account and a row per date. Select entries and delete them in
	// one go, with Undo. Every rule is in the core.

	let screen = $state<HistoryScreen | null>(null);
	let loadError = $state<string | null>(null);
	let error = $state<string | null>(null);
	let selected = $state<string[]>([]);
	/** The worked-out consequences of deleting the selection, while confirming. */
	let check = $state<DeleteCheck | null>(null);
	/** The IDs just deleted, for Undo. */
	let undo = $state<string[] | null>(null);

	/** Only the latest request may update the screen. */
	let latest = 0;

	load();

	// Entries may be gone and a delete warning out of date (the sidebar's panel).
	onDataChanged(async () => {
		check = null;
		await load();
		const shown = new Set(screen?.rows.flatMap((r) => r.cells.flat().map((c) => c.entry_id)));
		selected = selected.filter((id) => shown.has(id));
	});

	async function load() {
		const mine = ++latest;
		try {
			const next = await commands.historyScreen();
			if (mine !== latest) return;
			screen = next;
			loadError = null;
		} catch (e) {
			const err = screenError(e);
			loadError = err.message;
		}
	}

	// Worked out once per load or selection, not per checkbox: the table holds
	// all of history, so it can be thousands of cells.
	const picked = $derived(new Set(selected));
	const rowIds = $derived(screen?.rows.map((r) => r.cells.flat().map((c) => c.entry_id)) ?? []);
	const columnIds = $derived(
		screen?.accounts.map((_, col) => screen!.rows.flatMap((r) => r.cells[col].map((c) => c.entry_id))) ??
			[]
	);
	const rowSame = $derived(
		screen?.rows.map((r) =>
			r.cells.flat().filter((c) => c.same_as_previous).map((c) => c.entry_id)
		) ?? []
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
	/** Adds one date's same-as-previous entries; never more than one date. */
	function selectSame(ids: string[]) {
		check = null;
		selected = [...new Set([...selected, ...ids])];
	}
	function clear() {
		check = null;
		selected = [];
	}

	async function startDelete() {
		error = null;
		undo = null;
		try {
			check = await commands.checkDeleteEntries($state.snapshot(selected), DISPLAY_CURRENCY);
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
<p class="sub">Every balance entered, by date. Select entries to delete them in one go.</p>

{#if loadError}<p class="alert" role="alert">{loadError}</p>{/if}

{#if screen}
	<div class="card">
		<div class="bar">
			<span>
				{count(screen.rows.length, 'date', 'dates')} · {count(screen.accounts.length, 'account', 'accounts')}
			</span>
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
					{count(check.accounts, 'account', 'accounts')}? Balances on other dates are kept.
				</p>
				{#if check.linked_to_snapshots > 0}
					<p>
						{check.linked_to_snapshots} belong to snapshots from the import, which stay in place. Running
						the import again brings them back.
					</p>
				{/if}
				{#if check.snapshots_changed.length > 0}
					<p>
						This changes the net worth of {count(check.snapshots_changed.length, 'snapshot', 'snapshots')}
						({check.snapshots_changed.join(', ')}), because those dates fall back to an earlier balance.
					</p>
				{/if}
				{#each check.accounts_emptied as name (name)}
					<p>Account {name} would have no balance.</p>
				{/each}
				<button class="btn danger" type="button" onclick={confirmDelete}
					>Delete {entries(check.entries)}</button
				>
				<button class="btn" type="button" onclick={() => (check = null)}>Cancel</button>
			</div>
		{/if}

		{#if undo}
			<p class="undo" role="status">
				Deleted {entries(undo.length)} ·
				<button class="link" type="button" onclick={undoDelete}>Undo</button>
			</p>
		{/if}

		{#if screen.rows.length === 0}
			<p class="muted">No balances entered yet.</p>
		{:else}
			<div class="scroll">
				<table class="history">
					<thead>
						<tr>
							<th class="date corner">Date</th>
							{#each screen.accounts as account, col (account.id)}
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
						{#each screen.rows as row, i (row.date)}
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
									{#if rowSame[i].length > 0}
										<button
											class="link same-day"
											type="button"
											aria-label={`Select same as previous on ${row.date}`}
											title="Select this date's balances that repeat the previous one"
											onclick={() => selectSame(rowSame[i])}>Select =</button
										>
									{/if}
								</th>
								{#each row.cells as cells, col (screen.accounts[col].id)}
									<td class="n">
										{#each cells as cell (cell.entry_id)}
											<label class={['cell', { same: cell.same_as_previous }]}>
												<input
													type="checkbox"
													aria-label={`Select ${screen.accounts[col].name} on ${row.date}`}
													checked={picked.has(cell.entry_id)}
													onchange={() => toggle([cell.entry_id])}
												/>
												<span>{cell.balance}</span>
												{#if cell.same_as_previous}<span class="mark" title="Same as previous">=</span>{/if}
												{#if cell.holdings}<span class="mark" title="Holdings">H</span>{/if}
												{#if cell.notes}<span class="mark" title={cell.notes}>✎</span>{/if}
											</label>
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
	table.history th.date {
		position: sticky;
		left: 0;
		z-index: 1;
		text-align: left;
	}
	table.history th.corner {
		z-index: 3;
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
	.cell.same {
		opacity: 0.55;
	}
	.mark,
	.tag {
		font-size: 0.75em;
		border: 1px solid currentColor;
		border-radius: 4px;
		padding: 0 4px;
		margin-left: 4px;
	}
	.same-day {
		display: block;
		font-size: 0.8em;
		font-weight: normal;
	}
	.small {
		font-size: 0.8em;
	}
</style>
