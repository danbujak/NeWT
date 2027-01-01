<script lang="ts">
	import { onMount, untrack } from 'svelte';
	import Details from './Details.svelte';
	import {
		commands,
		type HoldingInput,
		type PasteApplied,
		type PasteReview
	} from './bindings.ts';
	import { fieldErrors } from './api.ts';

	// Paste holdings (spec 020): the owner pastes the JSON their own LLM made
	// from a statement. The core reads it, matches it and creates any new
	// security; this panel only holds the typed text and the choices the owner
	// makes in the review, and shows what the core returned.

	let {
		accountId,
		current,
		date,
		showTotal = false,
		initial = '',
		onfilled,
		oncancel
	}: {
		accountId: string;
		/** The form's holding lines now, so the review can say what goes. */
		current: HoldingInput[];
		/** The date of the entry or screen being filled. */
		date: string;
		/** Whether the screen has a Statement total the paste fills in (the entry form). */
		showTotal?: boolean;
		/** Text to start with and read at once, such as a chat draft. */
		initial?: string;
		onfilled: (applied: PasteApplied) => void;
		oncancel: () => void;
	} = $props();

	let text = $state(untrack(() => initial));
	onMount(() => {
		if (initial) void read();
	});
	let review = $state<PasteReview | null>(null);
	let error = $state('');
	let busy = $state(false);
	/** The class picked for each new line, and the security for each choose line. */
	let classes = $state<Record<number, string>>({});
	let picks = $state<Record<number, string>>({});
	/** The prompt, shown for copying by hand when the clipboard is blocked. */
	let promptText = $state('');
	let copied = $state(false);

	async function copyPrompt() {
		error = '';
		const prompt = await commands.holdingsPastePrompt();
		try {
			await navigator.clipboard.writeText(prompt);
			copied = true;
			promptText = '';
		} catch {
			copied = false;
			promptText = prompt;
		}
	}

	async function read() {
		if (busy) return;
		busy = true;
		error = '';
		try {
			const r = await commands.readPastedHoldings(
				accountId,
				text,
				$state.snapshot(current),
				date
			);
			classes = {};
			picks = {};
			for (const l of r.lines) {
				if (l.status === 'new' && l.class_id) classes[l.position] = l.class_id;
			}
			review = r;
			if (r.problems.length > 0) {
				error = r.problems[0];
				review = null;
			}
		} catch (e) {
			error = fieldErrors(e)[''] ?? Object.values(fieldErrors(e))[0];
		} finally {
			busy = false;
		}
	}

	const ready = $derived(
		review !== null &&
			review.can_fill &&
			review.lines.every(
				(l) =>
					(l.status !== 'new' || !!classes[l.position]) &&
					(l.status !== 'choose' || !!picks[l.position])
			)
	);

	async function fill() {
		if (!review || !ready || busy) return;
		busy = true;
		error = '';
		try {
			const applied = await commands.applyPastedHoldings(accountId, {
				text,
				choices: review.lines
					.filter((l) => l.status === 'new' || l.status === 'choose')
					.map((l) => ({
						position: l.position,
						security_id: picks[l.position] ?? '',
						class_id: classes[l.position] ?? ''
					}))
			});
			onfilled(applied);
		} catch (e) {
			error = Object.values(fieldErrors(e))[0];
		} finally {
			busy = false;
		}
	}

	const statusText = (s: string) =>
		({ matched: 'Matched', new: 'New', choose: 'Choose', problem: 'Problem' })[s] ?? s;
</script>

<div class="paste" role="group" aria-label="Paste holdings">
	{#if !review}
		<label class="f"
			>Paste the JSON your LLM gave you
			<textarea rows="8" bind:value={text} aria-label="Pasted holdings"></textarea>
		</label>
		<Details>
			Paste the prompt into your LLM, then your statement under it, then paste its answer here.
		</Details>
		{#if promptText}
			<label class="f"
				>Copy this prompt by hand
				<textarea
					rows="6"
					readonly
					value={promptText}
					onfocus={(e) => e.currentTarget.select()}
				></textarea>
			</label>
		{/if}
		{#if error}<p class="err" role="alert">{error}</p>{/if}
		<div class="actions">
			<button class="btn" type="button" onclick={copyPrompt}
				>{copied ? 'Prompt copied' : 'Copy the prompt'}</button
			>
			<button class="btn pri" type="button" disabled={busy || !text.trim()} onclick={read}
				>Convert</button
			>
			<button class="btn cancel" type="button" onclick={oncancel}>Cancel</button>
		</div>
	{:else}
		<table>
			<thead>
				<tr><th>Security</th><th>Value</th><th>Units</th><th>Cost</th><th>Class</th><th>Status</th></tr>
			</thead>
			<tbody>
				{#each review.lines as line (line.position)}
					<tr>
						<td>
							{#if line.status === 'new'}<b>New:</b>{/if}
							{line.label}
							{#if line.status === 'choose'}
								<select
									aria-label="Which security is line {line.position}"
									bind:value={picks[line.position]}
								>
									<option value="">Choose…</option>
									{#each line.candidates as c (c.id)}
										<option value={c.id}>{c.label}</option>
									{/each}
								</select>
							{/if}
						</td>
						<td>{line.value ? `${line.value.text} ${line.value.currency}` : ''}</td>
						<td>{line.units ?? ''}</td>
						<td>{line.cost ? `${line.cost.text} ${line.cost.currency}` : ''}</td>
						<td>
							{#if line.status === 'new'}
								<select
									aria-label="Class for line {line.position}"
									bind:value={classes[line.position]}
								>
									<option value="">Pick a class…</option>
									{#each review.class_choices as c (c.value)}
										<option value={c.value}>{c.label}</option>
									{/each}
								</select>
							{:else}
								{line.class_label}
							{/if}
						</td>
						<td>
							{statusText(line.status)}
							{#if line.message}<span class={line.status === 'problem' ? 'err' : 'muted'}
									>{line.message}</span
								>{/if}
						</td>
					</tr>
				{/each}
			</tbody>
		</table>
		{#each review.removed as r, i (i)}
			<p class="muted">
				Not in the paste: {r.label}{r.value ? ` (${r.value.text} ${r.value.currency})` : ''} will be
				removed
			</p>
		{/each}
		{#if review.as_of_note}<p class="muted">{review.as_of_note}</p>{/if}
		{#if showTotal && review.statement_total}
			<p class="muted">
				Statement total {review.statement_total.text}
				{review.statement_total.currency} will be filled in.
			</p>
		{/if}
		{#if showTotal && review.statement_total_note}<p class="muted">{review.statement_total_note}</p>{/if}
		{#if review.lines.some((l) => l.status === 'new')}
			<p class="muted">New securities are added on Accept.</p>
		{/if}
		{#if error}<p class="err" role="alert">{error}</p>{/if}
		<div class="actions">
			<button class="btn pri" type="button" disabled={!ready || busy} onclick={fill}
				>Accept</button
			>
			<button class="btn" type="button" onclick={() => (review = null)}>Back</button>
			<button class="btn cancel" type="button" onclick={oncancel}>Cancel</button>
		</div>
	{/if}
</div>

<style>
	.paste {
		border: 1px solid var(--line);
		border-radius: 8px;
		padding: 12px;
		margin: 8px 0;
	}
	.paste textarea {
		width: 100%;
		font-family: monospace;
	}
	.actions {
		display: flex;
		gap: 8px;
		margin-top: 8px;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		margin-bottom: 8px;
	}
	th,
	td {
		text-align: left;
		padding: 4px 8px;
		vertical-align: top;
	}
</style>
