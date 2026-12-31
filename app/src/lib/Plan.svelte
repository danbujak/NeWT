<script lang="ts">
	import { onMount } from 'svelte';
	import {
		commands,
		type PlanHoldInput,
		type PlanScreen,
		type PlanStepInput
	} from './bindings.ts';
	import { screenError } from './api.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import PlanTag from './PlanTag.svelte';

	// The Plan screen (spec 044): what not to buy, what to do and notes. The
	// core orders and labels everything; this screen sends what is typed.

	let screen = $state<PlanScreen | null>(null);
	let loadError = $state<string | null>(null);
	/** The step or hold being added (empty ID) or changed. */
	let step = $state<PlanStepInput | null>(null);
	let hold = $state<PlanHoldInput | null>(null);
	let formError = $state<{ field: string; message: string } | null>(null);
	/** A failure outside the forms. */
	let actionError = $state<string | null>(null);
	/** The row whose delete is being confirmed. */
	let deleting = $state<string | null>(null);
	/** The notes as typed, and as last saved. */
	let notes = $state('');
	let savedNotes = $state('');
	let sent = 0;
	/** A save is on its way: a second one would add the row twice. */
	let busy = $state(false);
	/** One form at a time, so typed text is never dropped for another. */
	const formOpen = $derived(step !== null || hold !== null);

	holdUnsaved(() => step !== null || hold !== null || notes !== savedNotes);

	onMount(load);
	onDataChanged(load);

	async function load() {
		const mine = ++sent;
		try {
			const next = await commands.planScreen();
			if (mine !== sent) return;
			screen = next;
			// Notes being typed stay.
			if (notes === savedNotes) notes = next.notes;
			savedNotes = next.notes;
			loadError = null;
		} catch (e) {
			if (mine !== sent) return;
			screen = null;
			loadError = screenError(e).message;
		}
	}

	/** Runs a change outside the forms, then loads again. */
	async function act(change: () => Promise<unknown>) {
		try {
			await change();
			actionError = null;
		} catch (e) {
			actionError = screenError(e).message;
		}
		// A form on the deleted row has nothing left to save.
		if (deleting !== null && (step?.id === deleting || hold?.id === deleting)) close();
		deleting = null;
		await load();
	}

	function openStep(form?: PlanStepInput) {
		step = form
			? { ...form }
			: { id: '', due_on: '', or_later: false, account_id: '', what: '', amount: '' };
		hold = null;
		formError = null;
		deleting = null;
	}

	function openHold(form?: PlanHoldInput) {
		hold = form ? { ...form } : { id: '', what: '', until: '', account_id: '', reason: '' };
		step = null;
		formError = null;
		deleting = null;
	}

	function close() {
		step = null;
		hold = null;
		formError = null;
	}

	async function save(event: Event) {
		event.preventDefault();
		if (busy) return;
		busy = true;
		try {
			if (step) await commands.savePlanStep({ ...step });
			else if (hold) await commands.savePlanHold({ ...hold });
			close();
			await load();
		} catch (e) {
			const { field, message } = screenError(e);
			formError = { field: field ?? '', message };
		} finally {
			busy = false;
		}
	}

	async function saveNotes() {
		if (notes === savedNotes) return;
		const text = notes;
		try {
			await commands.savePlanNotes(text);
			savedNotes = text;
			actionError = null;
			// Also outdates a load that may still carry the old notes.
			await load();
		} catch (e) {
			actionError = screenError(e).message;
		}
	}

	const bad = (field: string) => (formError?.field === field ? 'true' : undefined);
</script>

{#snippet actions(id: string, name: string, edit: () => void, remove: () => Promise<unknown>)}
	{#if deleting === id}
		<span>Delete this?</span>
		<button class="btn danger" type="button" onclick={() => act(remove)}>Delete</button>
		<button class="btn cancel" type="button" onclick={() => (deleting = null)}>Cancel</button>
	{:else}
		<button
			class="link"
			type="button"
			aria-label={`Edit ${name}`}
			disabled={formOpen}
			onclick={edit}>Edit</button
		>
		<button
			class="link"
			type="button"
			aria-label={`Delete ${name}`}
			onclick={() => (deleting = id)}>Delete</button
		>
	{/if}
{/snippet}

{#snippet accountSelect(form: { account_id: string }, none: string)}
	<label class="f"
		>Account<select bind:value={form.account_id}>
			<option value="">{none}</option>
			{#each screen?.accounts ?? [] as account (account.id)}
				<option value={account.id}>{account.name}</option>
			{/each}
		</select></label
	>
{/snippet}

{#snippet formEnd()}
	{#if formError}<p class="err wide" role="alert">{formError.message}</p>{/if}
	<div class="actions wide">
		<button class="btn pri" type="submit" disabled={busy}>Save</button>
		<button class="btn cancel" type="button" onclick={close}>Cancel</button>
	</div>
{/snippet}

<div class="top">
	<h1>Plan</h1>
	<div class="actions">
		<button class="btn pri" type="button" disabled={formOpen} onclick={() => openStep()}
			>Add step</button
		>
		<button class="btn" type="button" disabled={formOpen} onclick={() => openHold()}
			>Add don't-buy</button
		>
	</div>
</div>

{#if loadError}<p class="alert" role="alert">{loadError}</p>{/if}
{#if actionError}<p class="alert" role="alert">{actionError}</p>{/if}

{#if step}
	<form class="card form" onsubmit={save} aria-label={step.id ? 'Edit step' : 'Add step'}>
		<label class="f wide"
			>What to do<input type="text" aria-invalid={bad('what')} bind:value={step.what} /></label
		>
		<label class="f"
			>Amount (optional)<input type="text" bind:value={step.amount} /></label
		>
		{@render accountSelect(step, 'None')}
		<label class="f"
			>Date (optional)<input type="date" aria-invalid={bad('due_on')} bind:value={step.due_on} /></label
		>
		<label class="check"
			><input type="checkbox" bind:checked={step.or_later} /> That day or later</label
		>
		{@render formEnd()}
	</form>
{/if}

{#if hold}
	<form class="card form" onsubmit={save} aria-label={hold.id ? "Edit don't-buy" : "Add don't-buy"}>
		<label class="f"
			>What not to buy<input type="text" aria-invalid={bad('what')} bind:value={hold.what} /></label
		>
		<label class="f"
			>Until<input type="date" aria-invalid={bad('until')} bind:value={hold.until} /></label
		>
		{@render accountSelect(hold, 'Any account')}
		<label class="f wide">Why (optional)<input type="text" bind:value={hold.reason} /></label>
		{@render formEnd()}
	</form>
{/if}

{#if screen}
	{#if screen.holds.length > 0}
		<section class="card" aria-label="Don't buy">
			<h2>Don't buy</h2>
			<div class="scroll">
				<table>
					<tbody>
						{#each screen.holds as row (row.form.id)}
							<tr>
								<td><PlanTag kind="stop" text={row.what} /></td>
								<td>Until <b>{row.until}</b> · {row.account}</td>
								<td class="muted">{row.reason}</td>
								<td class="n muted">{row.left}</td>
								<td class="n">
									{@render actions(row.form.id, row.what, () => openHold(row.form), () =>
										commands.deletePlanHold(row.form.id)
									)}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</section>
	{/if}

	<section class="card" aria-label="To do">
		<h2>To do</h2>
		{#if screen.to_do.length === 0}
			<p class="muted">Nothing to do.</p>
		{:else}
			<div class="scroll">
				<table>
					<thead>
						<tr>
							<th>When</th>
							<th>Account</th>
							<th>What</th>
							<th class="n">Amount</th>
							<th><span class="sr">Actions</span></th>
						</tr>
					</thead>
					<tbody>
						{#each screen.to_do as row (row.form.id)}
							<tr>
								<td class="nowrap">
									{#if row.due}<PlanTag kind="due" text={row.when} />{:else}{row.when}{/if}
								</td>
								<td>{row.account}</td>
								<td>{row.what}</td>
								<td class="n">{row.amount}</td>
								<td class="n">
									<button
										class="btn"
										type="button"
										aria-label={`Done: ${row.what}`}
										onclick={() => act(() => commands.setPlanStepDone(row.form.id, true))}
										>Done</button
									>
									{@render actions(row.form.id, row.what, () => openStep(row.form), () =>
										commands.deletePlanStep(row.form.id)
									)}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</section>

	<section class="card" aria-label="Notes">
		<h2>Notes</h2>
		<textarea
			aria-label="Notes"
			rows="6"
			placeholder="Monthly buys, rules, anything to keep"
			bind:value={notes}
			onblur={saveNotes}
		></textarea>
	</section>

	{#if screen.done.length > 0}
		<details>
			<summary>Done ({screen.done.length})</summary>
			<div class="scroll">
				<table>
					<tbody>
						{#each screen.done as row (row.form.id)}
							<tr>
								<td class="nowrap">Done {row.done_on}</td>
								<td>{row.account}</td>
								<td>{row.what}</td>
								<td class="n">{row.amount}</td>
								<td class="n">
									<button
										class="link"
										type="button"
										aria-label={`Put back ${row.what}`}
										onclick={() => act(() => commands.setPlanStepDone(row.form.id, false))}
										>Put back</button
									>
									{@render actions(row.form.id, row.what, () => openStep(row.form), () =>
										commands.deletePlanStep(row.form.id)
									)}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</details>
	{/if}

	{#if screen.ended_holds.length > 0}
		<details>
			<summary>Ended don't-buys ({screen.ended_holds.length})</summary>
			<div class="scroll">
				<table>
					<tbody>
						{#each screen.ended_holds as row (row.form.id)}
							<tr>
								<td>{row.what}</td>
								<td>Until {row.until} · {row.account}</td>
								<td class="muted">{row.reason}</td>
								<td class="n">
									{@render actions(row.form.id, row.what, () => openHold(row.form), () =>
										commands.deletePlanHold(row.form.id)
									)}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</details>
	{/if}
{:else if !loadError}
	<p class="muted">Loading…</p>
{/if}

<style>
	td {
		vertical-align: middle;
	}
	.sr {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
	}
	textarea {
		width: 100%;
	}
	details {
		margin: 0 0 12px;
	}
	button:disabled {
		opacity: 0.5;
		cursor: default;
	}
	summary {
		cursor: pointer;
		color: var(--ink2);
	}
</style>
