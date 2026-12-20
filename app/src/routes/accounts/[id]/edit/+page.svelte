<script lang="ts">
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import AccountForm from '#lib/AccountForm.svelte';

	const id = $derived(page.params.id ?? '');
</script>

<p class="muted"><a href="/accounts">Accounts</a> / <a href="/accounts/{id}">Account</a> / Edit</p>
<h1>Edit account</h1>
{#key id}
	<AccountForm
		{id}
		onSaved={(saved) => goto(`/accounts/${saved}`)}
		onCancel={() => goto(`/accounts/${id}`)}
		onDeleted={() => goto('/accounts')}
	/>
{/key}
