<script lang="ts">
	import { holdUnsaved } from './unsaved.svelte.ts';
	import Details from './Details.svelte';
	import { onMount } from 'svelte';
	import { commands, type SortItem, type SortScreen } from './bindings.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { screenError } from './api.ts';
	import BucketsEditor from './BucketsEditor.svelte';

	// Sort holdings (spec 029): copy a prompt into your own AI chat, paste its
	// answer, check the dropdowns and save. The core writes the prompt and
	// reads the answer; this screen only holds what is typed and chosen.

	let { ondone }: { ondone: () => void } = $props();

	let screen = $state<SortScreen | null>(null);
	let error = $state<string | null>(null);
	let editing = $state(false);
	let text = $state('');
	/** The bucket picked for each item, and why the answer didn't fill one. */
	let picks = $state<Record<string, string>>({});
	let notes = $state<Record<string, string>>({});
	let answerError = $state('');
	let problems = $state<string[]>([]);
	let saveError = $state('');
	/** The prompt, shown for copying by hand when the clipboard is blocked. */
	let promptByHand = $state(false);
	let copied = $state(false);
	let busy = $state(false);
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	onMount(load);
	onDataChanged(load);

	const key = (i: { kind: string; id: string }) => `${i.kind}:${i.id}`;

	async function load() {
		const mine = ++sent;
		try {
			const next = await commands.sortScreen();
			if (mine !== sent) return;
			// A changed list makes the copied prompt and the read answer out of date.
			if (next.prompt !== screen?.prompt) {
				copied = false;
				promptByHand = false;
				notes = {};
				problems = [];
				answered = false;
			}
			// A deleted bucket can't stay picked.
			for (const [item, bucket] of Object.entries(picks)) {
				if (!next.buckets.some((b) => b.id === bucket)) delete picks[item];
			}
			screen = next;
			error = null;
		} catch (e) {
			if (mine !== sent) return;
			screen = null;
			error = screenError(e).message;
		}
	}

	async function copyPrompt() {
		if (!screen) return;
		try {
			await navigator.clipboard.writeText(screen.prompt);
			copied = true;
			promptByHand = false;
		} catch {
			copied = false;
			promptByHand = true;
		}
	}

	async function read() {
		if (busy) return;
		busy = true;
		answerError = '';
		problems = [];
		notes = {};
		answered = false;
		try {
			const reading = await commands.readSortAnswer(text);
			answerError = reading.error ?? '';
			problems = reading.problems;
			if (!reading.error) {
				answered = true;
				const said = new Map(reading.answers.map((a) => [key(a), a]));
				for (const item of screen?.items ?? []) {
					const k = key(item);
					const answer = said.get(k);
					if (answer) {
						// A line with a problem leaves what was picked by hand.
						if (answer.bucket_id) picks[k] = answer.bucket_id;
						notes[k] = answer.note;
					} else {
						notes[k] = 'Not in the answer.';
					}
				}
			}
		} catch (e) {
			answerError = screenError(e).message;
		} finally {
			busy = false;
		}
	}

	const chosen = $derived((screen?.items ?? []).filter((i) => picks[key(i)]));
	/** What Save would leave unsorted, and why. */
	const left = $derived((screen?.items ?? []).filter((i) => !picks[key(i)]));
	/** Whether the answer in hand has been read against this list. */
	let answered = $state(false);
	holdUnsaved(() => text.trim() !== '' || answered);

	async function save() {
		if (busy || chosen.length === 0) return;
		busy = true;
		saveError = '';
		try {
			await commands.saveSorting(
				chosen.map((i) => ({ kind: i.kind, id: i.id, bucket_id: picks[key(i)] }))
			);
			ondone();
		} catch (e) {
			saveError = screenError(e).message;
			await load();
		} finally {
			busy = false;
		}
	}

	const label = (i: SortItem) => `${i.label}${i.detail ? ` (${i.detail})` : ''}`;
</script>

<div class="top">
	<div>
		<h1>Sort holdings into buckets</h1>
		{#if screen && !screen.missing_rate}
			<p class="sub">
				{screen.items.length}
				{screen.items.length === 1 ? 'item needs' : 'items need'} a bucket
			</p>
		{/if}
	</div>
	<div class="actions"><a class="btn" href="/targets?open=milestones">Back to Targets</a></div>
</div>

{#if error}<p class="alert" role="alert">{error}</p>{/if}

{#if screen}
	{#if editing}
		<BucketsEditor
			buckets={screen.buckets}
			groups={screen.groups}
			rates={screen.rates}
			onchange={load}
			onclose={() => (editing = false)}
		/>
	{/if}

	{#if screen.missing_rate}
		<p class="alert" role="alert">{screen.missing_rate}</p>
	{:else}
		<div class="card">
			<h2>Your buckets</h2>
			{#if screen.buckets.length === 0}
				<p>No buckets yet.</p>
			{:else}
				<table aria-label="Your buckets">
					<thead>
						<tr><th>Bucket</th><th>Group</th><th>What belongs in it</th></tr>
					</thead>
					<tbody>
						{#each screen.buckets as b (b.id)}
							<tr><td>{b.name}</td><td>{b.group}</td><td>{b.description}</td></tr>
						{/each}
					</tbody>
				</table>
			{/if}
			<div class="row">
				<button class="btn" type="button" onclick={() => (editing = true)}>Edit buckets</button>
			</div>
		</div>

		{#if screen.items.length === 0}
			<div class="card"><p>Everything is sorted.</p></div>
		{:else}
			{#if screen.prompt}
				<div class="card">
					<h2>1. Copy the prompt into your own AI chat</h2>
					<pre>{screen.prompt}</pre>
					<p class="muted">No amounts or account numbers. NeWT sends nothing.</p>
					<Details>
						The prompt describes your buckets and what needs sorting, with no amounts, units,
						ownership or account numbers.
					</Details>
					{#if promptByHand}
						<label class="f"
							>Copy this prompt by hand
							<textarea
								rows="6"
								readonly
								value={screen.prompt}
								onfocus={(e) => e.currentTarget.select()}
							></textarea>
						</label>
					{/if}
					<button class="btn pri" type="button" onclick={copyPrompt}
						>{copied ? 'Prompt copied' : 'Copy prompt'}</button
					>
				</div>

				<div class="card">
					<h2>2. Paste its answer</h2>
					<textarea rows="6" bind:value={text} aria-label="Pasted answer"></textarea>
					{#if answerError}<p class="err" role="alert">{answerError}</p>{/if}
					{#each problems as p, i (i)}<p class="err" role="alert">{p}</p>{/each}
					<div class="row">
						<button class="btn" type="button" disabled={busy || !text.trim()} onclick={read}
							>Convert</button
						>
					</div>
					{#if answered}
						<p role="status">
							{chosen.length} of {screen.items.length} have a bucket.
							{#if left.length > 0}{left.length}
								{left.length === 1 ? 'does' : 'do'} not; see why above Save.{/if}
							Nothing is saved until you press Save.
						</p>
					{/if}
				</div>
			{/if}

			<div class="card">
				<h2>3. Check and save</h2>
				<table aria-label="Check and save">
					<thead>
						<tr><th>Holding or account</th><th>Account</th><th>Bucket</th></tr>
					</thead>
					<tbody>
						{#each screen.items as item (key(item))}
							<tr>
								<td
									>{item.label}
									{#if item.detail}<span class="muted detail">{item.detail}</span>{/if}</td
								>
								<td>{item.accounts}</td>
								<td>
									<select
										aria-label={`Bucket for ${label(item)}`}
										value={picks[key(item)] ?? ''}
										onchange={(e) => {
											picks[key(item)] = e.currentTarget.value;
											notes[key(item)] = '';
										}}
									>
										<option value="">No bucket</option>
										{#each screen.buckets as b (b.id)}
											<option value={b.id} selected={b.id === picks[key(item)]}>{b.name}</option>
										{/each}
									</select>
									{#if notes[key(item)]}<span class="muted detail">{notes[key(item)]}</span>{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
				{#if left.length > 0}
					<div class="left">
						<b
							>{left.length} of {screen.items.length}
							{left.length === 1 ? 'has' : 'have'} no bucket and will stay unsorted:</b
						>
						<ul aria-label="Left unsorted">
							{#each left as item (key(item))}
								<li>{label(item)}: {notes[key(item)] || 'No bucket picked.'}</li>
							{/each}
						</ul>
					</div>
				{/if}
				{#if saveError}<p class="err" role="alert">{saveError}</p>{/if}
				<div class="row">
					<button class="btn pri" type="button" disabled={busy || chosen.length === 0} onclick={save}
						>Save</button
					>
					<a class="btn cancel" href="/targets?open=milestones">Cancel</a>
				</div>
			</div>
		{/if}
	{/if}
{:else if !error}
	<p class="muted">Loading…</p>
{/if}

<style>
	.card {
		margin-bottom: 16px;
	}
	pre {
		max-height: 260px;
		overflow: auto;
		white-space: pre-wrap;
		background: var(--panel);
		border-radius: 8px;
		padding: 12px 14px;
		font-size: 13px;
	}
	textarea {
		width: 100%;
		box-sizing: border-box;
		font-family: monospace;
	}
	.row {
		display: flex;
		gap: 8px;
		margin-top: 10px;
	}
	a.btn {
		text-decoration: none;
	}
	.left {
		background: color-mix(in srgb, #e8a300 16%, transparent);
		border-radius: 8px;
		padding: 10px 14px;
		margin-top: 10px;
	}
	.left ul {
		margin: 6px 0 0;
		padding-left: 20px;
	}
	.detail {
		margin-left: 8px;
		font-size: 13px;
	}
</style>
