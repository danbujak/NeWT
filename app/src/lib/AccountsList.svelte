<script lang="ts">
	import Details from './Details.svelte';
	import {
		commands,
		type AccountRow,
		type AccountSort,
		type AccountsOverview,
		type Grouping,
		type RowUndo,
		type SortColumn
	} from './bindings.ts';
	import { accountsView } from './accountsView.svelte.ts';
	import { accountsOfType, screenError, typeColor } from './api.ts';
	import Amount from './Amount.svelte';
	import InlineBalance from './InlineBalance.svelte';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { endUpdate, startUpdate, updateMode } from './updateMode.svelte.ts';
	import { goto } from '$app/navigation';
	import { tick } from 'svelte';
	import { save } from '@tauri-apps/plugin-dialog';

	// The accounts list (spec 007): every account grouped by type, institution
	// or account group, with section subtotals. The second level (institution
	// or type) is a column on each row, not a separator row.
	// A click on a column heading makes it one flat list sorted by that column;
	// a Group by button brings the grouping back. The grouping, sorting and
	// totals all come from the core.

	const groupings: { value: Grouping; label: string }[] = [
		{ value: 'type_institution', label: 'Type, then institution' },
		{ value: 'institution_type', label: 'Institution, then type' },
		{ value: 'group', label: 'Account group' }
	];

	type Props = {
		/** Only accounts of this type are listed; `null` lists all of them. */
		type?: string | null;
		/** Also lists the loans the dashboard takes off that type (spec 011). */
		lessLoans?: boolean;
	};
	let { type = null, lessLoans = false }: Props = $props();

	function pickType(name: string | null) {
		goto(name ? accountsOfType(name) : '/accounts', {
			replace: true,
			reset: false
		});
	}

	const grouping = $derived(accountsView.grouping);
	const sort = $derived(accountsView.sort);
	/** Columns whose first click sorts the biggest or newest first. */
	const largestFirst: SortColumn[] = ['yours', 'balance', 'share', 'updated'];

	function sortBy(column: SortColumn) {
		accountsView.sort = {
			column,
			descending: sort?.column === column ? !sort.descending : largestFirst.includes(column)
		};
	}

	function groupBy(value: Grouping) {
		accountsView.sort = null;
		accountsView.grouping = value;
	}
	let showClosed = $state(false);
	let overview = $state<AccountsOverview | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		load(grouping, showClosed, type, lessLoans, sort);
	});
	onDataChanged(() => load(grouping, showClosed));

	/** Counts the loads, so an older answer never overwrites a newer one. */
	let loads = 0;

	let latest: Promise<void>;

	/** Resolves once the newest load has answered, even if this one was overtaken. */
	function load(
		g: Grouping,
		closed: boolean,
		only: string | null = type,
		loans: boolean = lessLoans,
		by: AccountSort | null = sort
	): Promise<void> {
		return (latest = fetchAccounts(g, closed, only, loans, by, ++loads));
	}

	async function fetchAccounts(
		g: Grouping,
		closed: boolean,
		only: string | null,
		loans: boolean,
		by: AccountSort | null,
		mine: number
	) {
		const current = () =>
			mine === loads &&
			g === grouping &&
			closed === showClosed &&
			only === type &&
			by === sort;
		try {
			const result = await commands.accountsOverview(
				await commands.dashboardCurrency(),
				g,
				closed,
				only,
				loans,
				by && { column: by.column, descending: by.descending }
			);
			// Ignore an answer for settings that changed while it was coming.
			if (current()) {
				overview = result;
				error = null;
			}
		} catch (e) {
			if (current()) error = screenError(e).message;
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

	const accounts = $derived([
		...(overview?.sections ?? []).flatMap((s) => s.subsections).flatMap((s) => s.accounts),
		...(overview?.sorted ?? [])
	]);
	// The columns follow what the core answered, so they change with the rows.
	const flat = $derived((overview?.sorted.length ?? 0) > 0 || (sort !== null && overview?.sections.length === 0));
	const columns = $derived(flat ? 9 : grouping === 'group' ? 7 : 8);

	function hasBox(a: AccountRow) {
		return updateMode.on && !a.closed_on && a.inline_editable && !updateMode.closed[a.id];
	}

	/** The box's text: what was typed, unless the stored amount has changed since. */
	function boxValue(a: AccountRow) {
		const stored = a.edit_amount ?? '';
		const typed = updateMode.typed[a.id];
		return typed && typed.base === stored ? typed.value : stored;
	}

	function typeInto(a: AccountRow, value: string) {
		updateMode.typed[a.id] = { value, base: a.edit_amount ?? '', name: a.name };
		confirming = false;
	}

	/**
	 * The names of the accounts with a box whose text differs from what is
	 * stored, those the type filter has hidden included.
	 */
	const unsaved = $derived([
		...accounts
			.filter((a) => hasBox(a) && !busy[a.id] && boxValue(a).trim() !== (a.edit_amount ?? ''))
			.map((a) => a.name),
		...Object.entries(updateMode.typed)
			.filter(
				([id, t]) =>
					!accounts.some((a) => a.id === id) && !busy[id] && t.value.trim() !== t.base
			)
			.map(([, t]) => t.name)
	]);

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
			const saved = await commands.saveInlineBalance(a.id, boxValue(a), await commands.dashboardCurrency());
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

	// The estate summary (spec 042). The dialog only picks the path; the core
	// makes the PDF.
	let exporting = $state(false);
	let exported = $state<string | null>(null);
	let exportError = $state<string | null>(null);

	async function exportSummary() {
		exporting = true;
		exported = null;
		exportError = null;
		try {
			const path = await save({
				defaultPath: 'Account summary.pdf',
				filters: [{ name: 'PDF', extensions: ['pdf'] }]
			});
			if (typeof path === 'string') {
				exported = await commands.exportEstateSummary(path, await commands.dashboardCurrency());
			}
		} catch (e) {
			exportError = screenError(e).message;
		} finally {
			exporting = false;
		}
	}

	const isEmpty = $derived(
		overview !== null &&
			overview.sections.length === 0 &&
			overview.sorted.length === 0 &&
			overview.closed.length === 0
	);
</script>

{#snippet row(a: AccountRow)}
	<tr class={{ closed: a.closed_on }}>
		<td class="ind">
			<a href="/accounts/{a.id}"><b>{a.name}</b></a>
			{#if a.number_hint}<span class="muted"> ({a.number_hint})</span>{/if}
			{#if a.partial}<span class="part">{a.partial.cash_only ? 'Cash only' : 'Without cash'}</span>{/if}
			{#if !flat && grouping === 'group' && a.institution}<span class="muted">
					· {a.institution}</span
				>{/if}
			{#if a.closed_on}<span class="muted"> closed {a.closed_on}</span>{/if}
		</td>
		{#if flat}
			<td>{a.institution ?? ''}</td>
			<td>{a.type_name}</td>
			<td>{a.tax_treatment ?? ''}</td>
		{:else}
			{#if grouping === 'type_institution'}<td>{a.institution ?? ''}</td>{/if}
			{#if grouping === 'institution_type'}<td>{a.type_name}</td>{/if}
			<td>{grouping === 'group' ? a.type_name : (a.tax_treatment ?? '')}</td>
		{/if}
		<td>{a.currency}</td>
		<td class="n">{a.ownership_percent}%</td>
		<td class="n">
			{#if a.closed_on}
				&nbsp;
			{:else if hasBox(a)}
				<InlineBalance
					bind:value={() => boxValue(a), (v) => typeInto(a, v)}
					name={a.name}
					currency={a.currency}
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
			{#if a.partial}<div class="muted of">of {a.partial.whole.text}</div>{/if}
		</td>
		<td
			class={[
				'nowrap',
				a.updated_today ? 'today' : a.updated_this_week ? 'week' : 'muted'
			]}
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
{/snippet}

{#snippet heading(column: SortColumn, label: string, cls: string = '')}
	<th
		class={cls}
		aria-sort={sort?.column === column ? (sort.descending ? 'descending' : 'ascending') : undefined}
	>
		<button type="button" class="sort" onclick={() => sortBy(column)}
			>{label}{#if sort?.column === column}<span aria-hidden="true"
					>{sort.descending ? ' ▼' : ' ▲'}</span
				>{/if}</button
		>
	</th>
{/snippet}

<h1>Accounts</h1>
{#if overview}
	<p class="sub">
		{overview.open_count}
		{overview.open_count === 1 ? 'open account' : 'open accounts'}.
		Net worth <Amount value={overview.net_worth} />.
	</p>
{/if}

<!-- One style for all of them (spec 026); Record snapshot is on the Snapshots screen. -->
<div class="bar">
	{#if overview && overview.open_count > 0}
		{#if updateMode.on}
			<button class="btn" type="button" onclick={done}>Done</button>
		{:else}
			<button class="btn" type="button" onclick={start}>Update</button>
		{/if}
	{/if}
	<a class="btn" href="/groups">Manage groups</a>
	<a class="btn" href="/accounts/new">Add account</a>
	{#if overview && overview.open_count > 0}
		<span class="estate"><button class="btn" type="button" onclick={exportSummary} disabled={exporting}>
			<svg viewBox="0 0 24 24" aria-hidden="true"
				><path d="M14 3H6a1 1 0 0 0-1 1v16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1V8z" /><path
					d="M14 3v5h5M8.5 13h7M8.5 17h7"
				/></svg
			>
			Export estate summary
		</button></span>
	{/if}
</div>

{#if exported}<p class="muted" role="status">Saved to {exported}</p>{/if}
{#if exportError}<p class="alert" role="alert">{exportError}</p>{/if}

{#if confirming && unsaved.length > 0}
	<div class="note" role="alert">
		<p>
			Not saved yet: {unsaved.join(', ')}. Finishing drops what you typed.
		</p>
		<div class="actions">
			<button class="btn danger" type="button" onclick={finish}>Drop and finish</button>
			<button class="btn cancel" type="button" onclick={() => (confirming = false)}>Keep updating</button>
		</div>
	</div>
{/if}

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if overview}
	{#if overview.missing_rates.length > 0}
		<div class="note" role="status">
			No exchange rate for {overview.missing_rates.join(', ')} on or before {overview.as_of}.
			<Details>
				Net worth and shares in {overview.display_currency} can't be worked out without it. NeWT
				never guesses a rate.
			</Details>
		</div>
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
				<button class="btn pri" type="submit" disabled={rateBusy || !rateText.trim()}>Save rate</button>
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

	<div class="card">
		<!-- How the table is shown, kept with the table and apart from the actions above. -->
		<div class="top view">
			<div class="actions">
				<span class="muted">Group by</span>
				<div class="seg small" role="group" aria-label="Group by">
					{#each groupings as g (g.value)}
						<button
							type="button"
							aria-pressed={!sort && grouping === g.value}
							onclick={() => groupBy(g.value)}>{g.label}</button
						>
					{/each}
				</div>
			</div>
			<label class="actions muted"
				>Type
				<select value={type ?? ''} onchange={(e) => pickType(e.currentTarget.value || null)}>
					<option value="">All types</option>
					{#each overview.type_names as name (name)}
						<option value={name}>{name}</option>
					{/each}
				</select></label
			>
			<label class="actions muted"><input type="checkbox" bind:checked={showClosed} /> Show closed</label>
		</div>
		{#if overview.filtered}
			<p class="filtered">
				<button
					type="button"
					class="chip"
					style:--c={typeColor(overview.filtered.type_name)}
					aria-label="Show all types, not only {overview.filtered.type_name}"
					onclick={() => pickType(null)}><i></i>{overview.filtered.type_name}{lessLoans ? ', as on Dashboard' : ''} <b>✕</b></button
				>
				<span
					>{overview.filtered.open_count}
					{overview.filtered.open_count === 1 ? 'account' : 'accounts'},
					<strong><Amount value={overview.filtered.total} /></strong></span
				>
			</p>
		{/if}
		{#if isEmpty}
			<p>{overview.filtered ? 'No accounts of this type.' : 'No accounts yet.'}</p>
		{:else}
			<div class="scroll">
				<table bind:this={table} class={{ flat }}>
					<thead>
						<tr>
							{@render heading('account', 'Account')}
							{#if flat || grouping === 'type_institution'}
								{@render heading('institution', 'Institution')}
							{/if}
							{#if flat || grouping !== 'type_institution'}
								{@render heading('type', 'Type')}
							{/if}
							{#if flat || grouping !== 'group'}
								{@render heading('tax_treatment', 'Tax treatment')}
							{/if}
							{@render heading('currency', 'Currency')}
							{@render heading('yours', 'Yours', 'n')}
							{@render heading('balance', 'Balance', 'n')}
							{@render heading('share', `Your share (${overview.display_currency})`, 'n')}
							{@render heading('updated', 'Updated', 'nowrap')}
							{#if updateMode.on}<th></th>{/if}
						</tr>
					</thead>
					<tbody>
						{#each overview.sorted as a (a.id)}
							{@render row(a)}
						{/each}
						{#each overview.sections as section, s (s)}
							<tr class="grp" style:--c={typeColor(section.type_name)}>
								<td colspan={grouping === 'group' ? 5 : 6}>{section.title}</td>
								<td class="n"><Amount value={section.total} empty="" /></td>
								<td></td>
								{#if updateMode.on}<td></td>{/if}
							</tr>
							{#each section.subsections as sub, i (sub.title ?? i)}
								{#each sub.accounts as a (a.id)}
									{@render row(a)}
								{/each}
							{/each}
						{/each}
						{#if overview.closed.length > 0}
							<tr class="grp">
								<td colspan={columns + (updateMode.on ? 1 : 0)}
									>Closed accounts</td
								>
							</tr>
							{#each overview.closed as a (a.id)}
								{@render row(a)}
							{/each}
						{/if}
					</tbody>
				</table>
			</div>
			<Details>
				Debts show as negative. Balance is in the account's own currency; your share applies
				ownership and the latest stored exchange rate.
			</Details>
		{/if}
	</div>
{:else if !error}
	<p class="muted">Loading…</p>
{/if}

<style>
	.bar {
		display: flex;
		flex-wrap: wrap;
		gap: 8px;
		margin-bottom: 18px;
	}
	.estate {
		margin-left: auto;
	}
	.estate button {
		display: inline-flex;
		align-items: center;
		gap: 8px;
	}
	.estate svg {
		width: 16px;
		height: 16px;
		fill: none;
		stroke: currentColor;
		stroke-width: 1.8;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	/* The flat list has a column more than the grouped ones: keep it in view. */
	table.flat {
		font-size: 14px;
	}
	table.flat th,
	table.flat td {
		padding-left: 5px;
		padding-right: 5px;
	}
	.sort {
		border: 0;
		padding: 0;
		background: none;
		font: inherit;
		color: inherit;
		text-transform: inherit;
		letter-spacing: inherit;
		text-align: inherit;
		white-space: nowrap;
		cursor: pointer;
	}
	.sort:hover {
		color: var(--ink);
		text-decoration: underline;
	}
	.view {
		align-items: center;
		margin-bottom: 8px;
	}
	.filtered {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 14px;
		align-items: center;
		margin: 4px 0 12px;
	}
	.chip {
		display: inline-flex;
		gap: 8px;
		align-items: center;
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 5px 12px;
		background: var(--bg);
		color: var(--ink);
		cursor: pointer;
		font-size: 14px;
	}
	.chip i {
		width: 12px;
		height: 12px;
		border-radius: 3px;
		background: var(--c);
	}
	.seg.small button {
		min-height: 32px;
		padding: 4px 10px;
		font-size: 13px;
	}
	.rate {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 12px;
		align-items: flex-end;
		margin: 0 0 12px;
	}
	.today,
	.week {
		background: var(--fresh-bg);
	}
	.today {
		color: var(--fresh-ink);
		font-weight: 600;
	}
	.part {
		display: inline-block;
		margin-left: 6px;
		border: 1px solid var(--line);
		border-radius: 999px;
		padding: 0 8px;
		font-size: 12px;
		color: var(--ink2);
		white-space: nowrap;
	}
	.of {
		font-size: 12px;
		white-space: nowrap;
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
