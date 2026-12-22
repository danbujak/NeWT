<script lang="ts">
	import { tick } from 'svelte';
	import type { ChartChoice } from './bindings.ts';

	// "Choose charts" (spec 024): a button and a small panel with one checkbox
	// per Trends card. Each tick is saved at once; the dashboard reloads behind
	// the panel. The core decides what a card is and whether it has data.

	type Props = {
		choices: ChartChoice[];
		/** Called with the keys of every hidden card; true when it was saved. */
		onchange: (hidden: string[]) => Promise<boolean>;
	};
	let { choices, onchange }: Props = $props();

	let open = $state(false);
	/** The hidden keys as ticked here, so quick ticks don't lose each other. */
	let hidden = $state<string[]>([]);
	let button = $state<HTMLButtonElement>();
	let panel = $state<HTMLDivElement>();

	$effect(() => {
		hidden = choices.filter((c) => !c.shown).map((c) => c.key);
	});

	async function toggle(key: string, shown: boolean) {
		hidden = shown ? hidden.filter((k) => k !== key) : [...hidden.filter((k) => k !== key), key];
		const saved = await onchange(hidden);
		if (!saved) hidden = choices.filter((c) => !c.shown).map((c) => c.key);
	}

	async function show() {
		open = true;
		await tick();
		panel?.querySelector<HTMLInputElement>('input')?.focus();
	}

	function close() {
		open = false;
		button?.focus();
	}

	function onkeydown(e: KeyboardEvent) {
		if (e.key === 'Escape') {
			e.stopPropagation();
			close();
		}
	}
</script>

<div class="chooser" {onkeydown} role="presentation">
	<button
		class="btn"
		type="button"
		bind:this={button}
		aria-expanded={open}
		aria-controls="chart-chooser"
		onclick={() => (open ? close() : show())}>Choose charts</button
	>
	{#if open}
		<div
			id="chart-chooser"
			class="panel card"
			role="dialog"
			aria-label="Choose charts"
			bind:this={panel}
		>
			<ul>
				{#each choices as c (c.key)}
					<li>
						<label>
							<input
								type="checkbox"
								checked={!hidden.includes(c.key)}
								onchange={(e) => toggle(c.key, e.currentTarget.checked)}
							/>
							{c.title}
							{#if !c.has_data}<span class="muted">No data yet</span>{/if}
						</label>
					</li>
				{/each}
			</ul>
			<button class="btn pri" type="button" onclick={close}>Done</button>
		</div>
	{/if}
</div>

<style>
	.chooser {
		position: relative;
	}
	.panel {
		position: absolute;
		right: 0;
		top: calc(100% + 6px);
		z-index: 5;
		min-width: 260px;
		margin: 0;
		box-shadow: 0 6px 24px rgb(0 0 0 / 0.18);
	}
	ul {
		list-style: none;
		margin: 0 0 12px;
		padding: 0;
	}
	li {
		padding: 4px 0;
	}
	label {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.muted {
		font-size: 12px;
		margin-left: auto;
	}
</style>
