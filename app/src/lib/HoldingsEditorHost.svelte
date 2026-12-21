<script lang="ts">
	// Test-only wrapper: gives HoldingsEditor reactive rows to bind to, as the
	// entry form does.
	import HoldingsEditor from './HoldingsEditor.svelte';
	import type { HoldingInput, SecurityChoice } from './bindings.ts';

	let {
		initial,
		choices,
		errors = {},
		onchange,
		onsecuritycreated
	}: {
		initial: HoldingInput[];
		choices: SecurityChoice[];
		errors?: Record<string, string>;
		onchange?: () => void;
		onsecuritycreated?: () => Promise<void>;
	} = $props();
	// svelte-ignore state_referenced_locally
	let rows = $state<HoldingInput[]>(structuredClone(initial));
</script>

<HoldingsEditor bind:rows {choices} {errors} {onchange} {onsecuritycreated} />
