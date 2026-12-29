<script lang="ts">
	import { commands, type IncomeInput, type RetirementScreen } from './bindings.ts';
	import { screenError } from './api.ts';
	import Details from './Details.svelte';

	// Pensions and other income on the Retirement screen (spec 043). The core
	// works out what each counts as; this card sends what is typed.

	let {
		screen,
		changed
	}: { screen: RetirementScreen; changed: () => void | Promise<void> } = $props();

	/** The income being added (empty ID) or changed. */
	let editing = $state<IncomeInput | null>(null);
	let error = $state<{ field: string; message: string } | null>(null);
	let assumption = $state<{ field: string; message: string } | null>(null);
	let deleting = $state<string | null>(null);
	/** As typed; a new answer from the core replaces it. */
	let born = $derived(screen.birth_year);
	let inflation = $derived(screen.inflation);

	// A fresh answer puts the saved figures back, so an old refusal goes.
	$effect(() => {
		void screen;
		assumption = null;
	});

	const heading = $derived(screen.age === null ? 'Counted today' : `Counted at ${screen.age}`);

	function open(income: IncomeInput) {
		editing = { ...income };
		error = null;
		deleting = null;
	}

	function close() {
		editing = null;
		error = null;
	}

	const add = () =>
		open({
			id: '',
			name: '',
			amount: '',
			currency: screen.currency,
			start_age: '',
			end_age: '',
			indexed: true
		});

	async function save(event: Event) {
		event.preventDefault();
		if (!editing) return;
		try {
			await commands.saveRetirementIncome({ ...editing });
			close();
			await changed();
		} catch (e) {
			const { field, message } = screenError(e);
			error = { field: field ?? '', message };
		}
	}

	async function remove(id: string) {
		try {
			await commands.deleteRetirementIncome(id);
			deleting = null;
			error = null;
			if (editing?.id === id) editing = null;
			await changed();
		} catch (e) {
			error = { field: '', message: screenError(e).message };
		}
	}

	async function saveAssumptions() {
		try {
			await commands.saveRetirementAssumptions(born, inflation);
			assumption = null;
			await changed();
		} catch (e) {
			const { field, message } = screenError(e);
			assumption = { field: field ?? '', message };
		}
	}

	const bad = (field: string) => (error?.field === field ? 'true' : undefined);
</script>

<section class="card" aria-label="Pensions and other income">
	<div class="head">
		<h2>Pensions and other income</h2>
		<button class="btn add" type="button" aria-label="Add income" title="Add income" onclick={add}
			>+</button
		>
	</div>

	{#if screen.incomes.length > 0}
		<div class="scroll">
			<table>
				<thead>
					<tr>
						<th>Name</th>
						<th class="n">Amount a year</th>
						<th class="n">Ages</th>
						<th>Rises with inflation</th>
						<th class="n">{heading}</th>
						<th><span class="sr">Actions</span></th>
					</tr>
				</thead>
				<tbody>
					{#each screen.incomes as income (income.id)}
						<tr>
							<td><b>{income.name}</b></td>
							<td class="n">{income.amount}</td>
							<td class="n"
								>{income.end_age === null
									? `from ${income.start_age}`
									: `${income.start_age} to ${income.end_age}`}</td
							>
							<td>{income.indexed ? 'Yes' : 'No'}</td>
							<td class="n">{income.counts ?? '—'}</td>
							<td class="acts">
								{#if deleting === income.id}
									<span>Delete this income?</span>
									<button class="btn danger" type="button" onclick={() => remove(income.id)}
										>Delete</button
									>
									<button class="btn cancel" type="button" onclick={() => (deleting = null)}
										>Cancel</button
									>
								{:else}
									<button
										class="btn"
										type="button"
										aria-label={`Edit ${income.name}`}
										onclick={() => open(income.form)}>Edit</button
									>
									<button
										class="btn"
										type="button"
										aria-label={`Delete ${income.name}`}
										onclick={() => (deleting = income.id)}>Delete</button
									>
								{/if}
							</td>
						</tr>
					{/each}
					{#if screen.income_total}
						<tr class="total">
							<td>Total</td>
							<td></td>
							<td></td>
							<td></td>
							<td class="n">{screen.income_total}</td>
							<td></td>
						</tr>
					{/if}
				</tbody>
			</table>
		</div>
	{:else if !editing}
		<p class="muted">None yet.</p>
	{/if}

	{#if editing}
		<form onsubmit={save} aria-label={editing.id ? 'Edit income' : 'Add income'}>
			<label class="f">Name<input type="text" bind:value={editing.name} /></label>
			<label class="f"
				>Amount a year<input
					type="text"
					inputmode="decimal"
					aria-invalid={bad('amount')}
					bind:value={editing.amount}
				/></label
			>
			<label class="f"
				>Currency<select bind:value={editing.currency}>
					<option>CAD</option>
					<option>USD</option>
				</select></label
			>
			<label class="f"
				>Starts at age<input
					class="short"
					type="text"
					inputmode="numeric"
					aria-invalid={bad('start_age')}
					bind:value={editing.start_age}
				/></label
			>
			<label class="f"
				>Ends at age (optional)<input
					class="short"
					type="text"
					inputmode="numeric"
					aria-invalid={bad('end_age')}
					bind:value={editing.end_age}
				/></label
			>
			<label class="check"
				><input type="checkbox" bind:checked={editing.indexed} />Rises with inflation</label
			>
			<div class="actions">
				<button class="btn pri" type="submit">Save</button>
				<button class="btn cancel" type="button" onclick={close}>Cancel</button>
			</div>
		</form>
	{/if}
	{#if error}<p class="err" role="alert">{error.message}</p>{/if}

	{#if screen.incomes.length > 0}
		{#if !screen.birth_year}
			<p class="note" role="status">Add your birth year to count these.</p>
		{/if}
		<div class="assume">
			<label
				>Birth year<input
					class="short"
					type="text"
					inputmode="numeric"
					aria-invalid={assumption?.field === 'birth_year' ? 'true' : undefined}
					bind:value={born}
					onchange={saveAssumptions}
				/></label
			>
			<label
				>Inflation % a year<input
					class="short"
					type="text"
					inputmode="decimal"
					aria-invalid={assumption?.field === 'inflation' ? 'true' : undefined}
					bind:value={inflation}
					onchange={saveAssumptions}
				/></label
			>
			{#if assumption}<span class="err" role="alert">{assumption.message}</span>{/if}
		</div>
		<Details>
			Amounts are before tax. Type one that rises with inflation in today's money. One that doesn't is
			reduced to today's money with the inflation rate, up to the age shown. What your savings pay is
			worked out from what you have today. The birth year is the one on Charts.
		</Details>
	{/if}
</section>

<style>
	.head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		margin-bottom: 8px;
	}
	.head h2 {
		margin: 0;
	}
	.add {
		font-size: 22px;
		min-width: 44px;
		justify-content: center;
	}
	table {
		width: 100%;
	}
	.acts {
		text-align: right;
		white-space: nowrap;
	}
	.total td {
		font-weight: 800;
	}
	form,
	.assume {
		display: flex;
		flex-wrap: wrap;
		gap: 10px 16px;
		align-items: flex-end;
		margin-top: 12px;
	}
	.assume {
		margin-bottom: 8px;
	}
	.assume label {
		display: flex;
		align-items: center;
		gap: 8px;
		font-size: 13px;
		color: var(--ink2);
	}
	input.short {
		width: 80px;
	}
	.sr {
		position: absolute;
		width: 1px;
		height: 1px;
		overflow: hidden;
		clip-path: inset(50%);
	}
</style>
