<script lang="ts">
	import { save as chooseFile } from '@tauri-apps/plugin-dialog';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import RecordSnapshot from './RecordSnapshot.svelte';
	import { unacceptedAccounts } from './unacceptedAccounts.ts';
	import Details from './Details.svelte';
	import SnapshotGrowthChart from './SnapshotGrowthChart.svelte';
	import { dataChanged, onDataChanged } from './dataChanged.svelte.ts';
	import { commands, type SnapshotInput, type SnapshotRow, type SnapshotsScreen } from './bindings.ts';
	import { fieldErrors, screenError } from './api.ts';

	// The Snapshots list (spec 014): every snapshot with its net worth and
	// change, edited in place or deleted. Every rule is in the core.

	let screen = $state<SnapshotsScreen | null>(null);
	let loadError = $state<string | null>(null);
	/** The snapshot being edited, with its form fields. One row at a time. */
	let editing = $state<SnapshotInput | null>(null);
	let editingLocked = $state(false);
	holdUnsaved(() => editing !== null);
	let editErrors = $state<Record<string, string>>({});
	/** The snapshot whose delete is being confirmed. */
	let confirming = $state<string | null>(null);
	let rowError = $state<string | null>(null);

	/** Where a row's PDF was saved, or why it wasn't. */
	let pdf = $state<{ path: string } | { error: string } | null>(null);
	let saving = $state(false);

	load();

	onDataChanged(load);

	async function load() {
		try {
			screen = await commands.snapshotsScreen(await commands.dashboardCurrency());
		} catch (e) {
			loadError = screenError(e).message;
		}
	}

	/** Asks where to put a snapshot's PDF and saves it there. Cancelling the
	 * save window saves nothing. */
	async function savePdf(date: string) {
		if (saving) return;
		saving = true;
		pdf = null;
		try {
			const path = await chooseFile({
				defaultPath: await commands.snapshotPdfSuggestion(date),
				filters: [{ name: 'PDF', extensions: ['pdf'] }]
			});
			if (typeof path === 'string')
				pdf = { path: await commands.exportSnapshotPdf(path, date) };
		} catch (e) {
			pdf = { error: screenError(e).message };
		} finally {
			saving = false;
		}
	}

	function startEdit(row: SnapshotRow) {
		confirming = null;
		rowError = null;
		editErrors = {};
		editingLocked = row.date_locked;
		editing = { id: row.id, date: row.date, notes: row.notes ?? '' };
	}

	function startDelete(row: SnapshotRow) {
		editing = null;
		rowError = null;
		confirming = row.id;
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (!editing) return;
		try {
			screen = await commands.updateSnapshot($state.snapshot(editing), await commands.dashboardCurrency());
			editing = null;
			editErrors = {};
		} catch (e) {
			const errors = fieldErrors(e);
			// An error on a field this form doesn't have is still shown.
			editErrors =
				'date' in errors || '' in errors ? errors : { '': Object.values(errors)[0] ?? '' };
		}
	}

	async function remove(id: string) {
		confirming = null;
		try {
			screen = await commands.deleteSnapshot(id, await commands.dashboardCurrency());
			rowError = null;
		} catch (e) {
			rowError = screenError(e).message;
		}
	}

	const ICONS = { up: '▲', down: '▼' };

	/** Which way a signed amount moved; nothing when it reads as zero. */
	function direction(text: string | undefined): 'up' | 'down' | null {
		if (!text || !/[1-9]/.test(text)) return null;
		return text.startsWith('-') ? 'down' : 'up';
	}

	function balances(n: number): string {
		return `${n} ${n === 1 ? 'balance' : 'balances'}`;
	}
</script>

<div class="head">
	<h1>Snapshots</h1>
	<RecordSnapshot skip={unacceptedAccounts()} onchange={dataChanged} />
</div>
<Details>
	Each snapshot marks a date your history and growth are measured at. Its net worth comes from each
	account's latest balance on that date.
</Details>

{#snippet change(text: string | undefined)}
	{const way = $derived(direction(text))}
	{#if way}<span aria-hidden="true">{ICONS[way]}</span>{/if}
	{text ?? ''}
{/snippet}

{#snippet growth(text: string | undefined, section?: string)}
	<td class={['n', section, direction(text)]}>{@render change(text)}</td>
{/snippet}

{#if loadError}<p class="alert" role="alert">{loadError}</p>{/if}
{#if rowError}<p class="alert" role="alert">{rowError}</p>{/if}

{#if pdf && 'path' in pdf}
	<p class="saved" role="status">PDF saved to {pdf.path}</p>
{:else if pdf}
	<p class="alert" role="alert">{pdf.error}</p>
{/if}

{#if screen}
	{#if screen.rows.length > 0}
		<SnapshotGrowthChart rows={screen.rows} currency={screen.display_currency} />
	{/if}
	<div class="card scroll">
		{#if screen.rows.length === 0}
			<p class="muted">No snapshots yet.</p>
		{:else}
			<table class="snapshots">
				<thead>
					<tr>
						<th class="date">Date</th>
						<th class="n section">Avg monthly</th>
						<th class="n">YoY</th>
						<th class="n">YoY %</th>
						<th class="n">2-yr avg monthly</th>
						<th class="n">Current monthly</th>
						<th class="n section">Net worth ({screen.display_currency})</th>
						<th class="n">Change</th>
						{#each screen.categories as category, i (i)}
							<th class="n">{category}</th>
						{/each}
						<th></th>
						<th>Notes</th>
					</tr>
				</thead>
				<tbody>
					{#each screen.rows as row, at (row.id)}
						{#if editing && editing.id === row.id}
							<tr>
								<td colspan={10 + screen.categories.length}>
									<form class="form" onsubmit={save} aria-label="Edit snapshot">
										<div class="field">
											<label class="f"
												>Date
												<input
													type="date"
													bind:value={editing.date}
													readonly={editingLocked}
													aria-invalid={editErrors.date ? 'true' : undefined}
												/>
											</label>
											{#if editingLocked}<span class="muted">Its date comes from the import</span>{/if}
											{#if editErrors.date}<span class="err" role="alert">{editErrors.date}</span>{/if}
										</div>
										<label class="f">Notes <input type="text" bind:value={editing.notes} /></label>
										{#if editErrors['']}<p class="err wide" role="alert">{editErrors['']}</p>{/if}
										<div class="actions">
											<button class="btn pri" type="submit">Save</button>
											<button class="btn cancel" type="button" onclick={() => (editing = null)}>Cancel</button>
										</div>
									</form>
								</td>
							</tr>
						{:else}
							<tr class={{ 'year-end': row.year_end }} title={row.year_end ? 'Year end' : undefined}>
								<td class="date nowrap">
									<b>{row.date}</b>
									<button
										class="link pdf"
										type="button"
										aria-label="PDF of {row.date}"
										onclick={() => savePdf(row.date)}
										disabled={saving}>PDF</button
									>
									{#if row.linked_balances > 0}
										<span class="muted tag" title="From the import · {balances(row.linked_balances)}">
											Imported
										</span>
									{/if}
									{#if row.history_notes.length > 0}
										<span class="muted tag" title={row.history_notes.join('\n')}>Notes</span>
									{/if}
								</td>
								{@render growth(row.growth.avg_monthly?.text, 'section')}
								{@render growth(row.growth.yoy_change?.text)}
								{@render growth(row.growth.yoy?.text)}
								{@render growth(row.growth.avg_monthly_2y?.text)}
								{@render growth(row.growth.current_monthly?.text)}
								<td class="n section">
									{#if row.net_worth}{row.net_worth.text}{:else}<span class="muted">No rate</span>{/if}
								</td>
								<td class={['n', direction(row.change?.text)]}>
									{const before = $derived(screen.rows[at + 1]?.date)}
									{@render change(row.change?.text)}
									{#if row.change && before && before < row.date}
										<a
											class="why"
											href="/why?from={before}&to={row.date}"
											aria-label="Why it changed by {row.date}">Why?</a
										>
									{/if}
								</td>
								{#each screen.categories as category, i (i)}
									{const text = $derived(row.category_changes[i]?.text)}
									<td class={['n', direction(text)]} data-category={category}>
										{@render change(text)}
									</td>
								{/each}
								<td class="nowrap">
									{#if confirming !== row.id}
										<button class="link" type="button" onclick={() => startEdit(row)}>Edit</button>
										<button class="link" type="button" onclick={() => startDelete(row)}>Delete</button>
									{/if}
								</td>
								<td class="nowrap">{row.notes ?? ''}</td>
							</tr>
							{#if confirming === row.id}
								<!-- Its own row, held in view so the warning wraps where it can be read. -->
								<tr aria-label="Confirm delete">
									<td colspan={10 + screen.categories.length}>
										<div class="stay">
											<span class="confirm">
												<span>
													Delete the snapshot of {row.date}? It leaves history and charts. Balances are
													kept.
													{#if row.date_locked}Importing again restores it.{/if}
												</span>
												<button class="btn danger" type="button" onclick={() => remove(row.id)}
													>Delete</button
												>
												<button class="btn cancel" type="button" onclick={() => (confirming = null)}
													>Cancel</button
												>
											</span>
										</div>
									</td>
								</tr>
							{/if}
						{/if}
					{/each}
				</tbody>
			</table>
			{#if screen.missing_rates.length > 0}
				<p class="muted">
					No net worth where a rate is missing: {screen.missing_rates.join(', ')}.
				</p>
			{/if}
		{/if}
	</div>
{/if}

<style>
	.head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: 12px;
	}
	.saved {
		overflow-wrap: anywhere;
	}
	/* One line a row: a long note makes the table wider and it scrolls. */
	.snapshots {
		font-size: 13px;
	}
	.snapshots th,
	.snapshots td {
		padding: 6px;
		vertical-align: baseline;
	}
	/* Edit and Delete must not make the row taller than its text. */
	.snapshots .link {
		min-height: 0;
		padding: 0 4px;
		font-size: inherit;
	}
	.n,
	.nowrap {
		white-space: nowrap;
	}
	.pdf {
		margin-left: 6px;
	}
	.why {
		margin-left: 8px;
	}
	.tag {
		margin-left: 6px;
		font-size: 0.85em;
	}
	/* The date stays in view while scrolling to the notes. */
	.date {
		position: sticky;
		left: 0;
		background: var(--bg);
	}
	/* Covers the card's padding, so nothing shows left of the date. */
	.date::before {
		content: '';
		position: absolute;
		top: 0;
		bottom: 0;
		right: 100%;
		width: 18px;
		background: var(--bg);
	}
	/* A rule before the growth figures and before the balances. */
	.section {
		border-left: 2px solid var(--line);
	}
	/* A light tint picks out each year's last snapshot. */
	.year-end td,
	.year-end .date::before {
		background: color-mix(in srgb, var(--accent) 12%, var(--bg));
	}
	/* A long note widens the table; the delete warning stays as wide as what shows. */
	.stay {
		position: sticky;
		left: 0;
		max-width: 100cqw;
	}
	.scroll {
		container-type: inline-size;
		overflow-x: auto;
	}
</style>
