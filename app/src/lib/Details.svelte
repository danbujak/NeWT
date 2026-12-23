<!-- The one way to put more behind a short message (docs/ARCHITECTURE.md, "Messages on screen"). -->
<script lang="ts">
	import type { Snippet } from 'svelte';

	let { children }: { children: Snippet } = $props();
</script>

<details>
	<summary>Details...</summary>
	<div>{@render children()}</div>
</details>

<style>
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
