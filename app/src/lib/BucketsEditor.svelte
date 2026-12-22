<script lang="ts">
	import { commands, type BucketInput, type BucketRow } from './bindings.ts';
	import { fieldErrors, screenError } from './api.ts';

	// Edit buckets (spec 029): add, rename, reorder and delete. Every rule is
	// checked in the core.

	let {
		buckets,
		groups,
		onchange,
		onclose
	}: {
		buckets: BucketRow[];
		groups: string[];
		onchange: () => Promise<void> | void;
		onclose: () => void;
	} = $props();

	const blank = (): BucketInput => ({ id: '', name: '', group: '', description: '' });

	let adding = $state<BucketInput>(blank());
	let addErrors = $state<Record<string, string>>({});
	let edit = $state<BucketInput | null>(null);
	let editErrors = $state<Record<string, string>>({});
	let confirming = $state<string | null>(null);
	let error = $state<string | null>(null);
	/** True while a write is running, so a double click can't send it twice. */
	let busy = $state(false);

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

	function startEdit(b: BucketRow) {
		edit = { id: b.id, name: b.name, group: b.group, description: b.description };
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
			<thead><tr><th>Bucket</th><th>Group</th><th>What belongs in it</th><th></th></tr></thead>
			<tbody>
				{#each buckets as b (b.id)}
					{#if edit && edit.id === b.id}
						<tr>
							<td colspan="4">
								<form class="form" onsubmit={save} aria-label="Edit bucket">
									{@render fields(edit, editErrors)}
									{#if editErrors['']}<p class="err wide" role="alert">{editErrors['']}</p>{/if}
									<div class="actions">
										<button class="btn pri" type="submit" disabled={busy}>Save</button>
										<button class="btn" type="button" onclick={() => (edit = null)}>Cancel</button>
									</div>
								</form>
							</td>
						</tr>
					{:else}
						<tr>
							<td><b>{b.name}</b></td>
							<td>{b.group}</td>
							<td>{b.description}</td>
							<td style="white-space: nowrap">
								{#if confirming === b.id}
									<span class="confirm">
										Delete {b.name}? What is in it goes back to no bucket.
										<button
											class="btn danger"
											type="button"
											onclick={() => {
												confirming = null;
												run(() => commands.deleteBucket(b.id));
											}}>Delete</button
										>
										<button class="btn" type="button" onclick={() => (confirming = null)}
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
</div>

<style>
	.head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 16px;
	}
</style>
