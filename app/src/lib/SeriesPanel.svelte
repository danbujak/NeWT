<script lang="ts">
	import { holdUnsaved } from './unsaved.svelte.ts';
	import type { Snippet } from 'svelte';
	import { commands, type SeriesCard, type SeriesInput } from './bindings.ts';
	import { screenError } from './api.ts';
	import { holdCurrency } from './currencyHold.svelte.ts';

	// Series typed by hand and plotted beside net worth (spec 033): the
	// switches above the chart and a table of points below it.

	type Props = {
		series: SeriesCard[];
		currency: string;
		/** Reloads the screen after a write. */
		changed: () => Promise<void>;
		/** The chart, drawn between the switches and the tables. */
		children: Snippet;
	};
	let { series, currency, changed, children }: Props = $props();

	/** The open form: a new series, or one being edited. */
	let form = $state<SeriesInput | null>(null);
	/** The form as it was opened, so untouched values are kept as stored. */
	let opened: SeriesInput = { id: '', name: '', points: [] };
	let failed = $state<{ field?: string | null; message: string } | null>(null);
	let deleting = $state<string | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	holdUnsaved(() => form !== null);

	holdCurrency(() => form !== null);

	const blank = () => ({ id: '', date: '', value: '' });

	function open(input: SeriesInput) {
		opened = input;
		form = { ...input, points: input.points.map((p) => ({ ...p })) };
		failed = null;
		deleting = null;
	}

	const add = () => open({ id: '', name: '', points: [blank()] });

	function close() {
		form = null;
		failed = null;
	}

	/** Runs one write and reloads; `false` when it was refused. */
	async function write(run: () => Promise<unknown>): Promise<boolean> {
		if (busy) return false;
		busy = true;
		try {
			await run();
			error = null;
			await changed();
			return true;
		} catch (e) {
			const { field, message } = screenError(e);
			if (form) failed = { field, message };
			else error = message;
			return false;
		} finally {
			busy = false;
		}
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (!form) return;
		const typed = $state.snapshot(form);
		if (await write(() => commands.saveSeries(typed, $state.snapshot(opened), currency))) close();
	}

	async function remove(id: string) {
		if (await write(() => commands.deleteSeries(id))) deleting = null;
	}

	const invalid = (field: string) => (failed?.field === field ? 'true' : undefined);
	const dot = (color: number) => `var(--s-type-${color})`;
</script>

{#snippet editor()}
	{#if form}
		<form class="editor" onsubmit={save} aria-label={form.id ? 'Edit series' : 'New series'}>
			<label>
				Name
				<input type="text" bind:value={form.name} aria-invalid={invalid('name')} />
			</label>
			{#each form.points as point, i (i)}
				<div class="point">
					<label>
						Date
						<input type="date" bind:value={point.date} aria-invalid={invalid(`points.${i}.date`)} />
					</label>
					<label>
						Value ({currency})
						<span class="money">
							<input
								type="text"
								inputmode="decimal"
								bind:value={point.value}
								aria-invalid={invalid(`points.${i}.value`)}
							/>
						</span>
					</label>
					<button
						class="btn"
						type="button"
						aria-label={`Remove point ${i + 1}`}
						onclick={() => form?.points.splice(i, 1)}>Remove</button
					>
				</div>
			{/each}
			{#if failed}<p class="err" role="alert">{failed.message}</p>{/if}
			<div class="actions">
				<button class="btn" type="button" onclick={() => form?.points.push(blank())}
					>+ Add point</button
				>
				<button class="btn pri" type="submit" disabled={busy}>Save</button>
				<button class="btn cancel" type="button" onclick={close}>Cancel</button>
			</div>
		</form>
	{/if}
{/snippet}

{#if error}<p class="alert" role="alert">{error}</p>{/if}

<div class="bar" role="group" aria-label="Your series">
	{#if series.length > 0}
		<strong>Your series</strong>
		{#each series as s (s.id)}
			<button
				class={['chip', { on: s.shown }]}
				type="button"
				aria-pressed={s.shown}
				disabled={form?.id === s.id}
				style:--dot={dot(s.color)}
				onclick={() => write(() => commands.showSeries(s.id, !s.shown))}
				><i aria-hidden="true"></i>{s.name}</button
			>
		{/each}
	{/if}
	<button class="btn" type="button" disabled={form !== null} onclick={add}>+ New series</button>
</div>

{#if form && !form.id}{@render editor()}{/if}

{@render children()}

{#each series.filter((s) => s.shown) as s (s.id)}
	<section aria-label={s.name}>
		<div class="head">
			<h2>{s.name}</h2>
			{#if form?.id !== s.id}
				<div class="actions">
					<button class="btn" type="button" disabled={form !== null} onclick={() => open(s.form)}>Edit points</button
					>
					<button class="btn danger" type="button" onclick={() => (deleting = s.id)}>Delete series</button>
				</div>
			{/if}
		</div>
		{#if deleting === s.id}
			<div class="confirm">
				<span>Delete this series and its points?</span>
				<button class="btn danger" type="button" onclick={() => remove(s.id)}>Delete</button>
				<button class="btn cancel" type="button" onclick={() => (deleting = null)}>Cancel</button>
			</div>
		{/if}
		{#if form?.id === s.id}
			{@render editor()}
		{:else if s.rows.length === 0}
			<p class="muted">No points yet.</p>
		{:else}
			<table>
				<thead>
					<tr><th>Date</th><th class="num">Value</th></tr>
				</thead>
				<tbody>
					{#each s.rows as row (row.date)}
						<tr>
							<td>{row.date}</td>
							<td class="num">{row.value ? `${row.value.text} ${row.value.currency}` : '—'}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		{/if}
	</section>
{/each}

<style>
	.bar,
	.head,
	.confirm,
	.point {
		display: flex;
		flex-wrap: wrap;
		gap: 10px;
		align-items: center;
	}
	.bar {
		margin-bottom: 12px;
	}
	.chip {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		min-height: 44px;
		padding: 0 18px;
		border: 2px solid var(--line);
		border-radius: 22px;
		background: var(--bg);
		cursor: pointer;
		font-size: 16px;
	}
	.chip i {
		width: 12px;
		height: 12px;
		border-radius: 50%;
		background: var(--line);
	}
	.chip.on {
		border-color: var(--dot);
		background: var(--panel);
	}
	.chip.on i {
		background: var(--dot);
	}
	.editor {
		display: flex;
		flex-direction: column;
		gap: 12px;
		align-items: flex-start;
		background: var(--panel);
		border-radius: 12px;
		padding: 16px 18px;
		margin-bottom: 14px;
	}
	.editor label {
		display: flex;
		flex-direction: column;
		font-size: 13px;
		color: var(--ink2);
	}
	.editor input {
		width: 180px;
		font-size: 16px;
		color: var(--ink);
	}
	.point {
		align-items: flex-end;
	}
	/* The empty alternative keeps the sign out of the field's name. */
	.money {
		position: relative;
		display: flex;
		align-items: center;
	}
	.money::before {
		content: '$';
		content: '$' / '';
		position: absolute;
		left: 10px;
		pointer-events: none;
		font-size: 16px;
		color: var(--ink);
	}
	.money input {
		padding-left: 24px;
	}
	.err {
		color: var(--down);
		margin: 0;
	}
	section {
		max-width: 520px;
		margin-bottom: 24px;
	}
	.head {
		justify-content: space-between;
		margin-bottom: 8px;
	}
	th.num,
	td.num {
		text-align: right;
	}
	.head h2 {
		margin: 0;
	}
	.confirm {
		margin-bottom: 10px;
	}
</style>
