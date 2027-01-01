<script lang="ts">
	import Details from './Details.svelte';
	import {
		commands,
		type EntryInput,
		type HoldingInput,
		type HoldingsPreview,
		type BalanceInput,
		type DraftForm,
		type PasteApplied,
		type SecurityChoice,
		type StatementCheck
	} from './bindings.ts';
	import HoldingsEditor from './HoldingsEditor.svelte';
	import PasteHoldings from './PasteHoldings.svelte';
	import { fieldErrors, kindLabel } from './api.ts';

	// The form for one entry (one balance on one date), new or existing. The
	// core fills it in, checks it and saves it; this only edits the text.
	// A new entry on an investment account, or on any account with holdings,
	// first asks how to type the holdings, by hand or from pasted JSON
	// (spec 027); both lead to the same form.

	let {
		accountId,
		entryId = null,
		fromUpdate = false,
		amount = '',
		draft,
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
		/** A row of the chat's draft card (spec 039): the form to start from. */
		draft?: DraftForm;
		onSaved: (id: string) => void;
		onCancel: () => void;
		/** Called after Stop tracking holdings, so the screen shows the change. */
		onHoldingsCleared?: () => void;
	} = $props();

	let input = $state<EntryInput | null>(null);
	let accountCurrency = $state('');
	let currencies = $state<string[]>([]);
	/** The form itself, the question of how to type holdings, or the paste box. */
	let step = $state<'form' | 'choose' | 'paste'>('form');
	/** Whether the question was opened from the one-balance form, so Cancel
	 * goes back there rather than closing. */
	let askedFromForm = $state(false);
	/** A chosen way is being prepared; a second click must not start it again. */
	let choosing = $state(false);
	let errors = $state<Record<string, string>>({});
	let saving = $state(false);
	/** `balance` or `holdings`: which way this entry is typed. */
	let mode = $state<'balance' | 'holdings'>('balance');
	let canUseHoldings = $state(false);
	let securityChoices = $state<SecurityChoice[]>([]);
	let askingStop = $state(false);
	let pasteOpen = $state(false);
	let hadHoldings = $state(false);
	/** An investment account types everything as holdings. */
	let holdingsFirst = $state(false);
	/** The form as it was filled in, to tell what the owner has changed since. */
	let loaded = $state<EntryInput | null>(null);
	let defaultBalances = $state<BalanceInput[]>([]);
	/** What was typed one way, put back on switching back. A non-null value
	 * also means Save will replace it. */
	let savedBalances = $state<BalanceInput[] | null>(null);
	let savedHoldings = $state<HoldingInput[] | null>(null);
	let preview = $state<HoldingsPreview | null>(null);
	let asked = 0;
	/** The statement's total, typed to check the holdings against; never saved. */
	let statementTotal = $state('');
	let statement = $state<StatementCheck | null>(null);
	let statementError = $state('');
	let statementAsked = 0;

	$effect(() => {
		load(accountId, entryId, fromUpdate, amount, draft);
	});

	/** `from` is a chat draft to start from; a reload reads what is stored. */
	async function load(
		account: string,
		entry: string | null,
		update: boolean,
		typed: string,
		from?: DraftForm
	) {
		const fromLatest = () =>
			commands.entryFormFromUpdate(account, typed.trim() ? typed : null);
		try {
			// Always awaited: what follows must not run inside the effect that
			// called, or it would set what it reads.
			let form = from
				? await Promise.resolve(structuredClone($state.snapshot(from.form)))
				: await (update && !entry ? fromLatest() : commands.entryForm(account, entry));
			const held = !from && !entry && form.mode === 'holdings';
			// Both ways of typing holdings start from the latest entry's.
			if (held && !update) form = await fromLatest();
			input = form.input;
			if (input.balances.length === 0 && input.holdings.length === 0) {
				input.balances = structuredClone(form.default_balances);
			}
			loaded = structuredClone(form.input);
			accountCurrency = form.account_currency;
			currencies = form.currencies;
			canUseHoldings = form.can_use_holdings;
			securityChoices = form.security_choices;
			defaultBalances = form.default_balances;
			savedBalances = null;
			savedHoldings = null;
			mode = form.mode === 'holdings' ? 'holdings' : 'balance';
			hadHoldings = form.tracks_holdings;
			holdingsFirst = form.holdings_first;
			// Drafted holdings start at the review step of Paste holdings.
			step = from?.paste ? 'paste' : held ? 'choose' : 'form';
			askedFromForm = false;
			errors = {};
			askingStop = false;
			pasteOpen = false;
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

	/** Asks the core for the holdings' total and how it compares with the
	 * typed statement total. */
	function refreshStatement() {
		const n = ++statementAsked;
		if (!input || mode !== 'holdings') {
			statement = null;
			statementError = '';
			return;
		}
		const holdings = $state.snapshot(input.holdings);
		const date = input.date;
		const ask = (total: string) =>
			commands.statementCheck(accountId, holdings, date, total);
		ask(statementTotal)
			.then((check) => {
				if (n !== statementAsked) return;
				statement = check;
				statementError = '';
			})
			.catch(async (e) => {
				if (n !== statementAsked) return;
				statementError = fieldErrors(e).statement_total ?? '';
				// The holdings' total still shows beside an unreadable statement total.
				const alone = await ask('').catch(() => null);
				if (n === statementAsked) statement = alone;
			});
	}

	async function reloadChoices() {
		securityChoices = (await commands.entryForm(accountId, entryId)).security_choices;
	}

	/** Before holdings are typed on a one-balance new entry: start from the
	 * latest entry, as on an account with holdings. Today's entry is edited,
	 * and ownership carries over unless already changed here. */
	async function startFromLatest(): Promise<boolean> {
		// A draft already has its entry's ID and ownership, and its date isn't today.
		if (mode !== 'balance' || entryId || fromUpdate || draft || !input || !loaded || input.id)
			return true;
		try {
			const fromLatest = await commands.entryFormFromUpdate(accountId, null);
			const latest = fromLatest.input;
			currencies = fromLatest.currencies;
			if (input.ownership === loaded.ownership) input.ownership = latest.ownership;
			loaded.ownership = input.ownership;
			if (latest.id && input.date === loaded.date) {
				input.id = loaded.id = latest.id;
				input.notes ||= latest.notes;
				loaded.notes = latest.notes;
				if (input.balances.every((b) => !b.amount.trim())) input.balances = latest.balances;
			}
			return true;
		} catch (e) {
			errors = fieldErrors(e);
			return false;
		}
	}

	/** "Use holdings instead", on the one-balance form. */
	function useHoldings() {
		askedFromForm = true;
		step = 'choose';
	}

	/** Forgets errors that named fields of the way being left. */
	function clearAmountErrors() {
		errors = Object.fromEntries(
			Object.entries(errors).filter(([field]) => !/^(balances|holdings)/.test(field))
		);
	}

	/** Whether the form holds today's entry but its date has since been changed:
	 * saving then makes a new entry and leaves today's alone. */
	const redated = $derived(!entryId && !!input?.id && input.date !== loaded?.date);

	function switchToHoldings() {
		if (!input) return;
		clearAmountErrors();
		savedBalances = $state.snapshot(input.balances);
		input.balances = [];
		input.holdings = savedHoldings ?? [{ security_id: '', value: '', quantity: '', cost: '' }];
		savedHoldings = null;
		mode = 'holdings';
		refreshPreview();
	}

	function switchToBalance() {
		if (!input) return;
		clearAmountErrors();
		pasteOpen = false;
		const rows = $state.snapshot(input.holdings);
		savedHoldings = rows.some((h) => h.security_id || h.value.trim()) ? rows : null;
		input.holdings = [];
		input.balances = savedBalances ?? $state.snapshot(defaultBalances);
		savedBalances = null;
		mode = 'balance';
		asked++;
		preview = null;
		statementTotal = '';
		refreshStatement();
	}

	/** Manual input, chosen for holdings. */
	async function typeByHand() {
		await choose(() => {
			if (mode === 'balance') switchToHoldings();
			step = 'form';
		});
	}

	async function typeFromJson() {
		await choose(() => (step = 'paste'));
	}

	async function choose(go: () => void) {
		if (choosing) return;
		choosing = true;
		if (await startFromLatest()) go();
		choosing = false;
	}

	function cancelChoice() {
		// Asked from the one-balance form: go back to it. Otherwise this was
		// the first thing shown.
		if (askedFromForm) step = 'form';
		else onCancel();
	}

	function pasted(applied: PasteApplied) {
		if (!input) return;
		if (mode === 'balance') switchToHoldings();
		step = 'form';
		input.holdings = applied.holdings;
		errors = Object.fromEntries(
			Object.entries(errors).filter(([field]) => !field.startsWith('holdings'))
		);
		securityChoices = applied.security_choices;
		if (applied.statement_total) statementTotal = applied.statement_total;
		refreshPreview();
	}

	async function stopTracking() {
		const target = entryId ?? (input?.id || null);
		if (!target) return;
		try {
			await commands.clearEntryHoldings(target);
			// By ID, so the form shows the balances this entry kept.
			await load(accountId, target, false, '');
			onHoldingsCleared?.();
		} catch (e) {
			errors = fieldErrors(e);
			askingStop = false;
		}
	}

	const balanceLabel = (b: BalanceInput) =>
		input && input.balances.length > 1
			? `${kindLabel(b.kind)} (${b.currency})`
			: `Balance (${b.currency})`;

	/** The typed or stored amounts that switching to holdings would replace. */
	const replaced = $derived(
		(savedBalances ?? [])
			.filter((b) => b.amount.trim())
			.map((b) => `${kindLabel(b.kind)} ${b.amount} ${b.currency}`)
			.join(', ')
	);

	/** Green, red, or yellow while there is nothing to compare. */
	const tone = $derived(
		statement?.state === 'matches'
			? 'green'
			: statement?.state === 'short' || statement?.state === 'over'
				? 'red'
				: 'yellow'
	);
	const verdict = $derived(
		statementError
			? ''
			: statement?.message ||
					(statementTotal.trim()
						? 'Add a holding to compare'
						: 'No statement total entered yet')
	);

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (!input) return;
		saving = true;
		try {
			const typed = $state.snapshot(input);
			if (redated) {
				typed.id = '';
				if (typed.notes === loaded?.notes) typed.notes = '';
			}
			const id = await commands.saveEntry(typed);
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
		if (/^holdings\.\d+\.(security|value|quantity|cost)$/.test(field)) return mode === 'holdings';
		return /^balances\.\d+\.(amount|currency)$/.test(field);
	}
</script>

{#if errors['']}<p class="alert" role="alert">{errors['']}</p>{/if}

{#if input && step === 'choose'}
	<div role="group" aria-label="How to enter the holdings">
		<p>How do you want to enter the holdings?</p>
		<div class="actions">
			<button class="btn" type="button" disabled={choosing} onclick={typeByHand}
				>Manual input</button>
			<button class="btn" type="button" disabled={choosing} onclick={typeFromJson}
				>JSON input</button>
			<button class="btn cancel" type="button" disabled={choosing} onclick={cancelChoice}
				>Cancel</button>
		</div>
		<Details>
			Manual input lists your last holdings, if there are any, ready to change. JSON input takes
			what your LLM made from a statement.
		</Details>
	</div>
{:else if input && step === 'paste'}
	<PasteHoldings
		{accountId}
		current={mode === 'holdings' ? input.holdings : []}
		date={input.date}
		showTotal
		initial={draft?.paste ?? ''}
		onfilled={pasted}
		oncancel={() => (step = 'choose')}
	/>
{:else if input}
	<form class="form" onsubmit={save} aria-label={entryId || input.id ? 'Edit entry' : 'New entry'}>
		{#if !entryId && input.id && !redated}
			<p class="muted wide">Saving edits {draft ? 'the entry of this date' : "today's entry"}.</p>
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

		{#if mode === 'holdings'}
			<fieldset class="wide box">
				<legend>Holdings</legend>
				<HoldingsEditor
					bind:rows={input.holdings}
					bind:pasteOpen
					{accountId}
					defaultCurrency={accountCurrency}
					date={input.date}
					onpaste={pasted}
					pasteTotal
					choices={securityChoices}
					{errors}
					onchange={refreshPreview}
					onsecuritycreated={reloadChoices}
				/>
				{#if preview?.note}<p class="muted">{preview.note}</p>{/if}
				<div class="totals">
					<div class="total">
						<span>Holdings total</span>
						<output data-testid="holdings-total">
							{#if statement?.total}
								{statement.total.text} {statement.total.currency}
							{:else if statement?.totals_by_currency.length}
								{statement.totals_by_currency.map((t) => `${t.text} ${t.currency}`).join(' + ')}
							{:else}
								–
							{/if}
						</output>
					</div>
					<div class={['field', 'check', tone]}>
						<label class="f"
							>Statement total
							<input
								type="text"
								inputmode="decimal"
								bind:value={statementTotal}
								oninput={refreshStatement}
								aria-describedby="{formId}-explain"
								aria-invalid={statementError ? 'true' : undefined}
							/>
						</label>
					</div>
				</div>
				<p class="muted" id="{formId}-explain">
					Checks that nothing is missing.
				</p>
				{#if statementError}<p class="err" role="alert">{statementError}</p>{/if}
				{#if verdict}<p class={['verdict', tone]} data-testid="statement-check">{verdict}</p>{/if}
				{#if savedBalances}
					<p class="muted">
						{replaced
							? `Saving replaces the balance (${replaced}) with these holdings.`
							: 'Saving replaces the balance with these holdings.'}
					</p>
				{/if}
				{#if hadHoldings && !redated}
					{#if askingStop}
						<p class="confirm">
							Removes this entry's holdings. The balance stays.
							<button class="btn danger" type="button" onclick={stopTracking}>Continue</button>
							<button class="btn cancel" type="button" onclick={() => (askingStop = false)}>Cancel</button>
						</p>
					{:else}
						<button class="link" type="button" onclick={() => (askingStop = true)}
							>Stop tracking holdings for this entry</button
						>
					{/if}
				{:else if !holdingsFirst}
					<button class="link" type="button" onclick={switchToBalance}>Use one balance instead</button>
				{/if}
			</fieldset>
		{:else}
			<div class="wide">
				{#each input.balances as balance, i (i)}
					<div class="balance">
						<label class="f"
							>{balanceLabel(balance)}
							<input
								type="text"
								inputmode="decimal"
								bind:value={balance.amount}
								aria-invalid={errors[`balances.${i}.amount`] ? 'true' : undefined}
							/>
						</label>
						<label class="f"
							>Currency
							<select
								bind:value={balance.currency}
								aria-invalid={errors[`balances.${i}.currency`] ? 'true' : undefined}
							>
								{#each currencies as code (code)}<option value={code}>{code}</option>{/each}
							</select>
						</label>
						{#if input.balances.length > 1}
							<button
								class="link"
								type="button"
								aria-label="Remove {balanceLabel(balance)}"
								onclick={() => {
									clearAmountErrors();
									input?.balances.splice(i, 1);
								}}>Remove</button
							>
						{/if}
						{#if errors[`balances.${i}.amount`]}
							<span class="err" role="alert">{errors[`balances.${i}.amount`]}</span>
						{/if}
						{#if errors[`balances.${i}.currency`]}
							<span class="err" role="alert">{errors[`balances.${i}.currency`]}</span>
						{/if}
					</div>
				{/each}
				{#if errors.balances}<p class="err" role="alert">{errors.balances}</p>{/if}
				{#if savedHoldings}
					<p class="muted">Saving replaces the holdings with this balance.</p>
				{/if}
				{#if canUseHoldings}
					<button class="link" type="button" onclick={useHoldings}
						>Use holdings instead</button
					>
				{/if}
			</div>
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
			<button class="btn cancel" type="button" onclick={onCancel}>Cancel</button>
		</div>
	</form>
{:else if !errors['']}
	<p class="muted">Loading…</p>
{/if}

<style>
	.box {
		border: 1px solid var(--line);
		border-radius: 10px;
		padding: 10px 14px;
	}
	legend {
		font-size: 13px;
		color: var(--ink2);
	}
	.balance {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
		align-items: flex-end;
		margin-bottom: 8px;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
	}
	.totals {
		display: flex;
		flex-wrap: wrap;
		gap: 12px 32px;
		align-items: flex-end;
		border-top: 1px solid var(--line);
		padding-top: 10px;
		margin-top: 10px;
	}
	.total span {
		display: block;
		font-size: 13px;
		color: var(--ink2);
	}
	.total output {
		display: block;
		font-weight: 600;
		font-variant-numeric: tabular-nums;
		padding: 6px 0;
	}
	.yellow {
		--tone: light-dark(#8f6200, #e8b84a);
	}
	.green {
		--tone: var(--up);
	}
	.red {
		--tone: var(--down);
	}
	.check input {
		border: 2px solid var(--tone);
	}
	.verdict {
		color: var(--tone);
		font-weight: 600;
	}
</style>
