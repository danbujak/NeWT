<script lang="ts">
	import { holdUnsaved } from './unsaved.svelte.ts';
	import { untrack } from 'svelte';
	import {
		commands,
		type BucketInput,
		type BucketRow,
		type Income,
		type RatesInput
	} from './bindings.ts';
	import { fieldErrors, screenError } from './api.ts';

	// Edit buckets (spec 029): add, rename, reorder and delete. Every rule is
	// checked in the core.

	let {
		buckets,
		groups,
		rates,
		onchange,
		onclose
	}: {
		buckets: BucketRow[];
		groups: string[];
		rates: RatesInput;
		onchange: () => Promise<void> | void;
		onclose: () => void;
	} = $props();

	const blank = (): BucketInput => ({
		id: '',
		name: '',
		group: '',
		description: '',
		income: 'none'
	});
	const ways: Record<Income, string> = $derived({
		none: 'Not counted',
		income: `Income investment (${rates.income}% a year)`,
		withdrawal: `Other investment (${rates.withdrawal}% a year)`
	});

	let typed = $state<RatesInput>(untrack(() => ({ ...rates })));
	let rateErrors = $state<Record<string, string>>({});
	let ratesSaved = $state(false);
	let adding = $state<BucketInput>(blank());
	let addErrors = $state<Record<string, string>>({});
	let edit = $state<BucketInput | null>(null);
	let editErrors = $state<Record<string, string>>({});
	let confirming = $state<string | null>(null);
	let error = $state<string | null>(null);
	/** True while a write is running, so a double click can't send it twice. */
	let busy = $state(false);
	holdUnsaved(() => true);

	async function write(action: () => Promise<unknown>): Promise<void> {
		if (busy) return;
		busy = true;
		try {
			await action();
			error = null;
			await onchange();
		} finally {
			busy = false;
		}
	}

	async function run(action: () => Promise<unknown>) {
		try {
			await write(action);
		} catch (e) {
			error = screenError(e).message;
			await onchange();
		}
	}

	async function add(event: SubmitEvent) {
		event.preventDefault();
		try {
			await write(async () => {
				await commands.saveBucket($state.snapshot(adding));
				adding = blank();
				addErrors = {};
			});
		} catch (e) {
			addErrors = fieldErrors(e);
		}
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		const input = edit && $state.snapshot(edit);
		if (!input) return;
		try {
			await write(async () => {
				await commands.saveBucket(input);
				edit = null;
				editErrors = {};
			});
		} catch (e) {
			editErrors = fieldErrors(e);
		}
	}

	async function saveRates(event: SubmitEvent) {
		event.preventDefault();
		const input = $state.snapshot(typed);
		try {
			await write(async () => {
				await commands.saveGoalRates(input);
				rateErrors = {};
				ratesSaved = true;
			});
		} catch (e) {
			rateErrors = fieldErrors(e);
			ratesSaved = false;
		}
	}

	function startEdit(b: BucketRow) {
		edit = {
			id: b.id,
			name: b.name,
			group: b.group,
			description: b.description,
			income: b.income
		};
		editErrors = {};
		confirming = null;
	}
</script>

{#snippet fields(input: BucketInput, errors: Record<string, string>)}
	<div class="field">
		<label class="f"
			>Name
			<input type="text" bind:value={input.name} aria-invalid={errors.name ? 'true' : undefined} />
		</label>
		{#if errors.name}<span class="err" role="alert">{errors.name}</span>{/if}
	</div>
	<label class="f"
		>Group
		<input type="text" list="bucket-groups" bind:value={input.group} />
	</label>
	<label class="f"
		>What belongs in it
		<input type="text" bind:value={input.description} />
	</label>
	<label class="f"
		>Retirement income
		<select bind:value={input.income}>
			{#each Object.entries(ways) as [value, label] (value)}
				<option {value}>{label}</option>
			{/each}
		</select>
	</label>
{/snippet}

<div class="card" aria-label="Edit buckets" role="region">
	<div class="head">
		<h2>Edit buckets</h2>
		<button class="btn" type="button" onclick={onclose}>Done</button>
	</div>
	<datalist id="bucket-groups">
		{#each groups as g (g)}<option value={g}></option>{/each}
	</datalist>
	{#if error}<p class="err" role="alert">{error}</p>{/if}
	{#if buckets.length > 0}
		<table>
			<thead><tr><th>Bucket</th><th>Group</th><th>What belongs in it</th><th>Income</th><th></th></tr></thead
			>
			<tbody>
				{#each buckets as b (b.id)}
					{#if edit && edit.id === b.id}
						<tr>
							<td colspan="5">
								<form class="form" onsubmit={save} aria-label="Edit bucket">
									{@render fields(edit, editErrors)}
									{#if editErrors['']}<p class="err wide" role="alert">{editErrors['']}</p>{/if}
									<div class="actions">
										<button class="btn pri" type="submit" disabled={busy}>Save</button>
										<button class="btn cancel" type="button" onclick={() => (edit = null)}>Cancel</button>
									</div>
								</form>
							</td>
						</tr>
					{:else}
						<tr>
							<td><b>{b.name}</b></td>
							<td>{b.group}</td>
							<td>{b.description}</td>
							<td>{ways[b.income]}</td>
							<td style="white-space: nowrap">
								{#if confirming === b.id}
									<span class="confirm">
										Delete {b.name}? Its items go back to no bucket.
										<button
											class="btn danger"
											type="button"
											onclick={() => {
												confirming = null;
												run(() => commands.deleteBucket(b.id));
											}}>Delete</button
										>
										<button class="btn cancel" type="button" onclick={() => (confirming = null)}
											>Cancel</button
										>
									</span>
								{:else}
									<button
										class="link"
										type="button"
										disabled={b.first || busy}
										aria-label={`Move ${b.name} up`}
										onclick={() => run(() => commands.moveBucket(b.id, 'up'))}>Up</button
									>
									<button
										class="link"
										type="button"
										disabled={b.last || busy}
										aria-label={`Move ${b.name} down`}
										onclick={() => run(() => commands.moveBucket(b.id, 'down'))}>Down</button
									>
									<button
										class="link"
										type="button"
										aria-label={`Edit ${b.name}`}
										onclick={() => startEdit(b)}>Edit</button
									>
									<button
										class="link"
										type="button"
										aria-label={`Delete ${b.name}`}
										onclick={() => (confirming = b.id)}>Delete</button
									>
								{/if}
							</td>
						</tr>
					{/if}
				{/each}
			</tbody>
		</table>
	{/if}

	<h3>Add a bucket</h3>
	<form class="form" onsubmit={add} aria-label="Add a bucket">
		{@render fields(adding, addErrors)}
		{#if addErrors['']}<p class="err wide" role="alert">{addErrors['']}</p>{/if}
		<div class="actions"><button class="btn pri" type="submit" disabled={busy}>Add bucket</button></div>
	</form>

	<h3>Yearly income</h3>
	
	<form class="form" onsubmit={saveRates} oninput={() => (ratesSaved = false)} aria-label="Rates">
		<div class="field">
			<label class="f"
				>Income investments (% a year)
				<input
					type="text"
					inputmode="decimal"
					bind:value={typed.income}
					aria-invalid={rateErrors.income ? 'true' : undefined}
				/>
			</label>
			{#if rateErrors.income}<span class="err" role="alert">{rateErrors.income}</span>{/if}
		</div>
		<div class="field">
			<label class="f"
				>Other investments (% a year)
				<input
					type="text"
					inputmode="decimal"
					bind:value={typed.withdrawal}
					aria-invalid={rateErrors.withdrawal ? 'true' : undefined}
				/>
			</label>
			{#if rateErrors.withdrawal}<span class="err" role="alert">{rateErrors.withdrawal}</span>{/if}
		</div>
		{#if rateErrors['']}<p class="err wide" role="alert">{rateErrors['']}</p>{/if}
		<div class="actions">
			<button class="btn pri" type="submit" disabled={busy}>Save rates</button>
			{#if ratesSaved}<span class="muted" role="status">Saved.</span>{/if}
		</div>
	</form>
</div>

<style>
	.head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 16px;
	}
</style>
