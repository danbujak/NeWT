<script lang="ts">
	import Details from './Details.svelte';
	import { chat, check, claudeLine, setProvider } from './assistant.svelte.ts';
	import ApiKeyForm from './ApiKeyForm.svelte';

	// Shown in the pane until a connection is chosen (spec 039). Until then
	// NeWT sends nothing to Anthropic.
	const status = $derived(chat.status!);
	const problem = $derived(claudeLine(status));
</script>

<p>What you ask, and the figures needed to answer, are sent to Anthropic.</p>

<section class="choice">
	<h3>Claude plan</h3>
	<p class="muted">
		Uses your Pro or Max plan through Claude Code on this computer. Counts toward the plan's usage
		limits.
	</p>
	{#if status.claude === 'ready'}
		<button class="btn pri" type="button" onclick={() => setProvider('plan')}>Use Claude plan</button
		>
	{:else}
		<p role="status">{problem}</p>
		{#if status.claude !== 'checking'}
			<button class="btn" type="button" onclick={check}>Check again</button>
		{/if}
	{/if}
	<Details>
		<p>
			To install Claude Code, follow <code>code.claude.com/docs/en/setup</code>. Then run
			<code>claude</code> in a terminal and sign in with your Claude account. NeWT never signs you
			in and never sees the sign-in.
		</p>
		<p>
			Sent: your messages, the figures a question needs, today's date and your display currency. No
			account numbers or notes.
		</p>
		<p>
			Anthropic's use and retention of it, including whether it may be used for training, follow
			your settings at <code>claude.ai/settings/data-privacy-controls</code>.
		</p>
	</Details>
</section>

<section class="choice">
	<h3>API key</h3>
	<p class="muted">Billed per use to your Claude Console account, apart from any Claude plan.</p>
	{#if status.api_key}
		<button class="btn pri" type="button" onclick={() => setProvider('api_key')}>Use API key</button>
	{:else}
		<ApiKeyForm onsaved={() => setProvider('api_key')} />
	{/if}
	{#if status.key_problem}<p class="err" role="alert">{status.key_problem}</p>{/if}
</section>

<style>
	.choice {
		margin-bottom: 12px;
		border: 1px solid var(--line);
		border-radius: 12px;
		padding: 14px;
		overflow-wrap: anywhere;
	}
	h3 {
		margin: 0 0 4px;
		font-size: 16px;
	}
</style>
