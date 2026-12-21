<script lang="ts">
	import {
		commands,
		type PasteApplied,
		type RateBox,
		type RowSaved,
		type RowCheck,
		type RowInput,
		type RowUndo,
		type ScreenError,
		type SecurityChoice,
		type UpdateAllScreen,
		type UpdateRow
	} from './bindings.ts';
	import { DISPLAY_CURRENCY, kindLabel, screenError, typeColor } from './api.ts';
	import Amount from './Amount.svelte';
	import RecordSnapshot from './RecordSnapshot.svelte';
	import HoldingsEditor from './HoldingsEditor.svelte';

	// Update all (spec 010): one row per open account. Typing a balance and
	// pressing Save on a row saves that entry straight away, and Undo puts it
	// back. Recording a snapshot is a separate button. This component keeps
	// no rules: it edits the typed text, asks the core to check each row as it
	// changes, and shows what the core answers.

	const noRate: RateBox = { rate: '', typed: false, source: '', rate_date: '', for_date: '' };

	let screen = $state<UpdateAllScreen | null>(null);
	let dateInput = $state('');
	let partKinds = $state<string[]>(['cash', 'invested', 'other']);
	let currencies = $state<string[]>(['CAD', 'USD']);
	let securityChoices = $state<SecurityChoice[]>([]);
	let loadError = $state<string | null>(null);
	/** What each row holds as typed, by account ID. */
	let rows = $state<Record<string, RowInput>>({});
	let checks = $state<Record<string, RowCheck>>({});
	/** An error from saving or undoing a row. */
	let rowError = $state<Record<string, ScreenError>>({});
	/** Rows saved in this visit, with what it takes to put each back. */
	let saved = $state<Record<string, RowUndo>>({});
	let busy = $state<Record<string, boolean>>({});
	/** Rows typed in since they were loaded or saved. */
	let dirty = $state<Record<string, boolean>>({});
	/** Rows whose newest check hasn't answered yet. */
	let pending = $state<Record<string, boolean>>({});
	let rate = $state<RateBox>({ ...noRate });
	let rateTag = $state<string | null>(null);
	let rateError = $state<string | null>(null);
	let fetchError = $state<string | null>(null);
	let fetching = $state(false);
	let confirmingDate = $state(false);
	/** Rows whose ownership field has been opened. */
	let ownershipOpen = $state<Record<string, boolean>>({});
	/** Counts the checks sent per row, so an answer to an older one is ignored. */
	const sent: Record<string, number> = {};
	let rateSent = 0;
	let fetches = 0;
	let loads = 0;

	$effect(() => {
		load('');
	});

	async function load(date: string) {
		const mine = ++loads;
		try {
			const [answer, choices, securities] = await Promise.all([
				commands.updateAllScreen(date, DISPLAY_CURRENCY),
				commands.formChoices(),
				commands.securityChoices()
			]);
			if (mine !== loads) return;
			screen = answer;
			dateInput = answer.date;
			partKinds = choices.part_kinds;
			currencies = choices.currencies;
			securityChoices = securities;
			rows = {};
			for (const section of answer.sections)
				for (const account of section.accounts) rows[account.id] = clone(account.start);
			checks = {};
			dirty = {};
			for (const id of Object.keys(sent)) sent[id]++;
			rowError = {};
			saved = {};
			busy = {};
			ownershipOpen = {};
			pasteOpen = {};
			pasteRestore = {};
			pastedTotal = {};
			loadError = null;
			fetchError = null;
			// A rate for another date is cleared by the core.
			const typedBefore = rate.typed;
			const view = await commands.rateView(answer.date, $state.snapshot(rate));
			if (mine !== loads) return;
			// Keep a rate typed while this answer was on its way.
			if (rate.typed && !typedBefore) return;
			adopt(view.rate, view.tag, view.error);
			if (view.needs_fetch) await fetchRate();
		} catch (e) {
			if (mine === loads) loadError = screenError(e).message;
		}
	}

	function clone<T>(value: T): T {
		return structuredClone($state.snapshot(value)) as T;
	}

	function adopt(box: RateBox, tag: string | null | undefined, error: ScreenError | null | undefined) {
		rate = box;
		rateTag = tag ?? null;
		rateError = error?.message ?? null;
	}

	/** Asks the core to read one row as typed. */
	async function runCheck(id: string) {
		if (!screen || !rows[id]) return;
		const mine = (sent[id] = (sent[id] ?? 0) + 1);
		const day = screen.date;
		pending[id] = true;
		try {
			const answer = await commands.checkUpdateRow(
				day,
				$state.snapshot(rows[id]),
				$state.snapshot(rate),
				DISPLAY_CURRENCY
			);
			if (mine === sent[id] && !saved[id] && screen?.date === day) checks[id] = answer;
		} catch (e) {
			if (mine === sent[id]) {
				delete checks[id];
				rowError[id] = screenError(e);
			}
		} finally {
			if (mine === sent[id]) delete pending[id];
		}
	}

	function edited(id: string) {
		dirty[id] = true;
		delete rowError[id];
		runCheck(id);
	}

	function recheckAll() {
		for (const id of Object.keys(checks)) if (!saved[id]) runCheck(id);
	}

	function replaceRow(row: UpdateRow) {
		for (const section of screen?.sections ?? []) {
			const at = section.accounts.findIndex((a) => a.id === row.id);
			if (at >= 0) section.accounts[at] = row;
		}
	}

	async function save(id: string) {
		if (!screen) return;
		await store(id, () =>
			commands.saveUpdateRow(
				screen!.date,
				$state.snapshot(rows[id]),
				$state.snapshot(rate),
				DISPLAY_CURRENCY
			)
		);
	}

	/** Balance unchanged: the core saves a copy of the latest entry on this date. */
	async function keepUnchanged(id: string) {
		if (!screen) return;
		await store(id, () => commands.saveUnchangedRow(screen!.date, id, DISPLAY_CURRENCY));
	}

	/** Runs a save and shows its answer on the row. */
	async function store(id: string, run: () => Promise<RowSaved>) {
		const mine = loads;
		busy[id] = true;
		try {
			const answer = await run();
			if (mine !== loads || !screen) return;
			replaceRow(answer.row);
			screen.summary = answer.summary;
			rows[id] = clone(answer.row.start);
			saved[id] = answer.undo;
			delete dirty[id];
			delete checks[id];
			delete rowError[id];
			delete pasteOpen[id];
			delete pasteRestore[id];
			sent[id] = (sent[id] ?? 0) + 1;
		} catch (e) {
			rowError[id] = screenError(e);
		} finally {
			busy[id] = false;
		}
	}

	async function undo(id: string) {
		if (!screen || !saved[id]) return;
		const mine = loads;
		busy[id] = true;
		try {
			const answer = await commands.undoUpdateRow(
				screen.date,
				$state.snapshot(saved[id]),
				DISPLAY_CURRENCY
			);
			if (mine !== loads || !screen) return;
			replaceRow(answer.row);
			screen.summary = answer.summary;
			rows[id] = clone(answer.row.start);
			delete saved[id];
			delete dirty[id];
			delete checks[id];
			delete rowError[id];
		} catch (e) {
			rowError[id] = screenError(e);
		} finally {
			busy[id] = false;
		}
	}

	/** After a snapshot is recorded or undone: new totals and staleness, typed values kept. */
	async function refreshSummary(ids: string[] = []) {
		if (!screen) return;
		const mine = loads;
		try {
			const answer = await commands.updateAllScreen(screen.date, DISPLAY_CURRENCY);
			if (mine !== loads || !screen) return;
			const fresh = new Map<string, UpdateRow>();
			for (const section of answer.sections)
				for (const a of section.accounts) fresh.set(a.id, a);
			for (const section of screen.sections)
				for (let i = 0; i < section.accounts.length; i++) {
					const a = section.accounts[i];
					const f = fresh.get(a.id);
					if (f && ids.includes(a.id)) {
						// Marked unchanged (or its undo): take the core's row whole. A row
						// typed into meanwhile keeps its typing and is checked again.
						section.accounts[i] = f;
						if (unsavedIds.includes(a.id)) {
							runCheck(a.id);
							continue;
						}
						rows[a.id] = clone(f.start);
						delete dirty[a.id];
						delete checks[a.id];
						delete rowError[a.id];
						continue;
					}
					a.stale = f?.stale ?? a.stale;
					a.offer_unchanged = f?.offer_unchanged ?? a.offer_unchanged;
				}
			screen.summary = answer.summary;
		} catch (e) {
			loadError = screenError(e).message;
		}
	}

	/** `replace`: the Fetch rate button, which replaces a typed rate. */
	async function fetchRate(replace = false) {
		if (!screen) return;
		const date = screen.date;
		const typedAt = rateSent;
		const mine = ++fetches;
		fetching = true;
		fetchError = null;
		try {
			const view = await commands.fetchUpdateRate(
				date,
				replace ? { ...$state.snapshot(rate), typed: false } : $state.snapshot(rate)
			);
			if (mine !== fetches || screen?.date !== date) return;
			// Keep a rate typed while this one was coming.
			if (rateSent !== typedAt) {
				rateError = view.error?.message ?? rateError;
				return;
			}
			adopt(view.rate, view.tag, view.error);
			recheckAll();
		} catch (e) {
			if (mine === fetches) fetchError = screenError(e).message;
		} finally {
			if (mine === fetches) fetching = false;
		}
	}

	async function rateTyped() {
		if (!screen) return;
		rate.typed = true;
		rate.for_date = screen.date;
		rate.source = '';
		rate.rate_date = '';
		fetchError = null;
		const mine = ++rateSent;
		try {
			const view = await commands.rateView(screen.date, $state.snapshot(rate));
			if (mine !== rateSent) return;
			rateTag = view.tag ?? null;
			rateError = view.error?.message ?? null;
			recheckAll();
		} catch (e) {
			if (mine === rateSent) fetchError = screenError(e).message;
		}
	}

	/** Whether the core says this row's errors stop a save. */
	function blocking(c: RowCheck): boolean {
		return c.blocked;
	}

	/** Switches a plain asset row to holdings, for this visit (Enter holdings). */
	function enterHoldings(id: string) {
		rows[id].use_holdings = true;
		rows[id].parts = [];
		rows[id].holdings = [];
		edited(id);
	}

	/** Which rows have the Paste holdings panel open. */
	let pasteOpen = $state<Record<string, boolean>>({});

	/** The row as it was before Paste holdings switched a plain row, to put back on Cancel. */
	let pasteRestore = $state<Record<string, RowInput>>({});
	/** The statement total a paste filled in, so a later paste without one can clear it. */
	let pastedTotal: Record<string, string> = {};

	/** A paste replaces the row's holding lines and fills its statement total. */
	function pasted(id: string, applied: PasteApplied) {
		// New securities exist whatever happens to the row.
		securityChoices = applied.security_choices;
		delete pasteRestore[id];
		if (!rows[id]?.use_holdings || saved[id] || busy[id]) return;
		rows[id].holdings = applied.holdings.map((h) => ({ ...h, added: false }));
		if (applied.statement_total) {
			rows[id].statement_total = applied.statement_total;
			pastedTotal[id] = applied.statement_total;
		} else if (pastedTotal[id] !== undefined && rows[id].statement_total === pastedTotal[id]) {
			// The earlier paste's total doesn't belong to these lines; a typed one stays.
			rows[id].statement_total = '';
			delete pastedTotal[id];
		}
		edited(id);
	}

	/** Paste holdings on a row that shows Enter holdings: switch it first. */
	function pasteHoldings(id: string) {
		pasteRestore[id] = clone(rows[id]);
		enterHoldings(id);
		pasteOpen[id] = true;
	}

	/** Closing the panel without filling puts a plain row back as it was. */
	function pasteCancelled(id: string) {
		const before = pasteRestore[id];
		delete pasteRestore[id];
		if (before && rows[id]?.use_holdings && rows[id].holdings.length === 0) {
			rows[id] = before;
			edited(id);
		}
	}

	async function reloadSecurityChoices() {
		securityChoices = await commands.securityChoices();
	}

	/** Rows that hold values that aren't saved: typed in and not yet answered, changed, or not readable. */
	const unsavedIds = $derived(
		Object.keys(dirty).filter((id) => {
			const c = checks[id];
			return !saved[id] && (!c || c.changed || blocking(c));
		})
	);
	const unsaved = $derived(unsavedIds.length > 0);

	/** Mark the rest unchanged (or its undo) changed these rows on the panel's date. */
	function marked(date: string, ids: string[]) {
		if (screen && date === screen.date) refreshSummary(ids);
	}

	function dateChanged() {
		if (!screen || dateInput === screen.date) return;
		if (unsaved) confirmingDate = true;
		else load(dateInput);
	}

	function confirmDate() {
		confirmingDate = false;
		load(dateInput);
	}

	function cancelDate() {
		confirmingDate = false;
		dateInput = screen?.date ?? '';
	}

	function addPart(account: UpdateRow) {
		const other = currencies.find((c) => c !== account.currency) ?? account.currency;
		rows[account.id].parts.push({ kind: 'cash', currency: other, amount: '0', added: true });
		edited(account.id);
	}

	function removePart(id: string, index: number) {
		rows[id].parts.splice(index, 1);
		edited(id);
	}

	/** A row's errors by field: from its check, and from a failed save. */
	function errorsOf(id: string): Record<string, string> {
		const map: Record<string, string> = {};
		for (const e of checks[id]?.errors ?? []) map[e.field ?? ''] ??= e.message;
		const failed = rowError[id];
		if (failed) map[failed.field ?? ''] ??= failed.message;
		return map;
	}

	const progress = $derived.by(() => {
		const s = screen?.summary;
		if (!s) return { text: '', share: 0 };
		const since = s.last_snapshot
			? `accounts updated since ${s.last_snapshot}`
			: 'accounts have a balance';
		return {
			text: `${s.updated} of ${s.total} ${since}`,
			share: s.total ? (s.updated / s.total) * 100 : 0
		};
	});

	const fieldId = $props.id();
</script>

<div class="top">
	<div>
		<h1>Update all</h1>
		<p class="sub">
			Type an account's new balance and press Save on its row. Saved rows are kept right away; you
			can stop at any time.
		</p>
	</div>
</div>

{#if loadError}
	<p class="alert" role="alert">{loadError}</p>
{:else if screen}
	<div class="head">
		<div class="field">
			<label class="f"
				>Date
				<input
					type="date"
					bind:value={dateInput}
					max={screen.today}
					onchange={dateChanged}
					disabled={Object.values(busy).some(Boolean)}
				/>
			</label>
		</div>
		<div class="field">
			<label class="f"
				>1 USD in CAD
				<input
					type="text"
					inputmode="decimal"
					size="8"
					bind:value={rate.rate}
					oninput={rateTyped}
					aria-invalid={rateError ? 'true' : undefined}
				/>
			</label>
			<span class="muted" data-testid="fx-tag"
				>{fetching ? 'Fetching from the Bank of Canada…' : (rateTag ?? 'No rate yet')}</span
			>
			{#if rateError}<span class="err" role="alert">{rateError}</span>{/if}
			{#if fetchError}<span class="err" role="alert">{fetchError}</span>{/if}
		</div>
		<button class="link" type="button" onclick={() => fetchRate(true)} disabled={fetching}>Fetch rate</button>
		<div class="prog" aria-live="polite">
			<b data-testid="progress">{progress.text}</b>
			<div class="pbar" aria-hidden="true">
				<i style="width:{progress.share}%;background:var(--accent)"></i>
			</div>
		</div>
	</div>

	{#if confirmingDate}
		<div class="note confirm" role="group" aria-label="Change the date?">
			Change the date? Values not yet saved will be cleared.
			<button class="btn danger" type="button" onclick={confirmDate}>Change date</button>
			<button class="btn" type="button" onclick={cancelDate}>Cancel</button>
		</div>
	{/if}

	{#if screen.sections.length === 0}
		<p class="note">There are no open accounts yet. <a href="/accounts/new">Add an account</a> first.</p>
	{/if}

	{#each screen.sections as section (section.type_name)}
		<section class="tgroup" style="--c:{typeColor(section.type_name)}" aria-label={section.type_name}>
			<h2 class="typehdr">{section.type_name}</h2>
			{#each section.accounts as account (account.id)}
				{const row = $derived(rows[account.id])}
				{const check = $derived(checks[account.id])}
				{const isSaved = $derived(!!saved[account.id])}
				{const locked = $derived(isSaved || !!busy[account.id])}
				{const errors = $derived(errorsOf(account.id))}
				{#if row}
					<div
						class={['acct', { saved: isSaved, stale: account.stale && !isSaved }]}
						role="group"
						aria-label={account.name}
					>
						<div>
							<div class="nm">
								{account.name}
								{#if account.number_hint}<span class="muted"> ({account.number_hint})</span>{/if}
								{#if isSaved}<span class="state ok">Saved</span>{/if}
							</div>
							<div class="muted">
								{[account.institution, account.tax_treatment].filter(Boolean).join(' · ')}
							</div>
							{#if account.stale && !isSaved}
								<div class="stale-note">
									{screen.summary.last_snapshot
										? `Not updated since ${screen.summary.last_snapshot}`
										: 'No balance yet'}
								</div>
							{/if}
							{#if account.show_ownership}
								{#if ownershipOpen[account.id] && !locked}
									<label class="f own"
										>Yours (%)
										<input
											type="text"
											inputmode="decimal"
											size="5"
											bind:value={row.ownership}
											oninput={() => edited(account.id)}
											aria-invalid={errors.ownership ? 'true' : undefined}
										/>
									</label>
								{:else}
									<button
										class="link"
										type="button"
										disabled={locked}
										onclick={() => (ownershipOpen[account.id] = true)}>{row.ownership}% yours</button
									>
								{/if}
								{#if errors.ownership}<span class="err" role="alert">{errors.ownership}</span>{/if}
							{/if}
						</div>
						<div class="muted last">
							{#if account.last_on}
								Last: <Amount value={account.last_balance} /><br />{account.last_on}
							{:else}
								No entries yet
							{/if}
						</div>
						<div class="parts">
							{#if row.use_holdings}
								<HoldingsEditor
									bind:rows={row.holdings}
									choices={securityChoices}
									mode="update"
									last={account.holdings}
									checks={check?.holdings ?? []}
									disabled={locked}
									errors={errors}
									onchange={() => edited(account.id)}
									onsecuritycreated={reloadSecurityChoices}
									accountId={account.id}
									date={screen?.date ?? ''}
									pasteTotal
									bind:pasteOpen={() => pasteOpen[account.id] ?? false, (v) => (pasteOpen[account.id] = v)}
									onpaste={(applied) => pasted(account.id, applied)}
									onpastecancel={() => pasteCancelled(account.id)}
								/>
								{#if check?.total.text}
									<div class="total" data-testid="row-total-{account.id}">{check.total.text}</div>
								{/if}
								<label class="f" for="{fieldId}-{account.id}-statement"
									>Statement total {account.currency} (optional)</label
								>
								<input
									id="{fieldId}-{account.id}-statement"
									type="text"
									inputmode="decimal"
									bind:value={row.statement_total}
									oninput={() => edited(account.id)}
									disabled={locked}
									aria-invalid={errors.statement_total ? 'true' : undefined}
								/>
								<span class="muted"
									>Type the total from your statement to check the holdings add up.</span
								>
								{#if check?.statement.message}
									<span
										class={['stmt', check.statement.state]}
										data-testid="statement-{account.id}">{check.statement.message}</span
									>
								{/if}
								{#if errors.statement_total}<span class="err" role="alert"
										>{errors.statement_total}</span
									>{/if}
							{/if}
							{#each row.use_holdings ? [] : row.parts as part, j (j)}
								{const pf = `parts.${j}`}
								{const pp = $derived(check?.parts[j])}
								<div class="part">
									{#if part.added && !locked}
										<div class="added">
											<label class="f"
												>Kind
												<select bind:value={part.kind} onchange={() => edited(account.id)}>
													{#each partKinds as kind (kind)}
														<option value={kind}>{kindLabel(kind)}</option>
													{/each}
												</select>
											</label>
											<label class="f"
												>Currency
												<input
													type="text"
													size="4"
													list="{fieldId}-currencies"
													bind:value={part.currency}
													oninput={() => edited(account.id)}
													aria-invalid={errors[`${pf}.currency`] ? 'true' : undefined}
												/>
											</label>
										</div>
									{/if}
									<label class="f" for="{fieldId}-{account.id}-{j}"
										>{kindLabel(part.kind)} {part.currency}</label
									>
									<input
										id="{fieldId}-{account.id}-{j}"
										type="text"
										inputmode="decimal"
										class={{ changed: pp?.changed }}
										bind:value={part.amount}
										oninput={() => edited(account.id)}
										disabled={locked}
										aria-invalid={errors[`${pf}.amount`] ? 'true' : undefined}
									/>
									<span class="muted delta"
										>{pp?.difference ? `${pp.difference.text} ${pp.difference.currency}` : ' '}</span
									>
									{#each ['kind', 'currency', 'amount'] as f (f)}
										{#if errors[`${pf}.${f}`]}<span class="err" role="alert"
												>{errors[`${pf}.${f}`]}</span
											>{/if}
									{/each}
									{#if part.added && !locked}
										<button class="link" type="button" onclick={() => removePart(account.id, j)}
											>Remove</button
										>
									{/if}
								</div>
							{/each}
							{#if account.show_book_value}
								<div class="part">
									<label class="f" for="{fieldId}-{account.id}-book"
										>Book value {account.currency}</label
									>
									<input
										id="{fieldId}-{account.id}-book"
										type="text"
										inputmode="decimal"
										bind:value={row.book_value}
										oninput={() => edited(account.id)}
										disabled={locked}
										aria-invalid={errors.book_value ? 'true' : undefined}
									/>
									{#if errors.book_value}<span class="err" role="alert">{errors.book_value}</span>{/if}
								</div>
							{/if}
							{#if !locked && !row.use_holdings}
								<button class="link" type="button" onclick={() => addPart(account)}>+ Add part</button>
							{/if}
							{#if !locked && !row.use_holdings && account.can_enter_holdings}
								<button class="link" type="button" onclick={() => enterHoldings(account.id)}
									>Enter holdings</button
								>
								<button class="link" type="button" onclick={() => pasteHoldings(account.id)}
									>Paste holdings</button
								>
							{/if}
							{#if errors.parts}<p class="err wide" role="alert">{errors.parts}</p>{/if}
							{#if errors.rate}<p class="err wide" role="alert">{errors.rate}</p>{/if}
							{#if errors['']}<p class="err wide" role="alert">{errors['']}</p>{/if}
						</div>
						<div class="acts">
							{#if isSaved}
								<button class="btn" type="button" onclick={() => undo(account.id)} disabled={busy[account.id]}
									>Undo</button
								>
							{:else}
								{#if account.offer_unchanged && (!dirty[account.id] || (check && !pending[account.id] && !check.changed && !blocking(check)))}
									<button
										class="btn"
										type="button"
										onclick={() => keepUnchanged(account.id)}
										disabled={busy[account.id]}>Balance unchanged</button
									>
								{/if}
								<button
									class="btn pri"
									type="button"
									onclick={() => save(account.id)}
									disabled={!check?.changed || blocking(check) || fetching || busy[account.id]}
									>Save</button
								>
							{/if}
						</div>
					</div>
				{/if}
			{/each}
		</section>
	{/each}
	<datalist id="{fieldId}-currencies">
		{#each currencies as c (c)}<option value={c}></option>{/each}
	</datalist>

	<div class="bar">
		<div>
			<div class="l">Net worth on {screen.date}</div>
			<div class="v" data-testid="net-worth"><Amount value={screen.summary.net_worth} /></div>
		</div>
		{#if screen.summary.last_snapshot}
			<div>
				<div class="l">Change since {screen.summary.last_snapshot}</div>
				<div class="v" data-testid="change"><Amount value={screen.summary.change} /></div>
			</div>
		{/if}
		<div class="left" aria-live="polite">
			{#if screen.summary.missing_rates.length > 0}
				<span>No rate for {screen.summary.missing_rates.join(', ')}.</span>
			{/if}
		</div>
		<RecordSnapshot
			date={screen.date}
			{rate}
			skip={unsavedIds}
			onmarked={marked}
			onchange={() => refreshSummary()}
		/>
	</div>
{:else}
	<p class="muted">Loading…</p>
{/if}

<style>
	.head {
		display: flex;
		flex-wrap: wrap;
		gap: 14px 22px;
		align-items: flex-end;
		margin-bottom: 8px;
	}
	.prog {
		margin-left: auto;
		min-width: 200px;
	}
	.prog b {
		display: block;
	}
	.pbar {
		height: 8px;
		background: var(--line);
		border-radius: 4px;
		display: flex;
		overflow: hidden;
		margin-top: 4px;
	}
	.tgroup {
		border-left: 5px solid var(--c);
		padding-left: 14px;
		margin-top: 22px;
	}
	.typehdr {
		margin: 0;
		font-size: 14px;
	}
	.acct {
		display: grid;
		grid-template-columns: minmax(160px, 1.2fr) minmax(120px, 0.8fr) minmax(0, 2fr) auto;
		gap: 10px 18px;
		align-items: start;
		padding: 14px 12px;
		border-radius: 10px;
		margin: 6px 0;
		border: 1px solid var(--line);
	}
	.acct.saved {
		background: light-dark(#e6f7ef, #0f2a1e);
		border-color: var(--accent);
	}
	.acct.stale {
		border-left: 4px solid var(--s-veh);
	}
	.stale-note {
		font-size: 13px;
		color: var(--s-veh);
	}
	.confirm {
		display: flex;
		gap: 10px;
		align-items: center;
	}
	.nm {
		font-weight: 600;
	}
	.state {
		font-size: 13px;
		color: var(--ink2);
		margin-left: 6px;
	}
	.state.ok {
		color: var(--accent-ink);
	}
	.parts {
		display: flex;
		flex-wrap: wrap;
		gap: 8px 14px;
		align-items: flex-start;
	}
	.part {
		display: flex;
		flex-direction: column;
		gap: 2px;
		font-size: 13px;
		color: var(--ink2);
	}
	.part input {
		width: 11em;
	}
	.added {
		display: flex;
		gap: 6px;
	}
	.added input {
		width: 5em;
	}
	.total {
		font-weight: 600;
		margin-top: 6px;
	}
	.stmt.matches {
		color: var(--accent-dark, #0b6b3a);
	}
	.stmt.short,
	.stmt.over,
	.stmt.needs_rate {
		color: var(--warn, #a15c00);
	}
	input.changed {
		border-color: var(--accent);
		background: light-dark(#e6f7ef, #0f2a1e);
	}
	.delta {
		min-height: 1.2em;
	}
	.wide {
		flex-basis: 100%;
		margin: 0;
	}
	.own input {
		width: 6em;
	}
	.acts {
		display: flex;
		align-items: flex-start;
	}
	.bar {
		position: sticky;
		bottom: 0;
		margin: 24px calc(-1 * clamp(16px, 3vw, 40px)) -80px;
		padding: 12px clamp(16px, 3vw, 40px);
		background: var(--side);
		color: var(--sideink);
		display: flex;
		flex-wrap: wrap;
		gap: 10px 24px;
		align-items: center;
	}
	.bar .l {
		font-size: 12px;
		color: #8fa79a;
	}
	.bar .v {
		font-size: 18px;
		font-weight: 700;
		color: #fff;
	}
	.bar .v :global(.muted) {
		color: #8fa79a;
	}
	.bar .left {
		flex: 1;
		font-size: 13px;
		color: #ffb3bf;
		display: flex;
		flex-direction: column;
	}
	.bar :global(.btn) {
		background: transparent;
		color: var(--sideink);
		border-color: #2c4a3b;
	}
	.bar :global(.btn.pri) {
		background: var(--accent);
		border-color: var(--accent);
		color: #04140d;
	}
	.bar :global(.btn:disabled) {
		opacity: 0.5;
		cursor: default;
	}
	@media (max-width: 900px) {
		.acct {
			grid-template-columns: minmax(0, 1fr) auto;
		}
		.parts {
			grid-column: 1 / -1;
		}
	}
</style>
