<script lang="ts">
	import StartScreen from '#lib/StartScreen.svelte';
	let { data } = $props();
</script>

<StartScreen notice={data.info?.notice} />
