<script lang="ts">
	import { holdUnsaved } from './unsaved.svelte.ts';
	import Details from './Details.svelte';
	import { onDataChanged } from './dataChanged.svelte.ts';
	import { commands, type ClassRow, type SecuritiesScreen, type SecurityRow } from './bindings.ts';
	import { fieldErrors, screenError } from './api.ts';

	// The Securities and asset classes screen (spec 019). Rules live in the
	// core; this shows what it returns and sends what was typed.

	type SecurityForm = {
		id: string;
		kind: string;
		symbol: string;
		exchange: string;
		name: string;
		currency: string;
		class_id: string;
		notes: string;
	};
	type Errors = Record<string, string>;

	let screen = $state<SecuritiesScreen | null>(null);
	let loadError = $state<string | null>(null);
	/** The row being edited anywhere on the screen, or null. */
	let editing = $state<string | null>(null);
	let classError = $state<string | null>(null);
	let securityError = $state<string | null>(null);
	let confirming = $state<string | null>(null);
	let busy = $state(false);

	let addClass = $state({ id: '', name: '', parent_id: '' });
	let addClassErrors = $state<Errors>({});
	let editClass = $state({ id: '', name: '', parent_id: '' });
	let editClassErrors = $state<Errors>({});

	const blankSecurity = (): SecurityForm => ({
		id: '',
		kind: 'invested',
		symbol: '',
		exchange: '',
		name: '',
		currency: '',
		class_id: '',
		notes: ''
	});
	let addSecurity = $state<SecurityForm>(blankSecurity());
	let addSecurityErrors = $state<Errors>({});
	let editSecurity = $state<SecurityForm>(blankSecurity());
	let editSecurityErrors = $state<Errors>({});
	holdUnsaved(() => editing !== null || addClass.name !== '' || addSecurity.name !== '' || addSecurity.symbol !== '');

	load();

	onDataChanged(load);

	async function load() {
		try {
			screen = await commands.securitiesScreen();
			loadError = null;
		} catch (e) {
			loadError = screenError(e).message;
		}
	}

	/** Runs a write once at a time, then reloads. */
	async function once(action: () => Promise<void>) {
		if (busy) return;
		busy = true;
		try {
			await action();
		} finally {
			busy = false;
		}
	}

	/** The class a cash kind starts on: the choice labelled Cash. */
	const cashClass = $derived(screen?.cash_class_id ?? '');

	function kindChanged(form: SecurityForm) {
		if (form.kind !== 'invested' && form.class_id === '') form.class_id = cashClass;
		if (form.kind === 'invested' && form.class_id === cashClass) form.class_id = '';
	}

	async function runCard(setError: (m: string | null) => void, write: () => Promise<unknown>) {
		await once(async () => {
			try {
				await write();
				setError(null);
			} catch (e) {
				setError(screenError(e).message);
			}
			await load();
		});
	}

	async function submitAddClass(event: SubmitEvent) {
		event.preventDefault();
		await once(async () => {
			try {
				await commands.saveAssetClass($state.snapshot(addClass));
				addClass = { id: '', name: '', parent_id: '' };
				addClassErrors = {};
				classError = null;
				await load();
			} catch (e) {
				addClassErrors = fieldErrors(e);
			}
		});
	}

	function startEditClass(row: ClassRow) {
		editClass = { id: row.id, name: row.name, parent_id: row.parent_id };
		editClassErrors = {};
		confirming = null;
		editing = row.id;
	}

	async function submitEditClass(event: SubmitEvent) {
		event.preventDefault();
		await once(async () => {
			try {
				const id = editClass.id;
				await commands.saveAssetClass($state.snapshot(editClass));
				if (editing === id) editing = null;
				classError = null;
				await load();
			} catch (e) {
				editClassErrors = fieldErrors(e);
			}
		});
	}

	function securityInput(form: SecurityForm) {
		return $state.snapshot(form);
	}

	async function submitAddSecurity(event: SubmitEvent) {
		event.preventDefault();
		await once(async () => {
			try {
				await commands.saveSecurity(securityInput(addSecurity));
				addSecurity = blankSecurity();
				addSecurityErrors = {};
				securityError = null;
				await load();
			} catch (e) {
				addSecurityErrors = fieldErrors(e);
			}
		});
	}

	function startEditSecurity(row: SecurityRow) {
		editSecurity = {
			id: row.id,
			kind: row.kind,
			symbol: row.symbol,
			exchange: row.exchange,
			name: row.name,
			currency: row.currency,
			class_id: row.class_id,
			notes: row.notes
		};
		editSecurityErrors = {};
		confirming = null;
		editing = row.id;
	}

	async function submitEditSecurity(event: SubmitEvent) {
		event.preventDefault();
		await once(async () => {
			try {
				const id = editSecurity.id;
				await commands.saveSecurity(securityInput(editSecurity));
				if (editing === id) editing = null;
				securityError = null;
				await load();
			} catch (e) {
				editSecurityErrors = fieldErrors(e);
			}
		});
	}

	const parentChoices = $derived(screen?.parent_choices ?? []);
</script>

{#snippet securityFields(form: SecurityForm, errs: Errors, locked: SecurityRow | null)}
	<div class="field">
		{#if locked}
			<span class="f"
				>Kind <b>{locked.kind_label}</b>
				<span class="muted">{locked.locked_note}</span>
			</span>
		{:else}
			<label class="f"
				>Kind
				<select bind:value={form.kind} onchange={() => kindChanged(form)}>
					{#each screen?.kinds ?? [] as k (k.value)}
						<option value={k.value}>{k.label}</option>
					{/each}
				</select>
			</label>
		{/if}
		{#if errs.kind}<span class="err" role="alert">{errs.kind}</span>{/if}
	</div>
	{#if form.kind !== 'currency'}
		<div class="field">
			<label class="f"
				>Symbol (optional)
				<input
					type="text"
					bind:value={form.symbol}
					aria-invalid={errs.symbol ? 'true' : undefined}
				/>
			</label>
			{#if errs.symbol}<span class="err" role="alert">{errs.symbol}</span>{/if}
		</div>
		<label class="f"
			>Exchange (optional)
			<input type="text" bind:value={form.exchange} />
		</label>
	{/if}
	<div class="field">
		<label class="f"
			>Name
			<input type="text" bind:value={form.name} aria-invalid={errs.name ? 'true' : undefined} />
		</label>
		{#if errs.name}<span class="err" role="alert">{errs.name}</span>{/if}
	</div>
	<div class="field">
		{#if locked}
			<span class="f">Currency <b>{locked.currency}</b></span>
		{:else}
			<label class="f"
				>Currency
				<input
					type="text"
					list="security-currencies"
					bind:value={form.currency}
					aria-invalid={errs.currency ? 'true' : undefined}
				/>
			</label>
		{/if}
		{#if errs.currency}<span class="err" role="alert">{errs.currency}</span>{/if}
	</div>
	<div class="field">
		<label class="f"
			>Class
			<select bind:value={form.class_id} aria-invalid={errs.class ? 'true' : undefined}>
				<option value="">Pick a class…</option>
				{#each screen?.class_choices ?? [] as c (c.value)}
					<option value={c.value}>{c.label}</option>
				{/each}
			</select>
		</label>
		{#if errs.class}<span class="err" role="alert">{errs.class}</span>{/if}
	</div>
	<label class="f wide"
		>Notes (optional)
		<input type="text" bind:value={form.notes} />
	</label>
	{#if errs['']}<p class="err wide" role="alert">{errs['']}</p>{/if}
{/snippet}

<p class="muted"><a href="/settings">Settings</a> / Securities and asset classes</p>
<h1>Securities and asset classes</h1>
<Details>
	Asset classes are the groups your net worth is split into. A security is something an account
	holds, such as a fund, a stock or cash in one currency, and each belongs to one class.
</Details>

{#if loadError}<p class="alert" role="alert">{loadError}</p>{/if}

{#if screen}
	<datalist id="security-currencies"><option value="CAD"></option><option value="USD"></option></datalist>

	<div class="card">
		<h2>Asset classes</h2>
		{#if classError}<p class="alert" role="alert">{classError}</p>{/if}
		<table>
			<thead>
				<tr><th>Name</th><th>Used by</th><th></th></tr>
			</thead>
			<tbody>
				{#each screen.classes as row (row.id)}
					{#if editing === row.id}
						<tr>
							<td colspan="3">
								<form class="form" onsubmit={submitEditClass} aria-label="Edit class">
									<div class="field">
										<label class="f"
											>Name
											<input
												type="text"
												bind:value={editClass.name}
												aria-invalid={editClassErrors.name ? 'true' : undefined}
											/>
										</label>
										{#if editClassErrors.name}<span class="err" role="alert"
												>{editClassErrors.name}</span
											>{/if}
									</div>
									<div class="field">
										<label class="f"
											>Under
											<select bind:value={editClass.parent_id}>
												<option value="">Top level</option>
												{#if !row.has_children}
													{#each parentChoices.filter((p) => p.value !== row.id) as p (p.value)}
														<option value={p.value}>{p.label}</option>
													{/each}
												{/if}
											</select>
										</label>
										{#if row.has_children}
											<span class="muted">Has classes below it, so it stays top level.</span>
										{/if}
										{#if editClassErrors.parent}<span class="err" role="alert"
												>{editClassErrors.parent}</span
											>{/if}
									</div>
									{#if editClassErrors['']}<p class="err wide" role="alert">{editClassErrors['']}</p>{/if}
									<div class="actions">
										<button class="btn pri" type="submit" disabled={busy}>Save</button>
										<button class="btn cancel" type="button" onclick={() => (editing = null)}>Cancel</button>
									</div>
								</form>
							</td>
						</tr>
					{:else}
						<tr>
							<td style="padding-left: {row.depth * 24 + 8}px"><b>{row.name}</b></td>
							<td>{row.used_by}</td>
							<td style="white-space: nowrap">
								{#if confirming === row.id}
									<span class="confirm">
										Delete {row.name}?
										<button
											class="btn danger"
											type="button"
											onclick={async () => {
												confirming = null;
												await runCard(
													(m) => (classError = m),
													() => commands.deleteAssetClass(row.id)
												);
											}}>Delete</button
										>
										<button class="btn cancel" type="button" onclick={() => (confirming = null)}
											>Cancel</button
										>
									</span>
								{:else}
									<button
										class="link"
										type="button"
										disabled={row.first || busy}
										aria-label="Move {row.name} up"
										onclick={() =>
											runCard((m) => (classError = m), () => commands.moveAssetClass(row.id, 'up'))}
										>Up</button
									>
									<button
										class="link"
										type="button"
										disabled={row.last || busy}
										aria-label="Move {row.name} down"
										onclick={() =>
											runCard((m) => (classError = m), () => commands.moveAssetClass(row.id, 'down'))}
										>Down</button
									>
									<button
										class="link"
										type="button"
										aria-label="Edit {row.name}"
										onclick={() => startEditClass(row)}>Edit</button
									>
									<button
										class="link"
										type="button"
										aria-label="Delete {row.name}"
										onclick={() => (confirming = row.id)}>Delete</button
									>
								{/if}
							</td>
						</tr>
					{/if}
				{/each}
			</tbody>
		</table>

		<h3>Add a class</h3>
		<form class="form" onsubmit={submitAddClass} aria-label="Add a class">
			<div class="field">
				<label class="f"
					>Name
					<input
						type="text"
						bind:value={addClass.name}
						aria-invalid={addClassErrors.name ? 'true' : undefined}
					/>
				</label>
				{#if addClassErrors.name}<span class="err" role="alert">{addClassErrors.name}</span>{/if}
			</div>
			<div class="field">
				<label class="f"
					>Under
					<select bind:value={addClass.parent_id}>
						<option value="">Top level</option>
						{#each parentChoices as p (p.value)}
							<option value={p.value}>{p.label}</option>
						{/each}
					</select>
				</label>
				{#if addClassErrors.parent}<span class="err" role="alert">{addClassErrors.parent}</span>{/if}
			</div>
			{#if addClassErrors['']}<p class="err wide" role="alert">{addClassErrors['']}</p>{/if}
			<div class="actions">
				<button class="btn pri" type="submit" disabled={busy}>Add class</button>
			</div>
		</form>
	</div>

	<div class="card">
		<h2>Securities</h2>
		{#if securityError}<p class="alert" role="alert">{securityError}</p>{/if}
		<table>
			<thead>
				<tr>
					<th>Symbol</th><th>Name</th><th>Kind</th><th>Currency</th><th>Class</th>
					<th class="n">Holdings</th><th></th>
				</tr>
			</thead>
			<tbody>
				{#each screen.securities as row (row.id)}
					{#if editing === row.id}
						<tr>
							<td colspan="7">
								<form class="form" onsubmit={submitEditSecurity} aria-label="Edit security">
									{@render securityFields(editSecurity, editSecurityErrors, row.locked ? row : null)}
									<div class="actions">
										<button class="btn pri" type="submit" disabled={busy}>Save</button>
										<button class="btn cancel" type="button" onclick={() => (editing = null)}>Cancel</button>
									</div>
								</form>
							</td>
						</tr>
					{:else}
						<tr>
							<td
								>{row.symbol
									? row.exchange
										? `${row.symbol} · ${row.exchange}`
										: row.symbol
									: 'none'}</td
							>
							<td><b>{row.name}</b></td>
							<td>{row.kind_label}</td>
							<td>{row.currency}</td>
							<td>{row.class_label}</td>
							<td class="n">{row.holding_count === 0 ? 'None' : row.holding_count}</td>
							<td style="white-space: nowrap">
								{#if confirming === row.id}
									<span class="confirm">
										Delete {row.name}?
										<button
											class="btn danger"
											type="button"
											onclick={async () => {
												confirming = null;
												await runCard(
													(m) => (securityError = m),
													() => commands.deleteSecurity(row.id)
												);
											}}>Delete</button
										>
										<button class="btn cancel" type="button" onclick={() => (confirming = null)}
											>Cancel</button
										>
									</span>
								{:else}
									<button
										class="link"
										type="button"
										aria-label="Edit {row.name}"
										onclick={() => startEditSecurity(row)}>Edit</button
									>
									<button
										class="link"
										type="button"
										aria-label="Delete {row.name}"
										onclick={() => (confirming = row.id)}>Delete</button
									>
								{/if}
							</td>
						</tr>
					{/if}
				{/each}
			</tbody>
		</table>
		{#if screen.securities.length === 0}<p class="muted">None yet.</p>{/if}

		<h3>Add a security</h3>
		<form class="form" onsubmit={submitAddSecurity} aria-label="Add a security">
			{@render securityFields(addSecurity, addSecurityErrors, null)}
			<div class="actions">
				<button class="btn pri" type="submit" disabled={busy}>Add security</button>
			</div>
		</form>
		<p class="muted">
			Cash securities are added automatically.
		</p>
	</div>
{/if}
