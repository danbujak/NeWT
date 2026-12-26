<script lang="ts">
	import { open } from '@tauri-apps/plugin-dialog';
	import Details from './Details.svelte';
	import {
		chat,
		check,
		claudeLine,
		refresh,
		setClaudePath,
		setModel,
		setProvider
	} from './assistant.svelte.ts';
	import { screenError } from './api.ts';

	// The Chat section of Settings (spec 039).
	void refresh();

	const status = $derived(chat.status);

	async function pickFile() {
		try {
			const picked = await open({ multiple: false });
			if (typeof picked === 'string') await setClaudePath(picked);
		} catch (e) {
			chat.problem = screenError(e).message;
		}
	}
</script>

<div class="card">
	<h2>Chat</h2>
	{#if chat.problem}<p class="err" role="alert">{chat.problem}</p>{/if}
	{#if status}
		<p>
			<b>Connect with:</b>
			{#if status.provider === 'plan'}Claude plan{:else}Not chosen{/if}
		</p>
		{#if status.provider !== 'plan'}
			<p class="muted">What you ask, and the figures needed to answer, are sent to Anthropic.</p>
			<div class="actions">
				<button class="btn" type="button" onclick={() => setProvider('plan')}>Use Claude plan</button
				>
			</div>
		{/if}
		<p>
			<b>Claude Code:</b>
			{claudeLine(status) ?? 'Found and signed in.'}
		</p>
		{#if status.claude_path}<p><code>{status.claude_path}</code></p>{/if}
		<div class="actions">
			<button class="btn" type="button" onclick={check}>Check again</button>
			<button class="btn" type="button" onclick={pickFile}>Choose file…</button>
			{#if status.chosen_claude_path}
				<button class="btn" type="button" onclick={() => setClaudePath(null)}
					>Search for it instead</button
				>
			{/if}
		</div>
		<label class="f model">
			Model
			<select value={status.model} onchange={(e) => setModel(e.currentTarget.value)}>
				{#each status.models as model (model.id)}
					<option value={model.id}>{model.name}</option>
				{/each}
			</select>
		</label>
		<Details>
			<p>Changing the connection or the model starts a new chat.</p>
			<p>List prices per million tokens on {status.prices_date}:</p>
			<ul>
				{#each status.models as model (model.id)}
					<li>{model.name}: {model.price}</li>
				{/each}
			</ul>
		</Details>
	{/if}
</div>

<style>
	code {
		word-break: break-all;
	}
	.model {
		max-width: 320px;
		margin: 16px 0 6px;
	}
</style>
