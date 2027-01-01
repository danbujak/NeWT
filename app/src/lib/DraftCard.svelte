<script lang="ts">
	import { goto } from '$app/navigation';
	import { commands, type DraftCard, type DraftRow } from './bindings.ts';
	import { screenError } from './api.ts';
	import { dataChanged } from './dataChanged.svelte.ts';
	import { draftEdit } from './draftEdit.svelte.ts';
	import { closePane, type DraftChoices } from './assistant.svelte.ts';

	// The review card for entries the chat drafted (spec 039). Only the OK
	// button saves; the core works out every figure shown here.

	let {
		card,
		choices,
		onchange
	}: {
		card: DraftCard;
		/** What the user ticked and picked, owned by the chat so it stays. */
		choices: DraftChoices;
		onchange: (card: DraftCard) => void;
	} = $props();

	let error = $state('');
	let busy = $state(false);

	const open = $derived(card.state === 'open');
	const ticked = (row: DraftRow, i: number) => !row.blocked && !choices.unticked[i];
	const classOf = (row: number, line: DraftRow['lines'][number]) =>
		choices.classes[`${row}:${line.position}`] ?? line.class_id ?? '';
	const ready = $derived(
		card.rows.some(ticked) &&
			card.rows.every(
				(row, i) =>
					!ticked(row, i) ||
					row.lines.every(
						(l) =>
							(l.status !== 'new' || !!classOf(i, l)) &&
							(l.status !== 'choose' || !!choices.picks[`${i}:${l.position}`])
					)
			)
	);

	async function run(action: () => Promise<DraftCard>) {
		if (busy) return;
		busy = true;
		error = '';
		try {
			onchange(await action());
		} catch (e) {
			error = screenError(e).message;
		} finally {
			dataChanged();
			busy = false;
		}
	}

	const ok = () =>
		run(() =>
			commands.assistantSaveDrafts(
				card.id,
				card.rows.flatMap((row, i) =>
					ticked(row, i)
						? [
								{
									row: i,
									lines: row.lines
										.filter((l) => l.status === 'new' || l.status === 'choose')
										.map((l) => ({
											position: l.position,
											security_id: choices.picks[`${i}:${l.position}`] ?? '',
											class_id: l.status === 'new' ? classOf(i, l) : ''
										}))
								}
							]
						: []
				)
			)
		);

	const undo = () => run(() => commands.assistantUndoDrafts(card.id));

	async function edit(row: DraftRow, i: number) {
		error = '';
		try {
			const draft = await commands.assistantDraftForm(card.id, i);
			// Saved from the form, so OK here must not save it again.
			choices.unticked[i] = true;
			draftEdit.pending = { accountId: row.account_id, draft };
			// In a narrow window the pane would lie over the form.
			if (window.innerWidth < 1280) closePane();
			await goto(`/accounts/${row.account_id}`);
		} catch (e) {
			error = screenError(e).message;
		}
	}

	const money = (a: { text: string; currency: string }) => `${a.text} ${a.currency}`;
	const sum = (list: DraftRow['current']) => list.map(money).join(' + ');
</script>

<section class="card drafts" aria-label="Drafted entries">
	{#each card.rows as row, i (i)}
		<div class="row">
			<label class="who">
				{#if open}
					<input
						type="checkbox"
						checked={ticked(row, i)}
						disabled={!!row.blocked || busy}
						onchange={(e) => (choices.unticked[i] = !e.currentTarget.checked)}
					/>
				{/if}
				<b>{row.account_name}</b>
				<span class="muted">{row.date}</span>
			</label>
			{#if row.date_missing}<p class="muted">No date on the statement</p>{/if}
			<dl>
				<dt>Now</dt>
				<dd>
					{#if row.current.length}{sum(row.current)}
						<span class="muted">({row.current_date})</span>{:else}–{/if}
				</dd>
				<dt>Draft</dt>
				<dd><b>{sum(row.drafted)}</b></dd>
				{#if row.change}
					<dt>Change</dt>
					<dd>{money(row.change)}</dd>
				{/if}
			</dl>
			{#if row.replaces.length}
				<p class="warn">Replaces the entry of this date ({sum(row.replaces)})</p>
			{/if}
			{#if row.holdings}
				<ul>
					{#each row.lines as line (line.position)}
						<li>
							<span>{#if line.status === 'new'}<b>New:&nbsp;</b>{/if}{line.label}</span>
							<span class="value">{line.value ? money(line.value) : ''}</span>
							{#if line.cost}<span class="muted">cost {money(line.cost)}</span>{/if}
							{#if line.status === 'new' && open}
								<select
									aria-label="Class for {line.label}"
									value={classOf(i, line)}
									onchange={(e) =>
										(choices.classes[`${i}:${line.position}`] = e.currentTarget.value)}
								>
									<option value="">Pick a class…</option>
									{#each card.class_choices as c (c.value)}
										<option value={c.value}>{c.label}</option>
									{/each}
								</select>
							{:else if line.status === 'choose' && open}
								<select
									aria-label="Which security is {line.label}"
									bind:value={choices.picks[`${i}:${line.position}`]}
								>
									<option value={undefined}>Choose…</option>
									{#each line.candidates as c (c.id)}
										<option value={c.id}>{c.label}</option>
									{/each}
								</select>
							{/if}
						</li>
					{/each}
					{#each row.removed as r, n (n)}
						<li class="warn">
							<span>Removes {r.label}</span>
							<span class="value">{r.value ? money(r.value) : ''}</span>
						</li>
					{/each}
				</ul>
				{#if row.note}<p class="muted">{row.note}</p>{/if}
			{/if}
			{#if row.blocked}<p class="warn">{row.blocked}</p>{/if}
			{#if open}
				<button
					class="link"
					type="button"
					aria-label="Edit {row.account_name}, {row.date}"
					onclick={() => edit(row, i)}>Edit</button
				>
			{/if}
		</div>
	{/each}

	{#each card.notes as note, n (n)}<p class="warn" role="status">{note}</p>{/each}
	{#if error}<p class="err" role="alert">{error}</p>{/if}
	{#if open}
		<button class="btn pri" type="button" disabled={!ready || busy} onclick={ok}>OK</button>
	{:else if card.state === 'saved'}
		<p role="status">
			Saved · <button class="link" type="button" disabled={busy} onclick={undo}>Undo</button>
		</p>
	{:else}
		<p role="status">Undone</p>
	{/if}
</section>

<style>
	.drafts {
		margin: 8px 0;
		padding: 10px 12px;
		font-size: 14px;
	}
	.row {
		padding-bottom: 8px;
		margin-bottom: 8px;
		border-bottom: 1px solid var(--line);
	}
	.who {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
		align-items: center;
	}
	.who .muted {
		margin-left: auto;
	}
	dl {
		display: grid;
		grid-template-columns: auto 1fr;
		gap: 2px 10px;
		margin: 6px 0;
		font-variant-numeric: tabular-nums;
	}
	dt {
		color: var(--ink2);
	}
	dd {
		margin: 0;
		text-align: right;
	}
	ul {
		list-style: none;
		margin: 6px 0;
		padding: 6px 0 0 10px;
		border-left: 2px solid var(--line);
		font-size: 13px;
	}
	li {
		display: flex;
		flex-wrap: wrap;
		justify-content: space-between;
		gap: 2px 8px;
		margin-bottom: 3px;
	}
	li select {
		width: 100%;
	}
	.value {
		margin-left: auto;
		font-variant-numeric: tabular-nums;
	}
	.warn {
		color: var(--down);
	}
	p {
		margin: 4px 0;
	}
</style>
