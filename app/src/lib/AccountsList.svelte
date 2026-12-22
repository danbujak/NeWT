<script lang="ts">
	import { commands, type AccountRow, type AccountsOverview, type Grouping, type RowUndo } from './bindings.ts';
	import { DISPLAY_CURRENCY, screenError, typeColor } from './api.ts';
	import Amount from './Amount.svelte';
	import InlineBalance from './InlineBalance.svelte';
	import RecordSnapshot from './RecordSnapshot.svelte';
	import { goto } from '$app/navigation';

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

	async function load(g: Grouping, closed: boolean) {
		try {
			const result = await commands.accountsOverview(DISPLAY_CURRENCY, g, closed);
			// Ignore an answer for settings that changed while it was coming.
			if (g === grouping && closed === showClosed) {
				overview = result;
				error = null;
			}
		} catch (e) {
			if (g === grouping && closed === showClosed) error = screenError(e).message;
		}
	}

	// The Update button's boxes (spec 026), by account ID.
	type Box = { value: string; error: string | null };
	let boxes = $state<Record<string, Box>>({});
	/** What "Saved · Undo" puts back, by account ID. */
	let undos = $state<Record<string, RowUndo>>({});
	let rowBusy = $state<string | null>(null);

	function openBox(a: AccountRow) {
		if (!a.inline_editable) {
			entryForm(a);
			return;
		}
		boxes[a.id] = { value: a.edit_amount ?? '', error: null };
	}

	function closeBox(id: string) {
		delete boxes[id];
	}

	/** The account's entry form for today, with a typed amount carried in. */
	function entryForm(a: AccountRow) {
		const typed = boxes[a.id]?.value.trim();
		const amount = typed && a.inline_editable ? `&amount=${encodeURIComponent(typed)}` : '';
		closeBox(a.id);
		goto(`/accounts/${a.id}?entry=new&from=update${amount}`);
	}

	async function accept(a: AccountRow) {
		const box = boxes[a.id];
		if (!box || rowBusy) return;
		rowBusy = a.id;
		try {
			const saved = await commands.saveInlineBalance(a.id, box.value, DISPLAY_CURRENCY);
			if (saved.saved && saved.undo) undos[a.id] = saved.undo;
			closeBox(a.id);
			await load(grouping, showClosed);
		} catch (e) {
			box.error = screenError(e).message;
		} finally {
			rowBusy = null;
		}
	}

	async function undo(a: AccountRow) {
		const u = undos[a.id];
		if (!u || rowBusy) return;
		rowBusy = a.id;
		try {
			await commands.undoInlineBalance($state.snapshot(u));
			delete undos[a.id];
			await load(grouping, showClosed);
		} catch (e) {
			error = screenError(e).message;
		} finally {
			rowBusy = null;
		}
	}

	/** Rows with a box open and a typed value that differs from the stored one. */
	const skip = $derived(
		(overview?.sections ?? [])
			.flatMap((s) => s.subsections)
			.flatMap((s) => s.accounts)
			.filter((a) => boxes[a.id] && boxes[a.id].value.trim() !== (a.edit_amount ?? ''))
			.map((a) => a.id)
	);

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

<div class="top">
	<div>
		<h1>Accounts</h1>
		{#if overview}
			<p class="sub">
				{overview.open_count}
				{overview.open_count === 1 ? 'open account' : 'open accounts'}.
				Net worth <Amount value={overview.net_worth} />.
			</p>
		{/if}
	</div>
	<div class="actions">
		<a class="btn" href="/groups">Manage groups</a>
		<a class="btn" href="/accounts/new">Add account</a>
	</div>
</div>

{#if overview && overview.open_count > 0}
	<RecordSnapshot date={overview.as_of} {skip} onchange={() => load(grouping, showClosed)} />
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
				<table>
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
							<th></th>
						</tr>
					</thead>
					<tbody>
						{#each overview.sections as section, s (s)}
							<tr class="grp" style:--c={typeColor(section.type_name)}>
								<td colspan={grouping === 'group' ? 5 : 6}>{section.title}</td>
								<td class="n"><Amount value={section.total} empty="" /></td>
								<td></td>
								<td></td>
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
											{:else if boxes[a.id]}
												<InlineBalance
													bind:value={boxes[a.id].value}
													name={a.name}
													owed={a.category === 'liability'}
													error={boxes[a.id].error}
													onaccept={() => accept(a)}
													oncancel={() => closeBox(a.id)}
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
															disabled={rowBusy === a.id}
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
										<td class="nowrap">
											{#if !a.closed_on}
												{#if boxes[a.id]}
													<span class="mini" role="group" aria-label="Update {a.name}">
														<button
															type="button"
															class="ok"
															aria-label="Accept and record the balance of {a.name}"
															disabled={rowBusy === a.id}
															onclick={() => accept(a)}>✓</button
														>
														<button
															type="button"
															class="no"
															aria-label="Cancel the update of {a.name}"
															onclick={() => closeBox(a.id)}>✕</button
														>
														<button
															type="button"
															class="pen"
															aria-label="Open the entry form for {a.name}"
															onclick={() => entryForm(a)}>✎</button
														>
													</span>
												{:else}
													<button
														type="button"
														class="btn small"
														aria-label="Update {a.name}"
														onclick={() => openBox(a)}>Update</button
													>
												{/if}
											{/if}
										</td>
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
	.btn.small {
		min-height: 30px;
		padding: 3px 10px;
		font-size: 14px;
	}
</style>
