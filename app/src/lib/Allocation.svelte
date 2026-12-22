<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type AllocationScreen, type DateChoice } from './bindings.ts';
	import { screenError } from './api.ts';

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
		await load();
	}

	function pickDate(event: Event) {
		date = (event.currentTarget as HTMLSelectElement).value;
		load();
	}

	function negative(text: string): boolean {
		// A sign check on the core's text, not arithmetic.
		return text.startsWith('-');
	}
</script>

<div class="top">
	<div>
		<h1>Allocation</h1>
		<p class="sub">Net worth split by asset class.</p>
	</div>
	<div class="actions">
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
		<div class="card">
			<table>
				<thead>
					<tr>
						<th>Class</th>
						<th class="n">Amount</th>
						<th class="n">Share <span class="muted">of net worth</span></th>
					</tr>
				</thead>
				<tbody>
					{#each screen.rows as row, i (i)}
						<tr class={{ child: row.depth > 0 }}>
							<td class="name" style="padding-left:{row.depth > 0 ? 28 : 8}px"
								>{row.label}</td
							>
							<td class={["n", { down: negative(row.amount.text) }]}
								>{row.amount.text} {row.amount.currency}</td
							>
							<td
								class="n"
								title={row.parent_label ? `of ${row.parent_label}` : 'of net worth'}
							>
								{#if row.share_text}
									<span class="pct">{row.share_text}</span>
									<span class="bar" aria-hidden="true"
										><i style="--s:{row.share}"></i></span
									>
								{:else}
									<span class="muted" aria-label="No share">–</span>
								{/if}
							</td>
						</tr>
					{/each}
					{#if screen.net_worth}
						<tr class="tot">
							<td>Total</td>
							<td class={["n", { down: negative(screen.net_worth.text) }]}
								>{screen.net_worth.text} {screen.net_worth.currency}</td
							>
							<td></td>
						</tr>
					{/if}
				</tbody>
			</table>
		</div>
		{#if screen.has_unclassified}
			<p class="note" role="status">
				Unclassified is value that no asset class covers yet. Give an account a class on its
				account form, or enter its holdings, so it is counted in the right place.
				<a href="/accounts">Accounts</a>
			</p>
		{/if}
	{/if}
{:else if !error}
	<p class="muted">Loading…</p>
{/if}

<style>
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
</style>
