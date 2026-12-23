<script lang="ts">
	import type { Snippet } from 'svelte';

	// The one way to put more behind a short message (AGENTS.md, "UI messages").
	// With a `summary`, the note and a Details… button share one line and the
	// extra content opens below. Without one, it is a small "Details…" line to
	// put under a message or a title.

	let {
		summary,
		actions,
		children,
		open = $bindable(false)
	}: {
		summary?: Snippet;
		/** More buttons or links, after Details…. Only with a `summary`. */
		actions?: Snippet;
		children: Snippet;
		open?: boolean;
	} = $props();
</script>

{#if summary}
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
{:else}
	<details bind:open>
		<summary>Details…</summary>
		<div>{@render children()}</div>
	</details>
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
	details {
		font-size: 14px;
		color: var(--ink2);
		margin: 4px 0;
	}
	/* Under a page title it takes the subtitle's place. */
	:global(h1) + details {
		margin: 0 0 22px;
	}
	summary {
		cursor: pointer;
		width: fit-content;
	}
</style>
