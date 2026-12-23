<script lang="ts">
	import Details from './Details.svelte';
	import { currencyPicked, onDataChanged } from './dataChanged.svelte.ts';
	import { onMount } from 'svelte';
	import { commands, type AllocationScreen, type DateChoice } from './bindings.ts';
	import { screenError } from './api.ts';
	import TargetsEditor from './TargetsEditor.svelte';

	// The allocation tab (spec 022): net worth split by asset class, today or
	// at a snapshot. The core works out every amount and share; this screen
	// maps them to a table and does no arithmetic.

	let currency = $state('CAD');
	/** `''` is today. */
	let date = $state('');
	let screen = $state<AllocationScreen | null>(null);
	/** Kept across a failed load so the date can still be changed back. */
	let dates = $state<DateChoice[]>([{ value: '', label: 'Today' }]);
	let error = $state<string | null>(null);
	/** The Set targets panel: closed (`null`), or open on a date (`''` is today). */
	let editingOn = $state<string | null>(null);
	/** The target set whose delete is being confirmed. */
	let confirming = $state<string | null>(null);
	let historyError = $state<string | null>(null);
	/** The rows showing their accounts, kept when the date or currency changes. */
	let open = $state<Record<string, boolean>>({});
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	onMount(async () => {
		try {
			currency = await commands.dashboardCurrency();
		} catch {
			// The default stands; load() reports a database that did not open.
		}
		await load();
	});

	onDataChanged(load);

	async function load() {
		const mine = ++sent;
		try {
			const next = await commands.allocationScreen(date === '' ? null : date, currency);
			if (mine !== sent) return;
			screen = next;
			dates = next.dates;
			error = null;
		} catch (e) {
			if (mine !== sent) return;
			screen = null;
			error = screenError(e).message;
		}
	}

	async function pickCurrency(code: string) {
		if (code === currency) return;
		try {
			await commands.setDashboardCurrency(code);
		} catch (e) {
			error = screenError(e).message;
			return;
		}
		currency = code;
		currencyPicked();
		await load();
	}

	function pickDate(event: Event) {
		date = (event.currentTarget as HTMLSelectElement).value;
		load();
	}

	async function removeSet(id: string) {
		try {
			await commands.deleteTargets(id);
			historyError = null;
		} catch (e) {
			historyError = screenError(e).message;
		}
		confirming = null;
		await load();
	}

	function savedTargets() {
		editingOn = null;
		load();
	}

	const STATUS = { far: 'far under', near: 'a little under', on: 'on target', over: 'over' };

	/** The core's signed amount with an explicit plus for buying. */
	function moveText(text: string): string {
		if (text.startsWith('-')) return `−${text.slice(1)}`;
		return text === '0.00' ? text : `+${text}`;
	}

	/** A second-level name can repeat under two parents, so the parent is part of it. */
	function rowKey(row: AllocationScreen['rows'][number]): string {
		return JSON.stringify([row.parent_label, row.label]);
	}

	function negative(text: string): boolean {
		// A sign check on the core's text, not arithmetic.
		return text.startsWith('-');
	}
</script>

<div class="top">
	<div>
		<h1>Allocation</h1>
		
	</div>
	<div class="actions">
		<button class="btn pri" type="button" onclick={() => (editingOn = '')}>Set targets</button>
		<label class="datepick"
			>Date
			<select aria-label="Date" value={date} onchange={pickDate}>
				{#each dates as choice (choice.value)}
					<option value={choice.value} selected={choice.value === date}>{choice.label}</option>
				{/each}
			</select>
		</label>
		<div class="seg" role="group" aria-label="Display currency">
			{#each ['CAD', 'USD'] as code (code)}
				<button type="button" aria-pressed={currency === code} onclick={() => pickCurrency(code)}
					>{code}</button
				>
			{/each}
		</div>
	</div>
</div>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if editingOn !== null}
	{#key editingOn}
		<TargetsEditor
			date={editingOn === '' ? null : editingOn}
			onclose={() => (editingOn = null)}
			onsaved={savedTargets}
		/>
	{/key}
{/if}

{#if screen}
	{#if screen.net_worth}
		<p class="summary">
			{screen.is_today ? 'Net worth today' : `Net worth on ${screen.date}`}:
			<b class={{ down: negative(screen.net_worth.text) }}
				>{screen.net_worth.text} {screen.net_worth.currency}</b
			>
		</p>
	{/if}

	{#if screen.missing_rate}
		<p class="alert" role="alert">{screen.missing_rate}</p>
	{:else if screen.rows.length === 0}
		<div class="card"><p class="muted">Nothing to show on this date.</p></div>
	{:else}
		<p class="muted targets-line">
			{#if screen.targets}
				Targets in force: set of {screen.targets.effective_on}
				{#if screen.targets.notes}· {screen.targets.notes}{/if}
			{:else if screen.target_sets.length === 0}
				No targets set.
			{:else}
				No targets on this date.
			{/if}
		</p>
		<div class="card">
			<table>
				<thead>
					<tr>
						<th>Class</th>
						<th class="n">Amount</th>
						<th class="n">Share <span class="muted">of net worth</span></th>
						{#if screen.targets}
							<th class="n">Target</th>
							<th class="n">Target amount</th>
							<th class="n">To move (+ buy, − sell)</th>
						{/if}
					</tr>
				</thead>
				<tbody>
					{#each screen.rows as row, i (i)}
						{const key = $derived(rowKey(row))}
						<tr class={{ child: row.depth > 0 }}>
							<td class="name" style="padding-left:{row.depth > 0 ? 28 : 8}px">
								{#if row.parts.length > 0}
									<button
										class="open"
										type="button"
										aria-expanded={!!open[key]}
										onclick={() => (open[key] = !open[key])}
										><span class="arrow" aria-hidden="true">{open[key] ? '▾' : '▸'}</span
										>{row.label}</button
									>
								{:else}
									<span class="arrow"></span>{row.label}
								{/if}
							</td>
							<td class={["n", { down: negative(row.amount.text) }]}
								>{row.amount.text} {row.amount.currency}</td
							>
							<td
								class="n"
								title={row.parent_label ? `of ${row.parent_label}` : 'of net worth'}
							>
								{#if row.share_text}
									<span class="pct">{row.share_text}</span>
									{#if !screen.targets}
										<span class="bar" aria-hidden="true"
											><i style="--s:{row.share}"></i></span
										>
									{/if}
								{:else}
									<span class="muted" aria-label="No share">–</span>
								{/if}
								{#if screen.targets}
									<span class="gauge">
										{#if row.gauge}
											<span
												class={['bar', row.gauge.status]}
												role="img"
												aria-label={`${row.gauge.text}, ${STATUS[row.gauge.status]}`}
												title={`${row.gauge.text}, ${STATUS[row.gauge.status]}`}
												><i style="--s:{row.gauge.fill}"></i></span
											>
										{/if}
									</span>
								{/if}
							</td>
							{#if screen.targets}
								<td class="n">{row.target_share_text ?? ''}</td>
								<td class="n"
									>{row.target_amount
										? `${row.target_amount.text} ${row.target_amount.currency}`
										: ''}</td
								>
								<td class="n">{row.to_move ? `${moveText(row.to_move.text)} ${row.to_move.currency}` : ''}</td>
							{/if}
						</tr>
						{#if open[key]}
							{#each row.parts as part, j (j)}
								<tr class="part">
									<td class="name" style="padding-left:{row.depth > 0 ? 62 : 42}px">
										<a href="/accounts/{part.account_id}">{part.account}</a>
										{#if part.holding}<span class="muted">· {part.holding}</span>{/if}
									</td>
									<td class={["n", { down: negative(part.amount.text) }]}
										>{part.amount.text} {part.amount.currency}</td
									>
									<td colspan={screen.targets ? 4 : 1}></td>
								</tr>
							{/each}
						{/if}
					{/each}
					{#if screen.net_worth}
						<tr class="tot">
							<td>Total</td>
							<td class={["n", { down: negative(screen.net_worth.text) }]}
								>{screen.net_worth.text} {screen.net_worth.currency}</td
							>
							<td></td>
							{#if screen.targets}<td></td><td></td><td></td>{/if}
						</tr>
					{/if}
				</tbody>
			</table>
		</div>
		{#if screen.has_untargeted_value}
			<div class="note" role="status">
				Some value has no target.
				<Details>So the amounts to move don't add up to zero.</Details>
			</div>
		{/if}
		{#if screen.has_unclassified}
			<div class="note" role="status">
				Some value has no asset class. <a href="/accounts">Accounts</a>
				<Details>
					It shows as Unclassified. Give the account a class on its account form, or enter its
					holdings, so it is counted in the right place.
				</Details>
			</div>
		{/if}
	{/if}

	{#if screen.target_sets.length > 0}
		<div class="card history">
			<h2>Target history</h2>
			{#if historyError}<p class="err" role="alert">{historyError}</p>{/if}
			<table>
				<tbody>
					{#each screen.target_sets as set (set.id)}
						<tr>
							<td>
								<b>{set.effective_on}</b>
								{#if set.in_force_today}<span class="muted"> · In force today</span>{/if}
							</td>
							<td>{set.summary}</td>
							<td>{set.notes ?? ''}</td>
							<td style="white-space: nowrap">
								{#if confirming === set.id}
									<span class="confirm">
										Delete the targets from {set.effective_on}? Later dates use the set before, or none.
										<button class="btn danger" type="button" onclick={() => removeSet(set.id)}
											>Delete</button
										>
										<button class="btn" type="button" onclick={() => (confirming = null)}
											>Cancel</button
										>
									</span>
								{:else}
									<button
										class="link"
										type="button"
										aria-label={`Edit the targets of ${set.effective_on}`}
										onclick={() => (editingOn = set.effective_on)}>Edit</button
									>
									<button
										class="link"
										type="button"
										aria-label={`Delete the targets of ${set.effective_on}`}
										onclick={() => (confirming = set.id)}>Delete</button
									>
								{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		</div>
	{/if}
{:else if !error}
	<p class="muted">Loading…</p>
{/if}

<style>
	.targets-line {
		margin: 0 0 8px;
	}
	.history {
		margin-top: 16px;
	}
	.summary {
		margin: 0 0 16px;
	}
	.datepick {
		display: inline-flex;
		align-items: center;
		gap: 8px;
	}
	.child .name {
		color: var(--muted, inherit);
	}
	button.open {
		all: unset;
		cursor: pointer;
	}
	button.open:focus-visible {
		outline: 2px solid var(--accent);
		outline-offset: 2px;
	}
	.arrow {
		display: inline-block;
		width: 1.3em;
		color: var(--ink2);
	}
	.part td {
		font-size: 0.92em;
		background: var(--panel);
	}
	.pct {
		display: inline-block;
		min-width: 4.5em;
	}
	.bar {
		display: inline-block;
		width: 90px;
		height: 6px;
		border-radius: 3px;
		background: var(--line);
		vertical-align: middle;
		overflow: hidden;
	}
	.bar i {
		display: block;
		height: 100%;
		width: calc(min(var(--s), 1) * 100%);
		background: var(--accent);
	}
	/* Room for half as much again past the target (the core caps the fill). */
	.gauge {
		display: inline-block;
		width: 135px;
		text-align: left;
		vertical-align: middle;
	}
	.gauge .bar {
		display: block;
		overflow: visible;
		position: relative;
	}
	/* The mark at 100% of target, over the fill so an excess shows past it. */
	.gauge .bar::after {
		content: '';
		position: absolute;
		left: calc(100% - 1px);
		top: -5px;
		width: 2px;
		height: 16px;
		background: var(--ink);
	}
	.gauge .bar i {
		width: calc(var(--s) * 100%);
		border-radius: 3px;
		background: var(--down);
	}
	.gauge .bar.near i {
		background: var(--warn);
	}
	.gauge .bar.on i {
		background: var(--up);
	}
	/* Striped as well as past the mark, so it isn't taken for far under. */
	.gauge .bar.over i {
		background: repeating-linear-gradient(-45deg, var(--down) 0 4px, transparent 4px 6px)
			var(--down-soft);
	}
</style>
