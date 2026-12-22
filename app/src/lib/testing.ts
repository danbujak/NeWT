// Made-up data and a fake core for the component tests. Not used by the app.

import { mockIPC } from '@tauri-apps/api/mocks';
import type {
	AccountChart,
	AccountDetail,
	AccountInput,
	AccountsOverview,
	AllocationScreen,
	Amount,
	DashboardScreen,
	EntryForm,
	DeleteCheck,
	FormChoices,
	HistoryScreen,
	GroupRow,
	HoldingsPreview,
	ListsScreen,
	RestorePreview,
	RowCheck,
	SecuritiesScreen,
	SettingsScreen,
	SuggestedPaths,
	SnapshotCheck,
	SnapshotsScreen,
	UpdateAllScreen,
	UpdateRow,
	UpdateSummary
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
							inline_editable: true,
							edit_amount: '1000'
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
							inline_editable: true,
							edit_amount: '600000'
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
							inline_editable: true,
							edit_amount: null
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
	classification_note: 'Counts in Equities.',
	entries: [
		{
			id: 'ent-2',
			date: '2026-12-01',
			parts: [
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
			parts: [{ kind: 'invested', amount: amount('800.00', 'USD') }],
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
	classify_by_holdings: true
};

export const newEntry: EntryForm = {
	input: {
		id: '',
		account_id: 'acc-broker',
		date: '2026-12-20',
		ownership: '100',
		book_value: '',
		notes: '',
		parts: [
			{ kind: 'cash', currency: 'USD', amount: '' },
			{ kind: 'invested', currency: 'USD', amount: '' }
		],
		holdings: []
	},
	book_value_allowed: true,
	account_name: 'Example Brokerage',
	account_currency: 'USD',
	mode: 'parts',
	can_use_holdings: true,
	default_parts: [{ kind: 'cash', currency: 'USD', amount: '' }],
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
		parts: [],
		holdings: [
			{ security_id: 'sec-exa', value: '', quantity: '' },
			{ security_id: 'sec-cad', value: '', quantity: '' }
		]
	}
};

export const holdingsPreview: HoldingsPreview = {
	parts: [],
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

export type Call = { cmd: string; args: Record<string, unknown> };

/**
 * Replaces the Tauri commands with `answers` (a value, or a function of the
 * arguments that returns one or throws). Returns the list of calls made.
 */
export function fakeCore(
	given: Record<string, unknown | ((args: Record<string, unknown>) => unknown)>
): Call[] {
	// The account screen also asks for its chart; most tests don't care.
	const answers: Record<string, unknown> = {
		account_chart: noAccountChart,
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

// --- Update all (spec 010) -------------------------------------------------

export const updateSummary: UpdateSummary = {
	net_worth: amount('301,000.00'),
	missing_rates: [],
	last_snapshot: '2026-09-30',
	change: amount('+600.00'),
	updated: 0,
	total: 2,
	snapshot_on_date: false
};

export const updateAllScreen: UpdateAllScreen = {
	date: '2026-12-20',
	today: '2026-12-20',
	display_currency: 'CAD',
	summary: updateSummary,
	sections: [
		{
			type_name: 'Cash',
			accounts: [
				{
					id: 'acc-chequing',
					name: 'Chequing',
					number_hint: '1234',
					institution: 'Example Bank',
					tax_treatment: null,
					type_name: 'Cash',
					category: 'asset',
					currency: 'CAD',
					last_balance: amount('1,000.00'),
					last_on: '2026-09-30',
					stale: true,
					offer_unchanged: true,
					show_ownership: false,
					show_book_value: false,
					holdings_mode: false,
					can_enter_holdings: true,
					holdings: [],
					start: {
						account_id: 'acc-chequing',
						ownership: '100',
						book_value: '',
						parts: [{ kind: 'cash', currency: 'CAD', amount: '1000', added: false }],
						holdings: [],
						statement_total: '',
						use_holdings: false
					}
				}
			]
		},
		{
			type_name: 'Property',
			accounts: [
				{
					id: 'acc-house',
					name: '12 Main St.',
					institution: null,
					tax_treatment: null,
					type_name: 'Property',
					category: 'asset',
					currency: 'CAD',
					last_balance: amount('600,000.00'),
					last_on: '2026-09-30',
					stale: true,
					offer_unchanged: false,
					show_ownership: true,
					show_book_value: true,
					holdings_mode: false,
					can_enter_holdings: true,
					holdings: [],
					start: {
						account_id: 'acc-house',
						ownership: '50',
						book_value: '400000',
						parts: [
							{
								kind: 'other',
								currency: 'CAD',
								amount: '600000',
								added: false
							}
						],
						holdings: [],
						statement_total: '',
						use_holdings: false
					}
				}
			]
		}
	]
};

export function rowCheck(over: Partial<RowCheck> = {}): RowCheck {
	return {
		parts: [{ changed: false, difference: null }],
		holdings: [],
		total: { in_account_currency: null, by_currency: [], text: '' },
		statement: { state: 'none', difference: null, message: '' },
		errors: [],
		blocked: (over.errors ?? []).some((e) => e.field !== 'statement_total'),
		changed: false,
		...over
	};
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
		composition: {
			assets_total: a('451,000.00'),
			rows: [
				{
					type_name: 'Cash',
					category: 'asset',
					value: a('1,000.00'),
					share: '0%',
					in_ring: true
				},
				{
					type_name: 'Property',
					category: 'asset',
					value: a('450,000.00'),
					share: '100%',
					in_ring: true
				},
				{
					type_name: 'Mortgage',
					category: 'liability',
					value: a('-150,000.00'),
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
				summary: { latest: a('1,000.00'), change: a('0.00') },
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
				summary: { latest: a('150,000.00'), change: a('-1,000.00') },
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
				summary: null,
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
				excluded: `Not shown: Equities (-12,000.00 ${currency}), because its debts exceed its assets.`,
				missing_rate: null
			},
			allocation_time: {
				classes: [
					{ label: 'Real estate', color_index: 1 },
					{ label: 'Unclassified', color_index: null }
				],
				columns: [
					{ date: '2025-12-01', shares: ['0.99', '0.01'], share_texts: ['99.0%', '1.0%'], amounts: [a('440,000.00'), a('1,000.00')] },
					{ date: '2026-12-01', shares: ['0.9978', '0.0022'], share_texts: ['99.8%', '0.2%'], amounts: [a('450,000.00'), a('1,000.00')] }
				],
				left_out: 0,
				summary: 'Largest at the last snapshot, 2026-12-01: Real estate 99.8%'
			}
		},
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
	rows: [
		{
			id: 'ck3',
			date: '2026-12-01',
			notes: 'year end',
			net_worth: amount('302,550.00'),
			change: amount('+250.00'),
			linked_balances: 0,
			date_locked: false
		},
		{
			id: 'ck2',
			date: '2026-09-30',
			notes: null,
			net_worth: amount('302,300.00'),
			change: null,
			linked_balances: 2,
			date_locked: true
		},
		{
			id: 'ck1',
			date: '2026-06-30',
			notes: null,
			net_worth: null,
			change: null,
			linked_balances: 0,
			date_locked: false
		}
	]
};

export const noSnapshots: SnapshotsScreen = {
	...snapshotsScreen,
	rows: [],
	missing_rates: []
};

/** A brokerage row typed as holdings, with made-up values. */
export const holdingsRow: UpdateRow = {
	id: 'acc-broker',
	name: 'Example Brokerage',
	number_hint: null,
	institution: 'Example Broker',
	tax_treatment: null,
	type_name: 'Investment',
	category: 'asset',
	currency: 'USD',
	last_balance: amount('1,000.00', 'USD'),
	last_on: '2026-09-30',
	stale: true,
	offer_unchanged: true,
	show_ownership: false,
	show_book_value: false,
	holdings_mode: true,
	can_enter_holdings: false,
	holdings: [
		{
			security_id: 'sec-exa',
			symbol: 'EXA',
			name: 'Example US Equity ETF',
			class_label: 'Equities / US equity',
			kind_label: 'Investment',
			value: amount('900.00', 'USD'),
			quantity: null
		},
		{
			security_id: 'sec-usd',
			symbol: '',
			name: 'USD cash',
			class_label: 'Cash',
			kind_label: 'Cash',
			value: amount('100.00', 'USD'),
			quantity: null
		}
	],
	start: {
		account_id: 'acc-broker',
		ownership: '100',
		book_value: '',
		parts: [],
		holdings: [
			{ security_id: 'sec-exa', value: '900', quantity: '', added: false },
			{ security_id: 'sec-usd', value: '100', quantity: '', added: false }
		],
		statement_total: '',
		use_holdings: true
	}
};

export const holdingsScreen: UpdateAllScreen = {
	...updateAllScreen,
	sections: [{ type_name: 'Investment', accounts: [holdingsRow] }, ...updateAllScreen.sections]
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
		{ security_id: 'sec-exa', value: '5000', quantity: '' },
		{ security_id: 'sec-new', value: '1200', quantity: '' }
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
		to_move: null,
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
	same_as_previous: false,
	holdings: false,
	notes: null,
	linked_to_snapshot: false,
	...extra
});

/** Two accounts and two dates; Chequing's second entry repeats the first. */
export const historyScreen: HistoryScreen = {
	today: '2026-12-20',
	from: '2026-01-01',
	earliest: '2025-06-01',
	accounts: [
		{ id: 'a1', name: 'Chequing', institution: 'Example Bank', number_hint: '1234', currency: 'CAD', closed: false },
		{ id: 'a2', name: 'Brokerage', institution: null, number_hint: null, currency: 'USD', closed: false },
		{ id: 'a3', name: 'Old savings', institution: null, number_hint: null, currency: 'CAD', closed: true }
	],
	rows: [
		{
			date: '2026-11-01',
			snapshot: false,
			cells: [[cellOf('e3', '1,000.00', { same_as_previous: true })], [cellOf('e4', '2,000.00', { holdings: true, notes: 'statement' })], []]
		},
		{
			date: '2026-09-30',
			snapshot: true,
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
