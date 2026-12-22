<script lang="ts">
	import {
		commands,
		type EntryInput,
		type FormChoices,
		type HoldingsPreview,
		type BalanceInput,
		type PasteApplied,
		type SecurityChoice,
		type StatementCheck
	} from './bindings.ts';
	import HoldingsEditor from './HoldingsEditor.svelte';
	import { fieldErrors, kindLabel } from './api.ts';

	// The form for one entry (one balance on one date), new or existing. The
	// core fills it in, checks it and saves it; this only edits the text.

	let {
		accountId,
		entryId = null,
		fromUpdate = false,
		amount = '',
		onSaved,
		onCancel,
		onHoldingsCleared
	}: {
		accountId: string;
		entryId?: string | null;
		/** Opened by Update (spec 026): dated today, started from the latest entry. */
		fromUpdate?: boolean;
		/** A balance typed in the Accounts list's box, carried into a single balance. */
		amount?: string;
		onSaved: (id: string) => void;
		onCancel: () => void;
		/** Called after Stop tracking holdings, so the screen shows the change. */
		onHoldingsCleared?: () => void;
	} = $props();

	let input = $state<EntryInput | null>(null);
	let bookValueAllowed = $state(false);
	let choices = $state<FormChoices | null>(null);
	let errors = $state<Record<string, string>>({});
	let saving = $state(false);
	/** `balance` or `holdings`: which way this entry is typed. */
	let mode = $state<'balance' | 'holdings'>('balance');
	let canUseHoldings = $state(false);
	let securityChoices = $state<SecurityChoice[]>([]);
	/** Which in-place question is open, if any. */
	let asking = $state<'to-holdings' | 'paste-to-holdings' | 'stop-tracking' | null>(null);
	let pasteOpen = $state(false);
	let hadHoldings = $state(false);
	let defaultBalances = $state<BalanceInput[]>([]);
	/** The balances typed before switching to holdings, put back on switching back. */
	let savedBalances: BalanceInput[] | null = null;
	let preview = $state<HoldingsPreview | null>(null);
	let asked = 0;
	/** The statement's total, typed to check the holdings against; never saved. */
	let statementTotal = $state('');
	let statement = $state<StatementCheck | null>(null);
	let statementError = $state('');
	let statementAsked = 0;

	$effect(() => {
		load(accountId, entryId, fromUpdate, amount);
	});

	async function load(account: string, entry: string | null, update: boolean, typed: string) {
		try {
			const [form, lists] = await Promise.all([
				update && !entry
					? commands.entryFormFromUpdate(account, typed.trim() ? typed : null)
					: commands.entryForm(account, entry),
				commands.formChoices()
			]);
			input = form.input;
			bookValueAllowed = form.book_value_allowed;
			canUseHoldings = form.can_use_holdings;
			securityChoices = form.security_choices;
			defaultBalances = form.default_balances;
			savedBalances = null;
			mode = form.mode === 'holdings' ? 'holdings' : 'balance';
			hadHoldings = form.mode === 'holdings' && !!(entry || form.input.id);
			choices = lists;
			errors = {};
			asking = null;
			statementTotal = '';
			refreshPreview();
		} catch (e) {
			errors = fieldErrors(e);
		}
	}

	/** Asks the core what the balance will be; ignores an answer that a newer
	 * question has overtaken. */
	function refreshPreview() {
		refreshStatement();
		if (!input || mode !== 'holdings') {
			preview = null;
			return;
		}
		const n = ++asked;
		commands
			.holdingsPreview(accountId, $state.snapshot(input.holdings))
			.then((p) => {
				if (n === asked) preview = p;
			})
			.catch(() => {
				if (n === asked) preview = null;
			});
	}

	/** Asks the core how the holdings compare with the typed statement total. */
	function refreshStatement() {
		const n = ++statementAsked;
		if (!input || mode !== 'holdings' || !statementTotal.trim()) {
			statement = null;
			statementError = '';
			return;
		}
		commands
			.statementCheck(accountId, $state.snapshot(input.holdings), input.date, statementTotal)
			.then((check) => {
				if (n !== statementAsked) return;
				statement = check;
				statementError = '';
			})
			.catch((e) => {
				if (n !== statementAsked) return;
				statement = null;
				statementError = fieldErrors(e).statement_total ?? '';
			});
	}

	async function reloadChoices() {
		securityChoices = (await commands.entryForm(accountId, entryId)).security_choices;
	}

	function switchToHoldings(thenPaste = false) {
		if (!input) return;
		savedBalances = $state.snapshot(input.balances);
		input.balances = [];
		input.holdings = [{ security_id: '', value: '', quantity: '' }];
		mode = 'holdings';
		asking = null;
		pasteOpen = thenPaste;
		refreshPreview();
	}

	function pasted(applied: PasteApplied) {
		if (!input) return;
		input.holdings = applied.holdings;
		errors = Object.fromEntries(
			Object.entries(errors).filter(([field]) => !field.startsWith('holdings'))
		);
		securityChoices = applied.security_choices;
		if (applied.statement_total) statementTotal = applied.statement_total;
		refreshPreview();
	}

	function switchToBalances() {
		if (!input) return;
		pasteOpen = false;
		input.holdings = [];
		input.balances = savedBalances ?? $state.snapshot(defaultBalances);
		mode = 'balance';
		asked++;
		preview = null;
		statementTotal = '';
		refreshStatement();
	}

	async function stopTracking() {
		const target = entryId ?? (input?.id || null);
		if (!target) return;
		try {
			await commands.clearEntryHoldings(target);
			await load(accountId, entryId, fromUpdate, amount);
			onHoldingsCleared?.();
		} catch (e) {
			errors = fieldErrors(e);
			asking = null;
		}
	}

	function addBalance() {
		if (!input) return;
		const last = input.balances[input.balances.length - 1];
		input.balances.push({ kind: 'cash', currency: last?.currency ?? 'CAD', amount: '' });
	}

	function removeBalance(index: number) {
		input?.balances.splice(index, 1);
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
		if (field === '' || field === 'date' || field === 'ownership' || field === 'balances') return true;
		if (field === 'holdings') return mode === 'holdings';
		if (/^holdings\.\d+\.(security|value|quantity)$/.test(field)) return mode === 'holdings';
		if (field === 'book_value') return bookValueAllowed;
		return /^balances\.\d+\.(kind|currency|amount)$/.test(field);
	}
</script>

{#if errors['']}<p class="alert" role="alert">{errors['']}</p>{/if}

{#if input && choices}
	<form class="form" onsubmit={save} aria-label={entryId || input.id ? 'Edit entry' : 'New entry'}>
		{#if !entryId && input.id}
			<p class="muted wide">Today already has an entry for this account; saving edits it.</p>
		{/if}
		<div class="field">
			<label class="f"
				>Date
				<input
					type="date"
					bind:value={input.date}
					oninput={refreshStatement}
					aria-invalid={errors.date ? 'true' : undefined}
				/>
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

		{#if mode === 'holdings'}
			<fieldset class="wide parts">
				<legend>Holdings</legend>
				<HoldingsEditor
					bind:rows={input.holdings}
					bind:pasteOpen
					{accountId}
					date={input.date}
					onpaste={pasted}
					pasteTotal
					choices={securityChoices}
					{errors}
					onchange={refreshPreview}
					onsecuritycreated={reloadChoices}
				/>
				<div class="field">
					<label class="f"
						>Statement total (optional)
						<input
							type="text"
							inputmode="decimal"
							bind:value={statementTotal}
							oninput={refreshStatement}
							aria-invalid={statementError ? 'true' : undefined}
						/>
					</label>
					{#if statementError}<span class="err" role="alert">{statementError}</span>{/if}
					{#if statement && statement.state !== 'none'}
						<span class={['stmt', statement.state]} data-testid="statement-check"
							>{statement.message}</span
						>
					{/if}
				</div>
				{#if preview?.summary}<p data-testid="holdings-preview"><b>{preview.summary}</b></p>{/if}
				{#if preview?.note}<p class="muted">{preview.note}</p>{/if}
				{#if hadHoldings}
					{#if asking === 'stop-tracking'}
						<p class="confirm">
							The entry keeps its balance but no longer lists what it holds. Continue?
							<button class="btn danger" type="button" onclick={stopTracking}>Continue</button>
							<button class="btn" type="button" onclick={() => (asking = null)}>Cancel</button>
						</p>
					{:else}
						<button class="link" type="button" onclick={() => (asking = 'stop-tracking')}
							>Stop tracking holdings for this entry</button
						>
					{/if}
				{:else}
					<button class="link" type="button" onclick={switchToBalances}>Enter as parts instead</button>
				{/if}
			</fieldset>
		{:else}
		<fieldset class="wide parts">
			<legend>Parts</legend>
			{#each input.balances as part, i (i)}
				<div class="part">
					<label class="f"
						>Kind
						<select bind:value={part.kind} aria-invalid={errors[`balances.${i}.kind`] ? 'true' : undefined}>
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
							aria-invalid={errors[`balances.${i}.currency`] ? 'true' : undefined}
						/>
					</label>
					<label class="f"
						>Amount
						<input
							type="text"
							inputmode="decimal"
							bind:value={part.amount}
							aria-invalid={errors[`balances.${i}.amount`] ? 'true' : undefined}
						/>
					</label>
					{#if input.balances.length > 1}
						<button class="link" type="button" onclick={() => removeBalance(i)}>Remove</button>
					{/if}
					{#each ['kind', 'currency', 'amount'] as f (f)}
						{#if errors[`balances.${i}.${f}`]}
							<span class="err wide" role="alert">{errors[`balances.${i}.${f}`]}</span>
						{/if}
					{/each}
				</div>
			{/each}
			<datalist id="{formId}-currencies">
				{#each choices.currencies as c (c)}<option value={c}></option>{/each}
			</datalist>
			<button class="link" type="button" onclick={addBalance}>+ Add part</button>
			{#if errors.balances}<p class="err" role="alert">{errors.balances}</p>{/if}
			{#if canUseHoldings}
				{#if asking === 'to-holdings' || asking === 'paste-to-holdings'}
					<p class="confirm">
						Enter holdings instead? The balance will be their total, replacing the amount typed above.
						<button class="btn" type="button" onclick={() => switchToHoldings(asking === 'paste-to-holdings')}
							>Use holdings</button
						>
						<button class="btn" type="button" onclick={() => (asking = null)}>Cancel</button>
					</p>
				{:else}
					<button class="link" type="button" onclick={() => (asking = 'to-holdings')}
						>Enter as holdings instead</button
					>
					<button class="link" type="button" onclick={() => (asking = 'paste-to-holdings')}
						>Paste holdings</button
					>
				{/if}
			{/if}
		</fieldset>
		{/if}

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
	.stmt {
		font-size: 13px;
		color: var(--ink2);
	}
	.stmt.matches {
		color: var(--accent-dark, #0b6b3a);
	}
	.stmt.short,
	.stmt.over,
	.stmt.needs_rate,
	.stmt.cannot_compare {
		color: var(--warn, #a15c00);
	}
	.part .wide {
		flex-basis: 100%;
	}
</style>
