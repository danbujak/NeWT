<script lang="ts">
	import { commands } from './bindings.ts';
	import { screenError } from './api.ts';
	import { currencyHold } from './currencyHold.svelte.ts';
	import { currencyPicked, dataChanged } from './dataChanged.svelte.ts';

	// The display currency (spec 032), at the bottom of the sidebar. A pick
	// is saved, then whatever is showing loads again in it.

	/** Changes when the screen or the database does, to read the setting again. */
	let { place }: { place: string } = $props();

	let currency = $state<string | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		void place;
		commands.dashboardCurrency().then(
			(code) => (currency = code),
			// The screen itself reports a database that did not open.
			() => {}
		);
	});

	async function pick(code: string) {
		if (code === currency) return;
		try {
			await commands.setDashboardCurrency(code);
		} catch (e) {
			error = screenError(e).message;
			return;
		}
		error = null;
		currency = code;
		currencyPicked();
		dataChanged();
	}

	const held = $derived(currencyHold.count > 0);
</script>

<div
	class="currency"
	role="group"
	aria-label="Display currency"
	title={held ? 'Finish editing first' : undefined}
>
	{#each ['CAD', 'USD'] as code (code)}
		<button type="button" aria-pressed={currency === code} disabled={held} onclick={() => pick(code)}
			>{code}</button
		>
	{/each}
</div>
{#if error}<p role="alert">{error}</p>{/if}

<style>
	/* A small pill in the sidebar's colours. */
	.currency {
		display: inline-flex;
		gap: 2px;
		padding: 3px;
		border-radius: 999px;
		background: #0f2a1e;
	}
	button {
		border: 0;
		border-radius: 999px;
		background: none;
		color: #8fa79a;
		font-size: 12px;
		font-weight: 600;
		padding: 4px 11px;
		cursor: pointer;
	}
	button[aria-pressed='true'] {
		background: #2b4a3a;
		color: #fff;
	}
	button:disabled {
		opacity: 0.5;
		cursor: default;
	}
	button:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: -2px;
	}
	p {
		margin: 0;
		color: #ffb4b4;
	}
</style>
