<script lang="ts">
	// Covers the window while NeWT is working, so nothing can be clicked. It
	// stays see-through for a moment, so quick work doesn't flash a message.
	let { message }: { message: string } = $props();
</script>

<div class="overlay">
	<div class="box" role="status" aria-live="polite">
		<span class="spinner" aria-hidden="true"></span>
		<span>{message}</span>
	</div>
</div>

<style>
	.overlay {
		position: fixed;
		inset: 0;
		z-index: 100;
		display: grid;
		place-items: center;
		cursor: progress;
		background: rgb(0 0 0 / 35%);
		opacity: 0;
		animation: appear 0s linear 0.4s forwards;
	}
	.box {
		display: flex;
		align-items: center;
		gap: 12px;
		max-width: 80vw;
		padding: 18px 22px;
		border-radius: 12px;
		background: var(--side);
		color: #fff;
		font-weight: 600;
	}
	.spinner {
		flex: none;
		width: 20px;
		height: 20px;
		border-radius: 50%;
		border: 3px solid rgb(255 255 255 / 30%);
		border-top-color: #fff;
		animation: spin 0.8s linear infinite;
	}
	@keyframes appear {
		to {
			opacity: 1;
		}
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
</style>
