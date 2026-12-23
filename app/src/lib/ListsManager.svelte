<script lang="ts">
	import Details from './Details.svelte';
	import { commands, type ListsScreen } from './bindings.ts';
	import { screenError, setTypeColours, typeColor } from './api.ts';
	import ListCard, { type ListField, type ListRow } from './ListCard.svelte';

	// The Lists screen (spec 013): edit the account type and tax treatment
	// lists. Rules live in the core; this shows what it returns.

	let screen = $state<ListsScreen | null>(null);
	let loadError = $state<string | null>(null);
	let editing = $state<string | null>(null);
	let typeError = $state<string | null>(null);
	let taxError = $state<string | null>(null);

	load();

	async function load() {
		try {
			const lists = await commands.listsScreen();
			setTypeColours(await commands.typeColours());
			screen = lists;
			loadError = null;
		} catch (e) {
			loadError = screenError(e).message;
		}
	}

	const typeRows = $derived<ListRow[]>(
		(screen?.types ?? []).map((t) => ({
			...t,
			swatch: typeColor(t.name),
			values: {
				category: t.category,
				default_part_kind: t.default_part_kind,
				default_class_id: t.default_class_id
			}
		}))
	);
	const taxRows = $derived<ListRow[]>(
		(screen?.tax_treatments ?? []).map((t) => ({ ...t, values: { tax_class: t.tax_class } }))
	);
	const typeFields = $derived<ListField[]>([
		{
			key: 'category',
			label: 'Category',
			choices: screen?.categories ?? [],
			initial: 'asset',
			lockedHint: "Used by accounts: can't switch asset/liability."
		},
		{
			key: 'default_part_kind',
			label: 'Default part',
			choices: screen?.part_kinds ?? [],
			initial: 'other'
		},
		{
			key: 'default_class_id',
			label: 'Default class',
			choices: [{ value: '', label: 'None' }, ...(screen?.class_choices ?? [])],
			initial: ''
		}
	]);
	const taxFields = $derived<ListField[]>([
		{
			key: 'tax_class',
			label: 'Tax class',
			choices: screen?.tax_classes ?? [],
			initial: 'taxable'
		}
	]);

	/** Runs a write, shows a whole-card error, and reloads. */
	async function run(setError: (m: string | null) => void, write: () => Promise<unknown>) {
		try {
			await write();
			setError(null);
		} catch (e) {
			setError(screenError(e).message);
		}
		await load();
	}
</script>

<p class="muted"><a href="/settings">Settings</a> / Lists</p>
<h1>Account types and tax treatments</h1>
<p class="sub">Choices on the account form, in list order.</p>
<p class="muted">Renaming or deleting? Update your import map too.</p>
<Details>
	The spreadsheet import map refers to types and tax treatments by name, so update it if you import
	again. Accounts and charts are listed in the order shown here.
</Details>

{#if loadError}<p class="alert" role="alert">{loadError}</p>{/if}

{#if screen}
	<ListCard
		title="Account types"
		noun="type"
		addTitle="Add a type"
		addButton="Add type"
		rows={typeRows}
		fields={typeFields}
		error={typeError}
		{editing}
		note="An account with no class of its own counts in its type's default class, or as Unclassified if there is none."
		onedit={(id) => (editing = id)}
		onsave={async (input) => {
			await commands.saveAccountType({
				id: input.id,
				name: input.name,
				category: input.category,
				default_part_kind: input.default_part_kind,
				default_class_id: input.default_class_id
			});
			typeError = null;
			await load();
		}}
		ondelete={(id) => run((m) => (typeError = m), () => commands.deleteAccountType(id))}
		onmove={(id, direction) =>
			run((m) => (typeError = m), () => commands.moveAccountType(id, direction))}
	/>

	<ListCard
		title="Tax treatments"
		noun="tax treatment"
		addTitle="Add a tax treatment"
		addButton="Add tax treatment"
		rows={taxRows}
		fields={taxFields}
		error={taxError}
		{editing}
		note="Tax class groups treatments across countries for planning, for example a TFSA and a Roth IRA are both tax free."
		onedit={(id) => (editing = id)}
		onsave={async (input) => {
			await commands.saveTaxTreatment({
				id: input.id,
				name: input.name,
				tax_class: input.tax_class
			});
			taxError = null;
			await load();
		}}
		ondelete={(id) => run((m) => (taxError = m), () => commands.deleteTaxTreatment(id))}
		onmove={(id, direction) =>
			run((m) => (taxError = m), () => commands.moveTaxTreatment(id, direction))}
	/>
{/if}
