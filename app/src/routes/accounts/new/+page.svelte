<script lang="ts">
	import { goto } from '$app/navigation';
	import AccountForm from '#lib/AccountForm.svelte';
</script>

<p class="muted"><a href="/accounts">Accounts</a> / New</p>
<h1>Add account</h1>
<AccountForm onSaved={(id) => goto(`/accounts/${id}`)} onCancel={() => goto('/accounts')} />
