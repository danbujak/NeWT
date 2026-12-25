<script lang="ts">
	import Details from './Details.svelte';
	import { screenError } from './api.ts';
	import { commands, type AssessedCard, type Comparison, type ScreenError } from './bindings.ts';

	// A property's assessed value beside the value on the books (spec 038). The
	// core works out every figure; this only shows them and sends what is typed.

	let {
		accountId,
		card,
		currency,
		today,
		onChanged
	}: {
		accountId: string;
		card: AssessedCard;
		currency: string;
		today: string;
		onChanged: () => Promise<unknown>;
	} = $props();

	/** Which form is open. */
	let form = $state<'value' | 'target' | null>(null);
	let value = $state('');
	let date = $state('');
	let target = $state('');
	let error = $state<ScreenError | null>(null);
	/** The assessed value whose Delete is waiting for confirmation. */
	let confirming = $state<string | null>(null);

	function open(which: 'value' | 'target') {
		form = which;
		value = '';
		date = today;
		target = card.target;
		error = null;
	}

	async function run(action: () => Promise<unknown>) {
		try {
			await action();
			form = null;
			error = null;
			await onChanged();
		} catch (e) {
			error = screenError(e);
		}
	}

	function save(event: SubmitEvent) {
		event.preventDefault();
		run(() =>
			form === 'target'
				? commands.setAssessedTarget(target)
				: commands.saveAssessment(accountId, date, value)
		);
	}

	/** The bar runs to 100%, or further when a figure is past it. */
	function scale(compared: Comparison): number {
		return Math.max(100, Number(compared.percent), Number(card.target || 0));
	}
</script>

{#snippet share(compared: Comparison)}
	<div class="share">
		<strong>{compared.percent}%</strong>
		<div class="bar" aria-hidden="true">
			<i style="width:{Math.max(0, (Number(compared.percent) / scale(compared)) * 100)}%"></i>
			{#if card.target}<b style="left:{(Number(card.target) / scale(compared)) * 100}%"></b>{/if}
		</div>
		{#if compared.against_target}<span class="muted">{compared.against_target}</span>{/if}
	</div>
{/snippet}

<section class="card" aria-label="Assessed value">
	<div class="top">
		<h2>Assessed value</h2>
		<div class="actions">
			<button class="btn" type="button" onclick={() => open('target')}
				>{card.target ? `Set target (${card.target}%)` : 'Set target'}</button
			>
			<button class="btn pri" type="button" onclick={() => open('value')}
				>{card.assessed ? 'Update' : 'Add assessed value'}</button
			>
		</div>
	</div>

	{#if form}
		<form onsubmit={save}>
			{#if form === 'target'}
				<label class="f"
					>Books as % of assessed, for all properties
					<input type="text" inputmode="decimal" bind:value={target} />
				</label>
			{:else}
				<label class="f"
					>Assessed value, whole property ({currency})
					<input type="text" inputmode="decimal" placeholder="$" bind:value />
				</label>
				<label class="f">As of <input type="date" bind:value={date} /></label>
			{/if}
			<button class="btn pri" type="submit">Save</button>
			<button class="btn cancel" type="button" onclick={() => (form = null)}>Cancel</button>
		</form>
	{/if}
	{#if error}<p class="err" role="alert">{error.message}</p>{/if}

	{#if card.assessed}
		<dl>
			<div>
				<dt>On your books</dt>
				<dd>{card.books ? `${card.books.text} ${card.books.currency}` : 'Not known'}</dd>
			</div>
			{#if card.loan}
				<div>
					<dt>Loan</dt>
					<dd>{card.loan.text} {card.loan.currency}</dd>
				</div>
				{#if card.equity}
					<div>
						<dt>Equity</dt>
						<dd>{card.equity.text} {card.equity.currency}</dd>
					</div>
				{/if}
			{/if}
			<div>
				<dt>Assessed</dt>
				<dd>
					{card.assessed.text}
					{card.assessed.currency}
					<span class="muted">as of {card.assessed_on}</span>
				</dd>
			</div>
			{#if card.compared}
				<div>
					<dt>Books ÷ assessed</dt>
					<dd>{@render share(card.compared)}</dd>
				</div>
			{/if}
		</dl>
	{:else}
		<p class="muted">No assessed value yet.</p>
	{/if}

	{#if card.all}
		<div class="all">
			<h3>All properties, your share</h3>
			<dl>
				<div>
					<dt>On your books</dt>
					<dd>{card.all.books.text} {card.all.books.currency}</dd>
				</div>
				<div>
					<dt>Loan</dt>
					<dd>{card.all.loan.text} {card.all.loan.currency}</dd>
				</div>
				<div>
					<dt>Equity</dt>
					<dd>{card.all.equity.text} {card.all.equity.currency}</dd>
				</div>
				<div>
					<dt>Assessed</dt>
					<dd>{card.all.assessed.text} {card.all.assessed.currency}</dd>
				</div>
				<div>
					<dt>Books ÷ assessed</dt>
					<dd>{@render share(card.all.compared)}</dd>
				</div>
			</dl>
		</div>
	{/if}

	{#if card.history.length > 0}
		<details class="history">
			<summary>All assessed values ({card.history.length})</summary>
			<ul>
				{#each card.history as row (row.id)}
					<li>
						<span>{row.date}</span>
						<span>{row.value.text} {row.value.currency}</span>
						{#if confirming === row.id}
							<span class="confirm">
								Delete this value?
								<button
									class="btn danger"
									type="button"
									onclick={() => {
										confirming = null;
										run(() => commands.deleteAssessment(row.id));
									}}>Delete</button
								>
								<button class="btn cancel" type="button" onclick={() => (confirming = null)}
									>Cancel</button
								>
							</span>
						{:else}
							<button class="link" type="button" onclick={() => (confirming = row.id)}
								>Delete</button
							>
						{/if}
					</li>
				{/each}
			</ul>
		</details>
	{/if}
	<Details>
		<p>
			Assessed values don't count in net worth. "On your books" is this account's latest value, and
			the loan is what is owed by the debts in its group.
		</p>
	</Details>
</section>

<style>
	.top {
		align-items: center;
		margin-bottom: 8px;
	}
	.top h2 {
		margin: 0;
	}
	form {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
		align-items: flex-end;
		margin-bottom: 14px;
	}
	dl {
		display: flex;
		flex-wrap: wrap;
		gap: 14px 34px;
		margin: 0 0 12px;
	}
	dt {
		font-size: 13px;
		color: var(--ink2);
	}
	dd {
		margin: 0;
		font-weight: 600;
	}
	dd .muted {
		display: block;
		font-weight: 400;
	}
	.share {
		min-width: 170px;
	}
	.bar {
		position: relative;
		width: 150px;
		height: 10px;
		margin: 4px 0;
		background: var(--line);
		border-radius: 5px;
	}
	.bar i {
		display: block;
		height: 100%;
		background: var(--s-inv);
		border-radius: 5px;
	}
	.bar b {
		position: absolute;
		top: -3px;
		width: 2px;
		height: 16px;
		background: var(--ink);
	}
	.all {
		border-top: 1px solid var(--line);
		padding-top: 12px;
	}
	h3 {
		font-size: 15px;
		margin: 0 0 8px;
	}
	.history summary {
		cursor: pointer;
		font-size: 14px;
		color: var(--ink2);
		width: fit-content;
	}
	ul {
		list-style: none;
		padding: 0;
		margin: 6px 0;
	}
	li {
		display: flex;
		gap: 18px;
		align-items: center;
	}
</style>
