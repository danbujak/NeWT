// The plan (spec 044) as the Dashboard and Allocation read it. A failed read
// leaves their card out: the Plan screen shows the error.

import { onMount } from 'svelte';
import { commands, type PlanScreen } from './bindings.ts';
import { onDataChanged } from './dataChanged.svelte.ts';

/** Call it while a component is set up. */
export function readPlan() {
	const state = $state<{ screen: PlanScreen | null }>({ screen: null });
	async function load() {
		try {
			state.screen = await commands.planScreen();
		} catch {
			state.screen = null;
		}
	}
	onMount(load);
	onDataChanged(load);
	return { state, load };
}
