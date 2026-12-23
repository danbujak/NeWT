<script lang="ts">
	// The one-box balance editor of the Accounts list (spec 026): a text box
	// that starts at the stored amount and selects it on focus. Enter accepts,
	// Escape cancels; both hand over the box so the list can move to the next.
	// The buttons that act on it sit in the row's last cell. No rules here: the
	// core reads the amount and says what is wrong with it.

	type Props = {
		value: string;
		name: string;
		/** The currency the box saves in. */
		currency: string;
		/** A debt: type the positive amount owed. */
		owed?: boolean;
		error?: string | null;
		/** A save is running: the text can't change and Escape can't cancel. */
		busy?: boolean;
		onaccept: (from: HTMLInputElement) => void;
		oncancel: (from: HTMLInputElement) => void;
	};
	let { value = $bindable(), name, currency, owed = false, error = null, busy = false, onaccept, oncancel }: Props = $props();

	function keydown(e: KeyboardEvent & { currentTarget: HTMLInputElement }) {
		if (e.key !== 'Enter' && e.key !== 'Escape') return;
		e.preventDefault();
		// A held key must not run down the list, saving or dropping row after row.
		if (e.repeat) return;
		if (e.key === 'Enter') onaccept(e.currentTarget);
		else if (!busy) oncancel(e.currentTarget);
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
	readonly={busy}
	onkeydown={keydown}
	onfocus={(e) => e.currentTarget.select()}
/>
<span class="unit">{currency}{owed ? ' owed' : ''}</span>
{#if error}<div class="err" role="alert">{error}</div>{/if}

<style>
	.box {
		width: 8em;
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
	.unit {
		display: block;
		text-align: right;
		font-size: 13px;
		color: var(--ink2);
	}
	.err {
		color: var(--down);
		font-size: 13px;
		text-align: right;
	}
</style>
