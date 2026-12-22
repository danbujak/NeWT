<script lang="ts">
	import {
		commands,
		type HoldingInput,
		type PasteApplied,
		type SecuritiesScreen,
		type SecurityChoice
	} from './bindings.ts';
	import { fieldErrors } from './api.ts';
	import PasteHoldings from './PasteHoldings.svelte';

	// The table of holdings on the entry form (spec 019): one row per holding,
	// with a security, a value and optional units. It holds no logic beyond
	// showing what the core returned and sending what was typed; the total, the
	// rules and the new-security checks are all in the core. Amounts stay
	// strings.

	let {
		rows = $bindable(),
		choices,
		errors = {},
		disabled = false,
		accountId = '',
		date = '',
		defaultCurrency = '',
		pasteOpen = $bindable(false),
		pasteTotal = false,
		onchange,
		onsecuritycreated,
		onpaste,
		onpastecancel
	}: {
		rows: HoldingInput[];
		choices: SecurityChoice[];
		disabled?: boolean;
		/** Errors by field, such as `holdings.1.value`. */
		errors?: Record<string, string>;
		/** With `onpaste`, shows the Paste holdings button (spec 020). */
		accountId?: string;
		/** The date of the entry or screen being filled, for the paste's date check. */
		date?: string;
		/** Filled into the currency of a new security. */
		defaultCurrency?: string;
		/** Whether the Paste holdings panel is open. */
		pasteOpen?: boolean;
		/** Whether the paste fills a Statement total on this screen. */
		pasteTotal?: boolean;
		/** Called with the lines a paste produced, which replace `rows`. */
		onpaste?: (applied: PasteApplied) => void;
		/** Called when the panel is closed without filling. */
		onpastecancel?: () => void;
		/** Called after any edit, so the form can refresh its preview. */
		onchange?: () => void;
		/** Called after a security was added, so the form reloads its choices. */
		onsecuritycreated?: () => Promise<void>;
	} = $props();

	const NEW = '__new__';
	const currencyOf = (id: string) => choices.find((c) => c.id === id)?.currency ?? '';
	/** Cash and general balances have no units. */
	const noUnits = (id: string) =>
		['currency', 'general'].includes(choices.find((c) => c.id === id)?.kind ?? '');

	/** The general "Cash" stands for a currency's cash security, so that one is
	 * listed only on a row that already uses it. */
	const offered = (picked: string) =>
		choices.filter(
			(c) =>
				c.kind !== 'currency' ||
				c.id === picked ||
				!choices.some((g) => g.id === `general:cash:${c.currency}`)
		);

	/** The row the New security form is open for, or null. */
	let creating = $state<number | null>(null);
	let setup = $state<SecuritiesScreen | null>(null);
	let fresh = $state({
		kind: 'invested',
		symbol: '',
		exchange: '',
		name: '',
		currency: '',
		class_id: '',
		notes: ''
	});
	let freshErrors = $state<Record<string, string>>({});
	let busy = $state(false);

	function add() {
		rows.push({ security_id: '', value: '', quantity: '' });
		onchange?.();
	}

	function remove(i: number) {
		rows.splice(i, 1);
		if (creating === i) creating = null;
		else if (creating !== null && i < creating) creating--;
		onchange?.();
	}

	async function pick(i: number, value: string) {
		if (value !== NEW) {
			rows[i].security_id = value;
			if (noUnits(value)) rows[i].quantity = '';
			onchange?.();
			return;
		}
		rows[i].security_id = '';
		onchange?.();
		freshErrors = {};
		fresh = { kind: 'invested', symbol: '', exchange: '', name: '', currency: defaultCurrency, class_id: '', notes: '' };
		creating = i;
		if (!setup) {
			try {
				setup = await commands.securitiesScreen();
			} catch (e) {
				freshErrors = fieldErrors(e);
			}
		}
	}

	function kindChanged() {
		const cash = setup?.cash_class_id ?? '';
		if (fresh.kind !== 'invested' && fresh.class_id === '') fresh.class_id = cash;
		if (fresh.kind === 'invested' && fresh.class_id === cash) fresh.class_id = '';
	}

	/** Enter adds the security, and never submits the form around it. */
	function newSecurityKey(event: KeyboardEvent) {
		if (event.key !== 'Enter' || !(event.target instanceof HTMLInputElement)) return;
		event.preventDefault();
		createSecurity();
	}

	async function createSecurity() {
		if (creating === null || busy) return;
		const target = creating;
		busy = true;
		try {
			const id = await commands.saveSecurity({ id: '', ...$state.snapshot(fresh) });
			await onsecuritycreated?.();
			setup = await commands.securitiesScreen();
			rows[target].security_id = id;
			creating = null;
			onchange?.();
		} catch (e) {
			freshErrors = fieldErrors(e);
		} finally {
			busy = false;
		}
	}
</script>

<div class="holdings">
	{#if onpaste && !disabled}
		{#if pasteOpen}
			<PasteHoldings
				{accountId}
				current={rows}
				{date}
				showTotal={pasteTotal}
				onfilled={(applied) => {
					pasteOpen = false;
					creating = null;
					onpaste(applied);
				}}
				oncancel={() => {
					pasteOpen = false;
					onpastecancel?.();
				}}
			/>
		{:else}
			<button class="link" type="button" onclick={() => (pasteOpen = true)}>Paste holdings</button>
		{/if}
	{/if}
	<div class="head muted">Units are for reference only; nothing uses them.</div>
	{#each rows as row, i (i)}
		<div class="hrow">
			<div class="field">
				<label class="f"
					>Security
					<select
						aria-label="Security {i + 1}"
						{disabled}
						value={row.security_id}
						aria-invalid={errors[`holdings.${i}.security`] ? 'true' : undefined}
						onchange={(e) => pick(i, e.currentTarget.value)}
					>
						<option value="">Choose…</option>
						{#each offered(row.security_id) as c (c.id)}
							<option value={c.id}>{c.label}</option>
						{/each}
						<option value={NEW}>New security…</option>
					</select>
				</label>
				{#if errors[`holdings.${i}.security`]}
					<span class="err" role="alert">{errors[`holdings.${i}.security`]}</span>
				{/if}
			</div>
			<div class="field">
				<label class="f"
					>Value {currencyOf(row.security_id)}
					<input
						type="text"
						inputmode="decimal"
						aria-label="Value {i + 1}"
						{disabled}
						bind:value={row.value}
						oninput={() => onchange?.()}
						aria-invalid={errors[`holdings.${i}.value`] ? 'true' : undefined}
					/>
				</label>
				{#if errors[`holdings.${i}.value`]}
					<span class="err" role="alert">{errors[`holdings.${i}.value`]}</span>
				{/if}
			</div>
			{#if !noUnits(row.security_id)}
				<div class="field">
					<label class="f"
						>Units (optional)
						<input
							type="text"
							inputmode="decimal"
							aria-label="Units {i + 1}"
							{disabled}
							bind:value={row.quantity}
							oninput={() => onchange?.()}
							aria-invalid={errors[`holdings.${i}.quantity`] ? 'true' : undefined}
						/>
					</label>
					{#if errors[`holdings.${i}.quantity`]}
						<span class="err" role="alert">{errors[`holdings.${i}.quantity`]}</span>
					{/if}
				</div>
			{/if}
			<button
				class="link"
				type="button"
				disabled={disabled || rows.length <= 1}
				title={rows.length <= 1 ? 'An entry in holdings mode needs at least one holding.' : undefined}
				aria-label="Remove holding {i + 1}"
				onclick={() => remove(i)}>Remove</button
			>
		</div>
		{#if creating === i}
			<!-- Not a <form>: it sits inside the entry's form, whose Save it would
			     otherwise also set off. -->
			<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
			<div class="hrow newsec" role="form" aria-label="New security" onkeydown={newSecurityKey}>
				<label class="f"
					>Kind
					<select bind:value={fresh.kind} onchange={kindChanged}>
						{#each setup?.kinds ?? [] as k (k.value)}
							<option value={k.value}>{k.label}</option>
						{/each}
					</select>
				</label>
				{#if fresh.kind !== 'currency'}
					<div class="field">
						<label class="f"
							>Symbol (optional)
							<input type="text" bind:value={fresh.symbol} size="8" />
						</label>
						{#if freshErrors.symbol}<span class="err" role="alert">{freshErrors.symbol}</span>{/if}
					</div>
				{/if}
				<div class="field">
					<label class="f"
						>Name
						<input type="text" bind:value={fresh.name} />
					</label>
					{#if freshErrors.name}<span class="err" role="alert">{freshErrors.name}</span>{/if}
				</div>
				<div class="field">
					<label class="f"
						>Currency
						<input type="text" bind:value={fresh.currency} size="5" />
					</label>
					{#if freshErrors.currency}<span class="err" role="alert">{freshErrors.currency}</span>{/if}
				</div>
				<div class="field">
					<label class="f"
						>Class
						<select bind:value={fresh.class_id}>
							<option value="">Pick a class…</option>
							{#each setup?.class_choices ?? [] as c (c.value)}
								<option value={c.value}>{c.label}</option>
							{/each}
						</select>
					</label>
					{#if freshErrors.class}<span class="err" role="alert">{freshErrors.class}</span>{/if}
				</div>
				{#if freshErrors['']}<span class="err" role="alert">{freshErrors['']}</span>{/if}
				<button class="btn pri" type="button" disabled={busy} onclick={createSecurity}
					>Add security</button
				>
				<button class="btn" type="button" onclick={() => (creating = null)}>Cancel</button>
			</div>
		{/if}
	{/each}
	{#if !disabled}
		<button class="link" type="button" onclick={add}>+ Add holding</button>
	{/if}
	{#if errors.holdings}<p class="err" role="alert">{errors.holdings}</p>{/if}
</div>

<style>
	.hrow {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
		align-items: flex-end;
		margin-bottom: 8px;
	}
	.head {
		font-size: 13px;
		margin-bottom: 6px;
	}
	.newsec {
		border-left: 3px solid var(--line);
		padding-left: 10px;
	}
</style>
