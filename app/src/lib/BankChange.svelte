<script lang="ts">
	import { commands, type IncomeBank, type IncomeBankInput } from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import Details from './Details.svelte';
	import type { FlowShow } from './charts.ts';

	// "Change in bank balance" under the money flow (spec 036): how the core
	// worked out what the banks account for, and the two figures that can be
	// typed instead.

	let {
		section,
		bank,
		show = 'amounts',
		editing = $bindable(false),
		onsaved
	}: {
		section: string;
		bank: IncomeBank;
		/** As on the diagrams: no dollar figure unless 'amounts'. */
		show?: FlowShow;
		editing?: boolean;
		onsaved: () => Promise<void> | void;
	} = $props();

	let draft = $state<IncomeBankInput | null>(null);
	/** The form as it was when editing started. */
	let shown: IncomeBankInput;
	let error = $state<{ field: string; message: string } | null>(null);
	let saving = $state(false);

	holdCurrency(() => draft !== null);
	holdUnsaved(() => draft !== null);
	$effect(() => {
		editing = draft !== null;
		return () => (editing = false);
	});

	/** The sign goes before the dollar sign. */
	const dollars = (text: string) => (text.startsWith('-') ? `-$${text.slice(1)}` : `$${text}`);

	function edit() {
		shown = { ...bank.form };
		draft = { ...bank.form };
		error = null;
	}

	async function save(event: Event) {
		event.preventDefault();
		if (saving) return;
		saving = true;
		try {
			await commands.saveIncomeBank(section, $state.snapshot(draft!) as IncomeBankInput, shown);
			draft = null;
			await onsaved();
		} catch (e) {
			const { field, message } = screenError(e);
			error = { field: field ?? '', message };
		} finally {
			saving = false;
		}
	}
</script>

<section class="card" aria-label="Change in bank balance">
	<div class="head">
		<h2>Change in bank balance</h2>
		{#if !draft && show === 'amounts'}
			<button class="btn" type="button" onclick={edit}>Type the figures</button>
		{/if}
	</div>

	{#if bank.note}<p class="note" role="status">{bank.note}</p>{/if}

	{#if bank.rows.length > 0 && show !== 'hidden'}
		<table class="working">
			<tbody>
				{#each bank.rows as row (row.label)}
					<tr>
						<th scope="row">{row.label}</th>
						<td>{show === 'amounts' ? dollars(row.text) : row.percent}</td>
					</tr>
				{/each}
			</tbody>
		</table>
	{/if}

	{#if bank.basis}<p class="muted">{bank.basis}</p>{/if}
	<Details>
		<p>
			Balances count for accounts named or typed as checking, and for credit cards. Savings and
			investments are left out, so moving money between them changes nothing here.
		</p>
		<p>
			Last year's tax refund counts in last year's income, so it is taken off here, and so is rental
			cash, which Rental shows. Small differences is what is still unexplained.
		</p>
		{#if bank.accounts.length > 0 && show === 'amounts'}
			<table>
				<thead>
					<tr><th>Account</th><th>Start</th><th>End</th></tr>
				</thead>
				<tbody>
					{#each bank.accounts as account, at (at)}
						<tr>
							<td>{account.name}</td>
							<td>{account.start_text} on {account.start}</td>
							<td>{account.end_text} on {account.end}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		{/if}
	</Details>

	{#if draft}
		<form aria-label="Bank figures" onsubmit={save}>
			<div class="field">
				<label for="bank-change">Change in bank balance ($)</label>
				<input
					id="bank-change"
					type="text"
					inputmode="decimal"
					bind:value={draft.change}
					aria-invalid={error?.field === 'change'}
				/>
				<select aria-label="Change currency" bind:value={draft.change_currency}>
					<option>CAD</option>
					<option>USD</option>
				</select>
				<span class="muted">Empty uses your balances. Minus means they went down.</span>
			</div>
			<div class="field">
				<label for="bank-refund">Last year's refund received ($)</label>
				<input
					id="bank-refund"
					type="text"
					inputmode="decimal"
					bind:value={draft.refund}
					aria-invalid={error?.field === 'refund'}
				/>
				<select aria-label="Refund currency" bind:value={draft.refund_currency}>
					<option>CAD</option>
					<option>USD</option>
				</select>
				<span class="muted">Minus if you paid tax instead.</span>
			</div>
			{#if error}<p class="alert" role="alert">{error.message}</p>{/if}
			<div class="actions">
				<button class="btn pri" type="submit" disabled={saving}>Save</button>
				<button class="btn cancel" type="button" onclick={() => (draft = null)}>Cancel</button>
			</div>
		</form>
	{/if}
</section>

<style>
	.head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 16px;
		margin-bottom: 8px;
	}
	h2 {
		margin: 0;
		font-size: 17px;
	}
	.working {
		width: auto;
		min-width: min(440px, 100%);
	}
	.working th {
		text-align: left;
		font-weight: normal;
	}
	.working td {
		text-align: right;
		font-variant-numeric: tabular-nums;
	}
	.field {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 8px;
		margin: 10px 0;
	}
	.field label {
		min-width: 250px;
	}
</style>
