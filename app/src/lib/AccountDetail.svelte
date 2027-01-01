<script lang="ts">
	import Details from './Details.svelte';
	import { onDataChanged, openEntryForm } from './dataChanged.svelte.ts';
	import { updateMode as listUpdate } from './updateMode.svelte.ts';
	import { commands, type AccountChart, type AccountDetail, type DraftForm } from './bindings.ts';
	import { draftEdit } from './draftEdit.svelte.ts';
	import { kindLabel, screenError } from './api.ts';
	import Amount from './Amount.svelte';
	import EntryForm from './EntryForm.svelte';
	import AssessedCard from './AssessedCard.svelte';
	import Chart from './Chart.svelte';
	import { accountOption } from './charts.ts';

	// One account's screen (spec 007): its details, its entries newest first,
	// and the actions on it. Every change goes through a core command, then
	// the screen reloads what the core says is stored.

	let {
		id,
		openNew = false,
		fromUpdate = false,
		amount = ''
	}: { id: string; openNew?: boolean; fromUpdate?: boolean; amount?: string } = $props();

	let detail = $state<AccountDetail | null>(null);
	let chart = $state<AccountChart | null>(null);
	let error = $state<string | null>(null);
	/** The entry being edited, 'new' for a new one, or null. */
	let editing = $state<string | null>(null);
	// The Update pencil on the Accounts list opens the new entry form at once.
	/** The new-entry form was opened by Update (spec 026), so it starts from the latest entry. */
	let updateMode = $state(false);
	$effect(() => {
		if (openNew) {
			editing = 'new';
			updateMode = fromUpdate;
		}
	});
	/** A row of the chat's draft card being edited (spec 039). */
	let draft = $state<{ key: number; form: DraftForm } | null>(null);
	let drafts = 0;
	$effect(() => {
		const pending = draftEdit.pending;
		if (!pending || pending.accountId !== id) return;
		draftEdit.pending = null;
		draft = { key: ++drafts, form: pending.draft };
		editing = 'draft';
		updateMode = false;
		closing = false;
	});
	/** The entry whose Delete is waiting for confirmation. */
	let confirmingDelete = $state<string | null>(null);
	let closing = $state(false);
	let closeDate = $state('');
	let closeError = $state<string | null>(null);

	$effect(() => {
		load(id);
	});
	onDataChanged(() => load(id));
	$effect(() => {
		if (!editing) return;
		openEntryForm.accountId = id;
		return () => (openEntryForm.accountId = null);
	});

	async function load(accountId: string) {
		try {
			const [nextDetail, nextChart] = await Promise.all([
				commands.accountDetail(accountId, await commands.dashboardCurrency()),
				commands.accountChart(accountId)
			]);
			detail = nextDetail;
			chart = nextChart;
			error = null;
		} catch (e) {
			error = screenError(e).message;
		}
	}

	async function run(action: () => Promise<unknown>) {
		let failed: string | null = null;
		try {
			await action();
		} catch (e) {
			failed = screenError(e).message;
		}
		await load(id);
		// Show the action's error even though the reload worked.
		if (failed) error = failed;
	}

	function startClosing() {
		editing = null;
		closing = true;
		closeDate = detail?.today ?? '';
		closeError = null;
	}

	async function close() {
		try {
			await commands.closeAccount(id, closeDate);
			// It has no box any more, so Done mustn't call its amount unsaved.
			delete listUpdate.typed[id];
			closing = false;
			await load(id);
		} catch (e) {
			closeError = screenError(e).message;
		}
	}

	async function saved() {
		// Spec 026: an amount typed on the Accounts list is out of date once saved here.
		delete listUpdate.typed[id];
		editing = null;
		updateMode = false;
		await load(id);
	}

	const chartTitle = $derived(
		chart ? `${chart.owed ? 'Amount owed over time' : 'Value over time'}, in ${chart.currency}` : ''
	);

	// Under the title: "Example Bank · (1234)", leaving out what is empty.
	const subtitle = $derived(
		detail
			? [detail.institution, detail.number_hint ? `(${detail.number_hint})` : null]
					.filter(Boolean)
					.join(' · ')
			: ''
	);

	const facts = $derived.by(() => {
		if (!detail) return [];
		const d = detail;
		const list: [string, string][] = [
			['Type', d.type_name],
			['Tax treatment', d.tax_treatment ?? 'None'],
			['Institution', d.institution ?? 'None'],
			['Main currency', d.currency],
			['Default ownership', `${d.default_ownership_percent}%`]
		];
		if (d.group) list.push(['Group', d.group]);
		if (d.number_hint) list.push(['Account number', `(${d.number_hint})`]);
		if (d.credit_limit) list.push(['Credit limit', `${d.credit_limit.text} ${d.credit_limit.currency}`]);
		if (d.opened_on) list.push(['Opened', d.opened_on]);
		if (d.closed_on) list.push(['Closed', d.closed_on]);
		return list;
	});
</script>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if detail}
	<p class="muted"><a href="/accounts">Accounts</a> / {detail.type_name}</p>
	<div class="top">
		<h1>{detail.name}</h1>
		<div class="actions">
			<a class="btn" href="/accounts/{detail.id}/edit">Edit account</a>
			{#if detail.closed_on}
				<button class="btn" type="button" onclick={() => run(() => commands.reopenAccount(id))}
					>Reopen</button
				>
			{:else}
				<button class="btn" type="button" onclick={startClosing}>Close account</button>
				<button class="btn pri" type="button" onclick={() => {
						updateMode = false;
						editing = 'new';
					}}>Add entry</button>
			{/if}
		</div>
	</div>
	{#if subtitle}<p class="muted" data-testid="subtitle">{subtitle}</p>{/if}

	<div class="facts">
		{#each facts as [label, value] (label)}
			<div><span>{label}</span> {value}</div>
		{/each}
		{#if detail.asset_class || detail.category === 'liability'}
			<div>
				<span>Asset class:</span>
				{detail.asset_class ?? 'Unclassified'}
				{#if detail.holdings_classed}
					<Details>
						<p>Holdings use their own asset classes instead.</p>
					</Details>
				{/if}
			</div>
		{:else}
			<div>
				No asset class selected for account
				<Details>
					<p>
						It counts as Unclassified, except cash, which counts as Cash.
						{#if detail.holdings_classed}Holdings use their own asset classes.{/if}
						<a href="/accounts/{detail.id}/edit">Choose an asset class</a>
					</p>
				</Details>
			</div>
		{/if}
	</div>
	{#if detail.beneficiaries.length > 0}
		<p>
			<span class="muted">Beneficiaries:</span>
			{detail.beneficiaries.map((b) => `${b.name} (${b.relationship}) ${b.percent}%`).join(', ')}
		</p>
	{/if}
	{#if detail.notes}<p>{detail.notes}</p>{/if}

	{#if closing}
		<div class="card">
			<h2>Close this account</h2>
			<p class="muted">
				Counts as zero from this date. History is kept.
			</p>
			<div class="actions">
				<label class="f"
					>Closing date
					<input
						type="date"
						bind:value={closeDate}
						aria-invalid={closeError ? 'true' : undefined}
					/>
				</label>
				<button class="btn pri" type="button" onclick={close}>Close</button>
				<button class="btn cancel" type="button" onclick={() => (closing = false)}>Cancel</button>
			</div>
			{#if closeError}<p class="err" role="alert">{closeError}</p>{/if}
		</div>
	{/if}

	{#if editing === 'draft' && draft}
		<div class="card">
			<h2>Drafted entry</h2>
			{#key draft.key}
				<EntryForm
					accountId={id}
					draft={draft.form}
					onHoldingsCleared={() => load(id)}
					onSaved={saved}
					onCancel={() => (editing = null)}
				/>
			{/key}
		</div>
	{/if}

	{#if editing === 'new'}
		<div class="card">
			<h2>New entry</h2>
			<EntryForm
				accountId={id}
				fromUpdate={updateMode}
				amount={updateMode ? amount : ''}
				onSaved={saved}
				onCancel={() => {
					editing = null;
					updateMode = false;
				}}
			/>
		</div>
	{/if}

	{#if detail.missing_rates.length > 0}
		<div class="note" role="status">
			No exchange rate for {detail.missing_rates.join(', ')}.
			<Details>
				Some entries have no stored rate on or before their date, so their totals or shares can't
				be worked out. NeWT never guesses a rate.
			</Details>
		</div>
	{/if}

	{#if detail.assessed}
		{#key id}
			<AssessedCard
				accountId={id}
				card={detail.assessed}
				currency={detail.currency}
				today={detail.today}
				onChanged={() => load(id)}
			/>
		{/key}
	{/if}

	{#if chart && chart.points.length > 0}
		<div class="card">
			<h2>{chartTitle}</h2>
			<Chart option={(r) => accountOption(chart!, r)} label={chartTitle} height={260} />
			<div class="legend">
				<span
					><i style="background:var({chart.owed ? '--s-debt' : '--s-inv'})"></i>{chart.owed
						? 'Owed'
						: 'Value'} (whole account, before ownership)</span
				>
				{#if chart.has_book_value}<span><i class="dash"></i>Cost basis</span>{/if}
			</div>
		</div>
	{/if}

	<div class="card">
		<h2>Entries</h2>
		{#if detail.entries.length === 0}
			<p class="muted">No entries yet.</p>
		{:else}
			<div class="scroll">
				<table>
					<thead>
						<tr>
							<th>Date</th>
							<th>Balance</th>
							<th class="n">Total ({detail.currency})</th>
							<th class="n">Yours</th>
							<th class="n">Your share ({detail.display_currency})</th>
							<th>Notes</th>
							<th></th>
						</tr>
					</thead>
					<tbody>
						{#each detail.entries as e (e.id)}
							{#if editing === e.id}
								<tr>
									<td colspan="7">
										<EntryForm
											accountId={id}
											entryId={e.id}
											onSaved={saved}
											onCancel={() => (editing = null)}
											onHoldingsCleared={() => load(id)}
										/>
									</td>
								</tr>
							{:else}
								<tr>
									<td style="white-space: nowrap">
										{e.date}
									</td>
									<td>
										{#each e.balances as p, i (i)}
											<span class="chip">{kindLabel(p.kind)} {p.amount.text} {p.amount.currency}</span>
										{/each}
										{#if e.holdings.length > 0}
											<details open={e.id === detail.entries[0].id} class="hold">
												<summary>Holdings ({e.holdings.length})</summary>
												<table class="inner">
													<thead>
														<tr>
															<th>Security</th><th>Class</th><th class="n">Value</th><th class="n">Units</th>
															{#if e.holdings.some((h) => h.cost)}
																<th class="n">Cost</th><th class="n">Gain</th>
															{/if}
														</tr>
													</thead>
													<tbody>
														{#each e.holdings as h (h.security_id)}
															<tr>
																<td>{h.symbol ? `${h.symbol} · ${h.name}` : h.name}</td>
																<td>{h.class_label}</td>
																<td class="n">{h.value.text} {h.value.currency}</td>
																<td class="n">{h.quantity ?? ''}</td>
																{#if e.holdings.some((h) => h.cost)}
																	<td class="n">{h.cost ? `${h.cost.text} ${h.cost.currency}` : ''}</td>
																	<td class="n">{h.gain ? `${h.gain.text} ${h.gain.currency}` : ''}</td>
																{/if}
															</tr>
														{/each}
													</tbody>
												</table>
											</details>
										{/if}
										{#if e.book_value}
											<br /><span class="muted"
												>Cost basis {e.book_value.text} {e.book_value.currency}{#if e.appreciation},
													appreciation {e.appreciation.text} {e.appreciation.currency}{/if}</span
											>
										{/if}
									</td>
									<td class="n"><Amount value={e.total} /></td>
									<td class="n">{e.ownership_percent}%</td>
									<td class="n"><Amount value={e.share} /></td>
									<td>{e.notes ?? ''}</td>
									<td style="white-space: nowrap">
										{#if confirmingDelete === e.id}
											<span class="confirm">
												Delete this entry?
												<button
													class="btn danger"
													type="button"
													onclick={() => {
														confirmingDelete = null;
														run(() => commands.deleteEntry(e.id));
													}}>Delete</button
												>
												<button class="btn cancel" type="button" onclick={() => (confirmingDelete = null)}
													>Cancel</button
												>
											</span>
										{:else}
											<button class="link" type="button" onclick={() => (editing = e.id)}
												>Edit</button
											>
											<button class="link" type="button" onclick={() => (confirmingDelete = e.id)}
												>Delete</button
											>
										{/if}
									</td>
								</tr>
							{/if}
						{/each}
					</tbody>
				</table>
			</div>
		{/if}
	</div>
{:else if !error}
	<p class="muted">Loading…</p>
{/if}

<style>
	.facts :global(details) {
		display: inline-block;
		vertical-align: top;
		margin: 0;
	}
	.hold {
		margin-top: 6px;
	}
	.hold summary {
		cursor: pointer;
		font-size: 13px;
		color: var(--ink2);
	}
	.legend {
		display: flex;
		flex-wrap: wrap;
		gap: 14px;
		font-size: 13px;
		color: var(--ink2);
		margin-top: 6px;
	}
	.legend i {
		display: inline-block;
		width: 12px;
		height: 12px;
		border-radius: 3px;
		margin-right: 6px;
		vertical-align: -1px;
	}
	.legend i.dash {
		height: 0;
		border-top: 2px dashed var(--ink2);
		border-radius: 0;
		vertical-align: 3px;
	}
</style>
