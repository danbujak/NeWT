<script lang="ts">
	import type { IncomeLineInput, IncomeLinesScreen } from './bindings.ts';

	// One yearly line (spec 036). The amount is typed positive; the category
	// says which way it goes.

	let {
		screen,
		form = $bindable(),
		isNew,
		error,
		saving,
		onsave,
		oncancel
	}: {
		screen: IncomeLinesScreen;
		form: IncomeLineInput;
		isNew: boolean;
		error: { field: string; message: string } | null;
		saving: boolean;
		onsave: () => void;
		oncancel: () => void;
	} = $props();

	const reverse = $derived(
		screen.categories.find((c) => c.form.id === form.category_id)?.reverse_label ?? 'Money back'
	);
	const invalid = (field: string) => (error?.field === field ? 'true' : undefined);

	function submit(event: Event) {
		event.preventDefault();
		onsave();
	}
</script>

<form class="card" aria-label={isNew ? 'Add a line' : 'Edit line'} onsubmit={submit}>
	<div class="form">
		<label class="f"
			>Category
			<select bind:value={form.category_id} aria-invalid={invalid('category_id')}>
				<option value="">Choose...</option>
				{#each screen.types as type (type.value)}
					<optgroup label={type.label}>
						{#each screen.categories.filter((c) => c.form.kind === type.value) as c (c.form.id)}
							<option value={c.form.id}>{c.form.name}</option>
						{/each}
					</optgroup>
				{/each}
			</select>
		</label>
		<label class="f"
			>Amount ($)
			<input
				type="text"
				inputmode="decimal"
				bind:value={form.amount}
				aria-invalid={invalid('amount')}
			/>
		</label>
		<label class="f"
			>Currency
			<select bind:value={form.currency} aria-invalid={invalid('currency')}>
				<option>CAD</option>
				<option>USD</option>
			</select>
		</label>
		<label class="f"
			>Year it counts in
			<input
				type="text"
				inputmode="numeric"
				bind:value={form.year}
				aria-invalid={invalid('year')}
			/>
		</label>
		<label class="f"
			>Date
			{#if form.whole_year}
				<input type="text" disabled value={`${form.year}-12-31`} />
			{:else}
				<input type="date" bind:value={form.date} aria-invalid={invalid('date')} />
			{/if}
		</label>
		<label class="f"
			>USD to CAD rate (optional)
			<input type="text" inputmode="decimal" bind:value={form.rate} aria-invalid={invalid('rate')} />
		</label>
		<label class="f"
			>Source (optional)
			<input type="text" bind:value={form.source} />
		</label>
		<label class="f"
			>Note (optional)
			<input type="text" bind:value={form.note} />
		</label>
		<div class="wide">
			<label class="check"
				><input type="checkbox" bind:checked={form.whole_year} /> Whole year total</label
			>
			<label class="check"><input type="checkbox" bind:checked={form.reversed} /> {reverse}</label>
		</div>
	</div>
	{#if error}<p class="err" role="alert">{error.message}</p>{/if}
	<div class="actions">
		<button class="btn pri" type="submit" disabled={saving}>Save line</button>
		<button class="btn cancel" type="button" onclick={oncancel}>Cancel</button>
	</div>
</form>

<style>
	.actions {
		margin-top: 14px;
	}
</style>
