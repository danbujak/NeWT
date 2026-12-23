<script lang="ts">
	import { holdUnsaved } from './unsaved.svelte.ts';
	import Details from './Details.svelte';
	import { commands, type TargetEditor, type TargetsCheck } from './bindings.ts';
	import { screenError } from './api.ts';

	// The Set targets panel (spec 023). Percent text goes to the core, which
	// parses it, adds the group totals and enforces the rules; this form does
	// no arithmetic.

	let {
		date,
		onclose,
		onsaved
	}: {
		/** The effective date to open on; `null` is today. */
		date: string | null;
		onclose: () => void;
		onsaved: () => void;
	} = $props();

	let editor = $state<TargetEditor | null>(null);
	let effectiveOn = $state('');
	let notes = $state('');
	/** The typed percent per class ID. */
	let percents = $state<Record<string, string>>({});
	let check = $state<TargetsCheck | null>(null);
	let errors = $state<Record<string, string>>({});
	let busy = $state(false);
	/** True while a date's set is being read, so Save can't pair a new date with old shares. */
	let loading = $state(true);
	holdUnsaved(() => true);
	let loadSent = 0;
	let checkSent = 0;

	// svelte-ignore state_referenced_locally
	load(date);

	async function load(on: string | null) {
		const mine = ++loadSent;
		++checkSent;
		loading = true;
		try {
			const next = await commands.targetEditor(on);
			if (mine !== loadSent) return;
			++checkSent;
			editor = next;
			effectiveOn = next.effective_on;
			notes = next.notes ?? '';
			percents = Object.fromEntries(next.classes.map((c) => [c.class_id, c.percent ?? '']));
			check = next.check;
			errors = {};
			loading = false;
		} catch (e) {
			if (mine !== loadSent) return;
			const err = screenError(e);
			errors = { [err.field ?? '']: err.message };
			// Keep what was shown, but only Save the date it belongs to.
			loading = false;
		}
	}

	function input() {
		return {
			effective_on: effectiveOn,
			notes: notes.trim() === '' ? null : notes,
			shares: (editor?.classes ?? []).map((c) => ({
				class_id: c.class_id,
				percent: percents[c.class_id] ?? ''
			}))
		};
	}

	/** Asks the core for the group totals after each change; late answers are ignored. */
	async function recheck() {
		const mine = ++checkSent;
		try {
			const next = await commands.checkTargets(input());
			if (mine === checkSent) check = next;
		} catch (e) {
			if (mine === checkSent) errors = { '': screenError(e).message };
		}
	}

	function typed() {
		errors = {};
		recheck();
	}

	function pickDate() {
		// An empty date is a half-typed one; wait for a whole date.
		if (effectiveOn !== '') load(effectiveOn);
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (loading || !editor || effectiveOn !== editor.effective_on) return;
		busy = true;
		try {
			await commands.saveTargets(input());
			onsaved();
		} catch (e) {
			const err = screenError(e);
			errors = { [err.field ?? '']: err.message };
		} finally {
			busy = false;
		}
	}

	const rowError = (id: string) =>
		errors[`shares.${id}`] ?? check?.row_errors.find((r) => r.class_id === id)?.message;
</script>

<form class="card editor" onsubmit={save} aria-label="Set targets">
	<h2>
		{#if editor?.editing_id}Edit the targets of {editor.effective_on}{:else}Set targets{/if}
	</h2>
	<div class="field">
		<label for="targets-date">Effective from</label>
		<input id="targets-date" type="date" bind:value={effectiveOn} onchange={pickDate} />
		{#if errors.effective_on}<span class="err" role="alert">{errors.effective_on}</span>{/if}
	</div>
	{#if editor}
		<p class="muted">Shares are percentages.</p>
		<Details>
			A top-level class is a share of net worth, and a class below it is a share of its parent.
			Leave a class blank for no target.
		</Details>
		<table>
			<tbody>
				{#each editor.classes as c (c.class_id)}
					<tr>
						<td style="padding-left:{c.depth > 0 ? 28 : 8}px">
							<label for={`share-${c.class_id}`}>{c.name}</label>
						</td>
						<td class="n">
							<input
								id={`share-${c.class_id}`}
								class="pct"
								type="text"
								inputmode="decimal"
								autocomplete="off"
								bind:value={percents[c.class_id]}
								disabled={loading}
								oninput={typed}
							/>
							%
							{#if rowError(c.class_id)}
								<span class="err" role="alert">{rowError(c.class_id)}</span>
							{/if}
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
		{#if check}
			<ul class="totals" aria-label="Totals">
				{#each check.groups as g (g.label)}
					<li class={{ ok: g.ok, bad: !g.ok }} title={g.problem ?? ''}>
						{g.label}: {g.total_text}{g.label === 'Top level' ? ' of net worth' : ''}
						<b>{g.ok ? 'OK' : (g.problem ?? 'must be 100%')}</b>
					</li>
				{/each}
			</ul>
		{/if}
		<div class="field">
			<label for="targets-notes">Note</label>
			<input
				id="targets-notes"
				type="text"
				bind:value={notes}
				placeholder="Moved 5% from bonds to equities"
			/>
		</div>
	{/if}
	{#if errors.shares}<p class="err" role="alert">{errors.shares}</p>{/if}
	{#if errors['']}<p class="err" role="alert">{errors['']}</p>{/if}
	<div class="buttons">
		<button class="btn pri" type="submit" disabled={busy || loading || !editor || effectiveOn !== editor.effective_on}>Save</button>
		<button class="btn cancel" type="button" onclick={onclose}>Cancel</button>
	</div>
</form>

<style>
	.editor {
		margin-bottom: 16px;
	}
	.pct {
		width: 5em;
		text-align: right;
	}
	.totals {
		list-style: none;
		padding: 0;
		margin: 12px 0;
	}
	.totals .ok b {
		color: var(--up, inherit);
	}
	.totals .bad b {
		color: var(--down, inherit);
	}
	.buttons {
		display: flex;
		gap: 8px;
	}
</style>
