<script lang="ts">
	// The one-box balance editor of the Accounts list (spec 026): a text box
	// that starts at the stored amount. Enter accepts, Escape cancels. The
	// buttons that act on it sit in the row's Update cell. No rules here: the
	// core reads the amount and says what is wrong with it.

	type Props = {
		value: string;
		name: string;
		/** A debt: type the positive amount owed. */
		owed?: boolean;
		error?: string | null;
		onaccept: () => void;
		oncancel: () => void;
	};
	let { value = $bindable(), name, owed = false, error = null, onaccept, oncancel }: Props = $props();

	function focusAndSelect(node: HTMLInputElement) {
		node.focus();
		node.select();
	}

	function keydown(e: KeyboardEvent) {
		if (e.key === 'Enter') {
			e.preventDefault();
			onaccept();
		} else if (e.key === 'Escape') {
			e.preventDefault();
			oncancel();
		}
	}
</script>

<input
	class="box"
	type="text"
	inputmode="decimal"
	autocomplete="off"
	aria-label="New balance for {name}"
	aria-invalid={error ? 'true' : undefined}
	bind:value
	onkeydown={keydown}
	{@attach focusAndSelect}
/>
{#if owed}<span class="owed">owed</span>{/if}
{#if error}<div class="err" role="alert">{error}</div>{/if}

<style>
	.box {
		width: 9em;
		text-align: right;
		padding: 4px 6px;
		border: 1px solid var(--line);
		border-radius: 6px;
		background: var(--bg);
		color: var(--ink);
		font: inherit;
	}
	.box[aria-invalid='true'] {
		border-color: var(--down);
	}
	.owed {
		margin-left: 4px;
		font-size: 13px;
		color: var(--ink2);
	}
	.err {
		color: var(--down);
		font-size: 13px;
		text-align: right;
	}
</style>
