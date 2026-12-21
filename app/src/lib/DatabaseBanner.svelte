<script lang="ts">
	import { commands, type DatabaseInfo } from './bindings.ts';
	import { reloadApp, screenError } from './api.ts';

	// Spec 021: a banner on every screen whenever the open file is not NeWT's
	// own, so the sample or another file is never mistaken for real data.
	let { onSwitched = reloadApp }: { onSwitched?: () => void } = $props();

	let info = $state<DatabaseInfo | null>(null);
	let error = $state<string | null>(null);

	commands
		.databaseInfo()
		.then((value) => (info = value))
		.catch((e) => (error = screenError(e).message));

	async function back() {
		try {
			await commands.useOwnDatabase();
			onSwitched();
		} catch (e) {
			error = screenError(e).message;
		}
	}
</script>

{#if info && info.kind !== 'own'}
	<div class={['banner', info.kind]} role="status" aria-label="Open database">
		{#if info.kind === 'sample'}
			<span><b>SAMPLE DATA.</b> These are made-up numbers. Your own data is not open.</span>
		{:else}
			<span
				><b>Another database is open:</b> <code>{info.name}</code>. Your own data is not open.</span
			>
		{/if}
		<button class="btn" type="button" onclick={back}>Back to my data</button>
		{#if error}<span class="err" role="alert">{error}</span>{/if}
	</div>
{/if}

<style>
	.banner {
		position: sticky;
		top: 0;
		z-index: 10;
		display: flex;
		align-items: center;
		gap: 12px;
		flex-wrap: wrap;
		padding: 8px clamp(16px, 3vw, 40px);
		background: #f2a600;
		color: #1a1200;
		font-size: 14px;
	}
	.banner.other {
		background: #257de0;
		color: #fff;
	}
	.btn {
		margin-left: auto;
	}
	.err {
		color: #7a0010;
		flex-basis: 100%;
	}
</style>
