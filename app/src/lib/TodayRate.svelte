<script module lang="ts">
	// When each database last asked the Bank, so moving between screens
	// doesn't ask again.
	const asked = new Map<string, number>();
	const AGAIN_AFTER = 60 * 60 * 1000;

	/** For tests. */
	export function forgetAsked() {
		asked.clear();
	}
</script>

<script lang="ts">
	import { commands, type TodayRate } from './bindings.ts';
	import { currencyHold } from './currencyHold.svelte.ts';
	import { currencyPicked, dataChanged, onDataChanged } from './dataChanged.svelte.ts';
	import { unsavedHold } from './unsaved.svelte.ts';

	// Today's USD to CAD rate, above the currency switch (spec 032).

	/** `place` changes with the screen; the rate is read again then. */
	let { place, database }: { place: string; database: string } = $props();

	let shown = $state<TodayRate | null>(null);

	async function read() {
		try {
			shown = await commands.todayRate();
		} catch {
			// The screen itself reports a database that did not open.
			shown = null;
		}
	}

	/** Asks the Bank when the stored rate isn't today's. */
	async function load(path: string) {
		await read();
		if (shown?.current) return;
		const last = asked.get(path);
		if (last !== undefined && Date.now() - last < AGAIN_AFTER) return;
		asked.set(path, Date.now());
		try {
			if (!(await commands.fetchTodayRate())) return;
		} catch {
			// Offline: the stored rate and its day stay on view.
			return;
		}
		await read();
		// An open Record snapshot panel works its figures out again.
		currencyPicked();
		// The screen loads again at the new rate, unless that would lose typing.
		const typing = document.activeElement?.matches('input, textarea, select') ?? false;
		if (!typing && currencyHold.count === 0 && unsavedHold.count === 0) dataChanged();
	}

	$effect(() => {
		void place;
		void load(database);
	});
	onDataChanged(read);
</script>

{#if shown}
	<p>
		1 USD = {shown.rate} CAD
		<small>{shown.source}, {shown.day}</small>
	</p>
{/if}

<style>
	p {
		margin: 0;
		padding: 0 8px 8px;
		font-size: 13px;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
		color: var(--sideink);
	}
	small {
		display: block;
		font-size: 11px;
		font-weight: 400;
		color: #8fa79a;
	}
</style>
