<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type IncomeSectionInput } from './bindings.ts';
	import { screenError } from './api.ts';

	// The pop-up for a new income entry (spec 036): a name, its dates and,
	// optionally, an earlier entry whose rows it starts from.

	let {
		onclose,
		oncreated
	}: { onclose: () => void; oncreated: (id: string) => void } = $props();

	const year = new Date().getFullYear();
	let form = $state<IncomeSectionInput>({
		id: '',
		name: '',
		from: `${year}-01-01`,
		to: `${year}-12-31`
	});
	let from = $state('');
	let sections = $state<{ value: string; label: string }[] | null>(null);
	let error = $state<string | null>(null);
	let saving = $state(false);

	/** A name that is a year is that year, so its dates follow. */
	function named() {
		const name = form.name.trim();
		if (/^\d{4}$/.test(name)) {
			form.from = `${name}-01-01`;
			form.to = `${name}-12-31`;
		}
	}

	// The latest entry is the one offered to start from.
	onMount(async () => {
		try {
			sections = (await commands.incomeSectionEditor(null)).sections;
			from = sections[0]?.value ?? '';
			if (!sections.length) form.name = String(year);
		} catch (e) {
			error = screenError(e).message;
		}
	});

	async function create(event: Event) {
		event.preventDefault();
		if (saving || !sections) return;
		saving = true;
		try {
			oncreated(await commands.newIncomeSection($state.snapshot(form), from || null));
		} catch (e) {
			error = screenError(e).message;
		} finally {
			saving = false;
		}
	}

	// A modal dialog: centred in the window, with the rest of it blocked.
	function openModal(dialog: HTMLDialogElement) {
		dialog.showModal();
	}
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && !saving && onclose()} />

<dialog
	aria-labelledby="new-entry"
	{@attach openModal}
	oncancel={(e) => saving && e.preventDefault()}
	{onclose}
>
	<h2 id="new-entry">Add income</h2>
	<form onsubmit={create}>
		<label
			>Name <input type="text" bind:value={form.name} oninput={named} placeholder="{year}-Q1" /></label
		>
		<label>From <input type="date" bind:value={form.from} /></label>
		<label>To <input type="date" bind:value={form.to} /></label>
		<label
			>Start with the rows of
			<select bind:value={from}>
				<option value="">Nothing</option>
				{#each sections ?? [] as each (each.value)}
					<option value={each.value}>{each.label}</option>
				{/each}
			</select>
		</label>
		{#if error}<p class="alert" role="alert">{error}</p>{/if}
		<div class="actions">
			<button class="btn pri" type="submit" disabled={saving || !sections}>Create</button>
			<button class="btn cancel" type="button" disabled={saving} onclick={onclose}
				>Cancel</button>
		</div>
	</form>
</dialog>

<style>
	dialog {
		margin: auto;
		width: min(340px, calc(100vw - 32px));
		padding: 22px;
		border: 1px solid var(--line);
		border-radius: 12px;
		background: var(--bg);
		color: var(--ink);
	}
	dialog::backdrop {
		background: rgb(0 0 0 / 0.4);
	}
	form,
	label {
		display: flex;
		flex-direction: column;
		gap: 4px;
	}
	form {
		gap: 14px;
	}
	input,
	select {
		min-height: 40px;
	}
	.alert {
		margin: 0;
	}
</style>
