<script lang="ts">
	// The pill the plan (spec 044) uses: orange for a step that can be done
	// now, red for something not to buy.
	let { kind, text }: { kind: 'due' | 'stop'; text: string } = $props();
</script>

<span class={['tag', kind]}>{text}</span>

<style>
	.tag {
		display: inline-block;
		border: 1px solid;
		border-radius: 6px;
		padding: 1px 8px;
		font-size: 13px;
		font-weight: 600;
	}
	.due {
		background: var(--cancel-bg);
		border-color: var(--cancel-line);
		color: var(--cancel-ink);
	}
	.stop {
		background: var(--bad-bg);
		border-color: var(--down);
		color: var(--down);
	}
</style>
