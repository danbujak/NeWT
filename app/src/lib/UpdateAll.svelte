<script lang="ts">
	import {
		commands,
		type CheckinAccount,
		type CheckinDraft,
		type CheckinPreview,
		type CheckinSection,
		type RowStatus,
		type SavedCheckin
	} from './bindings.ts';
	import { DISPLAY_CURRENCY, kindLabel, screenError, typeColor } from './api.ts';
	import Amount from './Amount.svelte';

	// Update all (spec 010): one row per open account, Confirm or Skip on
	// each, and one Save. Every change is sent to the core, which saves the
	// draft and sends back a preview (differences, errors, progress, net
	// worth). This component keeps no rules: it edits the typed text, copies
	// back the statuses and rate the core keeps, and shows the preview.

	let sections = $state<CheckinSection[]>([]);
	let draft = $state<CheckinDraft | null>(null);
	let preview = $state<CheckinPreview | null>(null);
	let partKinds = $state<string[]>(['cash', 'invested', 'other']);
	let currencies = $state<string[]>(['CAD', 'USD']);
	let loadError = $state<string | null>(null);
	let actionError = $state<string | null>(null);
	let fetchError = $state<string | null>(null);
	let fetching = $state(false);
	let saving = $state(false);
	let saved = $state<SavedCheckin | null>(null);
	let confirmingReset = $state(false);
	/** Rows whose ownership field has been opened. */
	let ownershipOpen = $state<Record<string, boolean>>({});
	/** Counts the changes sent, so an answer to an older one is ignored. */
	let sent = 0;
	/** Counts the rate fetches, so only the latest one's answer is used. */
	let fetches = 0;

	$effect(() => {
		load();
	});

	async function load() {
		try {
			const [screen, choices] = await Promise.all([
				commands.checkinScreen(DISPLAY_CURRENCY),
				commands.formChoices()
			]);
			sections = screen.sections;
			draft = screen.draft;
			preview = screen.preview;
			partKinds = choices.part_kinds;
			currencies = choices.currencies;
			loadError = null;
			actionError = null;
			fetchError = null;
			ownershipOpen = {};
			if (screen.preview.rate_needs_fetch) await fetchRate();
		} catch (e) {
			loadError = screenError(e).message;
		}
	}

	/** Copies what the core may have changed: the rate box and its tag. */
	function adoptRate(core: CheckinDraft) {
		if (!draft) return;
		draft.fx_rate = core.fx_rate;
		draft.fx_typed = core.fx_typed;
		draft.fx_source = core.fx_source;
		draft.fx_rate_date = core.fx_rate_date;
		draft.fx_for = core.fx_for;
	}

	/** Sends the draft to the core, which saves it and answers with a preview. */
	async function changed() {
		// Once saved, the draft is gone: don't write it back.
		if (!draft || saving || saved) return;
		const mine = ++sent;
		try {
			const state = await commands.updateCheckinDraft($state.snapshot(draft), DISPLAY_CURRENCY);
			if (mine !== sent || !draft) return;
			state.draft.rows.forEach((row, i) => {
				if (draft?.rows[i]) draft.rows[i].status = row.status;
			});
			adoptRate(state.draft);
			preview = state.preview;
			actionError = null;
		} catch (e) {
			if (mine === sent) actionError = screenError(e).message;
		}
	}

	async function fetchRate() {
		if (!draft) return;
		const date = draft.date;
		const typed = draft.fx_typed;
		const before = sent;
		const mine = ++fetches;
		fetching = true;
		fetchError = null;
		try {
			const state = await commands.fetchCheckinRate($state.snapshot(draft), DISPLAY_CURRENCY);
			if (!draft || saved || saving || mine !== fetches) return;
			// Keep a rate typed while this one was coming, and ignore a rate for another date.
			const stillWanted = draft.date === date && draft.fx_typed === typed;
			if (stillWanted) adoptRate(state.draft);
			// The core saved the draft as it was when the fetch started: if anything
			// changed since, send the draft as it is now.
			if (sent !== before || !stillWanted) await changed();
			else preview = state.preview;
		} catch (e) {
			if (mine === fetches) fetchError = screenError(e).message;
		} finally {
			if (mine === fetches) fetching = false;
		}
	}

	async function dateChanged() {
		await changed();
		if (preview?.rate_needs_fetch) await fetchRate();
	}

	function rateTyped() {
		if (!draft) return;
		draft.fx_typed = true;
		fetchError = null;
		changed();
	}

	function setStatus(row: number, status: RowStatus, checked: boolean) {
		if (!draft) return;
		draft.rows[row].status = checked ? status : 'open';
		changed();
	}

	function addPart(account: CheckinAccount) {
		if (!draft) return;
		const other = currencies.find((c) => c !== account.currency) ?? account.currency;
		draft.rows[account.row].parts.push({
			kind: 'cash',
			currency: other,
			amount: '0',
			added: true
		});
		changed();
	}

	function removePart(row: number, index: number) {
		draft?.rows[row].parts.splice(index, 1);
		changed();
	}

	async function save() {
		if (!draft) return;
		saving = true;
		try {
			saved = await commands.saveCheckin($state.snapshot(draft), DISPLAY_CURRENCY);
			actionError = null;
		} catch (e) {
			const error = screenError(e);
			actionError = error.message;
			// Show it beside its field too, as the preview would.
			if (preview && error.field) preview.errors = [...preview.errors, error];
		} finally {
			saving = false;
		}
	}

	async function startOver() {
		confirmingReset = false;
		try {
			await commands.discardCheckinDraft();
			await load();
		} catch (e) {
			actionError = screenError(e).message;
		}
	}

	async function another() {
		saved = null;
		await load();
	}

	const errors = $derived.by(() => {
		const map: Record<string, string> = {};
		for (const e of preview?.errors ?? []) map[e.field ?? ''] ??= e.message;
		return map;
	});

	const doneShare = $derived.by(() => {
		const total = draft?.rows.length || 1;
		return {
			confirmed: ((preview?.confirmed ?? 0) / total) * 100,
			skipped: ((preview?.skipped ?? 0) / total) * 100
		};
	});

	const fieldId = $props.id();
</script>

<div class="top">
	<div>
		<h1>Update all</h1>
		<p class="sub">Type each account's balance from its statement, then Confirm it, or Skip it.</p>
	</div>
</div>

{#if loadError}
	<p class="alert" role="alert">{loadError}</p>
{:else if saved}
	<div class="card saved" role="status">
		<h2>Check-in saved for {saved.date}</h2>
		<p>
			{saved.entries}
			{saved.entries === 1 ? 'entry' : 'entries'}{#if saved.skipped > 0}, {saved.skipped}
				{saved.skipped === 1 ? 'account' : 'accounts'} skipped{/if}.
		</p>
		<div class="actions">
			<a class="btn pri" href="/accounts">Go to accounts</a>
			<button class="btn" type="button" onclick={another}>Start another check-in</button>
		</div>
	</div>
{:else if draft && preview}
	<div class="head">
		<div class="field">
			<label class="f"
				>Check-in date
				<input
					type="date"
					bind:value={draft.date}
					onchange={dateChanged}
					aria-invalid={errors.date ? 'true' : undefined}
				/>
			</label>
			{#if errors.date}<span class="err" role="alert">{errors.date}</span>{/if}
		</div>
		<div class="field">
			<label class="f"
				>1 USD in CAD
				<input
					type="text"
					inputmode="decimal"
					size="8"
					bind:value={draft.fx_rate}
					oninput={rateTyped}
					aria-invalid={errors.fx_rate ? 'true' : undefined}
				/>
			</label>
			<span class="muted" data-testid="fx-tag"
				>{fetching ? 'Fetching from the Bank of Canada…' : (preview.fx_tag ?? 'No rate yet')}</span
			>
			{#if errors.fx_rate}<span class="err" role="alert">{errors.fx_rate}</span>{/if}
			{#if fetchError}<span class="err" role="alert">{fetchError}</span>{/if}
		</div>
		<button class="link" type="button" onclick={fetchRate} disabled={fetching}>Fetch rate</button>
		<div class="prog" aria-live="polite">
			<b>{preview.confirmed + preview.skipped} of {draft.rows.length} done</b>
			<span class="muted">{preview.confirmed} confirmed, {preview.skipped} skipped</span>
			<div class="pbar" aria-hidden="true">
				<i style="width:{doneShare.confirmed}%;background:var(--accent)"></i>
				<i style="width:{doneShare.skipped}%;background:var(--ink2)"></i>
			</div>
		</div>
	</div>

	{#if sections.length === 0}
		<p class="note">There are no open accounts yet. <a href="/accounts/new">Add an account</a> first.</p>
	{/if}

	{#each sections as section (section.type_name)}
		<section class="tgroup" style="--c:{typeColor(section.type_name)}" aria-label={section.type_name}>
			<h2 class="typehdr">{section.type_name}</h2>
			{#each section.accounts as account (account.id)}
				{const row = $derived(draft.rows[account.row])}
				{const rp = $derived(preview.rows[account.row])}
				{const locked = $derived(row.status !== 'open')}
				{const prefix = $derived(`rows.${account.row}`)}
				<div class={['acct', `st-${row.status}`]} role="group" aria-label={account.name}>
					<div>
						<div class="nm">
							{account.name}
							{#if row.status === 'confirmed'}<span class="state ok">Confirmed</span>{/if}
							{#if row.status === 'skipped'}<span class="state">Skipped</span>{/if}
						</div>
						<div class="muted">
							{[account.institution, account.tax_treatment].filter(Boolean).join(' · ')}
						</div>
						{#if account.show_ownership}
							{#if ownershipOpen[account.id] && !locked}
								<label class="f own"
									>Yours (%)
									<input
										type="text"
										inputmode="decimal"
										size="5"
										bind:value={row.ownership}
										oninput={changed}
										aria-invalid={errors[`${prefix}.ownership`] ? 'true' : undefined}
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
							{#if errors[`${prefix}.ownership`]}
								<span class="err" role="alert">{errors[`${prefix}.ownership`]}</span>
							{/if}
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
						{#each row.parts as part, j (j)}
							{const pf = $derived(`${prefix}.parts.${j}`)}
							{const pp = $derived(rp?.parts[j])}
							<div class="part">
								{#if part.added && !locked}
									<div class="added">
										<label class="f"
											>Kind
											<select bind:value={part.kind} onchange={changed}>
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
												oninput={changed}
												aria-invalid={errors[`${pf}.currency`] ? 'true' : undefined}
											/>
										</label>
									</div>
								{/if}
								<label class="f" for="{fieldId}-{account.row}-{j}"
									>{kindLabel(part.kind)} {part.currency}</label
								>
								<input
									id="{fieldId}-{account.row}-{j}"
									type="text"
									inputmode="decimal"
									class={{ changed: pp?.changed }}
									bind:value={part.amount}
									oninput={changed}
									disabled={locked}
									aria-invalid={errors[`${pf}.amount`] ? 'true' : undefined}
								/>
								<span class="muted delta">{pp?.difference ? `${pp.difference.text} ${pp.difference.currency}` : ' '}</span>
								{#each ['kind', 'currency', 'amount'] as f (f)}
									{#if errors[`${pf}.${f}`]}<span class="err" role="alert">{errors[`${pf}.${f}`]}</span>{/if}
								{/each}
								{#if part.added && !locked}
									<button class="link" type="button" onclick={() => removePart(account.row, j)}>Remove</button>
								{/if}
							</div>
						{/each}
						{#if account.show_book_value}
							<div class="part">
								<label class="f" for="{fieldId}-{account.row}-book">Book value {account.currency}</label>
								<input
									id="{fieldId}-{account.row}-book"
									type="text"
									inputmode="decimal"
									bind:value={row.book_value}
									oninput={changed}
									disabled={locked}
									aria-invalid={errors[`${prefix}.book_value`] ? 'true' : undefined}
								/>
								{#if errors[`${prefix}.book_value`]}
									<span class="err" role="alert">{errors[`${prefix}.book_value`]}</span>
								{/if}
							</div>
						{/if}
						{#if !locked}
							<button class="link" type="button" onclick={() => addPart(account)}>+ Add part</button>
						{/if}
						{#if errors[`${prefix}.parts`]}<p class="err wide" role="alert">{errors[`${prefix}.parts`]}</p>{/if}
						{#if errors[prefix]}<p class="err wide" role="alert">{errors[prefix]}</p>{/if}
					</div>
					<div class="acts">
						<label
							><input
								type="checkbox"
								checked={row.status === 'confirmed'}
								onchange={(e) => setStatus(account.row, 'confirmed', e.currentTarget.checked)}
							/> Confirm</label
						>
						<label
							><input
								type="checkbox"
								checked={row.status === 'skipped'}
								onchange={(e) => setStatus(account.row, 'skipped', e.currentTarget.checked)}
							/> Skip</label
						>
					</div>
				</div>
			{/each}
		</section>
	{/each}
	<datalist id="{fieldId}-currencies">
		{#each currencies as c (c)}<option value={c}></option>{/each}
	</datalist>

	<div class="bar">
		<div>
			<div class="l">Net worth with these balances</div>
			<div class="v" data-testid="preview-net-worth"><Amount value={preview.net_worth} /></div>
		</div>
		{#if preview.last_checkin}
			<div>
				<div class="l">Change since {preview.last_checkin}</div>
				<div class="v" data-testid="preview-change"><Amount value={preview.change} /></div>
			</div>
		{/if}
		<div class="left" aria-live="polite">
			{#if preview.missing_rates.length > 0}
				<span>No rate for {preview.missing_rates.join(', ')}.</span>
			{/if}
			{#if actionError}<span role="alert">{actionError}</span>{:else if preview.to_do}<span
					>{preview.to_do}</span
				>{/if}
		</div>
		{#if confirmingReset}
			<span class="confirm">
				Start over? This clears everything typed in this check-in.
				<button class="btn danger" type="button" onclick={startOver}>Start over</button>
				<button class="btn" type="button" onclick={() => (confirmingReset = false)}>Cancel</button>
			</span>
		{:else}
			<button class="btn" type="button" onclick={() => (confirmingReset = true)}>Start over</button>
		{/if}
		<button class="btn pri" type="button" onclick={save} disabled={!preview.ready || saving || fetching}
			>Save check-in</button
		>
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
	.acct.st-confirmed {
		background: light-dark(#e6f7ef, #0f2a1e);
		border-color: var(--accent);
	}
	.acct.st-skipped {
		background: var(--panel);
		opacity: 0.7;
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
		flex-direction: column;
		gap: 2px;
		font-size: 14px;
	}
	.acts label {
		display: flex;
		gap: 6px;
		align-items: center;
		min-height: 36px;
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
	.bar .btn {
		background: transparent;
		color: var(--sideink);
		border-color: #2c4a3b;
	}
	.bar .btn.pri {
		background: var(--accent);
		border-color: var(--accent);
		color: #04140d;
	}
	.bar .btn:disabled {
		opacity: 0.5;
		cursor: default;
	}
	.saved h2 {
		margin-bottom: 6px;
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
