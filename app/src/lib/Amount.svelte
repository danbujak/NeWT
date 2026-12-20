<script lang="ts">
	import type { Amount } from './bindings.ts';

	// Shows an amount from the core as "1,234.50 CAD", or "unavailable" when
	// the core couldn't work it out (for example a missing FX rate).
	let { value, empty = 'unavailable' }: { value?: Amount | null; empty?: string } = $props();
</script>

{#if value}
	<span class="amt">{value.text} {value.currency}</span>
{:else}
	<span class="muted">{empty}</span>
{/if}
