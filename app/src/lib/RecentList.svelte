<script lang="ts">
	import type { RecentEntry } from './bindings.ts';

	// The recently opened databases (spec 025). A file that is gone is shown
	// greyed as "not found": it can't be opened, only removed from the list.
	let {
		entries,
		busy = false,
		onOpen,
		onRemove
	}: {
		entries: RecentEntry[];
		busy?: boolean;
		onOpen: (path: string) => void;
		onRemove: (path: string) => void;
	} = $props();
</script>

{#if entries.length === 0}
	<p class="muted">No recent databases yet.</p>
{:else}
	<ul class="recent" aria-label="Recent databases">
		{#each entries as entry (entry.path)}
			<li class={{ missing: !entry.exists }}>
				<div class="what">
					<b>{entry.name}</b>
					{#if !entry.exists}<span class="muted">not found</span>{/if}
					<code>{entry.path}</code>
				</div>
				{#if entry.exists}
					<button
						class="btn"
						type="button"
						disabled={busy}
						aria-label="Open {entry.name}"
						onclick={() => onOpen(entry.path)}>Open</button
					>
				{/if}
				<button
					class="btn"
					type="button"
					disabled={busy}
					aria-label="Remove {entry.name} from the list"
					onclick={() => onRemove(entry.path)}>Remove</button
				>
			</li>
		{/each}
	</ul>
{/if}

<style>
	.recent {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: 8px;
	}
	li {
		display: flex;
		align-items: center;
		gap: 8px;
		padding: 8px 0;
		border-top: 1px solid var(--line, #dfe7e2);
	}
	.what {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-wrap: wrap;
		gap: 4px 10px;
		align-items: baseline;
	}
	li.missing .what {
		opacity: 0.55;
	}
	code {
		word-break: break-all;
		font-size: 12px;
	}
</style>
