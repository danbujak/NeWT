<script lang="ts">
	import Details from './Details.svelte';
	import type { Untaxed } from './bindings.ts';

	// The dashboard's Untaxed card (spec 047). The core works out everything
	// shown.

	let { untaxed }: { untaxed: Untaxed } = $props();

	const kinds: Record<string, string> = {
		pre_tax: 'Pre-tax',
		gains: 'Gains',
		unknown: 'Cost missing'
	};
</script>

<div class="card untaxed" role="region" aria-label="Untaxed">
	<h2>Untaxed</h2>
	<div class="figures">
		<div>
			<b class="v">{untaxed.total.text} <small>{untaxed.total.currency}</small></b>
			{#if untaxed.net_worth && untaxed.share}
				<span class="muted">of net worth {untaxed.net_worth.text} ({untaxed.share})</span>
			{/if}
		</div>
		<div><span class="muted">In pre-tax accounts</span><b>{untaxed.pre_tax.text}</b></div>
		<div><span class="muted">Gains not yet sold</span><b>{untaxed.gains.text}</b></div>
	</div>
	{#snippet missing()}{untaxed.note}{/snippet}
	<Details summary={untaxed.note ? missing : undefined}>
		<table>
			<thead>
				<tr><th>Account</th><th>Counted as</th><th class="n">Amount</th></tr>
			</thead>
			<tbody>
				{#each [...untaxed.rows, ...untaxed.unknown] as row (`${row.account_id} ${row.kind}`)}
					<tr>
						<td><a href="/accounts/{row.account_id}">{row.account_name}</a></td>
						<td>{kinds[row.kind]}</td>
						<td class="n">{row.amount.text} {row.amount.currency}</td>
					</tr>
				{/each}
			</tbody>
		</table>
		{#if untaxed.unknown.length > 0}
			<p class="muted">Amounts with cost missing are values left out of the figure.</p>
		{/if}
	</Details>
</div>

<style>
	.figures {
		display: flex;
		flex-wrap: wrap;
		gap: 10px 40px;
		align-items: flex-end;
		margin-bottom: 8px;
	}
	.figures span {
		display: block;
		font-size: 13px;
	}
	.figures b {
		font-size: 17px;
	}
	.figures .v {
		font-size: 30px;
		font-weight: 800;
	}
	.v small {
		font-size: 0.45em;
		font-weight: 600;
	}
</style>
