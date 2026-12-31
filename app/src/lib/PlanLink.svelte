<script lang="ts">
	import { readPlan } from './plan.svelte.ts';

	// Allocation's banner to the plan (spec 044): the gaps are there, what to
	// do about them is here.

	const plan = readPlan();
	const toDo = $derived(plan.state.screen?.to_do ?? []);
	const holds = $derived(plan.state.screen?.holds ?? []);
	const summary = $derived.by(() => {
		// Nothing is claimed while the plan is unread.
		if (!plan.state.screen) return 'Plan';
		const [first] = toDo;
		if (!first) return 'No steps planned.';
		const count = toDo.length === 1 ? '1 step to do.' : `${toDo.length} steps to do.`;
		const next = [first.when, first.what].filter(Boolean).join(': ');
		return `${count} Next: ${next}`;
	});
</script>

<div class="banner">
	<div>
		<b>{summary}</b>
		{#if holds.length > 0}
			<div class="holds">Don't buy {holds.map((h) => `${h.what} until ${h.until}`).join(' · ')}</div>
		{/if}
	</div>
	<a class="go" href="/plan">Action this →</a>
</div>

<style>
	.banner {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		align-items: center;
		gap: 10px 20px;
		background: var(--cancel-bg);
		border: 2px solid var(--cancel-line);
		color: var(--cancel-ink);
		border-radius: 12px;
		padding: 12px 16px;
		margin: 0 0 16px;
	}
	.holds {
		font-size: 14px;
	}
	.go {
		background: var(--cancel-ink);
		color: var(--bg);
		border-radius: 9px;
		padding: 10px 20px;
		min-height: 44px;
		display: inline-flex;
		align-items: center;
		font-weight: 700;
		text-decoration: none;
		white-space: nowrap;
	}
</style>
