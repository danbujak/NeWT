<script lang="ts">
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { commands, type SnapshotInput, type SnapshotRow, type SnapshotsScreen } from './bindings.ts';
	import { DISPLAY_CURRENCY, fieldErrors, screenError } from './api.ts';
	import Amount from './Amount.svelte';

	// The Snapshots list (spec 014): every snapshot with its net worth and
	// change, edited in place or deleted. Every rule is in the core.

	let screen = $state<SnapshotsScreen | null>(null);
	let loadError = $state<string | null>(null);
	/** The snapshot being edited, with its form fields. One row at a time. */
	let editing = $state<SnapshotInput | null>(null);
	let editingLocked = $state(false);
	let editErrors = $state<Record<string, string>>({});
	/** The snapshot whose delete is being confirmed. */
	let confirming = $state<string | null>(null);
	let rowError = $state<string | null>(null);

	load();

	onDataChanged(load);

	async function load() {
		try {
			screen = await commands.snapshotsScreen(DISPLAY_CURRENCY);
		} catch (e) {
			loadError = screenError(e).message;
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
			screen = await commands.updateSnapshot($state.snapshot(editing), DISPLAY_CURRENCY);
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
			screen = await commands.deleteSnapshot(id, DISPLAY_CURRENCY);
			rowError = null;
		} catch (e) {
			rowError = screenError(e).message;
		}
	}

	function balances(n: number): string {
		return `${n} ${n === 1 ? 'balance' : 'balances'}`;
	}
</script>

<h1>Snapshots</h1>
<p class="sub">
	Each snapshot marks a date your history and growth are measured at. Its net worth comes from each
	account's latest balance on that date.
</p>

{#if loadError}<p class="alert" role="alert">{loadError}</p>{/if}
{#if rowError}<p class="alert" role="alert">{rowError}</p>{/if}

{#if screen}
	<div class="card">
		{#if screen.rows.length === 0}
			<p class="muted">No snapshots yet. Use Record snapshot in the left pane.</p>
		{:else}
			<table>
				<thead>
					<tr>
						<th>Date</th>
						<th class="n">Net worth</th>
						<th class="n">Change</th>
						<th>Notes</th>
						<th></th>
					</tr>
				</thead>
				<tbody>
					{#each screen.rows as row (row.id)}
						{#if editing && editing.id === row.id}
							<tr>
								<td colspan="5">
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
											<button class="btn" type="button" onclick={() => (editing = null)}>Cancel</button>
										</div>
									</form>
								</td>
							</tr>
						{:else}
							<tr>
								<td>
									<b>{row.date}</b>
									{#if row.linked_balances > 0}
										<div class="muted">From the import · {balances(row.linked_balances)}</div>
									{/if}
								</td>
								<td class="n"><Amount value={row.net_worth} empty="No rate" /></td>
								<td class="n"><Amount value={row.change} empty="" /></td>
								<td>{row.notes ?? ''}</td>
								<td style="white-space: nowrap">
									{#if confirming === row.id}
										<span class="confirm">
											<span>
												Delete the snapshot of {row.date}? Its date leaves your history and charts.
												Account balances are kept.
												{#if row.date_locked}Running the import again brings it back.{/if}
											</span>
											<button class="btn danger" type="button" onclick={() => remove(row.id)}
												>Delete</button
											>
											<button class="btn" type="button" onclick={() => (confirming = null)}
												>Cancel</button
											>
										</span>
									{:else}
										<button class="link" type="button" onclick={() => startEdit(row)}>Edit</button>
										<button class="link" type="button" onclick={() => startDelete(row)}>Delete</button>
									{/if}
								</td>
							</tr>
						{/if}
					{/each}
				</tbody>
			</table>
			{#if screen.missing_rates.length > 0}
				<p class="muted">
					Net worth isn't shown on dates missing a rate: {screen.missing_rates.join(', ')}.
				</p>
			{/if}
		{/if}
	</div>
{/if}
