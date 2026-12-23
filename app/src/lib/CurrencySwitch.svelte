<script lang="ts">
	import { commands } from './bindings.ts';
	import { screenError } from './api.ts';
	import { currencyHold } from './currencyHold.svelte.ts';
	import { currencyPicked, dataChanged } from './dataChanged.svelte.ts';

	// The display currency (spec 032), at the top right of every screen. A pick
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

<div class="currency">
	<div
		class="seg"
		role="group"
		aria-label="Display currency"
		title={held ? 'Finish editing first' : undefined}
	>
		{#each ['CAD', 'USD'] as code (code)}
			<button
				type="button"
				aria-pressed={currency === code}
				disabled={held}
				onclick={() => pick(code)}>{code}</button
			>
		{/each}
	</div>
	{#if error}<p class="err" role="alert">{error}</p>{/if}
</div>

<style>
	/* Floated, so each screen's heading row sits beside it. */
	.currency {
		float: right;
		margin: 0 0 8px 16px;
	}
</style>
