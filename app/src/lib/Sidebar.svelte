<script lang="ts">
	import { commands } from './bindings.ts';
	import { database } from './databaseInfo.svelte.ts';
	import { screenError } from './api.ts';
	import CurrencySwitch from './CurrencySwitch.svelte';
	import RecordSnapshot from './RecordSnapshot.svelte';
	import { updateMode } from './updateMode.svelte.ts';
	import { dataChanged, openEntryForm } from './dataChanged.svelte.ts';

	// The fixed sidebar from the mockups. `path` is the current URL path, so
	// the matching item is highlighted.
	let { path }: { path: string } = $props();

	let closeError = $state<string | null>(null);

	/** Closes the open database; the start screen shows. */
	async function closeDatabase() {
		closeError = null;
		try {
			await commands.closeDatabase();
			window.location.assign('/');
		} catch (e) {
			closeError = screenError(e).message;
		}
	}
	const onDashboard = $derived(path.startsWith('/dashboard'));
	const onAccounts = $derived(path.startsWith('/accounts') || path.startsWith('/groups'));
	const onAllocation = $derived(path.startsWith('/allocation'));
	const onGoals = $derived(path.startsWith('/goals'));
	const onProjection = $derived(path.startsWith('/projection'));
	const onRetirement = $derived(path.startsWith('/retirement'));
	const onSnapshots = $derived(path.startsWith('/snapshots'));
	const onHistory = $derived(path.startsWith('/history'));
	const onSettings = $derived(path.startsWith('/settings'));

	// Accounts with an amount typed on the Accounts list and not accepted:
	// Mark the rest unchanged leaves them alone (spec 026).
	// So is an account whose entry form is open.
	const skip = $derived([
		...Object.entries(updateMode.typed)
			.filter(([id, t]) => !updateMode.closed[id] && t.value.trim() !== t.base)
			.map(([id]) => id),
		...(openEntryForm.accountId ? [openEntryForm.accountId] : [])
	]);
</script>

<nav aria-label="Main">
	<div class="logo">Ne<span>W</span>T</div>
	{#if database.info?.open}
		<div class="dbname" aria-label="Open database" title={database.info.path}>
			{database.info.name}
		</div>
		<button class="close" type="button" onclick={closeDatabase}>Close database</button>
		{#if closeError}<p class="closeerr" role="alert">{closeError}</p>{/if}
	{/if}
	<a
		class={["item", { on: onDashboard }]}
		href="/dashboard"
		aria-current={onDashboard ? 'page' : undefined}>Dashboard</a
	>
	<a class={["item", { on: onAccounts }]} href="/accounts" aria-current={onAccounts ? 'page' : undefined}
		>Accounts</a
	>
	<a
		class={["item", { on: onAllocation }]}
		href="/allocation"
		aria-current={onAllocation ? 'page' : undefined}>Allocation</a
	>
	<a class={["item", { on: onGoals }]} href="/goals" aria-current={onGoals ? 'page' : undefined}
		>Goals</a
	>
	<a
		class={["item", { on: onProjection }]}
		href="/projection"
		aria-current={onProjection ? 'page' : undefined}>Projection</a
	>
	<a
		class={["item", { on: onRetirement }]}
		href="/retirement"
		aria-current={onRetirement ? 'page' : undefined}>Retirement</a
	>
	<a
		class={["item", { on: onSnapshots }]}
		href="/snapshots"
		aria-current={onSnapshots ? 'page' : undefined}>Snapshots</a
	>
	<a
		class={["item", { on: onHistory }]}
		href="/history"
		aria-current={onHistory ? 'page' : undefined}>History</a
	>
	<div class="snapshot">
		<!-- Keyed so that going to another screen closes the panel. -->
		{#key path}
			<RecordSnapshot {skip} onchange={dataChanged} />
		{/key}
	</div>
	<div class="foot">
		{#if database.info?.open}
			<CurrencySwitch place={`${path} ${database.info.name}`} />
		{/if}
		<a
			class={["gear", { on: onSettings }]}
			href="/settings"
			aria-label="Settings"
			title="Settings"
			aria-current={onSettings ? 'page' : undefined}
		>
			<svg viewBox="0 0 24 24" aria-hidden="true">
				<circle cx="12" cy="12" r="3" />
				<path
					d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"
				/>
			</svg>
		</a>
	</div>
</nav>

<style>
	nav {
		background: var(--side);
		color: var(--sideink);
		padding: 20px 14px;
		display: flex;
		flex-direction: column;
		gap: 4px;
		position: sticky;
		top: 0;
		/* The Record snapshot panel opens over the screen beside it. */
		z-index: 10;
		height: 100vh;
	}
	.logo {
		font-weight: 800;
		font-size: 26px;
		letter-spacing: -0.02em;
		padding: 0 10px 18px;
		color: #fff;
	}
	.logo span {
		color: var(--accent);
	}
	.dbname {
		padding: 0 12px 14px;
		font-size: 14px;
		font-weight: 600;
		color: #fff;
		overflow-wrap: anywhere;
	}
	.close {
		margin: -8px 12px 14px;
		align-self: flex-start;
		background: none;
		border: 0;
		padding: 0;
		color: #8fa79a;
		font-size: 13px;
		text-decoration: underline;
		cursor: pointer;
	}
	.closeerr {
		margin: 0 12px 10px;
		font-size: 13px;
		color: #ffb4b4;
	}
	.item {
		color: var(--sideink);
		text-decoration: none;
		padding: 10px 12px;
		border-radius: 8px;
		display: block;
		min-height: 44px;
	}
	a.item:hover {
		background: #0f2a1e;
	}
	.item.on {
		background: var(--accent);
		color: #04140d;
		font-weight: 600;
	}
	.snapshot {
		margin-top: auto;
		display: flex;
		flex-direction: column;
		padding-bottom: 8px;
	}
	/* The currency on the left, Settings on the right, under a hairline. */
	.foot {
		display: flex;
		align-items: center;
		gap: 8px;
		border-top: 1px solid #17291f;
		padding: 12px 4px 0;
	}
	.gear {
		margin-left: auto;
		display: grid;
		place-items: center;
		width: 36px;
		height: 36px;
		border-radius: 8px;
		color: #8fa79a;
	}
	.gear:hover {
		background: #0f2a1e;
		color: #fff;
	}
	.gear.on {
		background: var(--accent);
		color: #04140d;
	}
	.gear svg {
		width: 20px;
		height: 20px;
		fill: none;
		stroke: currentColor;
		stroke-width: 1.8;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
</style>
