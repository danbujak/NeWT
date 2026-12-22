<script lang="ts">
	import { commands, type AccountRow, type AccountsOverview, type Grouping, type RowUndo } from './bindings.ts';
	import { DISPLAY_CURRENCY, screenError, typeColor } from './api.ts';
	import Amount from './Amount.svelte';
	import InlineBalance from './InlineBalance.svelte';
	import RecordSnapshot from './RecordSnapshot.svelte';
	import { endUpdate, startUpdate, updateMode } from './updateMode.svelte.ts';
	import { goto } from '$app/navigation';
	import { tick } from 'svelte';

	// The accounts list (spec 007): every account grouped by type, institution
	// or account group, with section subtotals. The second level (institution
	// or type) is a column on each row, not a separator row.
	// The grouping, sorting and totals all come from the core.

	const groupings: { value: Grouping; label: string }[] = [
		{ value: 'type_institution', label: 'Type, then institution' },
		{ value: 'institution_type', label: 'Institution, then type' },
		{ value: 'group', label: 'Account group' }
	];

	let grouping = $state<Grouping>('type_institution');
	let showClosed = $state(false);
	let overview = $state<AccountsOverview | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		load(grouping, showClosed);
	});

	/** Counts the loads, so an older answer never overwrites a newer one. */
	let loads = 0;

	let latest: Promise<void>;

	/** Resolves once the newest load has answered, even if this one was overtaken. */
	function load(g: Grouping, closed: boolean): Promise<void> {
		return (latest = fetchAccounts(g, closed, ++loads));
	}

	async function fetchAccounts(g: Grouping, closed: boolean, mine: number) {
		try {
			const result = await commands.accountsOverview(DISPLAY_CURRENCY, g, closed);
			// Ignore an answer for settings that changed while it was coming.
			if (mine === loads && g === grouping && closed === showClosed) {
				overview = result;
				error = null;
			}
		} catch (e) {
			if (mine === loads && g === grouping && closed === showClosed) error = screenError(e).message;
		}
		if (mine !== loads) await latest;
	}

	// Update mode (spec 026): one button opens a box on every open account that
	// one amount can describe. Each is accepted or cancelled on its own.
	let errors = $state<Record<string, string>>({});
	/** What "Saved · Undo" puts back, by account ID. */
	let undos = $state<Record<string, RowUndo>>({});
	let busy = $state<Record<string, boolean>>({});
	/** Done was pressed with amounts typed but not accepted. */
	let confirming = $state(false);
	let table = $state<HTMLTableElement>();

	const accounts = $derived(
		(overview?.sections ?? []).flatMap((s) => s.subsections).flatMap((s) => s.accounts)
	);

	function hasBox(a: AccountRow) {
		return updateMode.on && !a.closed_on && a.inline_editable && !updateMode.closed[a.id];
	}

	/** The box's text: what was typed, unless the stored amount has changed since. */
	function boxValue(a: AccountRow) {
		const stored = a.edit_amount ?? '';
		const typed = updateMode.typed[a.id];
		return typed && typed.base === stored ? typed.value : stored;
	}

	function type(a: AccountRow, value: string) {
		updateMode.typed[a.id] = { value, base: a.edit_amount ?? '' };
		confirming = false;
	}

	/** Accounts with a box whose text differs from what is stored. */
	const unsaved = $derived(
		accounts.filter(
			(a) => hasBox(a) && !busy[a.id] && boxValue(a).trim() !== (a.edit_amount ?? '')
		)
	);
	const skip = $derived(unsaved.map((a) => a.id));

	async function start() {
		startUpdate();
		errors = {};
		confirming = false;
		await tick();
		table?.querySelector<HTMLInputElement>('input.box')?.focus();
	}

	function finish() {
		endUpdate();
		errors = {};
		confirming = false;
	}

	function done() {
		if (unsaved.length > 0) confirming = true;
		else finish();
	}

	/** Moves from one box to the next one down the list. */
	function focusNext(from: HTMLInputElement) {
		const boxes = [...(table?.querySelectorAll<HTMLInputElement>('input.box') ?? [])];
		boxes[boxes.indexOf(from) + 1]?.focus();
	}

	function closeBox(id: string) {
		updateMode.closed[id] = true;
		delete updateMode.typed[id];
		delete errors[id];
	}

	/** The account's entry form for today, with a typed amount carried in. */
	function entryForm(a: AccountRow) {
		const typed = hasBox(a) ? boxValue(a).trim() : '';
		const amount = typed ? `&amount=${encodeURIComponent(typed)}` : '';
		goto(`/accounts/${a.id}?entry=new&from=update${amount}`);
	}

	async function accept(a: AccountRow) {
		if (busy[a.id]) return;
		busy[a.id] = true;
		const session = updateMode.session;
		try {
			const saved = await commands.saveInlineBalance(a.id, boxValue(a), DISPLAY_CURRENCY);
			if (saved.saved && saved.undo) undos[a.id] = saved.undo;
			await load(grouping, showClosed);
			if (session === updateMode.session) closeBox(a.id);
		} catch (e) {
			errors[a.id] = screenError(e).message;
		} finally {
			busy[a.id] = false;
		}
	}

	async function undo(a: AccountRow) {
		const u = undos[a.id];
		if (!u || busy[a.id]) return;
		busy[a.id] = true;
		try {
			await commands.undoInlineBalance($state.snapshot(u));
			delete undos[a.id];
			await load(grouping, showClosed);
			delete updateMode.closed[a.id];
		} catch (e) {
			error = screenError(e).message;
		} finally {
			busy[a.id] = false;
		}
	}

	// The missing-rate note's USD to CAD box (spec 026).
	let rateText = $state('');
	let rateTag = $state<string | null>(null);
	let rateError = $state<string | null>(null);
	let rateBusy = $state(false);
	const needsUsdCad = $derived(
		(overview?.missing_rates ?? []).some((p) => p === 'USD to CAD' || p === 'CAD to USD')
	);

	async function saveRate(event: SubmitEvent) {
		event.preventDefault();
		if (!overview || rateBusy) return;
		rateBusy = true;
		try {
			await commands.saveManualRate(overview.as_of, rateText);
			rateText = '';
			rateTag = null;
			rateError = null;
			await load(grouping, showClosed);
		} catch (e) {
			rateError = screenError(e).message;
		} finally {
			rateBusy = false;
		}
	}

	async function fetchRate() {
		if (!overview || rateBusy) return;
		rateBusy = true;
		rateError = null;
		try {
			const view = await commands.fetchUpdateRate(overview.as_of, {
				rate: '',
				typed: false,
				source: '',
				rate_date: '',
				for_date: ''
			});
			rateTag = view.tag ?? null;
			await load(grouping, showClosed);
		} catch (e) {
			rateError = screenError(e).message;
		} finally {
			rateBusy = false;
		}
	}

	const isEmpty = $derived(overview !== null && overview.sections.length === 0);
</script>

<h1>Accounts</h1>
{#if overview}
	<p class="sub">
		{overview.open_count}
		{overview.open_count === 1 ? 'open account' : 'open accounts'}.
		Net worth <Amount value={overview.net_worth} />.
	</p>
{/if}

<!-- The monthly steps come first, in the order they are done; the occasional
     actions sit after the divider and are drawn without a border (spec 026). -->
<div class="bar">
	{#if overview && overview.open_count > 0}
		{#if updateMode.on}
			<button class="btn on" type="button" onclick={done}>Done</button>
		{:else}
			<button class="btn" type="button" onclick={start}>Update</button>
		{/if}
		<RecordSnapshot
			date={overview.as_of}
			{skip}
			primary={false}
			onchange={() => load(grouping, showClosed)}
		/>
		<span class="sep" aria-hidden="true"></span>
	{/if}
	<a class="btn quiet" href="/groups">Manage groups</a>
	<a class="btn quiet" href="/accounts/new">Add account</a>
</div>

{#if confirming && unsaved.length > 0}
	<div class="note" role="alert">
		<p>
			Not saved yet: {unsaved.map((a) => a.name).join(', ')}. Finishing drops what you typed.
		</p>
		<div class="actions">
			<button class="btn danger" type="button" onclick={finish}>Drop and finish</button>
			<button class="btn" type="button" onclick={() => (confirming = false)}>Keep updating</button>
		</div>
	</div>
{/if}

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if overview}
	<div class="top">
		<div class="actions">
			<span class="muted">Group by</span>
			<div class="seg" role="group" aria-label="Group by">
				{#each groupings as g (g.value)}
					<button
						type="button"
						aria-pressed={grouping === g.value}
						onclick={() => (grouping = g.value)}>{g.label}</button
					>
				{/each}
			</div>
		</div>
		<label class="actions"><input type="checkbox" bind:checked={showClosed} /> Show closed</label>
	</div>

	{#if overview.missing_rates.length > 0}
		<p class="note" role="status">
			No stored FX rate on or before {overview.as_of} for {overview.missing_rates.join(', ')}, so
			shares in {overview.display_currency} and net worth can't be worked out. NeWT never guesses a
			rate.
		</p>
		{#if needsUsdCad}
			<form class="rate" onsubmit={saveRate} aria-label="USD to CAD rate">
				<label class="f"
					>1 USD in CAD
					<input
						type="text"
						inputmode="decimal"
						bind:value={rateText}
						aria-invalid={rateError ? 'true' : undefined}
					/>
				</label>
				<button class="btn" type="submit" disabled={rateBusy || !rateText.trim()}>Save rate</button>
				<button class="btn" type="button" onclick={fetchRate} disabled={rateBusy}>
					{rateBusy ? 'Fetching…' : 'Fetch rate'}
				</button>
				{#if rateError}<span class="err" role="alert">{rateError}</span>{/if}
			</form>
		{/if}
	{/if}

	{#if rateTag && !needsUsdCad}
		<p class="muted" role="status">Rate: {rateTag}</p>
	{/if}

	{#if isEmpty}
		<div class="card">
			<p>No accounts yet. Add one, or import your spreadsheet with <code>newt import</code>.</p>
		</div>
	{:else}
		<div class="card">
			<div class="scroll">
				<table bind:this={table}>
					<thead>
						<tr>
							<th>Account</th>
							{#if grouping === 'type_institution'}<th>Institution</th>{/if}
							{#if grouping === 'institution_type'}<th>Type</th>{/if}
							<th>{grouping === 'group' ? 'Type' : 'Tax treatment'}</th>
							<th>Currency</th>
							<th class="n">Yours</th>
							<th class="n">Balance</th>
							<th class="n">Your share ({overview.display_currency})</th>
							<th class="nowrap">Updated</th>
							{#if updateMode.on}<th></th>{/if}
						</tr>
					</thead>
					<tbody>
						{#each overview.sections as section, s (s)}
							<tr class="grp" style:--c={typeColor(section.type_name)}>
								<td colspan={grouping === 'group' ? 5 : 6}>{section.title}</td>
								<td class="n"><Amount value={section.total} empty="" /></td>
								<td></td>
								{#if updateMode.on}<td></td>{/if}
							</tr>
							{#each section.subsections as sub, i (sub.title ?? i)}
								{#each sub.accounts as a (a.id)}
									<tr class={{ closed: a.closed_on }}>
										<td class="ind">
											<a href="/accounts/{a.id}"><b>{a.name}</b></a>
											{#if a.number_hint}<span class="muted"> ({a.number_hint})</span>{/if}
											{#if grouping === 'group' && a.institution}<span class="muted">
													· {a.institution}</span
												>{/if}
											{#if a.closed_on}<span class="muted"> closed {a.closed_on}</span>{/if}
										</td>
										{#if grouping === 'type_institution'}<td>{a.institution ?? ''}</td>{/if}
										{#if grouping === 'institution_type'}<td>{a.type_name}</td>{/if}
										<td>{grouping === 'group' ? a.type_name : (a.tax_treatment ?? '')}</td>
										<td>{a.currency}</td>
										<td class="n">{a.ownership_percent}%</td>
										<td class="n">
											{#if a.closed_on}
												&nbsp;
											{:else if hasBox(a)}
												<InlineBalance
													bind:value={() => boxValue(a), (v) => type(a, v)}
													name={a.name}
													owed={a.category === 'liability'}
													error={errors[a.id]}
													busy={busy[a.id]}
													onaccept={(from) => {
														focusNext(from);
														accept(a);
													}}
													oncancel={(from) => {
														focusNext(from);
														closeBox(a.id);
													}}
												/>
											{:else if !a.has_entries}
												<span class="muted"
													>{a.first_entry_on ? `First entry ${a.first_entry_on}` : 'No entries yet'}</span
												>
											{:else}
												<Amount value={a.balance} />
												{#if undos[a.id]}
													<span class="saved"
														>Saved · <button
															type="button"
															class="link"
															aria-label="Undo the update of {a.name}"
															disabled={busy[a.id]}
															onclick={() => undo(a)}>Undo</button
														></span
													>
												{/if}
											{/if}
										</td>
										<td class="n">
											{#if !a.closed_on && a.has_entries}<Amount value={a.share} />{/if}
										</td>
										<td class={['nowrap', a.updated_today ? 'today' : 'muted']}
											>{a.updated_on ?? ''}{a.updated_today ? ' today' : ''}</td
										>
										{#if updateMode.on}
											<td class="nowrap">
												{#if hasBox(a) || (!a.closed_on && !a.inline_editable)}
													<span class="mini" role="group" aria-label="Update {a.name}">
														{#if hasBox(a)}
															<button
																type="button"
																class="ok"
																aria-label="Accept and record the balance of {a.name}"
																disabled={busy[a.id]}
																onclick={() => accept(a)}>✓</button
															>
															<button
																type="button"
																class="no"
																aria-label="Cancel the update of {a.name}"
																disabled={busy[a.id]}
																onclick={() => closeBox(a.id)}>✕</button
															>
														{/if}
														<button
															type="button"
															class="pen"
															aria-label="Open the entry form for {a.name}"
															onclick={() => entryForm(a)}>✎</button
														>
													</span>
												{/if}
											</td>
										{/if}
									</tr>
								{/each}
							{/each}
						{/each}
					</tbody>
				</table>
			</div>
			<p class="muted">
				Debts show as negative. Balance is in the account's own currency; your share applies
				ownership and the latest stored exchange rate.
			</p>
		</div>
	{/if}
{:else if !error}
	<p class="muted">Loading…</p>
{/if}

<style>
	.bar {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		align-items: center;
		margin-bottom: 18px;
	}
	.sep {
		width: 1px;
		height: 24px;
		margin: 0 6px;
		background: var(--line);
	}
	/* Done: update mode is on. */
	.btn.on {
		border-color: var(--ink);
		font-weight: 600;
	}
	.rate {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
		align-items: flex-end;
		margin: 0 0 12px;
	}
	.today {
		color: var(--up);
		background: var(--ok-bg);
		font-weight: 600;
	}
	.saved {
		font-size: 13px;
		color: var(--ink2);
		margin-left: 6px;
	}
	.mini {
		display: inline-flex;
		gap: 4px;
	}
	.mini button {
		width: 28px;
		height: 28px;
		border: 1px solid var(--line);
		border-radius: 6px;
		background: var(--bg);
		cursor: pointer;
		font-size: 15px;
		line-height: 1;
	}
	.mini .ok {
		color: #fff;
		background: #1e9e5a;
		border-color: #1e9e5a;
	}
	.mini .no {
		color: #fff;
		background: #d03a3a;
		border-color: #d03a3a;
	}
	.mini .pen {
		background: #f2c230;
		border-color: #f2c230;
		color: #3a2c00;
	}
</style>
