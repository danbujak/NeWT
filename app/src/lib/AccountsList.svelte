<script lang="ts">
	import { commands, type AccountsOverview, type Grouping } from './bindings.ts';
	import { DISPLAY_CURRENCY, screenError, typeColor } from './api.ts';
	import Amount from './Amount.svelte';

	// The accounts list (spec 007): every account grouped by type, institution
	// or account group, with section subtotals. The second level (institution
	// or type) is a column on each row, not a separator row.
	// The grouping, sorting and totals all come from the core.

	const groupings: { value: Grouping; label: string }[] = [
		{ value: 'type_institution', label: 'Type, then institution' },
		{ value: 'institution_type', label: 'Institution, then type' },
		{ value: 'group', label: 'Account group' }
	];

	let grouping = $state<Grouping>('type_institution');
	let showClosed = $state(false);
	let overview = $state<AccountsOverview | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		load(grouping, showClosed);
	});

	async function load(g: Grouping, closed: boolean) {
		try {
			const result = await commands.accountsOverview(DISPLAY_CURRENCY, g, closed);
			// Ignore an answer for settings that changed while it was coming.
			if (g === grouping && closed === showClosed) {
				overview = result;
				error = null;
			}
		} catch (e) {
			if (g === grouping && closed === showClosed) error = screenError(e).message;
		}
	}

	const isEmpty = $derived(overview !== null && overview.sections.length === 0);
</script>

<div class="top">
	<div>
		<h1>Accounts</h1>
		{#if overview}
			<p class="sub">
				{overview.open_count}
				{overview.open_count === 1 ? 'open account' : 'open accounts'}.
				Net worth <Amount value={overview.net_worth} />.
			</p>
		{/if}
	</div>
	<div class="actions">
		<a class="btn" href="/groups">Manage groups</a>
		<a class="btn" href="/accounts/new">Add account</a>
		<a class="btn pri" href="/update-all">Update all</a>
	</div>
</div>

{#if error}
	<p class="alert" role="alert">{error}</p>
{/if}

{#if overview}
	<div class="top">
		<div class="actions">
			<span class="muted">Group by</span>
			<div class="seg" role="group" aria-label="Group by">
				{#each groupings as g (g.value)}
					<button
						type="button"
						aria-pressed={grouping === g.value}
						onclick={() => (grouping = g.value)}>{g.label}</button
					>
				{/each}
			</div>
		</div>
		<label class="actions"><input type="checkbox" bind:checked={showClosed} /> Show closed</label>
	</div>

	{#if overview.missing_rates.length > 0}
		<p class="note" role="status">
			No stored FX rate on or before {overview.as_of} for {overview.missing_rates.join(', ')}, so
			shares in {overview.display_currency} and net worth can't be worked out. NeWT never guesses a
			rate.
		</p>
	{/if}

	{#if isEmpty}
		<div class="card">
			<p>No accounts yet. Add one, or import your spreadsheet with <code>newt import</code>.</p>
		</div>
	{:else}
		<div class="card">
			<div class="scroll">
				<table>
					<thead>
						<tr>
							<th>Account</th>
							{#if grouping === 'type_institution'}<th>Institution</th>{/if}
							{#if grouping === 'institution_type'}<th>Type</th>{/if}
							<th>{grouping === 'group' ? 'Type' : 'Tax treatment'}</th>
							<th>Currency</th>
							<th class="n">Yours</th>
							<th class="n">Balance</th>
							<th class="n">Your share ({overview.display_currency})</th>
							<th class="nowrap">Updated</th>
						</tr>
					</thead>
					<tbody>
						{#each overview.sections as section, s (s)}
							<tr class="grp" style:--c={typeColor(section.type_name)}>
								<td colspan={grouping === 'group' ? 5 : 6}>{section.title}</td>
								<td class="n"><Amount value={section.total} empty="" /></td>
								<td></td>
							</tr>
							{#each section.subsections as sub, i (sub.title ?? i)}
								{#each sub.accounts as a (a.id)}
									<tr class={{ closed: a.closed_on }}>
										<td class="ind">
											<a href="/accounts/{a.id}"><b>{a.name}</b></a>
											{#if a.number_hint}<span class="muted"> ({a.number_hint})</span>{/if}
											{#if grouping === 'group' && a.institution}<span class="muted">
													· {a.institution}</span
												>{/if}
											{#if a.closed_on}<span class="muted"> closed {a.closed_on}</span>{/if}
										</td>
										{#if grouping === 'type_institution'}<td>{a.institution ?? ''}</td>{/if}
										{#if grouping === 'institution_type'}<td>{a.type_name}</td>{/if}
										<td>{grouping === 'group' ? a.type_name : (a.tax_treatment ?? '')}</td>
										<td>{a.currency}</td>
										<td class="n">{a.ownership_percent}%</td>
										<td class="n">
											{#if a.closed_on}
												&nbsp;
											{:else if !a.has_entries}
												<span class="muted"
													>{a.first_entry_on ? `First entry ${a.first_entry_on}` : 'No entries yet'}</span
												>
											{:else}
												<Amount value={a.balance} />
											{/if}
										</td>
										<td class="n">
											{#if !a.closed_on && a.has_entries}<Amount value={a.share} />{/if}
										</td>
										<td class="muted nowrap">{a.updated_on ?? ''}</td>
									</tr>
								{/each}
							{/each}
						{/each}
					</tbody>
				</table>
			</div>
			<p class="muted">
				Debts show as negative. Balance is in the account's own currency; your share applies
				ownership and the latest stored exchange rate.
			</p>
		</div>
	{/if}
{:else if !error}
	<p class="muted">Loading…</p>
{/if}
