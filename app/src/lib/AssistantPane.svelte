<script lang="ts">
	import { tick } from 'svelte';
	import { open } from '@tauri-apps/plugin-dialog';
	import Details from './Details.svelte';
	import AssistantSetup from './AssistantSetup.svelte';
	import ApiKeyForm from './ApiKeyForm.svelte';
	import DraftCard from './DraftCard.svelte';
	import {
		attach,
		chat,
		check,
		claudeLine,
		closePane,
		newChat,
		ready,
		removeFile,
		send,
		sending,
		setProvider,
		stop,
		type Turn
	} from './assistant.svelte.ts';

	// The chat pane on the right of every screen (spec 039). Replies are shown
	// as plain text: nothing in them becomes HTML, a link or an image.

	const status = $derived(chat.status);
	const chosen = $derived(Boolean(status?.provider));
	const busy = $derived(sending());
	// The pane keeps the last answer while a new check runs.
	const trouble = $derived(
		status?.provider === 'plan' && status.claude !== 'ready' ? claudeLine(status) : null
	);
	const noKey = $derived(status?.provider === 'api_key' && !status.api_key);

	let pane = $state<HTMLElement>();
	let box = $state<HTMLTextAreaElement>();
	let list = $state<HTMLDivElement>();
	/** Follows a growing reply unless the user has scrolled up. */
	let follow = true;

	// Takes the focus when opened, so that Escape works, and moves it on to
	// the box when that appears, unless the user is busy elsewhere.
	let opened = false;
	$effect(() => {
		if (!pane) return;
		const elsewhere =
			opened && !pane.contains(document.activeElement) && document.activeElement !== document.body;
		opened = true;
		if (elsewhere) return;
		(box ?? pane).focus();
	});

	/** The last finished reply, for screen readers. */
	const spoken = $derived(chat.turns.findLast((t) => t.finished)?.reply ?? '');

	$effect(() => {
		const last = chat.turns[chat.turns.length - 1];
		void [chat.turns.length, last?.reply, last?.looking, last?.sent.length, last?.finished];
		void last?.card?.id;
		void tick().then(() => {
			if (list && follow) list.scrollTop = list.scrollHeight;
		});
	});

	function scrolled() {
		if (list) follow = list.scrollHeight - list.scrollTop - list.clientHeight < 40;
	}

	function submit() {
		follow = true;
		void send();
	}

	function keydown(e: KeyboardEvent) {
		if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
			e.preventDefault();
			submit();
		}
	}

	const nothing = $derived(!chat.input.trim() && !chat.files.length);

	async function pick() {
		const picked = await open({
			multiple: true,
			filters: [{ name: 'Statements', extensions: ['pdf', 'csv', 'txt', 'png', 'jpg', 'jpeg'] }]
		});
		if (picked) await attach(picked);
		box?.focus();
	}

	/** Escape closes the pane, and nothing else sees it. */
	function escape(e: KeyboardEvent) {
		if (e.key !== 'Escape' || e.defaultPrevented) return;
		e.preventDefault();
		e.stopPropagation();
		closePane();
	}

	const lookups = (turn: Turn) =>
		turn.sent.length === 1 ? 'Sent: 1 lookup' : `Sent: ${turn.sent.length} lookups`;

	const toSettings = ['claude_not_found', 'key_refused', 'model_unavailable'];
</script>

<!-- The key handler only catches Escape on its way out of the pane. -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<aside aria-label="Chat" tabindex="-1" bind:this={pane} onkeydown={escape}>
	<div class="spoken" aria-live="polite">{spoken}</div>
	<header>
		<h2>Chat</h2>
		{#if chat.cost}<span class="muted">{chat.cost}</span>{/if}
		<button class="link" type="button" onclick={newChat}>New chat</button>
		<button class="link x" type="button" aria-label="Close chat" title="Close" onclick={closePane}
			>✕</button
		>
	</header>
	{#if chat.cost}
		<Details>An estimate from list prices. The Claude Console has the real bill.</Details>
	{/if}

	<div class="messages" bind:this={list} onscroll={scrolled}>
		{#if chat.problem}<p class="alert" role="alert">{chat.problem}</p>{/if}
		{#if !status}
			{#if !chat.problem}<p class="muted">Loading…</p>{/if}
		{:else if !chosen}
			<AssistantSetup />
		{:else if chat.turns.length === 0}
			<p class="muted">Ask about your figures.</p>
		{/if}

		{#each chat.turns as turn (turn.id)}
			<div class="you">
				{#if turn.files.length}
					<ul class="files" aria-label="Attached files">
						{#each turn.files as file (file.path)}
							<li>{file.name} <span class="muted">{file.size}</span></li>
						{/each}
					</ul>
				{/if}
				{#if turn.text}<div class="words">{turn.text}</div>{/if}
			</div>
			{#if turn.reply}<div class="reply">{turn.reply}</div>{/if}
			{#if turn.card}
				<DraftCard
					card={turn.card}
					choices={turn.choices}
					onchange={(card) => (turn.card = card)}
				/>
			{/if}
			{#if !turn.finished}
				<p class="muted" role="status">
					{turn.looking ? `Looking up ${turn.looking}…` : 'Thinking…'}
				</p>
			{/if}
			{#if turn.line}<p class="muted">{turn.line}</p>{/if}
			{#if turn.failed}
				<div class="alert" role="alert">
					<p>{turn.failed.line}</p>
					{#if turn.failed.resets}<p>It resets {turn.failed.resets}.</p>{/if}
					{#if turn.failed.detail}<Details><span class="pre">{turn.failed.detail}</span></Details>{/if}
					{#if toSettings.includes(turn.failed.error)}<p><a href="/settings">Settings</a></p>{/if}
					{#if turn.failed.error === 'network'}
						<button
							class="btn"
							type="button"
							disabled={busy || !ready(status)}
							onclick={() => send(turn)}>Try again</button
						>
					{/if}
				</div>
			{/if}
			{#if turn.sent.length}
				<details class="sent">
					<summary>{lookups(turn)}</summary>
					{#each turn.sent as lookup, i (i)}
						<p>{lookup.summary}</p>
						<pre>{lookup.content}</pre>
					{/each}
				</details>
			{/if}
		{/each}
	</div>

	{#if chosen}
		{#if trouble}
			<div class="note" role="status">
				<p>{trouble}</p>
				<div class="actions">
					{#if status?.claude !== 'checking'}
						<button class="btn" type="button" onclick={check}>Check again</button>
					{/if}
					{#if status?.api_key}
						<button class="btn" type="button" onclick={() => setProvider('api_key')}
							>Use API key</button
						>
					{:else}
						<a class="btn" href="/settings">Set up an API key</a>
					{/if}
				</div>
			</div>
		{/if}
		{#if noKey}
			<div class="note">
				<p role="status">{status?.key_problem ?? 'No API key is saved.'}</p>
				<ApiKeyForm />
			</div>
		{/if}
		<form
			onsubmit={(e) => {
				e.preventDefault();
				submit();
			}}
		>
			{#if chat.attachProblem}<p class="alert" role="alert">{chat.attachProblem}</p>{/if}
			{#if chat.files.length}
				<p class="whole">
					The whole file is sent to Claude, including any names and account numbers on it.
				</p>
				<ul class="chips" aria-label="Files to send">
					{#each chat.files as file (file.path)}
						<li>
							<span class="name">{file.name}</span>
							<span class="muted">{file.size}</span>
							<button
								class="link"
								type="button"
								aria-label={`Remove ${file.name}`}
								title="Remove"
								disabled={chat.attaching}
								onclick={() => removeFile(file.path)}>✕</button
							>
						</li>
					{/each}
				</ul>
			{/if}
			<textarea
				bind:this={box}
				bind:value={chat.input}
				aria-label="Message"
				placeholder="Message"
				rows="3"
				onkeydown={keydown}
			></textarea>
			<div class="buttons">
				<button class="btn" type="button" disabled={chat.attaching} onclick={pick}>Attach</button>
				{#if busy}
					<button class="btn cancel" type="button" onclick={stop}>Stop</button>
				{:else}
					<button
						class="btn pri"
						type="submit"
						disabled={!ready(status) || nothing || chat.attaching}>Send</button
					>
				{/if}
			</div>
		</form>
	{/if}
</aside>

<style>
	aside {
		display: flex;
		flex-direction: column;
		gap: 10px;
		width: 360px;
		max-width: 100vw;
		height: 100vh;
		position: sticky;
		top: 0;
		z-index: 20;
		padding: 16px;
		background: var(--bg);
		border-left: 1px solid var(--line);
	}
	/* Narrower than 1280px, it lies over the right side of the screen. */
	@media (max-width: 1279px) {
		aside {
			position: fixed;
			right: 0;
			box-shadow: -8px 0 24px rgb(0 0 0 / 0.18);
		}
	}
	aside:focus {
		outline: none;
	}
	.spoken {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
		white-space: nowrap;
	}
	header {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	header h2 {
		margin: 0;
		margin-right: auto;
	}
	.x {
		font-size: 18px;
		min-width: 32px;
	}
	.messages {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		overflow-wrap: anywhere;
	}
	.messages p {
		margin: 6px 0;
	}
	.you {
		margin: 12px 0 8px auto;
		width: fit-content;
		max-width: 85%;
		padding: 8px 12px;
		border-radius: 12px;
		background: var(--panel);
		border: 1px solid var(--line);
	}
	.words,
	.reply,
	.pre {
		white-space: pre-wrap;
	}
	.sent {
		font-size: 13px;
		color: var(--ink2);
		margin: 6px 0;
	}
	.sent summary {
		cursor: pointer;
		width: fit-content;
	}
	pre {
		max-height: 180px;
		overflow: auto;
		white-space: pre-wrap;
		margin: 0 0 10px;
		padding: 8px;
		border-radius: 8px;
		background: var(--panel);
		font-size: 12px;
	}
	.note {
		margin: 0;
	}
	.note p {
		margin: 0 0 8px;
	}
	form {
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	form p {
		margin: 0;
	}
	.buttons {
		display: flex;
		justify-content: space-between;
	}
	.whole {
		font-size: 13px;
		color: var(--ink2);
	}
	.chips,
	.files {
		list-style: none;
		margin: 0;
		padding: 0;
		font-size: 13px;
		overflow-wrap: anywhere;
	}
	.chips {
		display: flex;
		flex-direction: column;
		gap: 4px;
		max-height: 150px;
		overflow-y: auto;
	}
	.chips li {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 2px 4px 2px 10px;
		border: 1px solid var(--line);
		border-radius: 8px;
		background: var(--panel);
	}
	.chips .name {
		margin-right: auto;
		min-width: 0;
	}
	.chips span.muted {
		white-space: nowrap;
	}
	textarea {
		width: 100%;
		resize: none;
	}
</style>
