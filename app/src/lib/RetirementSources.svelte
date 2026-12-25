<script lang="ts">
	import { holdUnsaved } from './unsaved.svelte.ts';
	import { commands, type RetirementScreen, type SourceKind, type SourcesEdit } from './bindings.ts';
	import { screenError } from './api.ts';

	// The Sources form (spec 031): the sources, which source each asset class is
	// in and which accounts are the home, saved together.

	let {
		screen,
		done
	}: { screen: RetirementScreen; done: () => void | Promise<void> } = $props();

	const kinds: [SourceKind, string][] = [
		['investment', 'Investment'],
		['real_estate', 'Real estate'],
		['residence', 'Residence (the home)']
	];

	// The form starts from the screen once and keeps what is typed.
	// svelte-ignore state_referenced_locally
	let form = $state<SourcesEdit>({
		sources: screen.sources.map((s) => ({
			id: s.id,
			key: s.id,
			name: s.name,
			note: s.note,
			kind: s.kind,
			total_rate: s.total_rate,
			cash_rate: s.cash_rate
		})),
		classes: screen.classes.map((c) => ({ class_id: c.id, source: c.source_id })),
		home: screen.accounts.filter((a) => a.is_home).map((a) => a.id)
	});
	let error = $state<{ field: string; message: string } | null>(null);
	let saving = $state(false);
	holdUnsaved(() => true);
	let added = 0;

	const holders = $derived(form.sources.filter((s) => s.kind !== 'residence'));
	const hasHome = $derived(form.sources.some((s) => s.kind === 'residence'));
	const classes = $derived(new Map(screen.classes.map((c) => [c.id, c])));

	function add() {
		added += 1;
		form.sources.push({
			id: '',
			key: `new-${added}`,
			name: '',
			note: '',
			kind: 'investment',
			total_rate: '',
			cash_rate: ''
		});
	}

	function remove(i: number) {
		const [gone] = form.sources.splice(i, 1);
		for (const c of form.classes) if (c.source === gone.key) c.source = '';
		error = null;
	}

	async function save(event: Event) {
		event.preventDefault();
		saving = true;
		// A class left on a source that is now the home belongs to none.
		const keys = new Set(holders.map((s) => s.key));
		const edit = $state.snapshot(form) as SourcesEdit;
		for (const c of edit.classes) if (!keys.has(c.source)) c.source = '';
		if (!hasHome) edit.home = screen.accounts.filter((a) => a.is_home).map((a) => a.id);
		try {
			await commands.saveRetirementSources(edit);
			await done();
		} catch (e) {
			const { field, message } = screenError(e);
			error = { field: field ?? '', message };
		} finally {
			saving = false;
		}
	}
	const bad = (field: string) => (error?.field === field ? 'true' : undefined);
</script>

<form onsubmit={save} aria-label="Edit sources">
	{#if error}
		<p class="alert" role="alert">{error.message}</p>
	{/if}
	<div class="scroll">
		<table>
			<thead>
				<tr>
					<th>Name</th>
					<th>Note</th>
					<th>Kind</th>
					<th>Total rate %</th>
					<th>Cash rate %</th>
					<th></th>
				</tr>
			</thead>
			<tbody>
				{#each form.sources as source, i (source.key)}
					<tr>
						<td><input type="text" aria-label="Name" bind:value={source.name} /></td>
						<td><input type="text" aria-label="Note" bind:value={source.note} /></td>
						<td>
							<select aria-label="Kind" bind:value={source.kind}>
								{#each kinds as [value, label] (value)}
									<option {value}>{label}</option>
								{/each}
							</select>
						</td>
						<td>
							<input
								class="rate"
								type="text"
								inputmode="decimal"
								aria-label="Total rate"
								aria-invalid={bad(`sources.${i}.total_rate`)}
								bind:value={source.total_rate}
							/>
						</td>
						<td>
							<input
								class="rate"
								type="text"
								inputmode="decimal"
								aria-label="Cash rate"
								aria-invalid={bad(`sources.${i}.cash_rate`)}
								bind:value={source.cash_rate}
							/>
						</td>
						<td><button class="btn danger" type="button" onclick={() => remove(i)}>Delete</button></td>
					</tr>
				{/each}
			</tbody>
		</table>
	</div>
	<p><button class="btn" type="button" onclick={add}>Add source</button></p>

	<div class="places">
		<fieldset>
			<legend>Which source each asset class is in</legend>
			{#each form.classes as place (place.class_id)}
				<label class={['place', { below: classes.get(place.class_id)?.parent }]}>
					<span>{classes.get(place.class_id)?.name}</span>
					<select bind:value={place.source}>
						<option value=""
							>{classes.get(place.class_id)?.parent
								? `Same as ${classes.get(place.class_id)?.parent}`
								: 'None'}</option
						>
						{#each holders as s (s.key)}
							<option value={s.key}>{s.name || 'New source'}</option>
						{/each}
					</select>
				</label>
			{/each}
		</fieldset>
		{#if hasHome}
			<fieldset>
				<legend>Accounts that are the home</legend>
				{#each screen.accounts as account (account.id)}
					<label class="check">
						<input type="checkbox" value={account.id} bind:group={form.home} />
						{account.name}
					</label>
				{/each}
			</fieldset>
		{/if}
	</div>

	<div class="actions">
		<button class="btn pri" type="submit" disabled={saving}>Save</button>
		<button class="btn cancel" type="button" onclick={() => done()}>Cancel</button>
	</div>
</form>

<style>
	input[type='text'] {
		width: 100%;
		min-width: 130px;
	}
	input.rate {
		width: 90px;
		min-width: 90px;
	}
	.places {
		display: flex;
		flex-wrap: wrap;
		gap: 16px;
		margin-bottom: 16px;
	}
	fieldset {
		border: 1px solid var(--line);
		border-radius: 10px;
		min-width: 320px;
	}
	legend {
		font-size: 13px;
		color: var(--ink2);
	}
	.place {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: 16px;
		margin: 6px 0;
	}
	.place.below span {
		padding-left: 16px;
	}
	.place select {
		min-width: 180px;
	}
</style>
