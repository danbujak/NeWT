// The text of the Help screen (spec 046). A change to what a screen does
// updates its topic here in the same PR. No real figures or names.

export type HelpSection = { heading?: string; text?: string; steps?: string[]; points?: string[] };
export type HelpTopic = { id: string; title: string; summary: string; sections: HelpSection[] };

export const helpTopics: HelpTopic[] = [
	{
		id: 'overview',
		title: 'Overview',
		summary: 'NeWT tracks your net worth from the balances you record.',
		sections: [
			{
				heading: 'Getting started',
				steps: [
					'Open Accounts and add each account you own or owe.',
					'Give each one a balance. Press Update to type several in a row.',
					'Press Record snapshot at the top right of the Snapshots screen. History and growth are measured between snapshots.',
					'On Allocation, press Set targets to say how you want your money split.'
				]
			},
			{
				heading: 'A regular check-in',
				steps: [
					'On Accounts, press Update and enter what changed.',
					'On Snapshots, press Record snapshot. It lists the accounts you haven’t updated and can mark them unchanged.',
					'To read it on a phone, press PDF on that snapshot’s row.'
				]
			},
			{
				heading: 'On every screen',
				points: [
					'CAD / USD at the bottom of the sidebar changes the currency totals are shown in. Each account keeps its own.',
					'The chat button asks an AI assistant about your figures. Set it up in Settings.',
					'Your data is a file on this computer. Settings has backups.'
				]
			}
		]
	},
	{
		id: 'dashboard',
		title: 'Dashboard',
		summary: 'Where you stand today.',
		sections: [
			{
				points: [
					'Net worth today, your share after debts, and the change since the last snapshot.',
					'Why? splits that change into exchange rate, market prices, property and money in or out.',
					'The ring shows what your money is in. Click a slice to list those accounts.',
					'Trends holds the smaller charts. Click one to see it full size on Charts.',
					'Due next shows the next two steps from Plan and what not to buy yet.',
					'Untaxed adds what is in pre-tax accounts to the gains you have not sold. Details lists the accounts, and those with a cost missing.'
				]
			}
		]
	},
	{
		id: 'accounts',
		title: 'Accounts',
		summary: 'Every account, its balance and when it was last updated.',
		sections: [
			{
				heading: 'Update balances',
				steps: [
					'Press Update.',
					'Type a balance and press Enter or ✓. It is saved with today’s date.',
					'For another date, or an account with holdings, press ✎ to open its entry form.',
					'Press Done when you’ve finished.'
				]
			},
			{
				heading: 'Holdings',
				points: [
					'Open an account and press Add entry, or press ✎ while updating. If you see one balance box, press Use holdings instead.',
					'Manual input starts from your last holdings, ready to change.',
					'JSON input takes what your own AI assistant makes from a pasted statement, using the prompt NeWT gives you.',
					'Statement total checks that nothing is missing.',
					'Cost is optional: the total you paid for the holding. The account screen then shows the gain.'
				]
			},
			{
				heading: 'Also here',
				points: [
					'Add account and Manage groups.',
					'Click an account’s name for its chart and past entries, or to close it. Close an account you no longer use: delete is only for mistakes.',
					'Export estate summary saves a PDF of open accounts and beneficiaries.'
				]
			}
		]
	},
	{
		id: 'allocation',
		title: 'Allocation',
		summary: 'How your net worth is split by asset class, against your targets.',
		sections: [
			{
				points: [
					'Set targets saves a dated set of target shares. Earlier dates keep the set that applied then.',
					'To move says how much to buy (+) or sell (−) to reach a target.',
					'A class inside another is measured as a share of that parent.',
					'Click a class to see which accounts and holdings make it up.',
					'Unclassified money needs an asset class: set one on the account or its holdings.',
					'Pick a snapshot date to see the split as it was. ≈ marks an estimate.'
				]
			}
		]
	},
	{
		id: 'plan',
		title: 'Plan',
		summary: 'Things to do with your money, and things not to buy yet.',
		sections: [
			{
				points: [
					'Add step records something to do, with an optional account, amount and date.',
					'Done ticks a step off. It changes no balance, so update the account too.',
					'Add don’t-buy holds something off until a date.',
					'Notes is for monthly habits and anything else.'
				]
			}
		]
	},
	{
		id: 'targets',
		title: 'Targets',
		summary: 'Where you want your net worth to be, and lines to compare it with.',
		sections: [
			{
				points: [
					'A milestone is a date and a net worth. Its class amounts come from your targets on Allocation.',
					'Once a date has passed, its column shows what you reached.',
					'A series is a named line: points you type, or a starting amount with yearly saving and growth.',
					'Milestones and series are drawn on the projection on Charts.'
				]
			}
		]
	},
	{
		id: 'charts',
		title: 'Charts',
		summary: 'Your net worth carried forward, and the dashboard and income charts at full size.',
		sections: [
			{
				points: [
					'The projection runs from today: still saving, coasting (no more saving) and your trendline.',
					'Change the target, saving and growth fields to see the effect. Each is saved as you leave it. Inflation is not included.',
					'Click a line’s name to hide or show it.',
					'The range buttons zoom. Drag a zoomed chart to move back and forth.',
					'Click a section’s heading to close or open it. It stays that way.'
				]
			}
		]
	},
	{
		id: 'retirement',
		title: 'Retirement',
		summary: 'What your money could pay you each year.',
		sections: [
			{
				heading: 'Setting it up',
				steps: [
					'Open Setup at the bottom. Under Sources, press Edit, group asset classes into sources and give each a yearly rate.',
					'Add income levels: the yearly incomes you care about.',
					'In Setup, add pensions or other income with the age they start, and your birth year below them. Without it they aren’t counted.'
				]
			},
			{
				heading: 'Simulating your plan',
				steps: [
					'Under Your plan, type the age to retire at and your spending a year, after tax, in today’s dollars. Must-have is never cut; nice-to-have can be.',
					'Press Run. Nothing is recalculated until you press it again.',
					'Press Save result to keep today’s chances and compare them later.'
				]
			},
			{
				heading: 'What the simulation says',
				points: [
					'Random markets: how often your money lasts across many futures built from US history. Past markets: retiring into each real starting year.',
					'The table shows how the chance changes if you retire earlier or later, or spend more or less.',
					'How your money is invested sets what each asset class behaves like. Your home is never counted.',
					'The past is no promise, and tax is one rate you type.'
				]
			},
			{
				heading: 'Reading it',
				points: [
					'Each level shows how far it is covered, counted four ways, from cash income only to including your home.',
					'The top card shows what each of the four ways pays a year. When a pension starts later, it also says what you get from then.'
				]
			}
		]
	},
	{
		id: 'income',
		title: 'Income',
		summary: 'What came in each year and where it went.',
		sections: [
			{
				heading: 'Charts',
				points: ['Click a chart to see it large on Charts, with a table of its figures.']
			},
			{
				heading: 'Entries',
				points: [
					'An entry holds the figures of one period: a year, a quarter or any dates within one year. Name it what you like, such as 2030 or 2030-Q1.',
					'Each earlier year with payments is already an entry named after it.',
					'The entry named after a year, such as 2030, is that year in the table and charts. Any other entry only draws its own money flow.'
				]
			},
			{
				heading: 'Enter figures',
				steps: [
					'Press Add for a new entry. It can start with an earlier one’s rows, with blank amounts.',
					'Press Edit to change entries, and pick one in the card at the top.',
					'Fill in each row. Source and Note say what it is, and + Add a row adds another under a category.',
					'Pick CAD or USD on each row. Type a minus for money back, and 0 if there was nothing.',
					'A row with a source or note is kept while its amount is empty, and is yellow. Show only what’s left lists those.',
					'Each row covers From to To. Whole year, or Whole period, is all of the entry’s dates; untick it to set others. × takes a row away.',
					'Missing a category? Press + Add a category. What you have typed stays.',
					'Press Done to save, or Cancel to drop what you typed.'
				]
			},
			{
				heading: 'What to enter',
				points: [
					'Each amount goes in once: income before tax under Income, then where it went under Deductions, Saving or Spending. Rental is separate.',
					'Stock pay: its full value under Income, its tax under Deductions, and what you keep under Saving.',
					'Money you put into savings or investments goes under Saving. Leave out other transfers between your own accounts, credit card payments, and investments rising or falling in value.',
					'Large “Small differences” (or “Left over”) on Sankey usually means something is missing or counted twice.'
				]
			},
			{
				heading: 'Earlier years',
				points: [
					'Press Edit, pick Typed totals in the card at the top, to change yearly totals, in CAD. + Add a past year adds a column.',
					'If a year has typed totals, the table keeps them, and payments you enter feed only Sankey.'
				]
			},
			{
				heading: 'Where to find the figures',
				points: [
					'Income and deductions: your tax slips or last pay statement of the year.',
					'Saving: pay statements and account statements.',
					'Spending: your budgeting app or card statements.',
					'Rental: your rent and expense records.'
				]
			},
			{
				heading: 'Sankey',
				points: [
					'Draws a diagram of one entry from its lines. It draws the entry picked in the card at the top.',
					'To add or change amounts, press Edit, type them and press Done.',
					'Change in bank balance is how much your checking and credit card balances improved, less last year’s tax refund. Small differences is the rest.',
					'Type the figures if your balances weren’t recorded near the start and end, and to give the refund.',
					'Before sharing a diagram, choose % or ✕ at its top right to leave dollar amounts off it. The bands keep their widths.',
					'A year with only typed totals has no diagram until its amounts are entered.'
				]
			}
		]
	},
	{
		id: 'snapshots',
		title: 'Snapshots',
		summary: 'The dates your history and growth are measured at.',
		sections: [
			{
				points: [
					'Record snapshot, at the top right, records one.',
					'PDF saves that snapshot’s figures to read on a phone. An older one leaves out the plan, and uses today’s milestones and retirement settings.',
					'Each row shows net worth, the change since the one before and growth figures.',
					'Edit changes the notes or the date (an imported one keeps its date). Delete removes the date from charts but keeps the balances.',
					'Why? explains that row’s change.'
				]
			}
		]
	},
	{
		id: 'history',
		title: 'History',
		summary: 'Every balance you have entered, by date and account.',
		sections: [
			{
				points: [
					'A cell is filled only if that account was entered on that date, with the change from its entry before.',
					'Tick Show closed to include closed accounts.',
					'Tick a date, an account or a single balance, then Delete selected. Undo shows right after.'
				]
			}
		]
	},
	{
		id: 'settings',
		title: 'Settings',
		summary: 'Your database, backups and lists.',
		sections: [
			{
				points: [
					'Open, rename or save your database as a new file, or load the sample to try things safely.',
					'NeWT backs up daily. Back up now, restore or export from here.',
					'Edit lists changes account types and tax treatments.',
					'Edit securities and classes sets what each holding counts as.',
					'Set up the chat assistant with your own Claude plan or API key.'
				]
			}
		]
	}
];

/** The topic for the screen at `path`; the overview when it has none. */
export function helpTopicFor(path: string): string {
	const first = path.split('/')[1] ?? '';
	const id = first === 'why' ? 'dashboard' : first === 'groups' ? 'accounts' : first;
	return helpTopics.some((t) => t.id === id) ? id : 'overview';
}
