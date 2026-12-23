<script lang="ts">
	import { onMount } from 'svelte';
	import { commands, type GoalItem, type GoalsScreen } from './bindings.ts';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { screenError } from './api.ts';
	import Details from './Details.svelte';
	import BucketsEditor from './BucketsEditor.svelte';
	import GoalTargetsEditor from './GoalTargetsEditor.svelte';

	// The Goals screen (spec 029): each bucket against this year's and next
	// year's targets, and what is in each. The core works out every amount; this
	// screen only shows them.

	let screen = $state<GoalsScreen | null>(null);
	let error = $state<string | null>(null);
	/** Why a move failed, and whether it was made from the banner's list. */
	let moveError = $state<{ text: string; banner: boolean } | null>(null);
	let editing = $state<'buckets' | 'targets' | null>(null);
	/** Counts the loads sent, so an answer to an older request is ignored. */
	let sent = 0;

	onMount(load);
	onDataChanged(load);

	async function load() {
		const mine = ++sent;
		try {
			const next = await commands.goalsScreen();
			if (mine !== sent) return;
			screen = next;
			error = null;
		} catch (e) {
			if (mine !== sent) return;
			screen = null;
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

<div class="top">
	<div>
		<h1>Goals</h1>
		<p class="sub">What you planned for each bucket, against what you have today.</p>
	</div>
	<div class="actions">
		<button class="btn" type="button" onclick={() => (editing = 'buckets')}>Edit buckets</button>
		{#if screen && screen.buckets.length > 0}
			<button class="btn" type="button" onclick={() => (editing = 'targets')}>Edit targets</button>
		{/if}
	</div>
</div>

{#if error}<p class="alert" role="alert">{error}</p>{/if}

{#if screen}
	{#if editing === 'buckets'}
		<BucketsEditor
			buckets={screen.buckets}
			groups={screen.groups}
			rates={screen.rates}
			onchange={load}
			onclose={() => (editing = null)}
		/>
	{:else if editing === 'targets'}
		<GoalTargetsEditor
			buckets={screen.buckets}
			years={screen.years}
			thisYear={screen.this_year}
			onchange={load}
			onclose={() => (editing = null)}
		/>
	{/if}

	{#if screen.missing_rate}
		<p class="alert" role="alert">{screen.missing_rate}</p>
	{:else if screen.buckets.length === 0}
		<div class="card">
			<h2>No buckets yet</h2>
			<p>
				A bucket is a group you set a goal for, such as "Bonds" or "House fund". Each holding or
				account goes in one bucket, and this screen shows what each bucket holds against your goal.
			</p>
			<button class="btn pri" type="button" onclick={() => (editing = 'buckets')}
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
							({screen?.unsorted?.total} {screen?.currency}). They count in net worth, but in no
							bucket.</span
						>
					{/snippet}
					{#snippet actions()}
						<a class="btn pri" href="/goals/sort">Sort holdings</a>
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

		<div class="card">
			<h2>This year and next</h2>
			{#if !screen.has_targets}
				<p class="muted">
					No targets yet.
					<button class="link" type="button" onclick={() => (editing = 'targets')}
						>Set your targets</button
					>
				</p>
			{/if}
			<div class="scroll">
				<table aria-label="Buckets this year and next">
					<thead>
						<tr>
							<th></th>
							<th class="year" colspan="3">{screen.this_year}</th>
							<th class="year next" colspan="2">{screen.next_year}</th>
						</tr>
						<tr>
							<th>Bucket ({screen.currency})</th>
							<th class="n">Target</th>
							<th class="n">Actual today</th>
							<th class="n">Gap</th>
							<th class="n next">Target</th>
							<th class="n">Still to go</th>
						</tr>
					</thead>
					<tbody>
						{#each screen.rows as row, i (i)}
							<tr class={{ tot: row.kind === 'group' || row.kind === 'net_worth' }}>
								<td class={{ indented: row.indented }}
									>{row.label}
									{#if row.share}<span class="muted share"
											>{row.share} of net worth{row.target_share
												? `, target ${row.target_share}`
												: ''}</span
										>{/if}</td
								>
								<td class="n">{row.target}</td>
								<td class={['n', { down: negative(row.amount) }]}>{row.amount}</td>
								<td class={['n', row.gap && (negative(row.gap) ? 'down' : 'up')]}>{row.gap}</td>
								<td class="n next">{row.next_target}</td>
								<td class="n">{row.still_to_go}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</div>

		<div class="card">
			<h2>Yearly income these buckets would pay</h2>
			{#if !screen.has_income_buckets}
				<p class="muted">
					No bucket counts toward retirement income yet.
					<button class="link" type="button" onclick={() => (editing = 'buckets')}
						>Choose which do</button
					>
				</p>
			{/if}
			<div class="scroll">
				<table aria-label="Yearly income">
					<thead>
						<tr>
							<th></th>
							<th class="year" colspan="3">{screen.this_year}</th>
							<th class="year next">{screen.next_year}</th>
						</tr>
						<tr>
							<th>{screen.currency} per year</th>
							<th class="n">Target</th>
							<th class="n">Today</th>
							<th class="n">Gap</th>
							<th class="n next">Target</th>
						</tr>
					</thead>
					<tbody>
						{#each screen.income as row, i (i)}
							<tr class={{ tot: row.total }}>
								<td>{row.label}</td>
								<td class="n">{row.target}</td>
								<td class={['n', { down: negative(row.amount) }]}>{row.amount}</td>
								<td class={['n', row.gap && (negative(row.gap) ? 'down' : 'up')]}>{row.gap}</td>
								<td class="n next">{row.next_target}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		</div>

		{#if screen.past}
			<div class="card">
				<h2>Past years</h2>
				<div class="scroll">
					<table aria-label="Past years">
						<thead>
							<tr>
								<th></th>
								{#each screen.past.years as y, i (y.year)}
									<th class={['year', { next: i > 0 }]} colspan="3"
										>{y.year}<span class="muted source">{y.source}</span></th
									>
								{/each}
							</tr>
							<tr>
								<th>Bucket ({screen.currency})</th>
								{#each screen.past.years as y, i (y.year)}
									<th class={['n', { next: i > 0 }]}>Target</th>
									<th class="n">Actual</th>
									<th class="n">Gap</th>
								{/each}
							</tr>
						</thead>
						<tbody>
							{#each screen.past.rows as row, i (i)}
								<tr class={{ tot: row.kind === 'group' || row.kind === 'net_worth' }}>
									<td class={['name', { indented: row.indented }]}>{row.label}</td>
									{#each row.cells as cell, j (j)}
										<td class={['n', { next: j > 0 }]}>{cell.target}</td>
										<td class={['n', { down: negative(cell.amount) }]}>{cell.amount}</td>
										<td class={['n', cell.gap && (negative(cell.gap) ? 'down' : 'up')]}
											>{cell.gap}</td
										>
									{/each}
								</tr>
							{/each}
						</tbody>
					</table>
				</div>
			</div>
		{/if}

		{#if screen.further.length > 0}
			<div class="card">
				<h2>Further out</h2>
				<table aria-label="Further out">
					<thead>
						<tr>
							<th>Year</th>
							<th class="n">Net worth target ({screen.currency})</th>
							<th class="n">Still to go</th>
						</tr>
					</thead>
					<tbody>
						{#each screen.further as y (y.year)}
							<tr>
								<td>{y.year}</td>
								<td class="n">{y.target}</td>
								<td class="n">{y.still_to_go}</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</div>
		{/if}

		<div class="card">
			<h2>What is in each bucket</h2>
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
		</div>
	{/if}
{:else if !error}
	<p class="muted">Loading…</p>
{/if}

<style>
	.banner {
		background: color-mix(in srgb, #e8a300 16%, transparent);
		border-radius: 12px;
		padding: 12px 18px;
		margin-bottom: 16px;
	}
	.card {
		margin-bottom: 16px;
	}
	tr.tot td {
		background: var(--panel);
		font-weight: 600;
	}
	.scroll {
		overflow-x: auto;
	}
	th.year {
		text-align: center;
	}
	.next {
		border-left: 1px solid var(--line);
	}
	.source {
		display: block;
		font-size: 13px;
		font-weight: 400;
	}
	.name {
		white-space: nowrap;
		position: sticky;
		left: 0;
		background: var(--bg);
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
