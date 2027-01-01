<script lang="ts">
	import {
		commands,
		type IncomeCategoryInput,
		type IncomeCategoryRow,
		type IncomeEditor
	} from './bindings.ts';
	import { screenError } from './api.ts';
	import { onMount } from 'svelte';
	import { holdUnsaved } from './unsaved.svelte.ts';

	// The categories lines are filed under (spec 036).

	let {
		screen,
		adding = null,
		addOnly = false,
		onchange,
		onclose
	}: {
		screen: Pick<IncomeEditor, 'categories' | 'types'>;
		/** A type to open the new-category form for. */
		adding?: string | null;
		/** Amounts are unsaved, so existing categories stay as they are. */
		addOnly?: boolean;
		onchange: () => Promise<void>;
		onclose: () => void;
	} = $props();

	let editing = $state<{ form: IncomeCategoryInput; shown: IncomeCategoryInput | null } | null>(
		null
	);
	let deleting = $state<IncomeCategoryRow | null>(null);
	let error = $state<string | null>(null);
	let saving = $state(false);

	let section: HTMLElement;

	holdUnsaved(() => editing !== null);
	onMount(() => {
		if (adding) add(adding);
		// The button that opened this can be far down the page.
		section.scrollIntoView?.({ block: 'nearest' });
	});

	const choices = $derived(
		screen.types.find((t) => t.value === editing?.form.kind)?.counts_as ?? []
	);
	const locked = $derived(
		screen.categories.some((c) => c.form.id === editing?.form.id && c.has_lines)
	);

	function add(kind = 'spending') {
		error = null;
		deleting = null;
		const direction = kind === 'income' ? 'in' : 'out';
		editing = { form: { id: '', name: '', kind, counts_as: 'none', direction }, shown: null };
	}

	function typePicked() {
		const form = editing!.form;
		if (!choices.some((c) => c.value === form.counts_as)) form.counts_as = 'none';
		if (form.id === '') form.direction = form.kind === 'income' ? 'in' : 'out';
	}

	async function run(command: () => Promise<unknown>) {
		try {
			await command();
			error = null;
			await onchange();
			return true;
		} catch (e) {
			error = screenError(e).message;
			return false;
		}
	}

	async function save(event: Event) {
		event.preventDefault();
		if (saving) return;
		saving = true;
		const { form, shown } = $state.snapshot(editing!);
		if (await run(() => commands.saveIncomeCategory(form, shown))) {
			editing = null;
			// Opened to add one: that is done.
			if (adding && !shown) onclose();
		}
		saving = false;
	}

	async function remove() {
		if (await run(() => commands.deleteIncomeCategory(deleting!.form.id))) deleting = null;
	}
</script>

<section class="card" aria-label="Categories" bind:this={section}>
	<div class="top">
		<h2>Categories</h2>
		<div class="actions">
			<button class="btn" type="button" disabled={editing !== null} onclick={() => add()}
				>Add a category</button
			>
			<button class="btn" type="button" disabled={editing !== null} onclick={onclose}>Done</button>
		</div>
	</div>
	{#if error}<p class="alert" role="alert">{error}</p>{/if}
	{#if addOnly}
		<p class="note" role="status">Save your amounts to change existing categories.</p>
	{/if}

	{#if editing}
		<form class="edit" aria-label="Category" onsubmit={save}>
			<div class="form">
				<label class="f">Name <input type="text" bind:value={editing.form.name} /></label>
				<label class="f"
					>Type
					<select bind:value={editing.form.kind} disabled={locked} onchange={typePicked}>
						{#each screen.types as type (type.value)}
							<option value={type.value}>{type.label}</option>
						{/each}
					</select>
				</label>
				<label class="f"
					>Counts as
					<select bind:value={editing.form.counts_as} disabled={choices.length < 2}>
						{#each choices as choice (choice.value)}
							<option value={choice.value}>{choice.label}</option>
						{/each}
					</select>
				</label>
				<label class="f"
					>Usual direction
					<select bind:value={editing.form.direction}>
						<option value="in">Money in</option>
						<option value="out">Money out</option>
					</select>
				</label>
			</div>
			<div class="actions">
				<button class="btn pri" type="submit" disabled={saving}>Save category</button>
				<button class="btn cancel" type="button" onclick={() => (editing = null)}>Cancel</button>
			</div>
		</form>
	{/if}

	{#if deleting}
		<div class="actions confirm" role="group" aria-label="Delete category">
			<span>Delete the {deleting.form.name} category?</span>
			<button class="btn danger" type="button" onclick={remove}>Delete</button>
			<button class="btn cancel" type="button" onclick={() => (deleting = null)}>Cancel</button>
		</div>
	{/if}

	<div class="scroll">
		<table aria-label="Categories">
			<thead>
				<tr>
					<th>Name</th>
					<th>Type</th>
					<th>Counts as</th>
					<th>Usual direction</th>
					<th></th>
				</tr>
			</thead>
			<tbody>
				{#each screen.categories as row (row.form.id)}
					<tr>
						<td>{row.form.name}</td>
						<td>{row.type_label}</td>
						<td>
							{row.form.counts_as === 'none' && row.form.kind !== 'deductions' ? '' : row.counts_as_label}
						</td>
						<td>{row.form.direction === 'in' ? 'Money in' : 'Money out'}</td>
						<td class="n">
							<button
								class="link"
								type="button"
								aria-label={`Move ${row.form.name} up`}
								disabled={row.first || addOnly || editing !== null}
								onclick={() => run(() => commands.moveIncomeCategory(row.form.id, true))}>↑</button
							>
							<button
								class="link"
								type="button"
								aria-label={`Move ${row.form.name} down`}
								disabled={row.last || addOnly || editing !== null}
								onclick={() => run(() => commands.moveIncomeCategory(row.form.id, false))}>↓</button
							>
							<button
								class="link"
								type="button"
								aria-label={`Edit category ${row.form.name}`}
								disabled={addOnly || editing !== null}
								onclick={() => {
									error = null;
									deleting = null;
									editing = { form: { ...row.form }, shown: { ...row.form } };
								}}>Edit</button
							>
							{#if !row.has_lines}
								<button
									class="link remove"
									type="button"
									aria-label={`Delete category ${row.form.name}`}
									disabled={addOnly || editing !== null}
									onclick={() => (deleting = row)}>Delete</button
								>
							{/if}
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
</section>

<style>
	.edit,
	.confirm {
		margin-bottom: 14px;
	}
	.edit .actions {
		margin-top: 14px;
	}
	.remove {
		color: var(--down);
	}
	.link:disabled {
		opacity: 0.4;
		cursor: default;
	}
</style>
