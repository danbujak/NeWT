<script lang="ts">
	import Details from './Details.svelte';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { onMount } from 'svelte';
	import { commands, type AllocationScreen, type DateChoice } from './bindings.ts';
	import { screenError } from './api.ts';
	import Gauge from './Gauge.svelte';
	import PlanLink from './PlanLink.svelte';
	import TargetsEditor from './TargetsEditor.svelte';

	// The allocation tab (spec 022): net worth split by asset class, today or
	// at a snapshot. The core works out every amount and share; this screen
	// maps them to a table and does no arithmetic.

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

	onMount(load);

	onDataChanged(load);

	async function load() {
		const mine = ++sent;
		try {
			const currency = await commands.dashboardCurrency();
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

	/** The core's signed amount with an explicit plus for buying. */
	function moveText(text: string): string {
		if (text.startsWith('-')) return `−${text.slice(1)}`;
		return text === '0.00' ? text : `+${text}`;
	}

	/** Up for money to add, down for money to take out, none at zero. */
	function moveDirection(text: string): 'up' | 'down' | null {
		if (text === '0.00') return null;
		return negative(text) ? 'down' : 'up';
	}

	const MOVE_ICONS = { up: '▲', down: '▼' };

	/** "(not split)" repeats under each parent, so the parent is part of the key. */
	function rowKey(row: AllocationScreen['rows'][number]): string {
		return JSON.stringify([row.parent_label, row.label]);
	}

	/** An amount that includes money placed by the past asset mix reads "≈ 1,200". */
	function marked(estimated: boolean, text: string): string {
		return estimated ? `≈ ${text}` : text;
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
	</div>
</div>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

<PlanLink />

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
		<div class="card scroll">
			<table class={{ wide: screen.targets }}>
				<thead>
					<tr>
						<th>Class</th>
						<th class="n">Amount ({screen.currency})</th>
						{#if screen.targets}
							<th class="n">Target amount</th>
							<th class="n">Target %</th>
							<th class="n">To move <span class="signs">(+ buy, − sell)</span></th>
							<th>Actual / target</th>
						{:else}
							<th class="n">Actual %</th>
						{/if}
					</tr>
				</thead>
				<tbody>
					{#each screen.rows as row, i (i)}
						{const key = $derived(rowKey(row))}
						{#if row.depth > 0 && screen.rows[i - 1]?.depth === 0}
							<tr class="within">
								<td colspan={screen.targets ? 6 : 3}>Within {row.parent_label}: % of {row.parent_label}</td>
							</tr>
						{/if}
						<tr class={{ grp: row.depth === 0, child: row.depth > 0 }}>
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
								>{marked(row.estimated, row.amount.text)}</td
							>
							{#if screen.targets}
								<td class="n"
									>{row.target_amount?.text ?? ''}</td
								>
								<td class="n goal" title={row.parent_label ? `of ${row.parent_label}` : 'of net worth'}
									>{row.target_share_text ?? '–'}</td
								>
								<td class="n">
									{#if row.to_move}
										{const direction = $derived(moveDirection(row.to_move.text))}
										{#if direction}<span class={['move', row.gauge?.status]} aria-hidden="true"
												>{MOVE_ICONS[direction]}</span
											>{/if}
										{marked(row.estimated, moveText(row.to_move.text))}
									{/if}
								</td>
							{/if}
							{#if screen.targets}
								<td class="share progress" title={row.parent_label ? `of ${row.parent_label}` : 'of net worth'}>
									<span class="slot">{#if row.gauge}<Gauge gauge={row.gauge} words={false} />{/if}</span
									><span class="pcts"
										>{#if row.share_text}{row.share_text}{:else}<span aria-label="No share">–</span
											>{/if}{' / '}{row.target_share_text ?? '–'}</span
									>
								</td>
							{:else}
								<td class="n share" title={row.parent_label ? `of ${row.parent_label}` : 'of net worth'}>
									{#if row.share_text}
										<span class="pct">{row.share_text}</span>
										<span class="bar" aria-hidden="true"><i style="--s:{row.share}"></i></span>
									{:else}
										<span class="muted" aria-label="No share">–</span>
									{/if}
								</td>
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
										>{marked(part.estimated, part.amount.text)}</td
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
								>{screen.net_worth.text}</td
							>
							{#if screen.targets}
								<td></td>
								<td class="n goal">100.0%</td>
								<td></td>
								<td class="progress"
									><span class="slot"></span><span class="pcts"
										>{screen.rows.some((r) => r.depth === 0 && r.share_text) ? '100.0%' : '–'} / 100.0%</span
									></td
								>
							{:else}
								<td class="n"
									>{screen.rows.some((r) => r.depth === 0 && r.share_text) ? '100.0%' : ''}</td
								>
							{/if}
						</tr>
					{/if}
				</tbody>
			</table>
			{#if screen.rows.some((r) => r.estimated)}
				<p class="muted">≈ Estimate</p>
			{/if}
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
										<button class="btn cancel" type="button" onclick={() => (confirming = null)}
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
	/* The arrow takes its row's bar colour (Gauge.svelte). */
	.move.far,
	.move.over {
		color: var(--down);
	}
	.move.near {
		color: var(--warn);
	}
	.move.on {
		color: var(--up);
	}
	/* Six columns have to fit the app's default window. */
	.wide th,
	.wide td {
		padding-left: 5px;
		padding-right: 5px;
	}
	.wide th {
		white-space: normal;
		vertical-align: bottom;
	}
	/* Keeps the larger target percentage on the line with the figures beside it. */
	.wide tbody td {
		vertical-align: baseline;
	}
	.signs {
		display: block;
		white-space: nowrap;
	}
	/* A shorter bar than the gauge's own, to leave room for the columns. */
	.wide .slot :global(.bar) {
		width: 60px;
		margin-right: 30px;
	}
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
	.grp .name {
		border-left: 5px solid var(--accent);
	}
	/* The target percentage is what this screen is for, so it stands out. */
	td.goal {
		font-size: 1.2em;
		font-weight: 700;
		color: var(--ink);
	}
	.child td.goal {
		font-size: 1.1em;
	}
	.within td {
		padding: 6px 10px 2px 28px;
		border-bottom: 0;
		font-size: 12px;
		color: var(--ink2);
	}
	/* A group's own percentages sit in from the top-level ones and are quieter. */
	.child td.n.share {
		padding-right: 28px;
	}
	.child .share {
		font-size: 0.92em;
		color: var(--ink2);
	}
	td.name {
		white-space: nowrap;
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
		color: var(--ink2);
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
	.progress {
		width: 1%;
		white-space: nowrap;
		vertical-align: middle;
	}
	/* Keeps the percentages lined up, with or without a bar. */
	.slot {
		display: inline-block;
		width: 90px;
		vertical-align: middle;
	}
	.pcts {
		display: inline-block;
		min-width: 8em;
		text-align: right;
		vertical-align: middle;
	}
</style>
