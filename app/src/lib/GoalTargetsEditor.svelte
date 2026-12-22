<script lang="ts">
	import { untrack } from 'svelte';
	import { commands, type BucketRow, type TargetsForm } from './bindings.ts';
	import { fieldErrors } from './api.ts';

	// Edit targets (spec 029): one year at a time. The core checks and adds up
	// every figure.

	let {
		buckets,
		years,
		thisYear,
		onchange,
		onclose
	}: {
		buckets: BucketRow[];
		years: TargetsForm[];
		thisYear: number;
		onchange: () => Promise<void> | void;
		onclose: () => void;
	} = $props();

	/** The form for a year: what is stored, with a field for every bucket. */
	function formFor(year: string): TargetsForm {
		const found = years.find((y) => y.year === year);
		return {
			year,
			net_worth_target: found?.net_worth_target ?? '',
			rent_target: found?.rent_target ?? '',
			rent_actual: found?.rent_actual ?? '',
			buckets: buckets.map((b) => ({
				bucket_id: b.id,
				target: found?.buckets.find((t) => t.bucket_id === b.id)?.target ?? '',
				actual: found?.buckets.find((t) => t.bucket_id === b.id)?.actual ?? ''
			}))
		};
	}

	let form = $state<TargetsForm>(untrack(() => formFor(String(thisYear))));
	/** What was typed and not saved, kept while another year is shown. */
	const drafts: Record<string, TargetsForm> = {};
	let added = $state<string[]>([]);
	let newYear = $state('');
	let errors = $state<Record<string, string>>({});
	let saved = $state<string | null>(null);
	/** True while a write is running, so a double click can't send it twice. */
	let busy = $state(false);

	const choices = $derived(
		[...new Set([...years.map((y) => y.year), ...added])].sort((a, b) => Number(a) - Number(b))
	);
	const finished = $derived(Number(form.year) < thisYear);
	const byBucket = $derived(form.buckets.some((b) => b.target.trim() !== ''));

	/** "Bonds (Investments)". */
	function nameOf(id: string): string {
		const b = buckets.find((x) => x.id === id);
		return b ? `${b.name}${b.group ? ` (${b.group})` : ''}` : '';
	}

	function pick(year: string) {
		drafts[form.year] = $state.snapshot(form);
		form = drafts[year] ?? formFor(year);
		errors = {};
		saved = null;
	}

	function addYear(event: SubmitEvent) {
		event.preventDefault();
		const year = newYear.trim();
		if (!/^(19|20|21)\d\d$/.test(year)) {
			errors = { newYear: 'enter a year such as 2027' };
			return;
		}
		added = [...added, year];
		newYear = '';
		pick(year);
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (busy) return;
		busy = true;
		const input = $state.snapshot(form);
		try {
			await commands.saveGoalTargets(input);
			errors = {};
			await onchange();
			saved = input.year;
			delete drafts[input.year];
			// Show what is stored now, unless more was typed meanwhile.
			if (JSON.stringify($state.snapshot(form)) === JSON.stringify(input)) {
				form = formFor(input.year);
			}
		} catch (e) {
			errors = fieldErrors(e);
			saved = null;
		} finally {
			busy = false;
		}
	}
</script>

<div class="card" aria-label="Edit targets" role="region">
	<div class="head">
		<h2>Edit targets</h2>
		<button class="btn" type="button" onclick={onclose}>Done</button>
	</div>
	<p class="muted">All amounts are in CAD.</p>

	<div class="years">
		<label class="f"
			>Year
			<select value={form.year} disabled={busy} onchange={(e) => pick(e.currentTarget.value)}>
				{#each choices as y (y)}<option value={y} selected={y === form.year}>{y}</option>{/each}
			</select>
		</label>
		<form onsubmit={addYear} aria-label="Add a year">
			<label class="f"
				>Another year
				<input type="text" inputmode="numeric" size="6" bind:value={newYear} />
			</label>
			<button class="btn" type="submit" disabled={busy}>Add year</button>
		</form>
	</div>
	{#if errors.newYear}<p class="err" role="alert">{errors.newYear}</p>{/if}

	<form
		class="form"
		onsubmit={save}
		oninput={() => (saved = null)}
		aria-label={`Targets for ${form.year}`}
	>
		{#if finished}
			<p class="muted wide">
				Leave every actual empty to work them out from the year's last snapshot.
			</p>
		{/if}
		{#each form.buckets as b, i (b.bucket_id)}
			<div class="field">
				<label class="f"
					>{nameOf(b.bucket_id)}
					<span class="money">
						<input
							type="text"
							inputmode="decimal"
							bind:value={form.buckets[i].target}
							aria-invalid={errors[`buckets.${b.bucket_id}`] ? 'true' : undefined}
						/>
					</span>
				</label>
				{#if errors[`buckets.${b.bucket_id}`]}
					<span class="err" role="alert">{errors[`buckets.${b.bucket_id}`]}</span>
				{/if}
			</div>
			{#if finished}
				<div class="field">
					<label class="f"
						>{nameOf(b.bucket_id)} actual
						<span class="money">
							<input
								type="text"
								inputmode="decimal"
								bind:value={form.buckets[i].actual}
								aria-invalid={errors[`actuals.${b.bucket_id}`] ? 'true' : undefined}
							/>
						</span>
					</label>
					{#if errors[`actuals.${b.bucket_id}`]}
						<span class="err" role="alert">{errors[`actuals.${b.bucket_id}`]}</span>
					{/if}
				</div>
			{/if}
		{/each}
		<div class="field wide">
			{#if byBucket}
				<p class="muted">The net worth target is the sum of the bucket targets.</p>
			{:else}
				<label class="f"
					>Net worth target (only a total for this year)
					<span class="money">
						<input
							type="text"
							inputmode="decimal"
							bind:value={form.net_worth_target}
							aria-invalid={errors.net_worth_target ? 'true' : undefined}
						/>
					</span>
				</label>
				{#if errors.net_worth_target}
					<span class="err" role="alert">{errors.net_worth_target}</span>
				{/if}
			{/if}
		</div>
		<div class="field">
			<label class="f"
				>Net rental income target
				<span class="money">
					<input
						type="text"
						inputmode="decimal"
						bind:value={form.rent_target}
						aria-invalid={errors.rent_target ? 'true' : undefined}
						aria-describedby="rent-hint"
					/>
				</span>
			</label>
			<span class="muted" id="rent-hint">Rent for the year, minus the rental's costs</span>
			{#if errors.rent_target}<span class="err" role="alert">{errors.rent_target}</span>{/if}
		</div>
		{#if Number(form.year) <= thisYear}
			<div class="field">
				<label class="f"
					>Net rental income actual
					<span class="money">
						<input
							type="text"
							inputmode="decimal"
							bind:value={form.rent_actual}
							aria-invalid={errors.rent_actual ? 'true' : undefined}
						/>
					</span>
				</label>
				{#if errors.rent_actual}<span class="err" role="alert">{errors.rent_actual}</span>{/if}
			</div>
		{/if}
		{#if errors['']}<p class="err wide" role="alert">{errors['']}</p>{/if}
		{#if errors.year}<p class="err wide" role="alert">{errors.year}</p>{/if}
		<div class="actions">
			<button class="btn pri" type="submit" disabled={busy}>Save {form.year}</button>
			{#if saved === form.year}<span class="muted" role="status">Saved.</span>{/if}
		</div>
	</form>
</div>

<style>
	.head {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 16px;
	}
	.money {
		position: relative;
		display: block;
	}
	/* The empty alternative keeps the sign out of the field's name. */
	.money::before {
		content: '$';
		content: '$' / '';
		position: absolute;
		left: 10px;
		top: 50%;
		transform: translateY(-50%);
		font-size: 16px;
		pointer-events: none;
	}
	.money input {
		width: 100%;
		box-sizing: border-box;
		padding-left: 24px;
	}
	.years,
	.years form {
		display: flex;
		align-items: flex-end;
		gap: 12px;
		flex-wrap: wrap;
	}
	.years {
		margin-bottom: 16px;
		gap: 32px;
	}
</style>
