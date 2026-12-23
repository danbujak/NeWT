<script lang="ts">
	import type { Snippet } from 'svelte';

	// A short note with the rest behind **Details…**: the summary and its
	// button on one line, and the extra content below once opened.

	let {
		summary,
		actions,
		children,
		open = $bindable(false)
	}: {
		summary: Snippet;
		/** More buttons or links, after Details…. */
		actions?: Snippet;
		children: Snippet;
		open?: boolean;
	} = $props();
</script>

<div class="line">
	<div>{@render summary()}</div>
	<div class="actions">
		<button class="btn" type="button" aria-expanded={open} onclick={() => (open = !open)}
			>{open ? 'Hide details' : 'Details…'}</button
		>
		{@render actions?.()}
	</div>
</div>
{#if open}
	<div class="more">{@render children()}</div>
{/if}

<style>
	.line {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 16px;
	}
	.actions {
		display: flex;
		flex-shrink: 0;
		gap: 8px;
	}
	.actions :global(.btn) {
		white-space: nowrap;
		text-decoration: none;
	}
	.more {
		margin-top: 10px;
	}
</style>
