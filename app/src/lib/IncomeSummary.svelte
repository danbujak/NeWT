<script lang="ts">
	import type { IncomeEntry } from './bindings.ts';

	// The card at the top of the Income screen (spec 036): the one place an
	// entry is picked, with its four figures.

	let {
		entries,
		picked,
		typed = false,
		disabled = false,
		typedTotals = false,
		masked = false,
		onpick
	}: {
		entries: IncomeEntry[];
		/** The ID of the entry shown. */
		picked: string;
		/** The typed totals are chosen; the figures stay on `picked`. */
		typed?: boolean;
		disabled?: boolean;
		/** Whether to offer the typed totals, while editing. */
		typedTotals?: boolean;
		/** Leaves the dollar amounts off, as the diagram below does. */
		masked?: boolean;
		/** An entry's ID, or `typed`. */
		onpick: (value: string) => void;
	} = $props();

	const metrics = [
		{ key: 'gross', label: 'Gross income' },
		{ key: 'take_home', label: 'Take home' },
		{ key: 'savings_growth', label: 'Savings growth' },
		{ key: 'investment_growth', label: 'Investment growth' }
	] as const;

	const shown = $derived(entries.find((e) => e.id === picked));
</script>

<section class="card summary" aria-label="Summary">
	<select
		aria-label="Income entry"
		value={typed ? 'typed' : picked}
		{disabled}
		onchange={(event) => onpick(event.currentTarget.value)}
	>
		{#each entries as entry (entry.id)}
			<option value={entry.id}>{entry.name}</option>
		{/each}
		{#if typedTotals}<option value="typed">Typed totals</option>{/if}
	</select>
	<dl>
		{#each metrics as metric (metric.key)}
			<div>
				<dt>{metric.label}</dt>
				{#if masked}
					<dd>•••</dd>
				{:else}
					<dd class={{ neg: shown?.[metric.key]?.text.startsWith('-') }}>
						{shown?.[metric.key]?.text.replace(/^(-?)/, '$1$') ?? '—'}
					</dd>
				{/if}
			</div>
		{/each}
	</dl>
</section>

<style>
	.summary {
		margin: 0 0 16px;
	}
	dl {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
		row-gap: 14px;
		margin: 14px 0 0 -16px;
		overflow: hidden;
	}
	/* Each divider sits just left of its figure, so a row's first is clipped. */
	dl div {
		margin-left: -1px;
		padding: 0 16px;
		border-left: 1px solid var(--line);
	}
	dt {
		color: var(--ink2);
		font-size: 14px;
	}
	dd {
		margin: 4px 0 0;
		font-size: 30px;
		font-weight: 600;
	}
	.neg {
		color: var(--down);
	}
</style>
