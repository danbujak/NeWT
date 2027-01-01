<script lang="ts">
	import {
		commands,
		type HoldingField,
		type HoldingInput,
		type PasteApplied,
		type SecuritiesScreen,
		type SecurityChoice
	} from './bindings.ts';
	import { SvelteMap } from 'svelte/reactivity';
	import { fieldErrors } from './api.ts';
	import PasteHoldings from './PasteHoldings.svelte';

	// The table of holdings on the entry form (spec 019): one short line per
	// holding, with a security, optional units and price per unit, and a total
	// value. It holds no logic beyond showing what the core returned and sending
	// what was typed; the sums, the rules and the new-security checks are all in
	// the core. Amounts stay strings.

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

	/** Price per unit by row. It is worked out for show and never saved. */
	const prices = new SvelteMap<HoldingInput, string>();
	const asked = new WeakSet<HoldingInput>();
	const typedPrices = new WeakSet<HoldingInput>();
	/** The newest solve asked for on each row; older replies are dropped. */
	const latest = new WeakMap<HoldingInput, number>();
	const next = (row: HoldingInput) => {
		const call = (latest.get(row) ?? 0) + 1;
		latest.set(row, call);
		return call;
	};

	/** On leaving a box: a price nobody typed goes with the units it came from,
	 * so that it can't bring them back from a new total. */
	function left(row: HoldingInput) {
		typing = null;
		if (!row.quantity.trim() && !typedPrices.has(row)) prices.delete(row);
	}

	$effect(() => {
		for (const row of rows) {
			if (asked.has(row) || !row.quantity || !row.value || noUnits(row.security_id)) continue;
			asked.add(row);
			commands
				.solveHolding(null, null, row.quantity, '', row.value)
				.then((s) => {
					if (s && !prices.has(row)) prices.set(row, s.value);
				})
				.catch(() => {});
		}
	});

	const read = (row: HoldingInput, field: HoldingField) =>
		field === 'units' ? row.quantity : field === 'total' ? row.value : (prices.get(row) ?? '');

	function write(row: HoldingInput, field: HoldingField, text: string) {
		if (field === 'units') row.quantity = text;
		else if (field === 'total') row.value = text;
		else prices.set(row, text);
	}

	/** The box being typed in, and the one it is writing to: chosen once, so a
	 * half-typed number doesn't change which of the other two moves. */
	let typing: {
		row: HoldingInput;
		field: HoldingField;
		target: HoldingField | null;
		before: string;
	} | null = null;

	async function typed(row: HoldingInput, field: HoldingField, text: string) {
		write(row, field, text);
		asked.add(row);
		if (field === 'price') typedPrices.add(row);
		onchange?.();
		if (noUnits(row.security_id)) return;
		if (typing?.row !== row || typing.field !== field)
			typing = { row, field, target: null, before: '' };
		const now = typing;
		const call = next(row);
		try {
			const solved = await commands.solveHolding(
				field,
				now.target,
				row.quantity,
				read(row, 'price'),
				row.value
			);
			if (call !== latest.get(row)) return;
			if (solved) {
				if (!now.target) {
					now.target = solved.field;
					now.before = read(row, solved.field);
				}
				write(row, solved.field, solved.value);
			} else if (now.target) {
				write(row, now.target, now.before);
			} else return;
			onchange?.();
		} catch {
			// The line keeps what was typed; saving still checks it.
		}
	}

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

	const invalid = (i: number, field: string) =>
		errors[`holdings.${i}.${field}`] ? 'true' : undefined;

	function add() {
		rows.push({ security_id: '', value: '', quantity: '', cost: '' });
		onchange?.();
	}

	function remove(i: number) {
		rows.splice(i, 1);
		if (creating === i) creating = null;
		else if (creating !== null && i < creating) creating--;
		onchange?.();
	}

	async function pick(i: number, value: string) {
		// A cost belongs to the security it was typed for.
		if (rows[i].security_id && value !== rows[i].security_id) rows[i].cost = '';
		if (value !== NEW) {
			rows[i].security_id = value;
			if (noUnits(value)) {
				rows[i].quantity = '';
				rows[i].cost = '';
				prices.delete(rows[i]);
				next(rows[i]);
			}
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
			if (fresh.kind === 'currency') rows[target].cost = '';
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
	<div class="head muted">Fill any two of units, price and total.</div>
	<div class="list">
		<div class="hrow titles" aria-hidden="true">
			<span>Security</span><span>Units</span><span>Price per unit</span><span>Total value</span><span
				>Cost (optional)</span
			>
		</div>
		{#each rows as row, i (i)}
			<div class="hrow">
				<select
					aria-label="Security {i + 1}"
					title={choices.find((c) => c.id === row.security_id)?.label}
					{disabled}
					value={row.security_id}
					aria-invalid={invalid(i, 'security')}
					onchange={(e) => pick(i, e.currentTarget.value)}
				>
					<option value="">Choose…</option>
					{#each offered(row.security_id) as c (c.id)}
						<option value={c.id}>{c.label}</option>
					{/each}
					<option value={NEW}>New security…</option>
				</select>
				{#if noUnits(row.security_id)}
					<span></span><span></span>
				{:else}
					<input
						type="text"
						inputmode="decimal"
						aria-label="Units {i + 1}"
						{disabled}
						value={row.quantity}
						oninput={(e) => typed(row, 'units', e.currentTarget.value)}
						onblur={() => left(row)}
						aria-invalid={invalid(i, 'quantity')}
					/>
					<input
						type="text"
						inputmode="decimal"
						aria-label="Price per unit {i + 1}"
						{disabled}
						value={prices.get(row) ?? ''}
						oninput={(e) => typed(row, 'price', e.currentTarget.value)}
						onblur={() => left(row)}
					/>
				{/if}
				<label class="amount">
					<input
						type="text"
						inputmode="decimal"
						aria-label="Value {i + 1}"
						{disabled}
						value={row.value}
						oninput={(e) => typed(row, 'total', e.currentTarget.value)}
						onblur={() => left(row)}
						aria-invalid={invalid(i, 'value')}
					/>
					<span class="muted">{currencyOf(row.security_id)}</span>
				</label>
				{#if noUnits(row.security_id)}
					<span></span>
				{:else}
					<input
						type="text"
						inputmode="decimal"
						aria-label="Cost {i + 1}"
						{disabled}
						value={row.cost}
						oninput={(e) => {
							row.cost = e.currentTarget.value;
							onchange?.();
						}}
						aria-invalid={invalid(i, 'cost')}
					/>
				{/if}
				<button
					class="link remove"
					type="button"
					disabled={disabled || rows.length <= 1}
					title={rows.length <= 1 ? 'Needs at least one holding.' : 'Remove'}
					aria-label="Remove holding {i + 1}"
					onclick={() => remove(i)}>✕</button
				>
				{#each noUnits(row.security_id) ? ['security', 'value'] : ['security', 'value', 'quantity', 'cost'] as field (field)}
					{#if errors[`holdings.${i}.${field}`]}
						<span class="err" role="alert">{errors[`holdings.${i}.${field}`]}</span>
					{/if}
				{/each}
			</div>
			{#if creating === i}
				<!-- Not a <form>: it sits inside the entry's form, whose Save it would
				     otherwise also set off. -->
				<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
				<div class="newsec" role="form" aria-label="New security" onkeydown={newSecurityKey}>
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
					<button class="btn cancel" type="button" onclick={() => (creating = null)}>Cancel</button>
				</div>
			{/if}
		{/each}
	</div>
	{#if !disabled}
		<button class="link" type="button" onclick={add}>+ Add holding</button>
	{/if}
	{#if errors.holdings}<p class="err" role="alert">{errors.holdings}</p>{/if}
</div>

<style>
	.holdings {
		container-type: inline-size;
	}
	.head {
		font-size: 13px;
		margin-bottom: 6px;
	}
	/* One holding to a line at every width. */
	.list {
		display: grid;
		grid-template-columns: minmax(0, 1fr);
		gap: 4px;
		margin-bottom: 4px;
	}
	.hrow {
		display: grid;
		grid-template-columns:
			minmax(9rem, 1fr) minmax(3.5rem, 6.5rem) minmax(3.5rem, 6.5rem) minmax(7rem, 9.5rem)
			minmax(4rem, 7.5rem) 28px;
		gap: 2px 6px;
		align-items: center;
	}
	.titles {
		font-size: 12px;
		color: var(--ink2);
	}
	.hrow select,
	.hrow input {
		width: 100%;
		min-width: 0;
		min-height: 34px;
		padding: 4px 8px;
		font-size: 14px;
	}
	.amount {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 2.2rem;
		gap: 4px;
		align-items: center;
		font-size: 12px;
	}
	.remove {
		padding: 0;
	}
	.hrow .err {
		grid-column: 1 / -1;
	}
	.newsec {
		grid-column: 1 / -1;
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
		align-items: flex-end;
		margin-bottom: 8px;
		border-left: 3px solid var(--line);
		padding-left: 10px;
	}
</style>
