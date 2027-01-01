<script lang="ts">
	import { helpTopics } from './help.ts';

	// Spec 046: one topic at a time, chosen from the list.
	let { topic = 'overview' }: { topic?: string } = $props();

	const shown = $derived(helpTopics.find((t) => t.id === topic) ?? helpTopics[0]);
</script>

<h1>Help</h1>
<div class="help">
	<nav aria-label="Help topics">
		{#each helpTopics as t (t.id)}
			<a
				class={{ on: t.id === shown.id }}
				href="/help?topic={t.id}"
				aria-current={t.id === shown.id ? 'page' : undefined}>{t.title}</a
			>
		{/each}
	</nav>
	<article class="card">
		<h2>{shown.title}</h2>
		<p class="muted">{shown.summary}</p>
		{#each shown.sections as section, i (i)}
			{#if section.heading}<h3>{section.heading}</h3>{/if}
			{#if section.text}<p>{section.text}</p>{/if}
			{#if section.steps}
				<ol>
					{#each section.steps as step (step)}<li>{step}</li>{/each}
				</ol>
			{/if}
			{#if section.points}
				<ul>
					{#each section.points as point (point)}<li>{point}</li>{/each}
				</ul>
			{/if}
		{/each}
		{#if shown.id !== 'overview'}
			<p><a href="/{shown.id}">Go to {shown.title}</a></p>
		{/if}
	</article>
</div>

<style>
	.help {
		display: flex;
		align-items: flex-start;
		flex-wrap: wrap;
		gap: 24px;
	}
	nav {
		display: flex;
		flex-direction: column;
		gap: 2px;
		width: 160px;
	}
	nav a {
		padding: 6px 12px;
		border-radius: 8px;
		color: var(--ink);
		text-decoration: none;
	}
	nav a.on {
		background: var(--panel);
		font-weight: 600;
	}
	article {
		flex: 1;
		min-width: 280px;
		max-width: 680px;
		line-height: 1.55;
	}
	h2 {
		margin-top: 0;
	}
	h3 {
		margin: 20px 0 4px;
		font-size: 16px;
	}
	li {
		margin: 4px 0;
	}
</style>
