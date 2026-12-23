<script lang="ts">
	import { holdUnsaved } from './unsaved.svelte.ts';
	import Details from './Details.svelte';
	import type { ListChoice } from './bindings.ts';
	import { fieldErrors } from './api.ts';

	// One editable list on the Lists screen (spec 013): a table with Up, Down,
	// Edit and Delete, and an add form. It only shows what the core gives it and
	// sends what was typed; every rule is checked in the core.

	export type ListRow = {
		id: string;
		name: string;
		account_count: number;
		first: boolean;
		last: boolean;
		/** The row's stored value for each field key. */
		values: Record<string, string>;
		/** A colour shown beside the name. */
		swatch?: string;
	};
	export type ListField = {
		key: string;
		label: string;
		choices: ListChoice[];
		/** The choice a new item starts with. */
		initial: string;
		/** When set, the field is shown as text while accounts use the item. */
		lockedHint?: string;
	};

	let {
		title,
		noun,
		addTitle,
		addButton,
		rows,
		fields,
		error,
		editing,
		note,
		onedit,
		onsave,
		ondelete,
		onmove
	}: {
		title: string;
		/** "type" or "tax treatment", for aria labels. */
		noun: string;
		addTitle: string;
		addButton: string;
		rows: ListRow[];
		fields: ListField[];
		error: string | null;
		/** The ID of the row being edited anywhere on the screen, or null. */
		editing: string | null;
		note?: string;
		onedit: (id: string | null) => void;
		onsave: (input: Record<string, string>) => Promise<void>;
		ondelete: (id: string) => Promise<void>;
		onmove: (id: string, direction: 'up' | 'down') => Promise<void>;
	} = $props();

	const blank = () => ({
		id: '',
		name: '',
		...Object.fromEntries(fields.map((f) => [f.key, f.initial]))
	});

	let adding = $state<Record<string, string>>(blank());
	let addErrors = $state<Record<string, string>>({});
	let edit = $state<Record<string, string>>({});
	let editErrors = $state<Record<string, string>>({});
	let confirming = $state<string | null>(null);
	/** True while a write is running, so a double click can't send it twice. */
	let busy = $state(false);
	holdUnsaved(() => rows.some((r) => r.id === editing) || (adding.name ?? '') !== '');

	const label = (field: ListField, value: string) =>
		field.choices.find((c) => c.value === value)?.label ?? value;

	/** Runs a move or delete one at a time. */
	async function once(action: () => Promise<void>) {
		if (busy) return;
		busy = true;
		try {
			await action();
		} finally {
			busy = false;
		}
	}

	function startEdit(row: ListRow) {
		edit = { id: row.id, name: row.name, ...row.values };
		editErrors = {};
		confirming = null;
		onedit(row.id);
	}

	async function add(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		busy = true;
		try {
			await onsave($state.snapshot(adding));
			adding = blank();
			addErrors = {};
		} catch (e) {
			addErrors = fieldErrors(e);
		} finally {
			busy = false;
		}
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		busy = true;
		try {
			const id = edit.id;
			await onsave($state.snapshot(edit));
			// Don't close an edit that was started on another row while saving.
			if (editing === id) onedit(null);
			editErrors = {};
		} catch (e) {
			editErrors = fieldErrors(e);
		} finally {
			busy = false;
		}
	}
</script>

<div class="card">
	<h2>{title}</h2>
	{#if error}<p class="alert" role="alert">{error}</p>{/if}
	<table>
		<thead>
			<tr>
				<th>Name</th>
				{#each fields as f (f.key)}<th>{f.label}</th>{/each}
				<th class="n">Accounts</th>
				<th></th>
			</tr>
		</thead>
		<tbody>
			{#each rows as row (row.id)}
				{#if editing === row.id}
					<tr>
						<td colspan={fields.length + 3}>
							<form class="form" onsubmit={save} aria-label="Edit {noun}">
								<div class="field">
									<label class="f"
										>Name
										<input
											type="text"
											bind:value={edit.name}
											aria-invalid={editErrors.name ? 'true' : undefined}
										/>
									</label>
									{#if editErrors.name}<span class="err" role="alert">{editErrors.name}</span>{/if}
								</div>
								{#each fields as f (f.key)}
									<div class="field">
										{#if f.lockedHint && row.account_count > 0}
											<span class="f"
												>{f.label}
												<b>{label(f, row.values[f.key])}</b>
												<span class="muted">{f.lockedHint}</span>
											</span>
										{:else}
											<label class="f"
												>{f.label}
												<select bind:value={edit[f.key]}>
													{#each f.choices as c (c.value)}
														<option value={c.value}>{c.label}</option>
													{/each}
												</select>
											</label>
										{/if}
										{#if editErrors[f.key]}<span class="err" role="alert">{editErrors[f.key]}</span
											>{/if}
									</div>
								{/each}
								{#if editErrors[''] ?? editErrors.id}<p class="err wide" role="alert">{editErrors[''] ?? editErrors.id}</p>{/if}
								<div class="actions">
									<button class="btn pri" type="submit" disabled={busy}>Save</button>
									<button class="btn cancel" type="button" onclick={() => onedit(null)}>Cancel</button>
								</div>
							</form>
						</td>
					</tr>
				{:else}
					<tr>
						<td>
							{#if row.swatch}<i class="swatch" style="background: {row.swatch}"></i>{/if}<b
								>{row.name}</b
							>
						</td>
						{#each fields as f (f.key)}<td>{label(f, row.values[f.key])}</td>{/each}
						<td class="n">{row.account_count === 0 ? 'None' : row.account_count}</td>
						<td style="white-space: nowrap">
							{#if confirming === row.id}
								<span class="confirm">
									Delete {row.name}?
									<button
										class="btn danger"
										type="button"
										onclick={async () => {
											confirming = null;
											await once(() => ondelete(row.id));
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
									disabled={row.first || busy}
									aria-label="Move {row.name} up"
									onclick={() => once(() => onmove(row.id, 'up'))}>Up</button
								>
								<button
									class="link"
									type="button"
									disabled={row.last || busy}
									aria-label="Move {row.name} down"
									onclick={() => once(() => onmove(row.id, 'down'))}>Down</button
								>
								<button
									class="link"
									type="button"
									aria-label="Edit {row.name}"
									onclick={() => startEdit(row)}>Edit</button
								>
								<button
									class="link"
									type="button"
									aria-label="Delete {row.name}"
									onclick={() => (confirming = row.id)}>Delete</button
								>
							{/if}
						</td>
					</tr>
				{/if}
			{/each}
		</tbody>
	</table>
	{#if rows.length === 0}<p class="muted">None yet.</p>{/if}
	{#if note}<Details>{note}</Details>{/if}

	<h3>{addTitle}</h3>
	<form class="form" onsubmit={add} aria-label={addTitle}>
		<div class="field">
			<label class="f"
				>Name
				<input
					type="text"
					bind:value={adding.name}
					aria-invalid={addErrors.name ? 'true' : undefined}
				/>
			</label>
			{#if addErrors.name}<span class="err" role="alert">{addErrors.name}</span>{/if}
		</div>
		{#each fields as f (f.key)}
			<div class="field">
				<label class="f"
					>{f.label}
					<select bind:value={adding[f.key]}>
						{#each f.choices as c (c.value)}
							<option value={c.value}>{c.label}</option>
						{/each}
					</select>
				</label>
				{#if addErrors[f.key]}<span class="err" role="alert">{addErrors[f.key]}</span>{/if}
			</div>
		{/each}
		{#if addErrors[''] ?? addErrors.id}<p class="err wide" role="alert">{addErrors[''] ?? addErrors.id}</p>{/if}
		<div class="actions"><button class="btn pri" type="submit" disabled={busy}>{addButton}</button></div>
	</form>
</div>

<style>
	.swatch {
		display: inline-block;
		width: 12px;
		height: 12px;
		border-radius: 3px;
		margin-right: 8px;
	}
</style>
