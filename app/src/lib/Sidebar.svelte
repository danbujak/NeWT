<script lang="ts">
	import { commands } from './bindings.ts';
	import { database } from './databaseInfo.svelte.ts';
	import { screenError } from './api.ts';
	import CurrencySwitch from './CurrencySwitch.svelte';
	import TodayRate from './TodayRate.svelte';
	import { currencyHold } from './currencyHold.svelte.ts';
	import { helpTopicFor } from './help.ts';
	import { unsavedHold } from './unsaved.svelte.ts';
	import { unacceptedAccounts } from './unacceptedAccounts.ts';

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
	const onPlan = $derived(path.startsWith('/plan'));
	const onTargets = $derived(path.startsWith('/targets'));
	const onCharts = $derived(path.startsWith('/charts'));
	const onRetirement = $derived(path.startsWith('/retirement'));
	const onIncome = $derived(path.startsWith('/income'));
	const onSnapshots = $derived(path.startsWith('/snapshots'));
	const onHistory = $derived(path.startsWith('/history'));
	const onSettings = $derived(path.startsWith('/settings'));
	const onHelp = $derived(path.startsWith('/help'));

	// Quit always asks, and says so when something typed would be lost: an
	// amount not accepted, or a form that is open or filled in.
	let confirmingQuit = $state(false);
	let quitError = $state<string | null>(null);

	function ask() {
		quitError = null;
		confirmingQuit = true;
	}

	async function quit() {
		quitError = null;
		try {
			await commands.quitApp();
		} catch (e) {
			quitError = screenError(e).message;
		}
	}

	const unsaved = $derived(unacceptedAccounts().length > 0 || currencyHold.count > 0 || unsavedHold.count > 0);

	// A modal dialog: centred in the window, with the rest of it blocked.
	function openModal(dialog: HTMLDialogElement) {
		dialog.showModal();
	}

	// Going to another screen closes the question.
	$effect(() => {
		void path;
		confirmingQuit = false;
	});
</script>

<svelte:window onkeydown={(e) => e.key === 'Escape' && (confirmingQuit = false)} />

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
	<a class={["item", { on: onPlan }]} href="/plan" aria-current={onPlan ? 'page' : undefined}
		>Plan</a
	>
	<a class={["item", { on: onTargets }]} href="/targets" aria-current={onTargets ? 'page' : undefined}
		>Targets</a
	>
	<a
		class={["item", { on: onCharts }]}
		href="/charts"
		aria-current={onCharts ? 'page' : undefined}>Charts</a
	>
	<a
		class={["item", { on: onRetirement }]}
		href="/retirement"
		aria-current={onRetirement ? 'page' : undefined}>Retirement</a
	>
	<a class={["item", { on: onIncome }]} href="/income" aria-current={onIncome ? 'page' : undefined}
		>Income</a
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
	<div class="push"></div>
	{#if database.info?.open}
		<TodayRate place={path} database={database.info.path ?? ''} />
	{/if}
	<div class="foot">
		{#if database.info?.open}
			<CurrencySwitch place={`${path} ${database.info.name}`} />
		{/if}
		<div class="icons">
			<!-- Opens at the screen you're on (spec 046). -->
			<a
				class={["help", { on: onHelp }]}
				href="/help?topic={helpTopicFor(path)}"
				aria-label="Help"
				title="Help"
				aria-current={onHelp ? 'page' : undefined}
			>
				<svg viewBox="0 0 24 24" aria-hidden="true">
					<circle cx="12" cy="12" r="9" />
					<path d="M9.2 9.2a2.9 2.9 0 0 1 5.6 1c0 1.9-2.8 2.5-2.8 4.3M12 17.6v.1" />
				</svg>
			</a>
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
			<button class="quit" type="button" aria-label="Quit" title="Quit" onclick={ask}>
				<svg viewBox="0 0 24 24" aria-hidden="true">
					<path d="M12 3v9" />
					<path d="M17.7 6.7a8 8 0 1 1-11.4 0" />
				</svg>
			</button>
		</div>
	</div>
</nav>

{#if confirmingQuit}
	<dialog
		class="quitask"
		aria-labelledby="quit-question"
		{@attach openModal}
		onclose={() => (confirmingQuit = false)}
	>
		<p id="quit-question">{unsaved ? 'Unsaved changes will be lost.' : 'Quit NeWT?'}</p>
		{#if quitError}<p class="quiterr" role="alert">{quitError}</p>{/if}
		<div class="answers">
			<button class={['btn', unsaved ? 'danger' : 'pri']} type="button" onclick={quit}
				>{unsaved ? 'Quit anyway' : 'Quit'}</button
			>
			<!-- svelte-ignore a11y_autofocus -->
			<button class="btn cancel" type="button" autofocus onclick={() => (confirmingQuit = false)}
				>Cancel</button
			>
		</div>
	</dialog>
{/if}

<style>
	nav {
		background: var(--side);
		color: var(--sideink);
		padding: 20px 14px;
		display: flex;
		flex-direction: column;
		gap: 2px;
		position: sticky;
		top: 0;
		z-index: 10;
		height: 100vh;
		/* A short window scrolls the pane, so the icons stay reachable. */
		overflow-y: auto;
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
		padding: 7px 12px;
		border-radius: 8px;
		display: block;
		min-height: 38px;
	}
	a.item:not(.on):hover {
		background: #0f2a1e;
	}
	.item.on {
		background: var(--accent);
		color: #04140d;
		font-weight: 600;
	}
	/* Sends what follows to the bottom, apart from the screens above it. */
	.push {
		margin-top: auto;
		padding-top: 10px;
		margin-bottom: 12px;
		border-bottom: 1px solid #17291f;
		flex-shrink: 0;
	}
	/* Two rows: the currency, then the icons under a hairline. */
	.foot {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		gap: 14px;
	}
	.icons {
		align-self: stretch;
		display: flex;
		justify-content: space-between;
		border-top: 1px solid #17291f;
		padding: 10px 4px 0;
	}
	/* The icons at the bottom share one style. */
	.help,
	.gear,
	.quit {
		display: grid;
		place-items: center;
		flex-shrink: 0;
		width: 40px;
		height: 36px;
		border-radius: 8px;
		color: #8fa79a;
	}
	.quit {
		background: none;
		border: 0;
		padding: 0;
		cursor: pointer;
	}
	.help:hover,
	.gear:hover,
	.quit:hover {
		background: #0f2a1e;
		color: #fff;
	}
	.help.on,
	.gear.on {
		background: var(--accent);
		color: #04140d;
	}
	.help svg,
	.gear svg,
	.quit svg {
		width: 20px;
		height: 20px;
		fill: none;
		stroke: currentColor;
		stroke-width: 1.8;
		stroke-linecap: round;
		stroke-linejoin: round;
	}
	.quitask {
		min-width: 300px;
		padding: 22px 24px;
		border: 1px solid var(--line);
		border-radius: 12px;
		background: var(--bg);
		color: var(--ink);
		box-shadow: 0 12px 40px rgb(0 0 0 / 0.3);
		text-align: center;
	}
	.quitask::backdrop {
		background: rgb(0 0 0 / 0.4);
	}
	.quitask p {
		margin: 0 0 18px;
		font-weight: 600;
	}
	.quitask .quiterr {
		font-weight: 400;
		font-size: 13px;
		color: var(--down);
	}
	.answers {
		display: flex;
		justify-content: center;
		gap: 10px;
	}
</style>
