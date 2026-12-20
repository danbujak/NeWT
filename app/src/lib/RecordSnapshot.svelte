<script lang="ts">
	import {
		commands,
		type RateBox,
		type SnapshotCheck,
		type SnapshotRecorded
	} from './bindings.ts';
	import { DISPLAY_CURRENCY, screenError } from './api.ts';
	import Amount from './Amount.svelte';

	// Record snapshot (spec 010): a button that opens a panel in place. The
	// panel asks the core which accounts haven't been updated since the last
	// snapshot and what net worth it would record, then records a check-in
	// for the chosen date. Update all uses it now; the dashboard (spec 011)
	// reuses it. No rules live here: everything shown comes from the core.

	type Props = {
		/** The date the panel starts with. */
		date: string;
		/** The USD to CAD box of the screen it sits on; empty on the dashboard. */
		rate?: RateBox;
		/** Called after a snapshot is recorded or undone. */
		onchange?: () => void;
	};
	const noRate: RateBox = { rate: '', typed: false, source: '', rate_date: '', for_date: '' };
	let { date, rate = noRate, onchange }: Props = $props();

	let open = $state(false);
	let day = $state('');
	let check = $state<SnapshotCheck | null>(null);
	let recorded = $state<SnapshotRecorded | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	/** Counts the checks sent, so an answer to an older date is ignored. */
	let sent = 0;

	function toggle() {
		if (open) {
			open = false;
			return;
		}
		open = true;
		day = date;
		recorded = null;
		refresh();
	}

	async function refresh() {
		const mine = ++sent;
		try {
			const answer = await commands.snapshotCheck(day, DISPLAY_CURRENCY);
			if (mine !== sent) return;
			check = answer;
			error = null;
		} catch (e) {
			if (mine !== sent) return;
			check = null;
			error = screenError(e).message;
		}
	}

	function dayChanged() {
		recorded = null;
		refresh();
	}

	async function record() {
		busy = true;
		const asked = day;
		try {
			const answer = await commands.recordSnapshot(asked, $state.snapshot(rate), DISPLAY_CURRENCY);
			// The date was changed while this ran: show nothing for the old one.
			if (asked === day) recorded = answer;
			error = null;
			await refresh();
			onchange?.();
		} catch (e) {
			error = screenError(e).message;
		} finally {
			busy = false;
		}
	}

	async function undo() {
		if (!recorded) return;
		busy = true;
		try {
			await commands.undoSnapshot(recorded.checkin_id);
			recorded = null;
			error = null;
			await refresh();
			onchange?.();
		} catch (e) {
			error = screenError(e).message;
		} finally {
			busy = false;
		}
	}
</script>

<div class="snap">
	<button class="btn pri" type="button" onclick={toggle} aria-expanded={open}
		>Record snapshot</button
	>
	{#if open}
		<div class="panel" role="group" aria-label="Record snapshot">
			<label class="f"
				>Snapshot date
				<input type="date" bind:value={day} onchange={dayChanged} disabled={busy} />
			</label>
			{#if error}<p class="err" role="alert">{error}</p>{/if}
			{#if check}
				<p>
					Net worth to record: <b data-testid="snapshot-net-worth"
						><Amount value={check.net_worth} /></b
					>
					{#if check.last_snapshot && check.change}
						<span class="muted">
							(<Amount value={check.change} /> since {check.last_snapshot})</span
						>
					{/if}
				</p>
				{#if check.missing_rates.length > 0}
					<p class="muted">No rate for {check.missing_rates.join(', ')}.</p>
				{/if}
				{#if recorded}
					<p role="status">
						Snapshot recorded for {recorded.date}{#if recorded.net_worth}:
							<Amount value={recorded.net_worth} />{/if}.
						{#if recorded.created}
							<button class="link" type="button" onclick={undo} disabled={busy}>Undo</button>
						{/if}
					</p>
				{:else if check.existing}
					<p role="status">A snapshot for {check.date} is already recorded.</p>
				{:else}
					{#if check.stale.length > 0}
						<p>
							Not updated since the last snapshot{check.last_snapshot
								? ` (${check.last_snapshot})`
								: ''}:
						</p>
						<ul>
							{#each check.stale as account (account.id)}
								<li>
									{account.name}{#if account.number_hint}<span class="muted">{' ending '}{account.number_hint}</span>{/if}{#if account.institution}
										<span class="muted">{' · '}{account.institution}</span>{/if}
									<span class="muted"
										>{account.last_on ? ` last entry ${account.last_on}` : ' no entries yet'}</span
									>
								</li>
							{/each}
						</ul>
					{/if}
					<button class="btn pri" type="button" onclick={record} disabled={busy}
						>{check.stale.length > 0 ? 'Record anyway' : 'Record snapshot'}</button
					>
				{/if}
			{/if}
		</div>
	{/if}
</div>

<style>
	.snap {
		display: contents;
	}
	.panel {
		flex-basis: 100%;
		background: var(--bg);
		color: var(--ink);
		border: 1px solid var(--line);
		border-radius: 10px;
		padding: 12px 16px;
		order: 10;
	}
	.panel p {
		margin: 6px 0;
	}
	.panel ul {
		margin: 4px 0 10px;
		padding-left: 20px;
	}
	.panel :global(.btn.pri) {
		background: var(--accent);
		border-color: var(--accent);
		color: #04140d;
	}
</style>
