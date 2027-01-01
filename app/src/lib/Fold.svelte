<script lang="ts">
	import { untrack, type Snippet } from 'svelte';

	// A section under a heading that closes it (spec 030).

	let {
		title,
		open,
		ontoggle,
		children
	}: { title: string; open: boolean; ontoggle: () => void; children: Snippet } = $props();

	// Drawn when first opened, then only hidden, so nothing typed or picked
	// inside is lost.
	let drawn = $state(untrack(() => open));
	$effect(() => {
		if (open) drawn = true;
	});
</script>

<h2>
	<button type="button" aria-expanded={open} onclick={ontoggle}>
		<span aria-hidden="true">{open ? '▾' : '▸'}</span>
		{title}
	</button>
</h2>
{#if drawn}
	<div hidden={!open}>{@render children()}</div>
{/if}

<style>
	h2 {
		margin: 24px 0 14px;
	}
	button {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 0;
		border: 0;
		background: none;
		color: inherit;
		font: inherit;
		cursor: pointer;
	}
	span {
		width: 1em;
		color: var(--ink2);
	}
</style>
