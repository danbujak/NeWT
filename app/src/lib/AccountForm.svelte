<script lang="ts">
	import { updateMode } from './updateMode.svelte.ts';
	import { holdUnsaved } from './unsaved.svelte.ts';
	import Details from './Details.svelte';
	import { commands, type AccountInput, type FormChoices } from './bindings.ts';
	import { untrack } from 'svelte';
	import { fieldErrors } from './api.ts';

	// The form to add an account or edit one (spec 007). The core fills it in,
	// checks it and saves it; the message for a broken rule shows beside its
	// field.

	let {
		id = null,
		onSaved,
		onCancel,
		onDeleted
	}: {
		id?: string | null;
		onSaved: (id: string) => void;
		onCancel: () => void;
		onDeleted?: () => void;
	} = $props();

	let input = $state<AccountInput | null>(null);
	let choices = $state<FormChoices | null>(null);
	let errors = $state<Record<string, string>>({});
	let saving = $state(false);
	let confirmingDelete = $state(false);
	/** The type the account was saved with, to tell why it has no cost basis. */
	let savedType = $state('');
	holdUnsaved(() => true);

	$effect(() => {
		load(id);
	});

	async function load(accountId: string | null) {
		try {
			const [form, lists] = await Promise.all([
				commands.accountForm(accountId),
				commands.formChoices()
			]);
			input = form;
			savedType = form.type_id;
			choices = lists;
			errors = {};
		} catch (e) {
			errors = fieldErrors(e);
		}
	}

	const typeDefault = $derived(
		choices?.types.find((t) => t.id === input?.type_id)?.default_class_label ?? ''
	);

	// Only debts have a credit limit; the field shows for those types.
	const isLiability = $derived(
		choices?.types.find((t) => t.id === input?.type_id)?.category === 'liability'
	);

	// A debt being turned into an asset gets the field once it is saved.
	const wasLiability = $derived(
		choices?.types.find((t) => t.id === savedType)?.category === 'liability'
	);

	// The sentence on how the account will be classified, asked again whenever
	// the type, the class or the switch changes. An answer that arrives after a
	// newer question was sent is ignored.
	let note = $state('');
	let asked = 0;
	$effect(() => {
		if (!input || !choices) return;
		const { type_id, asset_class_id, classify_by_holdings } = input;
		const question = untrack(() => ({
			...$state.snapshot(input!),
			type_id,
			asset_class_id,
			classify_by_holdings
		}));
		const n = ++asked;
		commands
			.classificationNote(question)
			.then((text) => {
				if (n === asked) note = text;
			})
			.catch(() => {
				if (n === asked) note = '';
			});
	});

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (!input) return;
		saving = true;
		try {
			const saved = await commands.saveAccount($state.snapshot(input));
			errors = {};
			onSaved(saved);
		} catch (e) {
			errors = fieldErrors(e);
		} finally {
			saving = false;
		}
	}

	async function remove() {
		if (!id) return;
		try {
			await commands.deleteAccount(id);
			delete updateMode.typed[id];
			onDeleted?.();
		} catch (e) {
			confirmingDelete = false;
			errors = fieldErrors(e);
		}
	}

	const formId = $props.id();
</script>

{#if errors['']}<p class="alert" role="alert">{errors['']}</p>{/if}

{#if input && choices}
	<form class="form" onsubmit={save} aria-label={id ? 'Edit account' : 'New account'}>
		<div class="field wide">
			<label class="f"
				>Name
				<input type="text" bind:value={input.name} aria-describedby="name-hint" aria-invalid={errors.name ? 'true' : undefined} />
			</label>
			<span id="name-hint" class="muted">Leave out the institution.</span>
			{#if errors.name}<span class="err" role="alert">{errors.name}</span>{/if}
		</div>
		<label class="f"
			>Institution
			<input type="text" bind:value={input.institution} />
		</label>
		<div class="field">
			<label class="f"
				>Type
				<select bind:value={input.type_id} aria-invalid={errors.type_id ? 'true' : undefined}>
					{#each choices.types as t (t.id)}
						<option value={t.id}>{t.name}</option>
					{/each}
				</select>
			</label>
			{#if errors.type_id}<span class="err" role="alert">{errors.type_id}</span>{/if}
		</div>
		<label class="f"
			>Tax treatment
			<select bind:value={input.tax_treatment_id}>
				<option value="">None</option>
				{#each choices.tax_treatments as t (t.id)}
					<option value={t.id}>{t.name}</option>
				{/each}
			</select>
		</label>
		<label class="f"
			>Group
			<select bind:value={input.group_id}>
				<option value="">None</option>
				{#each choices.groups as g (g.id)}
					<option value={g.id}>{g.name}</option>
				{/each}
			</select>
		</label>
		<div class="field">
			<label class="f"
				>Main currency
				<input
					type="text"
					list="{formId}-currencies"
					bind:value={input.currency}
					aria-invalid={errors.currency ? 'true' : undefined}
				/>
				<datalist id="{formId}-currencies">
					{#each choices.currencies as c (c)}<option value={c}></option>{/each}
				</datalist>
			</label>
			{#if errors.currency}<span class="err" role="alert">{errors.currency}</span>{/if}
		</div>
		<div class="field">
			<label class="f"
				>Default ownership %
				<input
					type="text"
					inputmode="decimal"
					bind:value={input.default_ownership}
					aria-invalid={errors.default_ownership ? 'true' : undefined}
				/>
			</label>
			{#if errors.default_ownership}<span class="err" role="alert">{errors.default_ownership}</span>{/if}
		</div>
		{#if id && !isLiability && !wasLiability}
			<div class="field">
				<label class="f"
					>Cost basis (optional)
					<input
						type="text"
						inputmode="decimal"
						value={input.cost_basis ?? ''}
						oninput={(e) => (input!.cost_basis = e.currentTarget.value)}
						disabled={input.cost_basis === null}
						aria-invalid={errors.cost_basis ? 'true' : undefined}
					/>
				</label>
				{#if input.cost_basis === null}<span class="muted">Add a value first.</span>{/if}
				{#if errors.cost_basis}<span class="err" role="alert">{errors.cost_basis}</span>{/if}
			</div>
		{/if}
		{#if isLiability || errors.credit_limit}
			<div class="field">
				<label class="f"
					>Credit limit (optional)
					<input
						type="text"
						inputmode="decimal"
						bind:value={input.credit_limit}
						aria-invalid={errors.credit_limit ? 'true' : undefined}
					/>
				</label>
				{#if errors.credit_limit}<span class="err" role="alert">{errors.credit_limit}</span>{/if}
			</div>
		{/if}
		<div class="field">
			<label class="f"
				>Last 4 digits (optional)
				<input
					type="text"
					inputmode="numeric"
					bind:value={input.number_hint}
					aria-invalid={errors.number_hint ? 'true' : undefined}
				/>
			</label>
			{#if errors.number_hint}<span class="err" role="alert">{errors.number_hint}</span>{/if}
		</div>
		<div class="field">
			<label class="f"
				>Opened (optional)
				<input
					type="date"
					bind:value={input.opened_on}
					aria-invalid={errors.opened_on ? 'true' : undefined}
				/>
			</label>
			{#if errors.opened_on}<span class="err" role="alert">{errors.opened_on}</span>{/if}
		</div>
		{#if !isLiability}
			<div class="field wide">
				<label class="f"
					>Asset class
					<select
						bind:value={input.asset_class_id}
						aria-describedby={note ? 'asset-class-hint' : undefined}
					>
						<option value=""
							>Use the type's default ({typeDefault ? typeDefault : 'none set'})</option
						>
						{#each choices.classes as c (c.value)}
							<option value={c.value}>{c.label}</option>
						{/each}
					</select>
				</label>
				{#if note}
					<span id="asset-class-hint" class="muted" data-testid="classification-note">{note}</span>
				{/if}
				{#if errors.asset_class_id}<span class="err" role="alert">{errors.asset_class_id}</span>{/if}
				<label class="check"
					><input type="checkbox" bind:checked={input.classify_by_holdings} />
					Split by holdings</label
				>
				<span class="muted">Each holding counts in its own class.</span>
				<Details>
					Turn this off to count the account in the class above, for an account kept as one pot.
					Cash still counts as Cash.
				</Details>
			</div>
		{/if}
		<fieldset class="wide beneficiaries">
			<legend>Beneficiaries (optional)</legend>
			{#each input.beneficiaries as b, i (b)}
				<div class="ben">
					<label class="f name">Name <input type="text" bind:value={b.name} /></label>
					<label class="f"
						>Relationship <input type="text" list="{formId}-relationships" bind:value={b.relationship} /></label
					>
					<label class="f percent">% <input type="text" inputmode="decimal" bind:value={b.percent} /></label>
					<button
						type="button"
						class="btn remove"
						aria-label="Remove beneficiary {i + 1}"
						onclick={() => input!.beneficiaries.splice(i, 1)}>✕</button
					>
				</div>
			{/each}
			<datalist id="{formId}-relationships">
				{#each ['Spouse', 'Partner', 'Child', 'Parent', 'Sibling', 'Estate', 'Charity'] as r (r)}
					<option value={r}></option>
				{/each}
			</datalist>
			<button
				type="button"
				class="btn add"
				onclick={() => input!.beneficiaries.push({ name: '', relationship: '', percent: '' })}
				>+ Add beneficiary</button
			>
			{#if errors.beneficiaries}<span class="err" role="alert">{errors.beneficiaries}</span>{/if}
		</fieldset>
		<label class="f wide"
			>Notes
			<textarea bind:value={input.notes}></textarea>
		</label>
		{#each Object.entries(errors).filter(([f]) => f !== '' && !shown.includes(f)) as [f, message] (f)}
			<p class="err wide" role="alert">{message}</p>
		{/each}
		<div class="actions wide">
			<button class="btn pri" type="submit" disabled={saving}>{id ? 'Save' : 'Add account'}</button>
			<button class="btn cancel" type="button" onclick={onCancel}>Cancel</button>
		</div>
	</form>

	{#if id}
		<div class="card danger-zone">
			<h2>Delete account</h2>
			{#if confirmingDelete}
				<p>
					Deletes the account and all its entries. To keep history, close it instead.
				</p>
				<div class="actions">
					<button class="btn danger" type="button" onclick={remove}>Delete account</button>
					<button class="btn cancel" type="button" onclick={() => (confirmingDelete = false)}>Cancel</button>
				</div>
			{:else}
				<p class="muted">Only for mistakes. To retire an account, close it.</p>
				<button class="btn danger" type="button" onclick={() => (confirmingDelete = true)}
					>Delete account…</button
				>
			{/if}
		</div>
	{/if}
{:else if !errors['']}
	<p class="muted">Loading…</p>
{/if}

<script lang="ts" module>
	/** Fields that show their own error beside them. */
	const shown = [
		'name',
		'type_id',
		'currency',
		'default_ownership',
		'credit_limit',
		'cost_basis',
		'number_hint',
		'opened_on',
		'asset_class_id',
		'beneficiaries'
	];
</script>

<style>
	.beneficiaries {
		border: 0;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 8px;
		justify-items: start;
	}
	.beneficiaries legend {
		padding: 0;
		margin-bottom: 6px;
	}
	.ben {
		display: grid;
		grid-template-columns: minmax(0, 2fr) minmax(0, 1.3fr) 90px auto;
		gap: 8px;
		align-items: end;
		width: 100%;
	}
	.ben input {
		width: 100%;
		min-width: 0;
		box-sizing: border-box;
	}
	.danger-zone {
		margin-top: 28px;
	}
</style>
