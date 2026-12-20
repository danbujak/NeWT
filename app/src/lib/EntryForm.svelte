<script lang="ts">
	import { commands, type EntryInput, type FormChoices } from './bindings.ts';
	import { fieldErrors, kindLabel } from './api.ts';

	// The form for one entry (one balance on one date), new or existing. The
	// core fills it in, checks it and saves it; this only edits the text.

	let {
		accountId,
		entryId = null,
		onSaved,
		onCancel
	}: {
		accountId: string;
		entryId?: string | null;
		onSaved: (id: string) => void;
		onCancel: () => void;
	} = $props();

	let input = $state<EntryInput | null>(null);
	let bookValueAllowed = $state(false);
	let choices = $state<FormChoices | null>(null);
	let errors = $state<Record<string, string>>({});
	let saving = $state(false);

	$effect(() => {
		load(accountId, entryId);
	});

	async function load(account: string, entry: string | null) {
		try {
			const [form, lists] = await Promise.all([
				commands.entryForm(account, entry),
				commands.formChoices()
			]);
			input = form.input;
			bookValueAllowed = form.book_value_allowed;
			choices = lists;
			errors = {};
		} catch (e) {
			errors = fieldErrors(e);
		}
	}

	function addPart() {
		if (!input) return;
		const last = input.parts[input.parts.length - 1];
		input.parts.push({ kind: 'cash', currency: last?.currency ?? 'CAD', amount: '' });
	}

	function removePart(index: number) {
		input?.parts.splice(index, 1);
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (!input) return;
		saving = true;
		try {
			const id = await commands.saveEntry($state.snapshot(input));
			errors = {};
			onSaved(id);
		} catch (e) {
			errors = fieldErrors(e);
		} finally {
			saving = false;
		}
	}

	const formId = $props.id();

	/** Whether an error for `field` shows beside an input on this form. */
	function shownHere(field: string): boolean {
		if (field === '' || field === 'date' || field === 'ownership' || field === 'parts') return true;
		if (field === 'book_value') return bookValueAllowed;
		return /^parts\.\d+\.(kind|currency|amount)$/.test(field);
	}
</script>

{#if errors['']}<p class="alert" role="alert">{errors['']}</p>{/if}

{#if input && choices}
	<form class="form" onsubmit={save} aria-label={entryId ? 'Edit entry' : 'New entry'}>
		<div class="field">
			<label class="f"
				>Date
				<input type="date" bind:value={input.date} aria-invalid={errors.date ? 'true' : undefined} />
			</label>
			{#if errors.date}<span class="err" role="alert">{errors.date}</span>{/if}
		</div>
		<div class="field">
			<label class="f"
				>Ownership %
				<input
					type="text"
					inputmode="decimal"
					bind:value={input.ownership}
					aria-invalid={errors.ownership ? 'true' : undefined}
				/>
			</label>
			{#if errors.ownership}<span class="err" role="alert">{errors.ownership}</span>{/if}
		</div>
		{#if bookValueAllowed}
			<div class="field">
				<label class="f"
					>Book value (optional)
					<input
						type="text"
						inputmode="decimal"
						bind:value={input.book_value}
						aria-invalid={errors.book_value ? 'true' : undefined}
					/>
				</label>
				{#if errors.book_value}<span class="err" role="alert">{errors.book_value}</span>{/if}
			</div>
		{/if}

		<fieldset class="wide parts">
			<legend>Parts</legend>
			{#each input.parts as part, i (i)}
				<div class="part">
					<label class="f"
						>Kind
						<select bind:value={part.kind} aria-invalid={errors[`parts.${i}.kind`] ? 'true' : undefined}>
							{#each choices.part_kinds as kind (kind)}
								<option value={kind}>{kindLabel(kind)}</option>
							{/each}
						</select>
					</label>
					<label class="f"
						>Currency
						<input
							type="text"
							list="{formId}-currencies"
							bind:value={part.currency}
							size="5"
							aria-invalid={errors[`parts.${i}.currency`] ? 'true' : undefined}
						/>
					</label>
					<label class="f"
						>Amount
						<input
							type="text"
							inputmode="decimal"
							bind:value={part.amount}
							aria-invalid={errors[`parts.${i}.amount`] ? 'true' : undefined}
						/>
					</label>
					{#if input.parts.length > 1}
						<button class="link" type="button" onclick={() => removePart(i)}>Remove</button>
					{/if}
					{#each ['kind', 'currency', 'amount'] as f (f)}
						{#if errors[`parts.${i}.${f}`]}
							<span class="err wide" role="alert">{errors[`parts.${i}.${f}`]}</span>
						{/if}
					{/each}
				</div>
			{/each}
			<datalist id="{formId}-currencies">
				{#each choices.currencies as c (c)}<option value={c}></option>{/each}
			</datalist>
			<button class="link" type="button" onclick={addPart}>+ Add part</button>
			{#if errors.parts}<p class="err" role="alert">{errors.parts}</p>{/if}
		</fieldset>

		<label class="f wide"
			>Notes
			<textarea bind:value={input.notes}></textarea>
		</label>

		{#each Object.entries(errors).filter(([f]) => !shownHere(f)) as [f, message] (f)}
			<p class="err wide" role="alert">{message}</p>
		{/each}
		<div class="actions wide">
			<button class="btn pri" type="submit" disabled={saving}>Save entry</button>
			<button class="btn" type="button" onclick={onCancel}>Cancel</button>
		</div>
	</form>
{:else if !errors['']}
	<p class="muted">Loading…</p>
{/if}

<style>
	.parts {
		border: 1px solid var(--line);
		border-radius: 10px;
		padding: 10px 14px;
	}
	legend {
		font-size: 13px;
		color: var(--ink2);
	}
	.part {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
		align-items: flex-end;
		margin-bottom: 8px;
	}
	.part .wide {
		flex-basis: 100%;
	}
</style>
