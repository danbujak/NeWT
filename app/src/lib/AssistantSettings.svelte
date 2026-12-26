<script lang="ts">
	import { open } from '@tauri-apps/plugin-dialog';
	import Details from './Details.svelte';
	import {
		chat,
		check,
		claudeLine,
		refresh,
		removeKey,
		setClaudePath,
		setModel,
		setProvider
	} from './assistant.svelte.ts';
	import { screenError } from './api.ts';
	import ApiKeyForm from './ApiKeyForm.svelte';

	// The Chat section of Settings (spec 039).
	void refresh();

	const status = $derived(chat.status);
	let replacing = $state(false);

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
			{#if status.provider === 'plan'}Claude plan{:else if status.provider === 'api_key'}API key{:else}Not
				chosen{/if}
		</p>
		{#if !status.provider}
			<p class="muted">What you ask, and the figures needed to answer, are sent to Anthropic.</p>
		{/if}
		<div class="actions">
			{#if status.provider !== 'plan'}
				<button class="btn" type="button" onclick={() => setProvider('plan')}>Use Claude plan</button
				>
			{/if}
			{#if status.provider !== 'api_key' && status.api_key}
				<button class="btn" type="button" onclick={() => setProvider('api_key')}>Use API key</button
				>
			{/if}
		</div>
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
		<p>
			<b>API key:</b>
			{status.key_problem ?? (status.api_key ? 'Saved.' : 'None saved.')}
		</p>
		{#if status.api_key && !replacing}
			<div class="actions">
				<button class="btn" type="button" onclick={() => (replacing = true)}>Replace key</button>
				<button class="btn danger" type="button" onclick={removeKey}>Remove key</button>
			</div>
		{:else}
			<div class="key">
				<ApiKeyForm onsaved={() => (replacing = false)} />
				{#if replacing}
					<button class="btn cancel" type="button" onclick={() => (replacing = false)}>Cancel</button
					>
				{/if}
			</div>
		{/if}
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
	.key {
		max-width: 420px;
	}
	.model {
		max-width: 320px;
		margin: 16px 0 6px;
	}
</style>
