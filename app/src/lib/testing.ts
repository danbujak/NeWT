// Made-up data and a fake core for the component tests. Not used by the app.

import { mockIPC } from '@tauri-apps/api/mocks';
import type {
	AccountDetail,
	AccountInput,
	AccountsOverview,
	Amount,
	CheckinDraft,
	CheckinPreview,
	CheckinScreen,
	EntryForm,
	FormChoices,
	GroupRow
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
							first_entry_on: null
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
							first_entry_on: null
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
							first_entry_on: null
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
	entries: [
		{
			id: 'ent-2',
			date: '2026-12-01',
			in_checkin: false,
			parts: [
				{ kind: 'cash', amount: amount('100.00', 'USD') },
				{ kind: 'invested', amount: amount('900.00', 'USD') }
			],
			total: amount('1,000.00', 'USD'),
			ownership_percent: '100',
			share: amount('1,400.00'),
			book_value: null,
			appreciation: null,
			notes: 'Made-up entry'
		},
		{
			id: 'ent-1',
			date: '2026-09-30',
			in_checkin: true,
			parts: [{ kind: 'invested', amount: amount('800.00', 'USD') }],
			total: amount('800.00', 'USD'),
			ownership_percent: '100',
			share: amount('1,100.00'),
			book_value: null,
			appreciation: null,
			notes: null
		}
	]
};

export const choices: FormChoices = {
	types: [
		{ id: 'type-cash', name: 'Cash', category: 'asset' },
		{ id: 'type-card', name: 'Credit card', category: 'liability' }
	],
	tax_treatments: [{ id: 'tax-tfsa', name: 'TFSA' }],
	groups: [{ id: 'grp-home', name: 'Home' }],
	currencies: ['CAD', 'USD'],
	part_kinds: ['cash', 'invested', 'other']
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
	notes: ''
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
		]
	},
	book_value_allowed: true,
	account_name: 'Example Brokerage',
	account_currency: 'USD'
};

export const groups: GroupRow[] = [
	{ id: 'grp-home', name: 'Home', notes: 'House and mortgage', account_count: 2 }
];

export type Call = { cmd: string; args: Record<string, unknown> };

/**
 * Replaces the Tauri commands with `answers` (a value, or a function of the
 * arguments that returns one or throws). Returns the list of calls made.
 */
export function fakeCore(
	answers: Record<string, unknown | ((args: Record<string, unknown>) => unknown)>
): Call[] {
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

export const checkinDraft: CheckinDraft = {
	version: 1,
	date: '2026-12-20',
	fx_rate: '',
	fx_typed: false,
	fx_source: '',
	fx_rate_date: '',
	fx_for: '',
	rows: [
		{
			account_id: 'acc-chequing',
			status: 'open',
			ownership: '100',
			book_value: '',
			parts: [{ kind: 'cash', currency: 'CAD', amount: '1000', added: false }]
		},
		{
			account_id: 'acc-house',
			status: 'open',
			ownership: '50',
			book_value: '400000',
			parts: [{ kind: 'other', currency: 'CAD', amount: '600000', added: false }]
		}
	]
};

export function checkinPreview(over: Partial<CheckinPreview> = {}): CheckinPreview {
	return {
		rows: [
			{ status: 'open', parts: [{ changed: false, difference: null }] },
			{ status: 'open', parts: [{ changed: false, difference: null }] }
		],
		errors: [],
		confirmed: 0,
		skipped: 0,
		left: 2,
		net_worth: amount('301,000.00'),
		change: amount('+600.00'),
		last_checkin: '2026-09-30',
		missing_rates: [],
		fx_tag: null,
		rate_needed: false,
		rate_needs_fetch: false,
		ready: false,
		to_do: '2 to confirm or skip',
		...over
	};
}

export const checkinScreen: CheckinScreen = {
	display_currency: 'CAD',
	today: '2026-12-20',
	sections: [
		{
			type_name: 'Cash',
			accounts: [
				{
					row: 0,
					id: 'acc-chequing',
					name: 'Chequing',
					institution: 'Example Bank',
					tax_treatment: null,
					type_name: 'Cash',
					category: 'asset',
					currency: 'CAD',
					last_balance: amount('1,000.00'),
					last_on: '2026-09-30',
					show_ownership: false,
					show_book_value: false
				}
			]
		},
		{
			type_name: 'Property',
			accounts: [
				{
					row: 1,
					id: 'acc-house',
					name: '12 Main St.',
					institution: null,
					tax_treatment: null,
					type_name: 'Property',
					category: 'asset',
					currency: 'CAD',
					last_balance: amount('600,000.00'),
					last_on: '2026-09-30',
					show_ownership: true,
					show_book_value: true
				}
			]
		}
	],
	draft: checkinDraft,
	preview: checkinPreview()
};
