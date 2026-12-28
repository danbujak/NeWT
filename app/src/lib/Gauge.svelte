<script lang="ts">
	import type { TargetGauge } from './bindings.ts';

	// Allocation's bar: how close an amount is to its target (spec 022).
	// Milestones use it too, where being over is good (spec 037).

	let {
		gauge,
		overIsGood = false,
		words = true
	}: { gauge: TargetGauge; overIsGood?: boolean; words?: boolean } = $props();

	const STATUS = { far: 'far under', near: 'a little under', on: 'on target', over: 'over' };
	const label = $derived(`${gauge.text}, ${STATUS[gauge.status]}`);
</script>

<span class="gauge" title={label}
	><span class={['bar', gauge.status, { good: overIsGood }]} role="img" aria-label={label}
		><i style="--s:{gauge.fill}"></i></span
	>{#if words}<span class="off">{gauge.off}</span>{/if}</span
>

<style>
	/* Room for half as much again past the target (the core caps the fill). */
	.gauge {
		display: flex;
		align-items: center;
		gap: 10px;
		white-space: nowrap;
	}
	.off {
		min-width: 6em;
		font-size: 13px;
		text-align: left;
	}
	.bar {
		flex: none;
		display: block;
		/* The full run is 135px: half as much again past the target. */
		margin-right: 45px;
		position: relative;
		width: 90px;
		height: 6px;
		border-radius: 3px;
		background: var(--line);
	}
	/* The mark at 100% of target, over the fill so an excess shows past it. */
	.bar::after {
		content: '';
		position: absolute;
		left: calc(100% - 1px);
		top: -5px;
		width: 2px;
		height: 16px;
		background: var(--ink);
	}
	i {
		display: block;
		height: 100%;
		width: calc(var(--s) * 100%);
		border-radius: 3px;
		background: var(--down);
	}
	.near i {
		background: var(--warn);
	}
	.on i {
		background: var(--up);
	}
	/* Striped as well as past the mark, so it isn't taken for far under. */
	.over i {
		background: repeating-linear-gradient(-45deg, var(--down) 0 4px, transparent 4px 6px)
			var(--down-soft);
	}
	.over.good i {
		background: var(--up);
	}
</style>
