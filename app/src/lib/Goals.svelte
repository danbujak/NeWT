<script lang="ts">
	import Details from './Details.svelte';
	import { onMount, untrack } from 'svelte';
	import { commands, type GoalItem, type GoalsScreen } from './bindings.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { screenError } from './api.ts';
	import BucketsEditor from './BucketsEditor.svelte';
	import GoalsTable from './GoalsTable.svelte';

	// The Milestones section of Targets (spec 029): every milestone in one
	// table, and what is in each bucket. The core works out every amount; this screen only shows them.

	/** Whether the section starts open. */
	let { open: startOpen = false }: { open?: boolean } = $props();
	let open = $state(untrack(() => startOpen));

	let screen = $state<GoalsScreen | null>(null);
	let error = $state<string | null>(null);
	/** Why a move failed, and whether it was made from the banner's list. */
	let moveError = $state<{ text: string; banner: boolean } | null>(null);
	let editingBuckets = $state(false);
	let editingGoals = $state(false);
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	onMount(load);
	onDataChanged(load);

	async function load() {
		const mine = ++sent;
		try {
			const next = await commands.goalsScreen();
			if (mine !== sent) return;
			// A table being edited stays up, so nothing typed is lost.
			if (editingGoals && next.missing_rate) {
				error = next.missing_rate;
				return;
			}
			screen = next;
			error = null;
		} catch (e) {
			if (mine !== sent) return;
			if (!editingGoals) screen = null;
			error = screenError(e).message;
		}
	}

	async function move(item: GoalItem, event: Event, banner = false) {
		const select = event.currentTarget as HTMLSelectElement;
		const bucket = select.value;
		try {
			await commands.setItemBucket(item.kind, item.id, bucket);
			moveError = null;
		} catch (e) {
			moveError = { text: screenError(e).message, banner };
			// Show the bucket it is still in.
			select.value = item.bucket_id;
		}
		await load();
	}

	const negative = (text: string) => text.startsWith('-');

	/** Whether the banner lists what is in no bucket. */
	let details = $state(false);
	const unsortedItems = $derived((screen?.items ?? []).filter((i) => !i.bucket_id));

	/** The closed section's line: the next milestone, and what needs sorting. */
	const next = $derived.by(() => {
		const s = screen;
		if (!s) return '';
		// The columns run from the newest date to the oldest.
		const at = s.columns.findLastIndex((c) => c.kind === 'future');
		const worth = s.rows.find((r) => r.kind === 'net_worth')?.cells[at]?.target;
		const parts = [];
		if (at >= 0) {
			parts.push(`Next: ${s.columns[at].date}${worth ? `, net worth ${worth}` : ''}`);
		}
		const n = s.unsorted?.count;
		if (n) parts.push(`${n} ${n === 1 ? 'item' : 'items'} not in a bucket yet`);
		return parts.join(' · ');
	});

	const label = (i: GoalItem) => `${i.label}${i.detail ? ` (${i.detail})` : ''}`;

	/** The items under each bucket's name, unsorted first. */
	const inBuckets = $derived.by(() => {
		const s = screen;
		if (!s) return [];
		const sections = [{ id: '', name: 'Not in a bucket yet' }, ...s.buckets].map((b) => ({
			id: b.id,
			name: b.name,
			items: s.items.filter((i) => i.bucket_id === b.id)
		}));
		return sections.filter((x) => x.items.length > 0);
	});
</script>

<section class="card section" aria-label="Milestones">
<div class="head">
	<button
		class="title"
		type="button"
		aria-expanded={open}
		disabled={editingGoals || editingBuckets}
		onclick={() => (open = !open)}
		><span aria-hidden="true">{open ? '▾' : '▸'}</span><span
			>Milestones<small>Dated goals with targets by asset class</small></span
		></button
	>
	<span class="muted">{next}</span>
	{#if open && screen}
		<div class="actions">
			<button
				class="btn"
				type="button"
				disabled={editingGoals}
				onclick={() => (editingBuckets = true)}>Edit buckets</button
			>
		</div>
	{/if}
</div>

{#if error}<p class="alert" role="alert">{error}</p>{/if}

{#if open}
{#if screen}
	{#if editingBuckets}
		<BucketsEditor
			buckets={screen.buckets}
			groups={screen.groups}
			rates={screen.rates}
			onchange={load}
			onclose={() => (editingBuckets = false)}
		/>
	{/if}

	{#if screen.missing_rate}
		<p class="alert" role="alert">{screen.missing_rate}</p>
	{:else if screen.buckets.length === 0}
		<div class="card">
			<h2>No buckets yet</h2>
			<Details>
				A bucket is a group you set a goal for, such as "Bonds" or "House fund". Each holding or
				account goes in one bucket, and this screen shows what each bucket holds against your goal.
			</Details>
			<button class="btn pri" type="button" onclick={() => (editingBuckets = true)}
				>Edit buckets</button
			>
		</div>
	{:else}
		{#if screen.unsorted}
			<div class="banner">
				<Details bind:open={details}>
					{#snippet summary()}
						<span role="status"
							><b
								>{screen?.unsorted?.count}
								{screen?.unsorted?.count === 1 ? 'item is' : 'items are'} not in a bucket yet</b
							>
							({screen?.unsorted?.total} {screen?.currency}).</span
						>
					{/snippet}
					{#snippet actions()}
						<a class="btn pri" href="/targets/sort">Sort holdings</a>
					{/snippet}
					{#if moveError?.banner}<p class="err" role="alert">{moveError.text}</p>{/if}
					<div class="scroll">
						<table aria-label="Not in a bucket yet">
							<thead>
								<tr>
									<th>Holding or account</th>
									<th>Account</th>
									<th class="n">{screen?.currency}</th>
									<th>Bucket</th>
								</tr>
							</thead>
							<tbody>
								{#each unsortedItems as item (item.kind + item.id)}
									<tr>
										<td
											>{item.label}
											{#if item.detail}<span class="muted share">{item.detail}</span>{/if}</td
										>
										<td>{item.accounts}</td>
										<td class={['n', { down: negative(item.amount) }]}>{item.amount}</td>
										<td>
											<select
												aria-label={`Sort ${label(item)}`}
												value=""
												onchange={(e) => move(item, e, true)}
											>
												<option value="">No bucket</option>
												{#each screen?.buckets as b (b.id)}
													<option value={b.id}>{b.name}</option>
												{/each}
											</select>
										</td>
									</tr>
								{/each}
							</tbody>
						</table>
					</div>
				</Details>
			</div>
		{/if}

		<GoalsTable
			{screen}
			onchange={load}
			locked={editingBuckets}
			bind:editing={editingGoals}
		/>
		{#if !screen.has_income_buckets}
			<p class="muted">
				No income buckets.
				<button
					class="link"
					type="button"
					disabled={editingGoals}
					onclick={() => (editingBuckets = true)}>Choose buckets</button
				>
			</p>
		{/if}

		<details class="card contents">
			<summary><h2>What is in each bucket</h2></summary>
			{#if moveError && !moveError.banner}<p class="err" role="alert">{moveError.text}</p>{/if}
			{#if inBuckets.length === 0}
				<p class="muted">Nothing has a value today.</p>
			{:else}
				<table aria-label="What is in each bucket">
					<thead>
						<tr><th>Holding or account</th><th class="n">{screen.currency}</th><th>Bucket</th></tr>
					</thead>
					<tbody>
						{#each inBuckets as section (section.id)}
							<tr class="tot"><td colspan="3">{section.name}</td></tr>
							{#each section.items as item (item.kind + item.id)}
								<tr>
									<td class="indented"
										>{item.label}
										{#if item.detail}<span class="muted share">{item.detail}</span>{/if}</td
									>
									<td class={['n', { down: negative(item.amount) }]}>{item.amount}</td>
									<td>
										<select
											aria-label={`Bucket for ${label(item)}`}
											value={item.bucket_id}
											onchange={(e) => move(item, e)}
										>
											<option value="">No bucket</option>
											{#each screen.buckets as b (b.id)}
												<option value={b.id} selected={b.id === item.bucket_id}>{b.name}</option>
											{/each}
										</select>
									</td>
								</tr>
							{/each}
						{/each}
					</tbody>
				</table>
			{/if}
		</details>
	{/if}
{:else if !error}
	<p class="muted">Loading…</p>
{/if}
{/if}
</section>

<style>
	.banner {
		background: color-mix(in srgb, #e8a300 16%, transparent);
		border-radius: 12px;
		padding: 12px 18px;
		margin-bottom: 16px;
	}
	.card {
		margin-bottom: 12px;
	}
	.head {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: 16px;
	}
	.head .actions {
		margin-left: auto;
	}
	.head:not(:last-child) {
		margin-bottom: 12px;
	}
	.title {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		min-width: 220px;
		border: 0;
		background: none;
		padding: 0;
		font-size: 19px;
		font-weight: 700;
		text-align: left;
		cursor: pointer;
	}
	.title small {
		display: block;
		font-size: 13px;
		font-weight: 400;
		color: var(--ink2);
	}
	.contents summary {
		cursor: pointer;
	}
	.contents summary h2 {
		display: inline;
		margin-left: 4px;
	}
	.contents[open] summary {
		margin-bottom: 12px;
	}
	tr.tot td {
		background: var(--panel);
		font-weight: 600;
	}
	.scroll {
		overflow-x: auto;
	}
	.indented {
		padding-left: 24px;
	}
	.share {
		margin-left: 8px;
		font-size: 13px;
		font-weight: 400;
	}
</style>
