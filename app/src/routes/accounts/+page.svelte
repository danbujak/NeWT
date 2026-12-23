<script lang="ts">
	import { page } from '$app/state';
	import AccountsList from '#lib/AccountsList.svelte';
</script>

<AccountsList
	type={page.url.searchParams.get('type')}
	lessLoans={page.url.searchParams.get('loans') === '1'}
/>
