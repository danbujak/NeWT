<script lang="ts">
	import { save } from '@tauri-apps/plugin-dialog';
	import { onCurrencyPicked } from './dataChanged.svelte.ts';
	import { untrack } from 'svelte';
	import {
		commands,
		type MarkedUnchanged,
		type RateBox,
		type SnapshotCheck,
		type SnapshotRecorded
	} from './bindings.ts';
	import { screenError } from './api.ts';
	import Amount from './Amount.svelte';

	// Record snapshot (spec 010): a button in the sidebar that opens a panel
	// beside it. The panel asks the core which accounts haven't been updated since the last
	// snapshot and what net worth it would record, then records a check-in
	// for the chosen date. No rules live here: everything shown comes from the
	// core.

	type Props = {
		/** The date the panel starts with; today when left out. */
		date?: string;
		/** The USD to CAD box of the screen it sits on; empty on the dashboard. */
		rate?: RateBox;
		/** Called after a snapshot is recorded or undone. */
		onchange?: () => void;
		/** Account IDs Mark the rest unchanged must leave alone (rows with unsaved typing). */
		skip?: string[];
		/** Called after Mark the rest unchanged and its undo, with the accounts they changed. */
		onmarked?: (date: string, accountIds: string[]) => void;
	};
	const noRate: RateBox = { rate: '', typed: false, source: '', rate_date: '', for_date: '' };
	let { date, rate = noRate, onchange, skip = [], onmarked }: Props = $props();

	let open = $state(false);
	let day = $state('');
	let check = $state<SnapshotCheck | null>(null);
	let recorded = $state<SnapshotRecorded | null>(null);
	let marked = $state<MarkedUnchanged | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	/** Where the PDF was saved, or why it wasn't. */
	let pdf = $state<{ path: string } | { error: string } | null>(null);
	let saving = $state(false);
	/** Counts the checks sent, so an answer to an older date is ignored. */
	let sent = 0;

	/** Asks where to put the snapshot PDF and saves it there. Cancelling the
	 * save window saves nothing. */
	async function savePdf() {
		if (saving) return;
		saving = true;
		pdf = null;
		try {
			const path = await save({
				defaultPath: await commands.snapshotPdfSuggestion(),
				filters: [{ name: 'PDF', extensions: ['pdf'] }]
			});
			if (typeof path === 'string') pdf = { path: await commands.exportSnapshotPdf(path) };
		} catch (e) {
			pdf = { error: screenError(e).message };
		} finally {
			saving = false;
		}
	}

	function toggle() {
		pdf = null;
		if (open) {
			open = false;
			return;
		}
		open = true;
		day = date ?? today();
		recorded = null;
		marked = null;
		refresh();
	}

	/** The computer's own date, as YYYY-MM-DD, like the core's today. */
	function today() {
		const d = new Date();
		const two = (n: number) => String(n).padStart(2, '0');
		return `${d.getFullYear()}-${two(d.getMonth() + 1)}-${two(d.getDate())}`;
	}

	let button = $state<HTMLButtonElement>();

	// Listens on the window: a clicked button doesn't take the focus in WebKit.
	// An Escape something else has used (an Accounts balance box) is left alone.
	function escape(event: KeyboardEvent) {
		if ((!open && !pdf) || event.key !== 'Escape' || event.defaultPrevented) return;
		open = false;
		pdf = null;
		button?.focus();
	}

	async function refresh() {
		const mine = ++sent;
		try {
			const answer = await commands.snapshotCheck(day, $state.snapshot(skip), await commands.dashboardCurrency());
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
		marked = null;
		refresh();
	}

	async function record() {
		busy = true;
		let done = false;
		const asked = day;
		try {
			const answer = await commands.recordSnapshot(asked, $state.snapshot(rate), await commands.dashboardCurrency());
			// The date was changed while this ran: show nothing for the old one.
			if (asked === day) recorded = answer;
			marked = null;
			error = null;
			done = true;
			await refresh();
			onchange?.();
		} catch (e) {
			error = screenError(e).message;
		} finally {
			busy = false;
		}
		// After the snapshot is saved, so cancelling here keeps it.
		if (done) await savePdf();
	}

	// The amounts shown are in the currency picked beside this panel.
	onCurrencyPicked(() => {
		recorded = null;
		marked = null;
		if (open) refresh();
	});

	// The count follows the rows typed into while the panel is open.
	let skipKey = '';
	$effect(() => {
		const key = [...skip].sort().join(',');
		if (key === skipKey) return;
		skipKey = key;
		if (untrack(() => open)) untrack(refresh);
	});

	async function markRest() {
		busy = true;
		const asked = day;
		++sent;
		try {
			const answer = await commands.markUnchanged(asked, $state.snapshot(skip), await commands.dashboardCurrency());
			if (asked === day) {
				check = answer.check;
				marked = answer;
			}
			error = null;
			onmarked?.(asked, answer.account_ids);
			onchange?.();
		} catch (e) {
			error = screenError(e).message;
		} finally {
			busy = false;
		}
	}

	async function undoMarked() {
		if (!marked) return;
		busy = true;
		const asked = day;
		++sent;
		try {
			const ids = marked.account_ids;
			check = await commands.undoMarkUnchanged(
				asked,
				marked.entry_ids,
				$state.snapshot(skip),
				await commands.dashboardCurrency()
			);
			marked = null;
			error = null;
			onmarked?.(asked, ids);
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

<svelte:window onkeydown={escape} />

{#snippet saved()}
	{#if pdf && 'path' in pdf}
		<p class="path" role="status">PDF saved to {pdf.path}</p>
	{:else if pdf}
		<p class="err" role="alert">{pdf.error}</p>
	{/if}
{/snippet}

<div class="snap">
	<div class="row">
		<button
			class="btn pri"
			type="button"
			bind:this={button}
			onclick={toggle}
			aria-expanded={open}
			>Record snapshot</button
		>
		<button
			class="pdf"
			type="button"
			aria-label="Save snapshot PDF"
			title="Save snapshot PDF"
			onclick={savePdf}
			disabled={saving}
		>
			<svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true">
				<path d="M6 3h8l4 4v14H6z M14 3v4h4 M12 11v6 M9.5 14.5 12 17l2.5-2.5" />
			</svg>
			<span>PDF</span>
		</button>
	</div>
	{#if pdf && !open}
		<div class="panel" role="group" aria-label="Snapshot PDF">
			{@render saved()}
			<p><button class="btn" type="button" onclick={() => (pdf = null)}>Close</button></p>
		</div>
	{/if}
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
				{#if pdf}{@render saved()}{/if}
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
					{#if marked}
						<p role="status">
							Marked {marked.account_ids.length}
							{marked.account_ids.length === 1 ? 'account' : 'accounts'} unchanged.
							<button class="link" type="button" onclick={undoMarked} disabled={busy}>Undo</button>
						</p>
					{/if}
					{#if check.stale.length > 0}
						<p>
							Not updated since the last snapshot{check.last_snapshot
								? ` (${check.last_snapshot})`
								: ''}:
						</p>
						<ul>
							{#each check.stale as account (account.id)}
								<li>
									{account.name}{#if account.number_hint}<span class="muted">{' ('}{account.number_hint})</span>{/if}{#if account.institution}
										<span class="muted">{' · '}{account.institution}</span>{/if}
									<span class="muted"
										>{account.last_on ? ` last entry ${account.last_on}` : ' no entries yet'}</span
									>
								</li>
							{/each}
						</ul>
						{#if check.unchanged_count > 0}
							<p>
								<button class="btn" type="button" onclick={markRest} disabled={busy}
									>Mark {check.unchanged_count} unchanged</button
								>
							</p>
							<p class="muted">
								Repeats each last balance, dated {check.date}.
							</p>
						{/if}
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
		/* Beside the 220px sidebar, level with the button. */
		position: fixed;
		left: 228px;
		bottom: 12px;
		width: 360px;
		max-height: calc(100vh - 24px);
		overflow-y: auto;
		box-shadow: 0 8px 30px rgb(0 0 0 / 0.25);
		background: var(--bg);
		color: var(--ink);
		border: 1px solid var(--line);
		border-radius: 10px;
		padding: 12px 16px;
	}
	.panel p {
		margin: 6px 0;
	}
	.panel ul {
		margin: 4px 0 10px;
		padding-left: 20px;
	}
	.row {
		display: flex;
		gap: 6px;
	}
	.row > .btn.pri {
		flex: 1;
	}
	.pdf {
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		width: 40px;
		padding: 2px;
		border: 1px solid #2f4a40;
		border-radius: 8px;
		background: #14261f;
		color: #dfe9e5;
		cursor: pointer;
		font-size: 9px;
		font-weight: 700;
	}
	.pdf svg {
		fill: none;
		stroke: currentColor;
		stroke-width: 1.8;
	}
	.path {
		overflow-wrap: anywhere;
	}
	/* The sidebar button stays solid green on every screen. */
	.row > .btn.pri {
		background: var(--accent);
		border-color: var(--accent);
		color: #04140d;
	}
</style>
