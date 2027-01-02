// Made-up data and a fake core for the component tests. Not used by the app.

import { mockIPC } from '@tauri-apps/api/mocks';
import type {
	AccountChart,
	AccountDetail,
	AccountInput,
	AccountsOverview,
	AllocationScreen,
	Amount,
	AssistantStatus,
	DashboardScreen,
	EntryForm,
	DeleteCheck,
	FormChoices,
	MilestonesScreen,
	HistoryScreen,
	GroupRow,
	HoldingsPreview,
	ListsScreen,
	RestorePreview,
	SecuritiesScreen,
	SettingsScreen,
	SuggestedPaths,
	SnapshotCheck,
	SnapshotsScreen,
	WhyScreen,
	SimulationScreen
} from './bindings.ts';

export function amount(text: string, currency = 'CAD'): Amount {
	return { amount: text.replace(/,/g, ''), currency, text };
}

export const overview: AccountsOverview = {
	as_of: '2026-12-20',
	display_currency: 'CAD',
	open_count: 3,
	net_worth: amount('201,400.00'),
	missing_rates: [],
	sorted: [],
	closed: [],
	type_names: ['Cash', 'Mortgage'],
	filtered: null,
	sections: [
		{
			title: 'Cash',
			type_name: 'Cash',
			total: amount('1,000.00'),
			subsections: [
				{
					title: 'Example Bank',
					total: null,
					accounts: [
						{
							id: 'acc-chequing',
							name: 'Chequing',
							number_hint: '1234',
							type_name: 'Cash',
							category: 'asset',
							institution: 'Example Bank',
							tax_treatment: null,
							group: null,
							currency: 'CAD',
							ownership_percent: '100',
							balance: amount('1,000.00'),
							share: amount('1,000.00'),
							updated_on: '2026-12-01',
							closed_on: null,
							has_entries: true,
							first_entry_on: null,
							updated_today: false,
							updated_this_week: false,
							inline_editable: true,
							edit_amount: '1000',
							partial: null
						}
					]
				}
			]
		},
		{
			title: 'Mortgage',
			type_name: 'Mortgage',
			total: amount('-300,000.00'),
			subsections: [
				{
					title: 'No institution',
					total: null,
					accounts: [
						{
							id: 'acc-mortgage',
							name: 'Mortgage',
							number_hint: null,
							type_name: 'Mortgage',
							category: 'liability',
							institution: null,
							tax_treatment: null,
							group: 'Home',
							currency: 'CAD',
							ownership_percent: '50',
							balance: amount('-600,000.00'),
							share: amount('-300,000.00'),
							updated_on: '2026-12-01',
							closed_on: null,
							has_entries: true,
							first_entry_on: null,
							updated_today: false,
							updated_this_week: false,
							inline_editable: true,
							edit_amount: '600000',
							partial: null
						},
						{
							id: 'acc-new',
							name: 'Second mortgage',
							number_hint: null,
							type_name: 'Mortgage',
							category: 'liability',
							institution: null,
							tax_treatment: null,
							group: null,
							currency: 'CAD',
							ownership_percent: '100',
							balance: null,
							share: null,
							updated_on: null,
							closed_on: null,
							has_entries: false,
							first_entry_on: null,
							updated_today: false,
							updated_this_week: false,
							inline_editable: true,
							edit_amount: null,
							partial: null
						}
					]
				}
			]
		}
	]
};

export const detail: AccountDetail = {
	id: 'acc-broker',
	name: 'Example Brokerage',
	institution: 'Example Broker',
	type_name: 'Investment',
	category: 'asset',
	tax_treatment: 'TFSA',
	group: null,
	currency: 'USD',
	default_ownership_percent: '100',
	credit_limit: null,
	number_hint: '9876',
	opened_on: '2020-01-15',
	closed_on: null,
	notes: null,
	display_currency: 'CAD',
	today: '2026-12-20',
	missing_rates: [],
	asset_class: 'Equities',
	holdings_classed: false,
	beneficiaries: [],
	entries: [
		{
			id: 'ent-2',
			date: '2026-12-01',
			balances: [
				{ kind: 'cash', amount: amount('100.00', 'USD') },
				{ kind: 'invested', amount: amount('900.00', 'USD') }
			],
			total: amount('1,000.00', 'USD'),
			ownership_percent: '100',
			share: amount('1,400.00'),
			book_value: null,
			appreciation: null,
			notes: 'Made-up entry',
			holdings: []
		},
		{
			id: 'ent-1',
			date: '2026-09-30',
			balances: [{ kind: 'invested', amount: amount('800.00', 'USD') }],
			total: amount('800.00', 'USD'),
			ownership_percent: '100',
			share: amount('1,100.00'),
			book_value: null,
			appreciation: null,
			notes: null,
			holdings: []
		}
	]
};

export const choices: FormChoices = {
	types: [
		{ id: 'type-cash', name: 'Cash', category: 'asset', default_class_label: 'Cash' },
		{ id: 'type-card', name: 'Credit card', category: 'liability', default_class_label: '' }
	],
	tax_treatments: [{ id: 'tax-tfsa', name: 'TFSA' }],
	groups: [{ id: 'grp-home', name: 'Home' }],
	currencies: ['CAD', 'USD'],
	part_kinds: ['cash', 'invested', 'other'],
	classes: [
		{ value: 'cl-eq', label: 'Equities' },
		{ value: 'cl-us', label: 'Equities / US equity' },
		{ value: 'cl-cash', label: 'Cash' }
	]
};

export const blankAccount: AccountInput = {
	id: '',
	name: '',
	institution: '',
	type_id: 'type-cash',
	tax_treatment_id: '',
	group_id: '',
	currency: 'CAD',
	default_ownership: '100',
	credit_limit: '',
	number_hint: '',
	opened_on: '',
	notes: '',
	asset_class_id: '',
	classify_by_holdings: true,
	cost_basis: null,
	beneficiaries: []
};

export const newEntry: EntryForm = {
	input: {
		id: '',
		account_id: 'acc-broker',
		date: '2026-12-20',
		ownership: '100',
		notes: '',
		balances: [
			{ kind: 'cash', currency: 'USD', amount: '' },
			{ kind: 'invested', currency: 'USD', amount: '' }
		],
		holdings: []
	},
	account_name: 'Example Brokerage',
	account_currency: 'USD',
	mode: 'balance',
	can_use_holdings: true,
	holdings_first: false,
	tracks_holdings: false,
	default_balances: [{ kind: 'cash', currency: 'USD', amount: '' }],
	currencies: ['USD', 'CAD'],
	security_choices: [
		{
			id: 'sec-exa',
			label: 'EXA · Example US Equity ETF (USD)',
			currency: 'USD',
			kind: 'invested'
		},
		{ id: 'sec-cad', label: 'CAD cash', currency: 'CAD', kind: 'currency' }
	]
};

export const holdingsEntry: EntryForm = {
	...newEntry,
	mode: 'holdings',
	input: {
		...newEntry.input,
		balances: [],
		holdings: [
			{ security_id: 'sec-exa', value: '', quantity: '', cost: '' },
			{ security_id: 'sec-cad', value: '', quantity: '', cost: '' }
		]
	}
};

export const holdingsPreview: HoldingsPreview = {
	balances: [],
	summary: 'Balance: Invested 14,000.00 USD, Cash 1,000.00 CAD',
	note: ''
};

export const groups: GroupRow[] = [
	{
		id: 'grp-home',
		name: 'Home',
		notes: 'House and mortgage',
		account_count: 2
	}
];

export const listsScreen: ListsScreen = {
	types: [
		{
			id: 'ty-cash',
			name: 'Cash',
			category: 'asset',
			default_part_kind: 'cash',
			default_class_id: 'cl-cash',
			default_class_label: 'Cash',
			account_count: 2,
			first: true,
			last: false
		},
		{
			id: 'ty-inv',
			name: 'Investment',
			category: 'asset',
			default_part_kind: 'invested',
			default_class_id: '',
			default_class_label: '',
			account_count: 1,
			first: false,
			last: false
		},
		{
			id: 'ty-mtg',
			name: 'Mortgage',
			category: 'liability',
			default_part_kind: 'other',
			default_class_id: '',
			default_class_label: '',
			account_count: 0,
			first: false,
			last: true
		}
	],
	tax_treatments: [
		{
			id: 'tx-tfsa',
			name: 'TFSA',
			tax_class: 'tax_free',
			account_count: 1,
			first: true,
			last: false
		},
		{
			id: 'tx-unr',
			name: 'Unregistered',
			tax_class: 'taxable',
			account_count: 0,
			first: false,
			last: true
		}
	],
	categories: [
		{ value: 'asset', label: 'Asset' },
		{ value: 'liability', label: 'Liability' }
	],
	part_kinds: [
		{ value: 'cash', label: 'Cash' },
		{ value: 'invested', label: 'Invested' },
		{ value: 'other', label: 'Other' }
	],
	tax_classes: [
		{ value: 'tax_free', label: 'Tax free' },
		{ value: 'tax_deferred', label: 'Tax deferred' },
		{ value: 'taxable', label: 'Taxable' }
	],
	class_choices: [
		{ value: 'cl-eq', label: 'Equities' },
		{ value: 'cl-us', label: 'Equities / US equity' },
		{ value: 'cl-cash', label: 'Cash' }
	]
};

export const securitiesScreen: SecuritiesScreen = {
	classes: [
		{
			id: 'cl-eq',
			name: 'Equities',
			parent_id: '',
			depth: 0,
			used_by: 'Nothing',
			first: true,
			last: false,
			has_children: true
		},
		{
			id: 'cl-us',
			name: 'US equity',
			parent_id: 'cl-eq',
			depth: 1,
			used_by: '1 security, 1 account',
			first: true,
			last: true,
			has_children: false
		},
		{
			id: 'cl-cash',
			name: 'Cash',
			parent_id: '',
			depth: 0,
			used_by: '1 security',
			first: false,
			last: true,
			has_children: false
		}
	],
	securities: [
		{
			id: 'sec-exa',
			symbol: 'EXA',
			exchange: 'TSX',
			name: 'Example US Equity ETF',
			kind: 'invested',
			kind_label: 'Investment',
			currency: 'USD',
			class_id: 'cl-us',
			class_label: 'Equities / US equity',
			notes: '',
			holding_count: 4,
			locked: true,
			locked_note: "Used by 4 holdings; kind and currency can't change."
		},
		{
			id: 'sec-cad',
			symbol: '',
			exchange: '',
			name: 'CAD cash',
			kind: 'currency',
			kind_label: 'Cash',
			currency: 'CAD',
			class_id: 'cl-cash',
			class_label: 'Cash',
			notes: '',
			holding_count: 0,
			locked: false,
			locked_note: ''
		}
	],
	kinds: [
		{ value: 'invested', label: 'Investment' },
		{ value: 'cash_like', label: 'Cash-like (counts as cash)' },
		{ value: 'currency', label: 'Cash' }
	],
	class_choices: [
		{ value: 'cl-eq', label: 'Equities' },
		{ value: 'cl-us', label: 'Equities / US equity' },
		{ value: 'cl-cash', label: 'Cash' }
	],
	parent_choices: [
		{ value: 'cl-eq', label: 'Equities' },
		{ value: 'cl-cash', label: 'Cash' }
	],
	cash_class_id: 'cl-cash'
};

// --- Chat (spec 039) --------------------------------------------------------

export function assistantStatus(over: Partial<AssistantStatus> = {}): AssistantStatus {
	return {
		provider: 'plan',
		api_key: false,
		key_problem: null,
		claude: 'ready',
		claude_path: '/opt/example/claude',
		chosen_claude_path: null,
		model: 'claude-opus-5-6',
		models: [
			{ id: 'claude-opus-5-6', name: 'Claude Opus 5.6', price: 'US$4 in, US$20 out' },
			{ id: 'claude-haiku-5-5', name: 'Claude Haiku 5.5', price: 'US$0.10 in, US$0.50 out' }
		],
		prices_date: '2026-12-26',
		...over
	};
}

export type Call = { cmd: string; args: Record<string, unknown> };

/**
 * Replaces the Tauri commands with `answers` (a value, or a function of the
 * arguments that returns one or throws). Returns the list of calls made.
 */
/** "Your plan" before anything is typed. */
export const noSimulation: SimulationScreen = {
	currency: 'CAD',
	plans: [],
	plan: {
		id: '',
		name: 'Plan 1',
		retire_age: '',
		last_age: '95',
		must: '',
		nice: '0',
		saving: '',
		tax_rate: '0',
		cut_on: true,
		cut_by: '50',
		cut_below: '20',
		invested_as: 'today',
		lower_returns: '0'
	},
	starts_from: null,
	left_out: [],
	invested: "today's mix",
	choices: [],
	classes: [],
	missing: 'Add the age to retire at.',
	stamp: '',
	saved: []
};

export function fakeCore(
	given: Record<string, unknown | ((args: Record<string, unknown>) => unknown)>
): Call[] {
	// The account screen also asks for its chart, and the Lists screen for the
	// type colours; most tests don't care.
	const answers: Record<string, unknown> = {
		account_chart: noAccountChart,
		database_opening_message: 'Opening your database…',
		type_colours: [],
		// Retirement also reads the plan; most tests don't care.
		simulation_screen: noSimulation,
		dashboard_currency: 'CAD',
		fetch_income_rates: { saved: false, error: null },
		today_rate: null,
		fetch_today_rate: false,
		assistant_status: assistantStatus(),
		assistant_check: assistantStatus(),
		assistant_new_chat: null,
		// Recording a snapshot offers its PDF; cancelled unless a test says.
		snapshot_pdf_suggestion: 'NeWT snapshot 2026-12-20.pdf',
		'plugin:dialog|save': null,
		...given
	};
	const calls: Call[] = [];
	mockIPC((cmd, args) => {
		const a = (args ?? {}) as Record<string, unknown>;
		calls.push({ cmd, args: a });
		if (!(cmd in answers)) throw new Error(`No fake for command ${cmd}`);
		const answer = answers[cmd];
		return typeof answer === 'function'
			? (answer as (args: Record<string, unknown>) => unknown)(a)
			: answer;
	});
	return calls;
}

export function snapshotCheck(over: Partial<SnapshotCheck> = {}): SnapshotCheck {
	return {
		date: '2026-12-20',
		existing: false,
		stale: [],
		net_worth: amount('301,000.00'),
		missing_rates: [],
		last_snapshot: '2026-09-30',
		change: amount('+600.00'),
		unchanged_count: 0,
		...over
	};
}

// --- Dashboard (spec 011) ---------------------------------------------------

export const noAccountChart: AccountChart = {
	currency: 'CAD',
	owed: false,
	has_book_value: false,
	points: []
};

export const propertyChart: AccountChart = {
	currency: 'CAD',
	owed: false,
	has_book_value: true,
	points: [
		{
			date: '2025-01-01',
			value: amount('500,000.00'),
			book_value: amount('400,000.00')
		},
		{
			date: '2026-09-30',
			value: amount('600,000.00'),
			book_value: amount('400,000.00')
		}
	]
};

function dashboardIn(currency: string): DashboardScreen {
	const a = (text: string) => amount(text, currency);
	return {
		today: '2026-12-20',
		display_currency: currency,
		range: 'all',
		trends_range: 'all',
		has_accounts: true,
		has_entries: true,
		title: 'Your net worth is up 12% over the last year',
		last_snapshot: '2026-12-01',
		net_worth: a('301,000.00'),
		since_last_snapshot: a('+1,234.00'),
		growth: {
			date: '2026-12-01',
			since_previous: a('+5,000.00'),
			over_year: a('-3,000.00'),
			per_month_2y: a('+2,500.00'),
			per_month_all_time: null,
			unavailable: false
		},
		untaxed: null,
		composition: {
			rows: [
				{
					type_name: 'Cash',
					category: 'asset',
					value: a('1,000.00'),
					less_loans: null,
					partly_netted: false,
					share: '0%',
					in_ring: true
				},
				{
					type_name: 'Property',
					category: 'asset',
					value: a('450,000.00'),
					less_loans: null,
					partly_netted: false,
					share: '100%',
					in_ring: true
				},
				{
					type_name: 'Mortgage',
					category: 'liability',
					value: a('-150,000.00'),
					less_loans: null,
					partly_netted: false,
					share: null,
					in_ring: false
				}
			],
			net_worth: a('301,000.00')
		},
		chart: {
			types: [
				{ name: 'Cash', category: 'asset' },
				{ name: 'Property', category: 'asset' },
				{ name: 'Mortgage', category: 'liability' }
			],
			points: [
				{
					date: '2025-12-01',
					net_worth: a('250,000.00'),
					by_type: [a('1,000.00'), a('400,000.00'), a('-151,000.00')]
				},
				{
					date: '2026-12-01',
					net_worth: a('301,000.00'),
					by_type: [a('1,000.00'), a('450,000.00'), a('-150,000.00')]
				}
			],
			left_out: 0
		},
		trends: [
			{
				key: 'type:cash',
				title: 'Cash',
				kind: 'line',
				type_name: 'Cash',
				latest: a('1,000.00'),
				points: [
					{ date: '2025-12-01', value: a('1,000.00'), since: null },
					{ date: '2026-12-01', value: a('1,000.00'), since: null }
				]
			},
			{
				key: 'debt',
				title: 'Total debt',
				kind: 'line',
				type_name: null,
				latest: a('150,000.00'),
				points: [
					{ date: '2025-12-01', value: a('151,000.00'), since: null },
					{ date: '2026-12-01', value: a('150,000.00'), since: null }
				]
			},
			{
				key: 'snapshot-changes',
				title: 'Change at each snapshot',
				kind: 'bars',
				type_name: null,
				latest: null,
				points: [{ date: '2026-12-01', value: a('+51,000.00'), since: '2025-12-01' }]
			}
		],
		extra_charts: {
			yoy: {
				bars: [
					{ date: '2025-12-01', percent: '-4.0', text: '-4.0%', change: a('-3,000.00'), positive: false },
					{ date: '2026-12-01', percent: '12.3', text: '+12.3%', change: a('+33,000.00'), positive: true }
				],
				summary: '12.3% over the year before the last snapshot'
			},
			appreciation: {
				points: [
					{ date: '2025-12-01', book_value: a('400,000.00'), appreciation: a('+40,000.00'), total: a('440,000.00') },
					{ date: '2026-12-01', book_value: a('400,000.00'), appreciation: a('+50,000.00'), total: a('450,000.00') }
				],
				summary: `Worth 450,000.00 ${currency} now.`
			},
			allocation_pie: {
				currency,
				total: a('451,000.00'),
				slices: [
					{ label: 'Real estate', amount: a('450,000.00'), share: '0.9978', share_text: '99.8%', color_index: 1 },
					{ label: 'Unclassified', amount: a('1,000.00'), share: '0.0022', share_text: '0.2%', color_index: null }
				],
				excluded: `Not shown (debts exceed assets): Equities (-12,000.00 ${currency}).`,
				missing_rate: null
			},
			allocation_time: {
				classes: [
					{ label: 'Real estate', color_index: 1 },
					{ label: 'Unclassified', color_index: null }
				],
				columns: [
					{ date: '2025-12-01', shares: ['0.99', '0.01'], share_texts: ['99.0%', '1.0%'], amounts: [a('440,000.00'), a('1,000.00')], estimated: false },
					{ date: '2026-12-01', shares: ['0.9978', '0.0022'], share_texts: ['99.8%', '0.2%'], amounts: [a('450,000.00'), a('1,000.00')], estimated: false }
				],
				left_out: 0,
				summary: 'Largest at the last snapshot, 2026-12-01: Real estate 99.8%'
			}
		},
		hover_values: true,
		chart_choices: [
			{ key: 'type:cash', title: 'Cash', shown: true, has_data: true },
			{ key: 'debt', title: 'Total debt', shown: true, has_data: true },
			{ key: 'snapshot-changes', title: 'Change at each snapshot', shown: true, has_data: true },
			{ key: 'yoy', title: 'Year-over-year growth', shown: true, has_data: true },
			{ key: 'appreciation', title: 'Assets and appreciation', shown: true, has_data: true },
			{ key: 'allocation-pie', title: 'Allocation by class', shown: true, has_data: true },
			{ key: 'allocation-time', title: 'Allocation over time', shown: true, has_data: true }
		],
		missing_rates: [],
		notes: []
	};
}

export const dashboardScreen: DashboardScreen = dashboardIn('CAD');
export const dashboardScreenUsd: DashboardScreen = dashboardIn('USD');

export const emptyDashboard: DashboardScreen = {
	...dashboardScreen,
	has_accounts: false,
	has_entries: false,
	title: 'Dashboard',
	last_snapshot: null,
	net_worth: amount('0.00'),
	since_last_snapshot: null,
	growth: null,
	composition: null,
	untaxed: null,
	chart: { types: [], points: [], left_out: 0 },
	trends: []
};

// --- Settings (spec 008) ---------------------------------------------------

export const settingsScreen: SettingsScreen = {
	backup_folder: '/data/NeWT/backups',
	folder_is_default: true,
	last_backup: '20 Dec 2026, 9:30',
	last_error: null
};

export const suggestedPaths: SuggestedPaths = {
	backup: '/data/NeWT/backups/NeWT backup 2026-12-20.sqlite',
	json: 'NeWT export 2026-12-20.json'
};

export const restorePreview: RestorePreview = {
	backup: {
		newest_change: '2026-11-30',
		accounts: 5,
		entries: 40,
		checkins: 8
	},
	current: {
		newest_change: '2026-12-20',
		accounts: 6,
		entries: 45,
		checkins: 9
	},
	safety_folder: '/data/NeWT/backups'
};

// --- Snapshots list (spec 014) ---------------------------------------------

export const snapshotsScreen: SnapshotsScreen = {
	display_currency: 'CAD',
	today: '2026-12-20',
	missing_rates: ['USD to CAD'],
	categories: ['Cash', 'Investment', 'Loans & cards'],
	rows: [
		{
			id: 'ck3',
			date: '2026-12-01',
			notes: 'year end',
			net_worth: amount('302,550.00'),
			change: amount('+250.00'),
			category_changes: [amount('-100.00'), amount('+300.00'), amount('+50.00')],
			linked_balances: 0,
			date_locked: false,
			year_end: false,
			history_notes: ['a made up History note'],
			growth: {
				avg_monthly: amount('+120.00'),
				yoy_change: amount('+1,500.00'),
				yoy: { value: '8.5', text: '+8.5%' },
				avg_monthly_2y: amount('+95.00'),
				current_monthly: amount('-40.00')
			}
		},
		{
			id: 'ck2',
			date: '2026-09-30',
			notes: null,
			net_worth: amount('302,300.00'),
			change: null,
			category_changes: [],
			linked_balances: 2,
			date_locked: true,
			year_end: false,
			history_notes: [],
			growth: { avg_monthly: null, yoy_change: null, yoy: null, avg_monthly_2y: null, current_monthly: null }
		},
		{
			id: 'ck1',
			date: '2026-06-30',
			notes: null,
			net_worth: null,
			change: null,
			category_changes: [],
			linked_balances: 0,
			date_locked: false,
			year_end: true,
			history_notes: [],
			growth: { avg_monthly: null, yoy_change: null, yoy: null, avg_monthly_2y: null, current_monthly: null }
		}
	]
};

export const noSnapshots: SnapshotsScreen = {
	...snapshotsScreen,
	rows: [],
	missing_rates: []
};

export const securityChoices = [
	{ id: 'sec-exa', label: 'EXA · Example US Equity ETF (USD)', currency: 'USD', kind: 'invested' },
	{ id: 'sec-usd', label: 'USD cash', currency: 'USD', kind: 'currency' }
];

// --- Paste holdings (spec 020) ----------------------------------------------

import type { PasteApplied, PasteLine, PasteReview } from './bindings.ts';

export function pasteLine(over: Partial<PasteLine> & { position: number }): PasteLine {
	return {
		status: 'matched',
		security_id: 'sec-exa',
		label: 'EXA · Example US Equity ETF (USD)',
		candidates: [],
		kind: 'invested',
		symbol: 'EXA',
		exchange: '',
		name: 'Example US Equity ETF',
		currency: 'USD',
		value: amount('5,000.00'),
		units: null,
		class_id: 'cls-us',
		class_label: 'Equities / US equity',
		message: '',
		combined: 1,
		...over
	};
}

export const pasteReview: PasteReview = {
	lines: [
		pasteLine({ position: 1 }),
		pasteLine({
			position: 2,
			status: 'new',
			security_id: null,
			label: 'EXMM · Example Money Market Fund (USD)',
			symbol: 'EXMM',
			value: amount('1,200.00'),
			class_id: null,
			class_label: ''
		})
	],
	as_of: '2026-12-15',
	as_of_note: 'The paste is dated 2026-12-15; this entry is dated 2026-12-20.',
	statement_total: amount('6,200.00'),
	statement_total_note: '',
	removed: [{ label: 'CAD cash', value: amount('50.00', 'CAD') }],
	problems: [],
	class_choices: [
		{ value: 'cls-us', label: 'Equities / US equity' },
		{ value: 'cls-cash', label: 'Cash' }
	],
	can_fill: true
};

export const pasteApplied: PasteApplied = {
	holdings: [
		{ security_id: 'sec-exa', value: '5000', quantity: '', cost: '' },
		{ security_id: 'sec-new', value: '1200', quantity: '', cost: '' }
	],
	security_choices: [
		...newEntry.security_choices,
		{ id: 'sec-new', label: 'EXMM · Example Money Market Fund (USD)', currency: 'USD', kind: 'cash_like' }
	],
	statement_total: '6200'
};

// --- Allocation (spec 022) --------------------------------------------------

export function allocationIn(
	currency: string,
	date = "2026-12-20",
): AllocationScreen {
	const a = (text: string) => amount(text, currency);
	const line = (
		label: string,
		depth: number,
		parent: string | null,
		text: string,
		share: string | null,
		shareText: string | null,
	) => ({
		label,
		depth,
		parent_label: parent,
		amount: a(text),
		share,
		share_text: shareText,
		target_share_text: null,
		target_amount: null,
		gauge: null,
		to_move: null,
		parts: [],
		estimated: false,
	});
	return {
		date,
		is_today: date === "2026-12-20",
		currency,
		dates: [
			{ value: "", label: "Today" },
			{ value: "2026-09-30", label: "2026-09-30" },
		],
		net_worth: a("1,000.00"),
		rows: [
			line("Equities", 0, null, "700.00", "0.7", "70.0%"),
			line("Canadian equity", 1, "Equities", "175.00", "0.25", "25.0%"),
			line("US equity", 1, "Equities", "525.00", "0.75", "75.0%"),
			line("Cash", 0, null, "250.00", "0.25", "25.0%"),
			line("Unclassified", 0, null, "50.00", "0.05", "5.0%"),
		],
		has_unclassified: true,
		targets: null,
		target_sets: [],
		has_untargeted_value: false,
	};
}

export const allocationScreen: AllocationScreen = allocationIn("CAD");
export const allocationScreenUsd: AllocationScreen = allocationIn("USD");

// --- History table (spec 028) ----------------------------------------------

const cellOf = (id: string, balance: string, extra: object = {}) => ({
	entry_id: id,
	balance,
	changes: [],
	notes: null,
	linked_to_snapshot: false,
	...extra
});

/** Two accounts and two dates; Chequing's second entry repeats the first. */
export const historyScreen: HistoryScreen = {
	today: '2026-12-20',
	currency: 'CAD',
	accounts: [
		{ id: 'a1', name: 'Chequing', institution: 'Example Bank', number_hint: '1234', currency: 'CAD', closed: false },
		{ id: 'a2', name: 'Brokerage', institution: null, number_hint: null, currency: 'USD', closed: false },
		{ id: 'a3', name: 'Old savings', institution: null, number_hint: null, currency: 'CAD', closed: true }
	],
	rows: [
		{
			date: '2026-11-01',
			snapshot: false,
			notes: [],
			net_worth: '5,000.00',
			settled: false,
			cells: [
				[cellOf('e3', '1,000.00', { changes: [{ text: '0.00', direction: 'same' }] })],
				[cellOf('e4', '2,000.00', { notes: 'statement', changes: [{ text: '+500.00', direction: 'up' }, { text: '-20.00 CAD', direction: 'down' }] })],
				[]
			]
		},
		{
			date: '2026-09-30',
			snapshot: true,
			notes: ['a made up History note'],
			net_worth: null,
			settled: true,
			cells: [[cellOf('e1', '1,000.00', { linked_to_snapshot: true })], [], [cellOf('e2', '50.00')]]
		}
	]
};

export const historyCheck: DeleteCheck = {
	entries: 2,
	dates: 1,
	accounts: 2,
	linked_to_snapshots: 1,
	snapshots_changed: ['2026-09-30'],
	accounts_emptied: ['Old savings']
};

const gauge = (fill: string, status: 'far' | 'near' | 'on' | 'over') => ({
	fill,
	status,
	text: `${Math.round(Number(fill) * 100)}% of target`,
	off: `${Math.abs(Math.round(Number(fill) * 100) - 100)}% ${Number(fill) < 1 ? 'under' : 'over'}`
});
const cell = (target: string, actual: string, gap: string) => ({ target, actual, gap, gauge: null, estimated: false, target_estimated: false });

/** A later, the next and a passed milestone, newest first. */
export const milestones: MilestonesScreen = {
	currency: 'CAD',
	missing_rate: null,
	has_targets: true,
	columns: [
		{ date: '2030-12-31', target: '$4,000', change: '+$1,500 from Dec 2027', kind: 'later', headline: '50% of goal · 4 years left', progress: '0.5', source: '', net_worth: '4000', bucket_sum: '', notes: '', has_typed_targets: false },
		{ date: '2027-12-31', target: '$2,500', change: '+$1,500 from Dec 2025', kind: 'next', headline: '80% of goal · 12 months left', progress: '0.8', source: '', net_worth: '2500', bucket_sum: '', notes: 'Pay off the car', has_typed_targets: false },
		{ date: '2025-12-31', target: '$1,000', change: '', kind: 'past', headline: '90% of goal', progress: '0.9', source: 'Snapshot of 2025-12-01', net_worth: '', bucket_sum: '1000', notes: '', has_typed_targets: true }
	],
	rows: [
		{ id: 'eq', kind: 'class', label: 'Equities', share: '60%', cells: [cell('2,400', '1,300', '-1,100'), { ...cell('1,500', '1,300', '-200'), gauge: gauge('0.87', 'near') }, cell('600', '500', '-100')] },
		{ id: 'us', kind: 'part', label: 'US equity', share: '50% of Equities', cells: [cell('1,200', '900', '-300'), { ...cell('750', '900', '+150'), gauge: gauge('1.2', 'over') }, { ...cell('300', '250', '-50'), estimated: true }] },
		{ id: 'net_worth', kind: 'net_worth', label: 'Net worth', share: null, cells: [cell('4,000', '2,000', '-2,000'), cell('2,500', '2,000', '-500'), cell('1,000', '900', '-100')] }
	],
	earlier: {
		dates: ['2025-12-31'],
		rows: [
			{ label: 'Investments', heading: true, cells: [] },
			{ label: 'Bonds', heading: false, cells: [{ target: '1,000', actual: '900' }] }
		],
		rent_now: '5,000'
	}
};

export const whyScreen: WhyScreen = {
	display_currency: 'CAD',
	today: '2026-12-20',
	from: '2026-09-30',
	to: '2026-12-20',
	from_choices: ['2026-09-30', '2026-06-30'],
	to_choices: ['2026-12-20', '2026-09-30', '2026-06-30'],
	start: amount('200,000.00'),
	end: amount('200,600.00'),
	change: amount('+600.00'),
	start_at: '60',
	end_at: '100',
	ticks: [
		{ at: '0', label: '$199k' },
		{ at: '100', label: '$201k' }
	],
	note: null,
	causes: [
		{
			label: 'Market prices',
			detail: 'From the units held on both dates',
			amount: amount('-900.00'),
			estimated: true,
			bar_left: '0',
			bar_width: '60',
			bar_from: '60',
			bar_to: '0',
			accounts: [{ id: 'broker', name: 'Brokerage', amount: amount('-900.00') }]
		},
		{
			label: 'Money in and out',
			detail: 'Pay, sale money and dividends, less spending. Moves between accounts cancel',
			amount: amount('+1,500.00'),
			estimated: false,
			bar_left: '0',
			bar_width: '100',
			bar_from: '0',
			bar_to: '100',
			accounts: [{ id: 'chequing', name: 'Chequing', amount: amount('+1,500.00') }]
		}
	]
};
