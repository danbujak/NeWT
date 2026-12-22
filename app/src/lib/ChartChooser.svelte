<script lang="ts">
	import type { ChartChoice } from './bindings.ts';

	// "Choose charts" (spec 024): a button and a small panel with one checkbox
	// per Trends card. Each tick is saved at once; the dashboard reloads behind
	// the panel. The core decides what a card is and whether it has data.

	type Props = {
		choices: ChartChoice[];
		/** Called with the keys of every hidden card. */
		onchange: (hidden: string[]) => void;
	};
	let { choices, onchange }: Props = $props();

	let open = $state(false);

	function toggle(key: string, shown: boolean) {
		// `shown` is the new state of this box.
		const hidden = choices
			.filter((c) => (c.key === key ? !shown : !c.shown))
			.map((c) => c.key);
		onchange(hidden);
	}
</script>

<div class="chooser">
	<button
		class="btn"
		type="button"
		aria-expanded={open}
		aria-controls="chart-chooser"
		onclick={() => (open = !open)}>Choose charts</button
	>
	{#if open}
		<div id="chart-chooser" class="panel card" role="dialog" aria-label="Choose charts">
			<ul>
				{#each choices as c (c.key)}
					<li>
						<label>
							<input
								type="checkbox"
								checked={c.shown}
								onchange={(e) => toggle(c.key, e.currentTarget.checked)}
							/>
							{c.title}
							{#if !c.has_data}<span class="muted">No data yet</span>{/if}
						</label>
					</li>
				{/each}
			</ul>
			<button class="btn pri" type="button" onclick={() => (open = false)}>Done</button>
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
