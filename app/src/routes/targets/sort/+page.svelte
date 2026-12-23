<script lang="ts">
	import { goto } from '$app/navigation';
	import SortHoldings from '#lib/SortHoldings.svelte';
</script>

<SortHoldings ondone={() => goto('/targets?open=milestones')} />
