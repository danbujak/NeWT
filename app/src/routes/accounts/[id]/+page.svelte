<script lang="ts">
	import { page } from '$app/state';
	import AccountDetail from '#lib/AccountDetail.svelte';

	const id = $derived(page.params.id ?? '');
</script>

{#key id}
	<AccountDetail {id} openNew={page.url.searchParams.get('entry') === 'new'} />
{/key}
