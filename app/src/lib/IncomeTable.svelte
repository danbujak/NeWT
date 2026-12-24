<script lang="ts" module>
	import type { IncomeYearInput } from './bindings.ts';

	export type Draft = Record<string, IncomeYearInput>;
</script>

<script lang="ts">
	import type { IncomeColumn, IncomeTableRow, IncomeScreen } from './bindings.ts';

	// The table of years (spec 036), newest first. With a `draft` the typed
	// rows are boxes.

	let {
		screen,
		draft,
		invalid,
		ondelete,
		onenter
	}: {
		screen: IncomeScreen;
		draft: Draft | null;
		/** The field a save was refused for, such as `2030.salary`. */
		invalid: string;
		ondelete: (year: number) => void;
		/** Opens a year's editor. */
		onenter?: (year: number) => void;
	} = $props();

	interface Column {
		year: string;
		saved: IncomeColumn | null;
		/** Its place in each row's cells. */
		at: number;
	}

	const columns = $derived.by(() => {
		const list: Column[] = screen.columns.map((saved, at) => ({
			year: String(saved.year),
			saved,
			at
		}));
		for (const year of Object.keys(draft ?? {})) {
			if (!list.some((c) => c.year === year)) list.push({ year, saved: null, at: -1 });
		}
		return list.sort((a, b) => Number(b.year) - Number(a.year));
	});

	const typed = (row: IncomeTableRow, year: string) =>
		row.field === 'usd_rate' ? draft![year].usd_rate : (draft![year].figures[row.field!] ?? '');

	function type(row: IncomeTableRow, year: string, value: string) {
		if (row.field === 'usd_rate') draft![year].usd_rate = value;
		else draft![year].figures[row.field!] = value;
	}

	/** The row name a box is for, with its heading so the two salaries differ. */
	const names = $derived.by(() => {
		let heading = '';
		return screen.rows.map((row) => {
			if (row.kind === 'heading') heading = row.label;
			return heading ? `${heading} ${row.label}` : row.label;
		});
	});
</script>

<div class="card scroll">
	<table aria-label="Income by year">
		<thead>
			<tr>
				<th class="label">All in {screen.currency}</th>
				{#each columns as column (column.year)}
					<th class="n">
						{column.year}{#if column.saved?.so_far}&nbsp;so far{/if}
						{#if !draft && onenter && column.saved?.editable}
							<button
								class={['btn', 'enter', { pri: column.saved.so_far }]}
								type="button"
								onclick={() => onenter(column.saved!.year)}
								>Edit {column.year}{#if column.saved.typed}&nbsp;detail{/if}</button
							>
						{/if}
						{#if draft && column.saved?.typed}
							<button
								class="link"
								type="button"
								aria-label={`Delete typed figures for ${column.year}`}
								onclick={() => ondelete(column.saved!.year)}>Delete</button
							>
						{/if}
					</th>
				{/each}
			</tr>
		</thead>
		<tbody>
			{#each screen.rows as row, i (i)}
				{#if row.kind === 'heading'}
					<tr class="heading">
						<th class="label" scope="row">{row.label}</th>
						<td colspan={columns.length}></td>
					</tr>
				{:else}
					<tr class={{ total: row.kind === 'total' }}>
						<th class="label" scope="row">{row.label}</th>
						{#each columns as column (column.year)}
							{const cell = $derived(column.saved ? row.cells[column.at] : undefined)}
							<td class={['n', { neg: cell?.negative, muted: cell?.muted }]}>
								{#if draft && row.field && draft[column.year] && (row.field === 'usd_rate' || column.saved?.typed !== false)}
									<input
										type="text"
										inputmode="decimal"
										size="9"
										aria-label={`${names[i]} ${column.year}`}
										aria-invalid={invalid === `${column.year}.${row.field}` ? 'true' : undefined}
										placeholder={cell?.muted ? cell.text : undefined}
										value={typed(row, column.year)}
										oninput={(e) => type(row, column.year, e.currentTarget.value)}
									/>
								{:else}
									{cell?.text ?? ''}
								{/if}
							</td>
						{/each}
					</tr>
				{/if}
			{/each}
		</tbody>
	</table>
</div>

<style>
	table {
		width: auto;
		min-width: 100%;
		border-collapse: separate;
		border-spacing: 0;
	}
	/* The row names stay in view while the years scroll. */
	.label {
		position: sticky;
		left: 0;
		background: var(--bg);
		text-align: left;
		white-space: nowrap;
		color: var(--ink);
		font-size: 16px;
		font-weight: 400;
		border-bottom: 1px solid var(--line);
		padding: 10px;
	}
	thead th {
		color: var(--ink);
		font-size: 16px;
		font-weight: 700;
	}
	thead th .enter {
		display: flex;
		margin: 6px 0 0 auto;
		min-height: 34px;
		padding: 4px 12px;
		font-size: 14px;
		white-space: nowrap;
	}
	thead th .link {
		display: block;
		margin-left: auto;
		color: var(--down);
	}
	.heading .label,
	.heading td {
		background: var(--panel);
		color: var(--ink2);
		font-size: 13px;
		font-weight: 700;
	}
	.total .label,
	.total td {
		font-weight: 700;
	}
	td.neg {
		color: var(--down);
	}
	td.muted {
		font-size: inherit;
	}
	input {
		text-align: right;
		width: 7.5em;
	}
</style>
