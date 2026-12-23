<script lang="ts">
	import { holdUnsaved } from './unsaved.svelte.ts';
	import Details from './Details.svelte';
	import { commands, type GroupInput, type GroupRow } from './bindings.ts';
	import { fieldErrors, screenError } from './api.ts';

	// Account groups (spec 007): related accounts, such as a property and its
	// mortgage, that can be listed together. Add, rename and delete.

	let groups = $state<GroupRow[] | null>(null);
	let error = $state<string | null>(null);
	let adding = $state<GroupInput>({ id: '', name: '', notes: '' });
	let addErrors = $state<Record<string, string>>({});
	/** The group being renamed, with its edited fields. */
	let editing = $state<GroupInput | null>(null);
	let editErrors = $state<Record<string, string>>({});
	let confirmingDelete = $state<string | null>(null);
	holdUnsaved(() => editing !== null || adding.name !== '' || adding.notes !== '');

	load();

	async function load() {
		try {
			groups = await commands.groupsList();
		} catch (e) {
			error = screenError(e).message;
		}
	}

	async function add(event: SubmitEvent) {
		event.preventDefault();
		try {
			await commands.saveGroup($state.snapshot(adding));
			adding = { id: '', name: '', notes: '' };
			addErrors = {};
			await load();
		} catch (e) {
			addErrors = fieldErrors(e);
		}
	}

	async function rename(event: SubmitEvent) {
		event.preventDefault();
		if (!editing) return;
		try {
			await commands.saveGroup($state.snapshot(editing));
			editing = null;
			editErrors = {};
			await load();
		} catch (e) {
			editErrors = fieldErrors(e);
		}
	}

	async function remove(id: string) {
		confirmingDelete = null;
		try {
			await commands.deleteGroup(id);
			error = null;
		} catch (e) {
			error = screenError(e).message;
		}
		await load();
	}
</script>

<p class="muted"><a href="/accounts">Accounts</a> / Groups</p>
<h1>Account groups</h1>
<Details>
	A group ties related accounts together, such as a property and its mortgage. Put an account in a
	group from its Edit account form.
</Details>

{#if error}<p class="alert" role="alert">{error}</p>{/if}

<div class="card">
	<h2>Add a group</h2>
	<form class="form" onsubmit={add} aria-label="Add a group">
		<div class="field">
			<label class="f"
				>Name
				<input type="text" bind:value={adding.name} aria-invalid={addErrors.name ? 'true' : undefined} />
			</label>
			{#if addErrors.name}<span class="err" role="alert">{addErrors.name}</span>{/if}
		</div>
		<label class="f"
			>Notes
			<input type="text" bind:value={adding.notes} />
		</label>
		<div class="actions"><button class="btn pri" type="submit">Add group</button></div>
	</form>
	{#if addErrors['']}<p class="err" role="alert">{addErrors['']}</p>{/if}
</div>

{#if groups}
	<div class="card">
		{#if groups.length === 0}
			<p class="muted">No groups yet.</p>
		{:else}
			<table>
				<thead><tr><th>Group</th><th>Notes</th><th class="n">Accounts</th><th></th></tr></thead>
				<tbody>
					{#each groups as g (g.id)}
						{#if editing && editing.id === g.id}
							<tr>
								<td colspan="4">
									<form class="form" onsubmit={rename} aria-label="Rename group">
										<div class="field">
											<label class="f"
												>Name
												<input
													type="text"
													bind:value={editing.name}
													aria-invalid={editErrors.name ? 'true' : undefined}
												/>
											</label>
											{#if editErrors.name}<span class="err" role="alert">{editErrors.name}</span>{/if}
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
							<tr>
								<td><b>{g.name}</b></td>
								<td>{g.notes ?? ''}</td>
								<td class="n">{g.account_count}</td>
								<td style="white-space: nowrap">
									{#if confirmingDelete === g.id}
										<span class="confirm">
											Delete this group?
											<button class="btn danger" type="button" onclick={() => remove(g.id)}>Delete</button>
											<button class="btn cancel" type="button" onclick={() => (confirmingDelete = null)}
												>Cancel</button
											>
										</span>
									{:else}
										<button
											class="link"
											type="button"
											onclick={() => {
												editing = { id: g.id, name: g.name, notes: g.notes ?? '' };
												editErrors = {};
											}}>Rename</button
										>
										<button class="link" type="button" onclick={() => (confirmingDelete = g.id)}
											>Delete</button
										>
									{/if}
								</td>
							</tr>
						{/if}
					{/each}
				</tbody>
			</table>
		{/if}
	</div>
{/if}
