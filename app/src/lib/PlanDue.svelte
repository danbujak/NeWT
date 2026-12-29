<script lang="ts">
	import { commands } from './bindings.ts';
	import { screenError } from './api.ts';
	import PlanTag from './PlanTag.svelte';
	import { readPlan } from './plan.svelte.ts';

	// The Dashboard's "Due next" card (spec 044): the next two steps and what
	// not to buy. It is left out when there is neither.

	const plan = readPlan();
	const next = $derived(plan.state.screen?.to_do.slice(0, 2) ?? []);
	const holds = $derived(plan.state.screen?.holds ?? []);
	let error = $state<string | null>(null);

	async function done(id: string) {
		try {
			await commands.setPlanStepDone(id, true);
			error = null;
		} catch (e) {
			error = screenError(e).message;
		}
		await plan.load();
	}
</script>

{#if next.length > 0 || holds.length > 0}
	<section class="card" aria-label="Due next">
		<div class="head">
			<h2>Due next</h2>
			<a href="/plan">Open plan</a>
		</div>
		{#if error}<p class="err" role="alert">{error}</p>{/if}
		{#if next.length > 0}
			<div class="scroll">
				<table>
					<tbody>
						{#each next as step (step.form.id)}
							<tr>
								<td class="nowrap">
									{#if step.due}<PlanTag kind="due" text={step.when} />{:else}{step.when}{/if}
								</td>
								<td>{step.account}</td>
								<td>{step.what}</td>
								<td class="n">{step.amount}</td>
								<td class="n">
									<button
										class="btn"
										type="button"
										aria-label={`Done: ${step.what}`}
										onclick={() => done(step.form.id)}>Done</button
									>
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
		{#if holds.length > 0}
			<p class="holds">
				<PlanTag kind="stop" text="Don't buy" />
				{holds.map((h) => `${h.what} until ${h.until}`).join(' · ')}
			</p>
		{/if}
	</section>
{/if}

<style>
	.head {
		display: flex;
		justify-content: space-between;
		align-items: baseline;
		gap: 12px;
	}
	td {
		vertical-align: middle;
	}
	.holds {
		margin: 10px 0 0;
	}
</style>
