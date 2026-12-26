<script lang="ts">
	import { chat, openPane } from './assistant.svelte.ts';

	// The round chat button at the bottom right of every screen (spec 039).
	let button = $state<HTMLButtonElement>();

	// Closing the pane gives the focus back to the button that opened it.
	$effect(() => {
		if (!button || !chat.closed) return;
		chat.closed = false;
		button.focus();
	});
</script>

<button bind:this={button} type="button" aria-label="Chat" title="Chat" onclick={openPane}>
	<svg viewBox="0 0 24 24" aria-hidden="true">
		<path
			d="M21 11.5a8.4 8.4 0 0 1-8.5 8.5 8.9 8.9 0 0 1-3.9-.9L3 21l1.9-5.1A8.4 8.4 0 0 1 4 11.5 8.4 8.4 0 0 1 12.5 3 8.4 8.4 0 0 1 21 11.5z"
		/>
	</svg>
</button>

<style>
	button {
		position: fixed;
		right: 20px;
		bottom: 20px;
		z-index: 20;
		display: grid;
		place-items: center;
		width: 52px;
		height: 52px;
		padding: 0;
		border-radius: 50%;
		border: 1px solid var(--pri-line);
		background: var(--pri-bg);
		color: var(--pri-ink);
		box-shadow: 0 4px 14px rgb(0 0 0 / 0.18);
		cursor: pointer;
	}
	button:focus-visible {
		outline: 3px solid var(--accent);
		outline-offset: 2px;
	}
	svg {
		width: 24px;
		height: 24px;
		fill: none;
		stroke: currentColor;
		stroke-width: 1.8;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
</style>
