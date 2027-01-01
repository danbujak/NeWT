//! The accounts list, the account screen and the account form.

use std::collections::{BTreeSet, HashMap};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::*;
use crate::beneficiaries::{Beneficiary, all_beneficiaries};
use crate::calc::{AccountValue, Ledger};
use crate::db::Db;
use crate::error::Error;
use crate::ids::{AccountId, AccountTypeId, EntryId};
use crate::model::{Account, AccountGroup, AccountType, Category, Entry, PartKind, TaxTreatment};
use crate::money::parse_decimal;
use crate::store::Queries;

// ---------------------------------------------------------------------------
// The accounts list.

/// How the accounts list is grouped.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum Grouping {
    /// By account type, then institution (the default).
    TypeInstitution,
    /// By institution, then account type.
    InstitutionType,
    /// By account group.
    Group,
}

/// The column a flat accounts list is sorted by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum SortColumn {
    Account,
    Institution,
    Type,
    TaxTreatment,
    Currency,
    /// The ownership percentage.
    Yours,
    /// Compared in the display currency.
    Balance,
    Share,
    Updated,
}

/// How a flat accounts list is sorted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountSort {
    pub column: SortColumn,
    pub descending: bool,
}

/// Everything the accounts list shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountsOverview {
    /// The date the balances are as of.
    pub as_of: String,
    pub display_currency: String,
    /// Accounts not closed on or before `as_of`.
    pub open_count: u32,
    /// `None` when an FX rate is missing.
    pub net_worth: Option<Amount>,
    /// Pairs with no stored rate on or before `as_of`, such as "USD to CAD".
    pub missing_rates: Vec<String>,
    /// The open accounts, grouped; empty when the list is sorted by a column.
    pub sections: Vec<AccountSection>,
    /// The open accounts as one flat list, when sorted by a column.
    pub sorted: Vec<AccountRow>,
    /// The closed accounts as one flat list, in name order or by the sorted
    /// column; empty unless asked for.
    pub closed: Vec<AccountRow>,
    /// The types that have an account, open or closed, in list order: what the
    /// list can be narrowed to.
    pub type_names: Vec<String>,
    /// Set when the list is narrowed to one type.
    pub filtered: Option<FilteredAccounts>,
}

/// What a list narrowed to one type adds up to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FilteredAccounts {
    pub type_name: String,
    /// Open accounts listed.
    pub open_count: u32,
    /// The sum of their shares, negative for a debt; `None` when an FX rate is
    /// missing.
    pub total: Option<Amount>,
}

/// A top-level group in the accounts list, for example a type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountSection {
    pub title: String,
    /// The account type, when the section is one (it sets the colour).
    pub type_name: Option<String>,
    /// The sum of the accounts' shares; `None` when an FX rate is missing.
    pub total: Option<Amount>,
    pub subsections: Vec<AccountSubsection>,
}

/// A group inside a section, for example an institution.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountSubsection {
    /// `None` when the section has no subsections (grouping by group).
    pub title: Option<String>,
    /// Only set when the subsection holds more than one account.
    pub total: Option<Amount>,
    pub accounts: Vec<AccountRow>,
}

/// One account in the accounts list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountRow {
    pub id: String,
    pub name: String,
    pub number_hint: Option<String>,
    pub type_name: String,
    /// `asset` or `liability`.
    pub category: String,
    pub institution: Option<String>,
    pub tax_treatment: Option<String>,
    pub group: Option<String>,
    pub currency: String,
    /// Of the latest entry, or the account's default when it has none.
    pub ownership_percent: String,
    /// The whole account in its own currency, negative for a debt. `None`
    /// when closed, with no entry, or when an FX rate is missing.
    pub balance: Option<Amount>,
    /// Your share in the display currency, negative for a debt.
    pub share: Option<Amount>,
    /// The date of the entry counted.
    pub updated_on: Option<String>,
    pub closed_on: Option<String>,
    /// Whether the account has an entry on or before the list's date.
    pub has_entries: bool,
    /// When `has_entries` is false: the date of its first entry, if it only
    /// has entries after the list's date.
    pub first_entry_on: Option<String>,
    /// The latest entry is dated today (spec 026): the Updated cell turns
    /// green.
    pub updated_today: bool,
    /// The latest entry is dated within the last 7 days, today included
    /// (spec 026): the Updated cell has the same green background.
    pub updated_this_week: bool,
    /// The Update button can open a one-box editor: the account is open and
    /// its latest entry has at most one part, in any currency, and no
    /// holdings. The box saves in the account's currency.
    pub inline_editable: bool,
    /// The single part's amount as stored, for the box; `None` when the
    /// account has no entry or isn't inline editable, or the amount is in
    /// another currency than the account's and isn't zero.
    pub edit_amount: Option<String>,
    /// Set in a list narrowed to one type when `share` is only part of the
    /// account: its cash, or all but its cash.
    pub partial: Option<PartialShare>,
}

/// Why a row's share is not the whole account's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PartialShare {
    /// The share is the account's cash; otherwise it is all but the cash.
    pub cash_only: bool,
    /// The share of the whole account.
    pub whole: Amount,
}

/// Names of the lists an account points into.
struct Lists {
    types: HashMap<crate::ids::AccountTypeId, AccountType>,
    treatments: HashMap<crate::ids::TaxTreatmentId, TaxTreatment>,
    groups: HashMap<crate::ids::AccountGroupId, AccountGroup>,
}

impl Lists {
    fn load(db: &Db) -> ScreenResult<Lists> {
        Ok(Lists {
            types: db.account_types()?.into_iter().map(|t| (t.id, t)).collect(),
            treatments: db
                .tax_treatments()?
                .into_iter()
                .map(|t| (t.id, t))
                .collect(),
            groups: db.groups()?.into_iter().map(|g| (g.id, g)).collect(),
        })
    }

    fn account_type(&self, a: &Account) -> ScreenResult<&AccountType> {
        self.types
            .get(&a.type_id)
            .ok_or_else(|| Error::Corrupt(format!("account {} has an unknown type", a.id)).into())
    }

    fn treatment_name(&self, a: &Account) -> Option<String> {
        a.tax_treatment_id
            .and_then(|id| self.treatments.get(&id))
            .map(|t| t.name.clone())
    }

    fn group_name(&self, a: &Account) -> Option<String> {
        a.group_id
            .and_then(|id| self.groups.get(&id))
            .map(|g| g.name.clone())
    }
}

/// An entry's parts converted into one currency and added up, or `None`
/// (with the missing pairs noted) when a rate is missing.
pub(super) fn entry_total(
    ledger: &Ledger,
    entry: &Entry,
    date: NaiveDate,
    factor: Decimal,
    to: Currency,
    missing: &mut BTreeSet<(Currency, Currency)>,
) -> Option<Money> {
    let mut total = Money::zero(to);
    let mut complete = true;
    for part in &entry.parts {
        match ledger.convert(date, part.value.times(factor), to) {
            Some(value) => total.amount += value.amount,
            None => {
                missing.insert((part.value.currency, to));
                complete = false;
            }
        }
    }
    complete.then_some(total)
}

/// Positive for an asset, negative for a liability.
pub(super) fn signed(category: Category, money: Money) -> Money {
    match category {
        Category::Asset => money,
        Category::Liability => -money,
    }
}

/// The accounts list as of `as_of`, with shares in `display_currency`.
pub fn accounts_overview(
    db: &Db,
    as_of: NaiveDate,
    display_currency: &str,
    grouping: Grouping,
    show_closed: bool,
) -> ScreenResult<AccountsOverview> {
    accounts_overview_on(db, as_of, today(), display_currency, grouping, show_closed)
}

/// [`accounts_overview`] listing only the accounts of one type, named as in the
/// type list. The count and net worth stay those of every account.
///
/// Cash in another type's account counts as Cash, as in What it's made of
/// (spec 011): the Cash list has the account with just its cash, and its own
/// type's list has it without.
///
/// `less_loans` lists the accounts as What it's made of counts them (spec
/// 011), so the total matches its row: with the debts taken off this type, and
/// without this type's debts that are taken off another.
pub fn accounts_overview_of_type(
    db: &Db,
    as_of: NaiveDate,
    display_currency: &str,
    grouping: Grouping,
    show_closed: bool,
    type_name: Option<&str>,
    less_loans: bool,
) -> ScreenResult<AccountsOverview> {
    overview(
        db,
        as_of,
        today(),
        display_currency,
        grouping,
        show_closed,
        type_name.map(|name| (name, less_loans)),
        None,
    )
}

/// [`accounts_overview_of_type`] as one flat list sorted by a column, when
/// `sort` is set.
#[allow(clippy::too_many_arguments)]
pub fn accounts_overview_sorted(
    db: &Db,
    as_of: NaiveDate,
    display_currency: &str,
    grouping: Grouping,
    show_closed: bool,
    type_name: Option<&str>,
    less_loans: bool,
    sort: Option<AccountSort>,
) -> ScreenResult<AccountsOverview> {
    overview(
        db,
        as_of,
        today(),
        display_currency,
        grouping,
        show_closed,
        type_name.map(|name| (name, less_loans)),
        sort,
    )
}

/// [`accounts_overview`] with the date taken as today, for tests.
pub fn accounts_overview_on(
    db: &Db,
    as_of: NaiveDate,
    today: NaiveDate,
    display_currency: &str,
    grouping: Grouping,
    show_closed: bool,
) -> ScreenResult<AccountsOverview> {
    overview(
        db,
        as_of,
        today,
        display_currency,
        grouping,
        show_closed,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
fn overview(
    db: &Db,
    as_of: NaiveDate,
    today: NaiveDate,
    display_currency: &str,
    grouping: Grouping,
    show_closed: bool,
    // The type to list, and whether to add the loans taken off it.
    only: Option<(&str, bool)>,
    sort: Option<AccountSort>,
) -> ScreenResult<AccountsOverview> {
    let currency = parse_currency("display_currency", display_currency)?;
    let ledger = Ledger::load(db)?;
    let lists = Lists::load(db)?;
    let mut missing: BTreeSet<(Currency, Currency)> = BTreeSet::new();

    // Shares come from the net worth calculation itself, so the list adds up
    // to the same total as everywhere else. A missing rate fails the whole
    // valuation (spec 005); the list then shows balances without shares.
    // Loans listed with another type because they come off its assets.
    let mut also_listed: BTreeSet<AccountId> = BTreeSet::new();
    // And this type's own debts that are listed there instead.
    let mut listed_elsewhere: BTreeSet<AccountId> = BTreeSet::new();
    // Accounts whose cash is listed here, and accounts listed here without
    // theirs, with the cash of each.
    let mut cash_in: HashMap<AccountId, (AccountTypeId, Decimal)> = HashMap::new();
    let mut cash_out: HashMap<AccountId, Decimal> = HashMap::new();
    // Types that hold another type's cash.
    let mut cash_types: BTreeSet<AccountTypeId> = BTreeSet::new();
    let values: Option<HashMap<AccountId, AccountValue>> = match ledger.net_worth(as_of, currency) {
        Ok(v) => {
            let named = |id| {
                only.is_some_and(|(name, _)| lists.types.get(&id).is_some_and(|t| t.name == name))
            };
            for cash in ledger.cash_in_accounts(&v) {
                cash_types.insert(cash.to_type);
                if only.is_some() {
                    if named(cash.to_type) {
                        cash_in.insert(cash.account_id, (cash.to_type, cash.net));
                    } else if named(cash.from_type) {
                        cash_out.insert(cash.account_id, cash.net);
                    }
                }
            }
            if let Some((_, true)) = only {
                for loan in ledger.netted_loans(&v)? {
                    if named(loan.asset_type) {
                        also_listed.insert(loan.account_id);
                    } else if named(loan.loan_type) {
                        listed_elsewhere.insert(loan.account_id);
                    }
                }
            }
            Some(
                v.accounts()
                    .into_iter()
                    .map(|a| (a.account_id, a))
                    .collect(),
            )
        }
        Err(Error::MissingFxRates { pairs, .. }) => {
            missing.extend(pairs);
            None
        }
        Err(other) => return Err(other.into()),
    };

    let mut rows: Vec<(Account, AccountRow, Option<Decimal>)> = Vec::new();
    let mut closed_rows: Vec<AccountRow> = Vec::new();
    let mut open_count = 0;
    let mut used_types = BTreeSet::new();
    for account in db.accounts()? {
        used_types.insert(account.type_id);
        let closed = account.closed_on.filter(|c| *c <= as_of);
        if closed.is_none() {
            open_count += 1;
        } else if !show_closed {
            continue;
        }
        let account_type = lists.account_type(&account)?;
        if only.is_some_and(|(t, _)| t != account_type.name)
            && !also_listed.contains(&account.id)
            && !cash_in.contains_key(&account.id)
            || listed_elsewhere.contains(&account.id)
        {
            continue;
        }
        let latest = ledger.latest_entry(account.id, as_of);
        let counted = latest.filter(|_| closed.is_none());
        let balance = counted.and_then(|e| {
            entry_total(
                &ledger,
                e,
                as_of,
                Decimal::ONE,
                account.currency,
                &mut missing,
            )
        });
        let mut share = match (&values, counted) {
            (Some(values), Some(_)) => values.get(&account.id).map(|v| v.net),
            _ => None,
        };
        // Only the part of the account that counts in the listed type.
        let mut partial = None;
        if let Some(whole) = share {
            let part = match (cash_in.get(&account.id), cash_out.get(&account.id)) {
                (Some((_, cash)), _) => Some((*cash, true)),
                (None, Some(cash)) => Some((whole.amount - cash, false)),
                (None, None) => None,
            };
            if let Some((part, cash_only)) = part {
                // Nothing left beside the cash: it is listed under Cash.
                if part.is_zero() && !cash_only {
                    continue;
                }
                if part != whole.amount {
                    partial = Some(PartialShare {
                        cash_only,
                        whole: Amount::new(whole),
                    });
                    share = Some(Money::new(part, currency));
                }
            }
        }
        let row = AccountRow {
            id: account.id.to_string(),
            name: account.name.clone(),
            number_hint: account.number_hint.clone(),
            type_name: account_type.name.clone(),
            category: account_type.category.to_string(),
            institution: account.institution.clone(),
            tax_treatment: lists.treatment_name(&account),
            group: lists.group_name(&account),
            currency: account.currency.to_string(),
            ownership_percent: percent_text(
                latest
                    .map_or(account.default_ownership, |e| e.ownership)
                    .value(),
            ),
            balance: balance.map(|b| Amount::new(signed(account_type.category, b))),
            share: share.map(Amount::new),
            updated_on: counted.map(|e| e.date.to_string()),
            closed_on: closed.map(|c| c.to_string()),
            updated_today: counted.is_some_and(|e| e.date == today),
            updated_this_week: counted
                .is_some_and(|e| (0..=7).contains(&(today - e.date).num_days())),
            inline_editable: closed.is_none()
                && counted.is_none_or(|e| e.holdings.is_empty() && e.parts.len() <= 1),
            edit_amount: counted
                .filter(|e| {
                    e.parts.len() == 1
                        && e.holdings.is_empty()
                        // Never shown as a figure in a currency it isn't in;
                        // zero is zero in any.
                        && (e.parts[0].value.currency == account.currency
                            || e.parts[0].value.amount.is_zero())
                })
                .map(|e| e.parts[0].value.amount.normalize().to_string()),
            has_entries: latest.is_some(),
            partial,
            first_entry_on: match latest {
                Some(_) => None,
                None => db
                    .entries_for_account(account.id)?
                    .first()
                    .map(|e| e.date.to_string()),
            },
        };
        // Closed accounts are listed apart and add nothing to totals.
        if row.closed_on.is_some() {
            closed_rows.push(row);
            continue;
        }
        // An account with no entry adds nothing to totals.
        let net = values
            .as_ref()
            .map(|_| share.map_or(Decimal::ZERO, |s| s.amount));
        // Cash from another type's account sits in the listed type's section.
        let mut account = account;
        if let Some((type_id, _)) = cash_in.get(&account.id) {
            account.type_id = *type_id;
        }
        rows.push((account, row, net));
    }

    let net_worth = values
        .as_ref()
        .map(|v| Amount::new(Money::new(v.values().map(|a| a.net.amount).sum(), currency)));

    let filtered = only.map(|(name, _)| FilteredAccounts {
        type_name: name.to_string(),
        open_count: rows.len() as u32,
        total: values.as_ref().map(|_| {
            let sum = rows.iter().filter_map(|(_, _, net)| *net).sum();
            Amount::new(Money::new(sum, currency))
        }),
    });
    used_types.extend(cash_types);
    let type_names = db
        .account_types()?
        .into_iter()
        .filter(|t| used_types.contains(&t.id))
        .map(|t| t.name)
        .collect();

    closed_rows.sort_by_cached_key(|r| (r.name.to_lowercase(), r.id.clone()));

    let (sections, sorted) = match sort {
        Some(sort) => {
            let mut sorted = rows.into_iter().map(|(_, row, _)| row).collect();
            sort_rows(&mut sorted, sort, &ledger, as_of, currency)?;
            sort_rows(&mut closed_rows, sort, &ledger, as_of, currency)?;
            (Vec::new(), sorted)
        }
        None => (
            group_rows(rows, &lists, grouping, currency, values.is_some()),
            Vec::new(),
        ),
    };

    Ok(AccountsOverview {
        as_of: as_of.to_string(),
        display_currency: currency.to_string(),
        open_count,
        net_worth,
        missing_rates: pair_texts(&missing.into_iter().collect::<Vec<_>>()),
        sections,
        sorted,
        closed: closed_rows,
        type_names,
        filtered,
    })
}

/// A row's value in the sorted column.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum SortValue {
    Text(String),
    Number(Decimal),
}

/// Sorts by one column. Rows with nothing in it go last in either direction,
/// and equal rows stay in name order.
fn sort_rows(
    rows: &mut Vec<AccountRow>,
    sort: AccountSort,
    ledger: &Ledger,
    as_of: NaiveDate,
    display: Currency,
) -> ScreenResult<()> {
    let text = |s: &Option<String>| {
        s.as_ref()
            .filter(|s| !s.is_empty())
            .map(|s| SortValue::Text(s.to_lowercase()))
    };
    let number = |a: &Option<Amount>| -> ScreenResult<Option<SortValue>> {
        let Some(a) = a else { return Ok(None) };
        let money = Money::new(
            parse_decimal("amount", &a.amount)?,
            parse_currency("currency", &a.currency)?,
        );
        // A balance in another currency compares by what it is worth; without
        // a rate it has no place among the others.
        Ok(ledger
            .convert(as_of, money, display)
            .map(|m| SortValue::Number(m.amount)))
    };

    let mut keyed = Vec::with_capacity(rows.len());
    for row in rows.drain(..) {
        let key = match sort.column {
            SortColumn::Account => Some(SortValue::Text(row.name.to_lowercase())),
            SortColumn::Institution => text(&row.institution),
            SortColumn::Type => Some(SortValue::Text(row.type_name.to_lowercase())),
            SortColumn::TaxTreatment => text(&row.tax_treatment),
            SortColumn::Currency => Some(SortValue::Text(row.currency.clone())),
            SortColumn::Yours => Some(SortValue::Number(parse_decimal(
                "ownership",
                &row.ownership_percent,
            )?)),
            SortColumn::Balance => number(&row.balance)?,
            SortColumn::Share => number(&row.share)?,
            SortColumn::Updated => text(&row.updated_on),
        };
        keyed.push((key, row));
    }
    keyed.sort_by(|(a, ra), (b, rb)| {
        let by_column = match (a, b) {
            (Some(a), Some(b)) if sort.descending => b.cmp(a),
            (Some(a), Some(b)) => a.cmp(b),
            (a, b) => a.is_none().cmp(&b.is_none()),
        };
        by_column
            .then_with(|| ra.name.to_lowercase().cmp(&rb.name.to_lowercase()))
            .then_with(|| ra.id.cmp(&rb.id))
    });
    rows.extend(keyed.into_iter().map(|(_, row)| row));
    Ok(())
}

const NO_INSTITUTION: &str = "No institution";
const NOT_GROUPED: &str = "Not grouped";

/// The sort key and title of an account's type: list order, then name.
fn type_key(lists: &Lists, a: &Account) -> (i64, String) {
    lists
        .types
        .get(&a.type_id)
        .map_or((i64::MAX, String::new()), |t| {
            (t.sort_order, t.name.clone())
        })
}

/// Sorts names A to Z (ignoring case) with the "none" title last.
fn name_key(name: &Option<String>) -> (bool, String, String) {
    match name {
        Some(n) => (false, n.to_lowercase(), n.clone()),
        None => (true, String::new(), String::new()),
    }
}

/// One level of grouping: its sort key, its title, and the type name if the
/// level is account types.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Type(i64, String),
    Name(bool, String, String),
}

impl Key {
    fn title(&self, none: &str) -> String {
        match self {
            Key::Type(_, name) => name.clone(),
            Key::Name(true, _, _) => none.to_string(),
            Key::Name(false, _, name) => name.clone(),
        }
    }

    fn type_name(&self) -> Option<String> {
        match self {
            Key::Type(_, name) => Some(name.clone()),
            Key::Name(..) => None,
        }
    }
}

/// Picks one level's key for an account.
type KeyFn<'a> = &'a dyn Fn(&Account) -> Key;

fn group_rows(
    mut rows: Vec<(Account, AccountRow, Option<Decimal>)>,
    lists: &Lists,
    grouping: Grouping,
    currency: Currency,
    with_totals: bool,
) -> Vec<AccountSection> {
    let by_type = |a: &Account| {
        let (order, name) = type_key(lists, a);
        Key::Type(order, name)
    };
    let by_institution = |a: &Account| {
        let (none, lower, name) = name_key(&a.institution);
        Key::Name(none, lower, name)
    };
    let by_group = |a: &Account| {
        let (none, lower, name) = name_key(&lists.group_name(a));
        Key::Name(none, lower, name)
    };
    let (first, second, none_first, none_second): (KeyFn, Option<KeyFn>, &str, &str) =
        match grouping {
            Grouping::TypeInstitution => (&by_type, Some(&by_institution), "", NO_INSTITUTION),
            Grouping::InstitutionType => (&by_institution, Some(&by_type), NO_INSTITUTION, ""),
            Grouping::Group => (&by_group, None, NOT_GROUPED, ""),
        };
    rows.sort_by_cached_key(|(a, _, _)| {
        (
            first(a),
            second.map(|f| f(a)),
            a.sort_order,
            a.name.to_lowercase(),
            a.id,
        )
    });

    let total = |items: &[&(Account, AccountRow, Option<Decimal>)]| {
        with_totals.then(|| {
            Amount::new(Money::new(
                items.iter().filter_map(|(_, _, net)| *net).sum(),
                currency,
            ))
        })
    };

    let mut sections: Vec<AccountSection> = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let key1 = first(&rows[i].0);
        let end1 = i + rows[i..]
            .iter()
            .take_while(|(a, _, _)| first(a) == key1)
            .count();
        let section_rows: Vec<_> = rows[i..end1].iter().collect();
        let mut subsections = Vec::new();
        match second {
            None => subsections.push(AccountSubsection {
                title: None,
                total: None,
                accounts: section_rows.iter().map(|(_, r, _)| r.clone()).collect(),
            }),
            Some(second) => {
                let mut j = 0;
                while j < section_rows.len() {
                    let key2 = second(&section_rows[j].0);
                    let end2 = j + section_rows[j..]
                        .iter()
                        .take_while(|(a, _, _)| second(a) == key2)
                        .count();
                    let sub = &section_rows[j..end2];
                    subsections.push(AccountSubsection {
                        title: Some(key2.title(none_second)),
                        total: if sub.len() > 1 { total(sub) } else { None },
                        accounts: sub.iter().map(|(_, r, _)| r.clone()).collect(),
                    });
                    j = end2;
                }
            }
        }
        sections.push(AccountSection {
            title: key1.title(none_first),
            type_name: key1.type_name(),
            total: total(&section_rows),
            subsections,
        });
        i = end1;
    }
    sections
}

// ---------------------------------------------------------------------------
// The account screen.

/// Everything the account screen shows.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountDetail {
    pub id: String,
    pub name: String,
    pub institution: Option<String>,
    pub type_name: String,
    /// `asset` or `liability`.
    pub category: String,
    pub tax_treatment: Option<String>,
    pub group: Option<String>,
    pub currency: String,
    pub default_ownership_percent: String,
    pub credit_limit: Option<Amount>,
    pub number_hint: Option<String>,
    pub opened_on: Option<String>,
    pub closed_on: Option<String>,
    pub notes: Option<String>,
    pub display_currency: String,
    /// Today's date, the default for closing the account.
    pub today: String,
    /// Pairs with no stored rate on or before some entry's date.
    pub missing_rates: Vec<String>,
    /// The class the account counts in (its own, else its type's default),
    /// by its own name: "US equity".
    pub asset_class: Option<String>,
    /// The newest entry lists holdings that are counted in their own classes.
    pub holdings_classed: bool,
    /// Newest first.
    pub entries: Vec<EntryRow>,
    /// Only for a property (spec 038).
    pub assessed: Option<super::AssessedCard>,
    pub beneficiaries: Vec<BeneficiaryInput>,
}

/// One entry on the account screen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EntryRow {
    pub id: String,
    pub date: String,
    pub balances: Vec<BalanceRow>,
    /// All balances in the account's currency at the entry's date, before
    /// ownership. `None` when an FX rate is missing.
    pub total: Option<Amount>,
    pub ownership_percent: String,
    /// Your share in the display currency at the entry's date, negative for
    /// a debt. `None` when an FX rate is missing.
    pub share: Option<Amount>,
    pub book_value: Option<Amount>,
    /// `total` minus `book_value`.
    pub appreciation: Option<Amount>,
    pub notes: Option<String>,
    /// What the account held on this date, by security name (spec 019).
    pub holdings: Vec<HoldingRow>,
}

/// One holding of an entry, in its security's own currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HoldingRow {
    pub security_id: String,
    /// Empty for cash and other securities with no ticker.
    pub symbol: String,
    pub name: String,
    /// As the core classifies it, for example "Equities / US equity".
    pub class_label: String,
    /// Investment, Cash-like (counts as cash) or Cash.
    pub kind_label: String,
    pub value: Amount,
    pub quantity: Option<String>,
    /// The total cost (spec 047).
    pub cost: Option<Amount>,
    /// Value less cost.
    pub gain: Option<Amount>,
}

/// The holdings of `entry` as screen rows, ordered by security name.
pub(crate) fn holding_rows(db: &Db, entry: &Entry) -> ScreenResult<Vec<HoldingRow>> {
    let classes = db.asset_classes()?;
    let general = db.general_securities()?;
    let mut rows = Vec::with_capacity(entry.holdings.len());
    for h in &entry.holdings {
        if let Some((kind, currency)) = general.get(&h.security_id).copied() {
            rows.push(general_row(db, entry, &classes, kind, currency, h.value)?);
            continue;
        }
        let s = db.security(h.security_id)?;
        rows.push(HoldingRow {
            security_id: s.id.to_string(),
            symbol: s.symbol.clone().unwrap_or_default(),
            class_label: class_label(&classes, s.asset_class_id),
            kind_label: security_kind_label(s.kind).to_string(),
            value: Amount::new(Money::new(h.value, s.currency)),
            quantity: h.quantity.map(|q| q.normalize().to_string()),
            cost: h.cost.map(|c| Amount::new(Money::new(c, s.currency))),
            gain: h
                .cost
                .map(|c| signed_amount(Money::new(h.value - c, s.currency))),
            name: s.name,
        });
    }
    rows.sort_by_cached_key(|r| r.name.to_lowercase());
    Ok(rows)
}

/// A general balance listed beside real holdings. It counts in its account's
/// class, as a balance does.
fn general_row(
    db: &Db,
    entry: &Entry,
    classes: &[crate::model::AssetClass],
    kind: crate::model::PartKind,
    currency: crate::Currency,
    value: rust_decimal::Decimal,
) -> ScreenResult<HoldingRow> {
    let account = db.account(entry.account_id)?;
    let class = match account
        .asset_class_id
        .or(db.account_type(account.type_id)?.default_asset_class_id)
    {
        Some(class) => Some(class),
        None if kind == crate::model::PartKind::Cash => db
            .securities()?
            .into_iter()
            .find(|s| s.kind == crate::model::SecurityKind::Currency && s.currency == currency)
            .map(|s| s.asset_class_id),
        None => None,
    };
    Ok(HoldingRow {
        security_id: super::entries::general_id(kind, currency),
        symbol: String::new(),
        name: super::entries::general_name(kind).to_string(),
        class_label: class.map_or_else(|| "Unclassified".to_string(), |c| class_label(classes, c)),
        kind_label: match kind {
            crate::model::PartKind::Cash => "Cash",
            crate::model::PartKind::Invested => "Investment",
            crate::model::PartKind::Other => "Other",
        }
        .to_string(),
        value: Amount::new(Money::new(value, currency)),
        quantity: None,
        cost: None,
        gain: None,
    })
}

/// One kind of value in an entry, in its own currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BalanceRow {
    /// `cash`, `invested` or `other`.
    pub kind: String,
    pub amount: Amount,
}

/// The account screen for `id`, with shares in `display_currency`. `today`
/// is offered as the closing date.
pub fn account_detail(
    db: &Db,
    id: &str,
    display_currency: &str,
    today: NaiveDate,
) -> ScreenResult<AccountDetail> {
    let currency = parse_currency("display_currency", display_currency)?;
    let id: AccountId = parse_id("id", id)?;
    let account = db.account(id)?;
    let lists = Lists::load(db)?;
    let account_type = lists.account_type(&account)?;
    let category = account_type.category;
    let ledger = Ledger::load(db)?;
    let mut missing = BTreeSet::new();

    let mut entries = db.entries_for_account(id)?;
    entries.sort_by_key(|e| std::cmp::Reverse(e.date));
    let rows = entries
        .iter()
        .map(|e| {
            let total = entry_total(
                &ledger,
                e,
                e.date,
                Decimal::ONE,
                account.currency,
                &mut missing,
            );
            let share = entry_total(
                &ledger,
                e,
                e.date,
                e.ownership.value(),
                currency,
                &mut missing,
            )
            .map(|s| signed(category, s));
            let book = e.book_value.map(|b| Money::new(b, account.currency));
            Ok(EntryRow {
                id: e.id.to_string(),
                date: e.date.to_string(),
                balances: e
                    .parts
                    .iter()
                    .map(|p| BalanceRow {
                        kind: p.kind.to_string(),
                        amount: Amount::new(p.value),
                    })
                    .collect(),
                total: total.map(Amount::new),
                ownership_percent: percent_text(e.ownership.value()),
                share: share.map(Amount::new),
                book_value: book.map(Amount::new),
                appreciation: match (total, book) {
                    (Some(t), Some(b)) => Some(Amount::new(Money::new(
                        t.amount - b.amount,
                        account.currency,
                    ))),
                    _ => None,
                },
                notes: e.notes.clone(),
                holdings: holding_rows(db, e)?,
            })
        })
        .collect::<ScreenResult<Vec<_>>>()?;

    let general = db.general_securities()?;
    let holdings_classed = category != Category::Liability
        && account.classify_by_holdings
        && entries.first().is_some_and(|e| {
            e.holdings
                .iter()
                .any(|h| !general.contains_key(&h.security_id))
        });

    Ok(AccountDetail {
        id: account.id.to_string(),
        name: account.name.clone(),
        institution: account.institution.clone(),
        type_name: account_type.name.clone(),
        category: category.to_string(),
        tax_treatment: lists.treatment_name(&account),
        group: lists.group_name(&account),
        currency: account.currency.to_string(),
        default_ownership_percent: percent_text(account.default_ownership.value()),
        credit_limit: account
            .credit_limit
            .map(|l| Amount::new(Money::new(l, account.currency))),
        number_hint: account.number_hint.clone(),
        opened_on: account.opened_on.map(|d| d.to_string()),
        closed_on: account.closed_on.map(|d| d.to_string()),
        notes: account.notes.clone(),
        display_currency: currency.to_string(),
        today: today.to_string(),
        missing_rates: pair_texts(&missing.into_iter().collect::<Vec<_>>()),
        asset_class: {
            // A liability counts in its type's class, whatever the account says.
            let own = account
                .asset_class_id
                .filter(|_| category != Category::Liability);
            let id = own.or(account_type.default_asset_class_id);
            db.asset_classes()?
                .into_iter()
                .find(|c| Some(c.id) == id)
                .map(|c| c.name)
        },
        holdings_classed,
        entries: rows,
        assessed: super::assessed::assessed_card(db, &account, currency, today)?,
        beneficiaries: beneficiary_inputs(db, account.id)?,
    })
}

// ---------------------------------------------------------------------------
// Choices for the forms.

/// The lists the account and entry forms choose from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct FormChoices {
    pub types: Vec<TypeChoice>,
    pub tax_treatments: Vec<Choice>,
    pub groups: Vec<Choice>,
    /// Suggestions for currency fields; any ISO code is accepted.
    pub currencies: Vec<String>,
    /// `cash`, `invested`, `other`.
    pub part_kinds: Vec<String>,
    /// Every live asset class, labelled "Equities / US equity" (spec 019).
    pub classes: Vec<ListChoice>,
}

/// An item of a list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Choice {
    pub id: String,
    pub name: String,
}

/// An account type, with what the forms need to know about it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct TypeChoice {
    pub id: String,
    pub name: String,
    /// `asset` or `liability`: only liabilities have a credit limit.
    pub category: String,
    /// The type's default asset class as "Equities / US equity", or empty
    /// when it has none (spec 019).
    pub default_class_label: String,
}

pub fn form_choices(db: &Db) -> ScreenResult<FormChoices> {
    let classes = db.asset_classes()?;
    Ok(FormChoices {
        types: db
            .account_types()?
            .into_iter()
            .map(|t| TypeChoice {
                id: t.id.to_string(),
                name: t.name,
                category: t.category.to_string(),
                default_class_label: t
                    .default_asset_class_id
                    .map(|c| class_label(&classes, c))
                    .unwrap_or_default(),
            })
            .collect(),
        tax_treatments: db
            .tax_treatments()?
            .into_iter()
            .map(|t| Choice {
                id: t.id.to_string(),
                name: t.name,
            })
            .collect(),
        groups: db
            .groups()?
            .into_iter()
            .map(|g| Choice {
                id: g.id.to_string(),
                name: g.name,
            })
            .collect(),
        currencies: vec![Currency::CAD.to_string(), Currency::USD.to_string()],
        part_kinds: crate::model::PartKind::ALL
            .iter()
            .map(|k| k.to_string())
            .collect(),
        classes: class_choices(&classes),
    })
}

// ---------------------------------------------------------------------------
// The account form.

/// The account form's fields, as typed. Empty text means "not set" (and an
/// empty `id` means a new account).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct AccountInput {
    /// Empty for a new account.
    pub id: String,
    pub name: String,
    pub institution: String,
    pub type_id: String,
    /// Empty for none.
    pub tax_treatment_id: String,
    /// Empty for none.
    pub group_id: String,
    pub currency: String,
    pub default_ownership: String,
    pub credit_limit: String,
    pub number_hint: String,
    pub opened_on: String,
    pub notes: String,
    /// The account's own asset class (spec 019). Empty means use the type's
    /// default. Ignored for a liability.
    pub asset_class_id: String,
    /// Count each holding in its own class when an entry lists holdings.
    /// Ignored for a liability. True for a new account.
    pub classify_by_holdings: bool,
    /// An asset's cost basis, in the account's currency; empty text means not
    /// set. It is the book value of the account's latest entry. `None` when
    /// there is no entry to keep it on, or the account is a debt: saving then
    /// leaves every entry alone.
    pub cost_basis: Option<String>,
    /// Who the account goes to (spec 042). Rows left wholly empty are dropped.
    pub beneficiaries: Vec<BeneficiaryInput>,
}

/// One beneficiary as typed, or as the account screen shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BeneficiaryInput {
    pub name: String,
    pub relationship: String,
    /// Out of 100, without the sign.
    pub percent: String,
}

fn beneficiary_inputs(db: &Db, id: AccountId) -> ScreenResult<Vec<BeneficiaryInput>> {
    Ok(all_beneficiaries(db)?
        .remove(&id)
        .unwrap_or_default()
        .into_iter()
        .map(|b| BeneficiaryInput {
            name: b.name,
            relationship: b.relationship,
            percent: b.percent.normalize().to_string(),
        })
        .collect())
}

fn parse_beneficiaries(typed: &[BeneficiaryInput]) -> ScreenResult<Vec<Beneficiary>> {
    typed
        .iter()
        .filter(|b| {
            [&b.name, &b.relationship, &b.percent]
                .iter()
                .any(|t| !t.trim().is_empty())
        })
        .map(|b| {
            let percent = b.percent.trim().trim_end_matches('%').trim_end();
            Ok(Beneficiary {
                name: b.name.trim().to_string(),
                relationship: b.relationship.trim().to_string(),
                percent: parse_decimal("percent", percent).map_err(|_| {
                    ScreenError::field("beneficiaries", "each beneficiary needs a percentage")
                })?,
            })
        })
        .collect()
}

impl Default for AccountInput {
    fn default() -> Self {
        AccountInput {
            id: String::new(),
            name: String::new(),
            institution: String::new(),
            type_id: String::new(),
            tax_treatment_id: String::new(),
            group_id: String::new(),
            currency: String::new(),
            default_ownership: String::new(),
            credit_limit: String::new(),
            number_hint: String::new(),
            opened_on: String::new(),
            notes: String::new(),
            asset_class_id: String::new(),
            classify_by_holdings: true,
            cost_basis: None,
            beneficiaries: Vec::new(),
        }
    }
}

/// One plain sentence on how an account's value is classified (spec 017,
/// "Classifying value"), for the account form, with `input`'s type, class and
/// switch.
pub fn classification_note(db: &Db, input: &AccountInput) -> ScreenResult<String> {
    let type_id: crate::ids::AccountTypeId = parse_id("type_id", &input.type_id)?;
    let account_type = db.account_type(type_id)?;
    let own: Option<crate::ids::AssetClassId> =
        optional_id("asset_class_id", &input.asset_class_id)?;
    Ok(note_text(
        db,
        account_type.category,
        account_type.default_part_kind == PartKind::Cash,
        own,
        account_type.default_asset_class_id,
        input.classify_by_holdings,
    )?)
}

fn note_text(
    db: &Db,
    category: Category,
    // A Cash type's account, whose cash stays in its class.
    cash_type: bool,
    own: Option<crate::ids::AssetClassId>,
    type_default: Option<crate::ids::AssetClassId>,
    split: bool,
) -> Result<String, Error> {
    let classes = db.asset_classes()?;
    let name = |id| class_label(&classes, id);
    if category == Category::Liability {
        return Ok(match type_default {
            Some(c) => format!("Counts in {}.", name(c)),
            None => "Counts as Unclassified.".to_string(),
        });
    }
    let class = own.or(type_default);
    let inherited = if own.is_none() && type_default.is_some() {
        " (its type's default class)"
    } else {
        ""
    };
    // Cash in another type's account stays in Cash.
    let except = |c| {
        if cash_type || name(c) == "Cash" {
            ""
        } else {
            ", except cash"
        }
    };
    Ok(match (class, split) {
        (Some(c), true) => format!(
            "Entries without holdings count in {}{inherited}{}.",
            name(c),
            except(c)
        ),
        (Some(c), false) => format!(
            "The whole account counts in {}{inherited}{}.",
            name(c),
            except(c)
        ),
        (None, true) => "Entries without holdings show as Unclassified, except cash.".to_string(),
        (None, false) => "The account shows as Unclassified, except cash.".to_string(),
    })
}

/// The account form, filled with account `id`, or with the defaults for a
/// new account (type Cash, CAD, 100%) when `id` is `None`.
pub fn account_form(db: &Db, id: Option<&str>) -> ScreenResult<AccountInput> {
    let Some(id) = id else {
        let types = db.account_types()?;
        let first = types
            .iter()
            .find(|t| t.name == "Cash")
            .or_else(|| types.first());
        return Ok(AccountInput {
            type_id: first.map(|t| t.id.to_string()).unwrap_or_default(),
            currency: Currency::CAD.to_string(),
            default_ownership: "100".to_string(),
            classify_by_holdings: true,
            ..AccountInput::default()
        });
    };
    let a = db.account(parse_id("id", id)?)?;
    let cost_basis = if db.account_type(a.type_id)?.category == Category::Asset {
        latest_entry(db, a.id)?.map(|e| e.book_value.map(|b| b.to_string()).unwrap_or_default())
    } else {
        None
    };
    Ok(AccountInput {
        cost_basis,
        beneficiaries: beneficiary_inputs(db, a.id)?,
        id: a.id.to_string(),
        name: a.name,
        institution: a.institution.unwrap_or_default(),
        type_id: a.type_id.to_string(),
        tax_treatment_id: a
            .tax_treatment_id
            .map(|t| t.to_string())
            .unwrap_or_default(),
        group_id: a.group_id.map(|g| g.to_string()).unwrap_or_default(),
        currency: a.currency.to_string(),
        default_ownership: percent_text(a.default_ownership.value()),
        credit_limit: a.credit_limit.map(|l| l.to_string()).unwrap_or_default(),
        number_hint: a.number_hint.unwrap_or_default(),
        opened_on: a.opened_on.map(|d| d.to_string()).unwrap_or_default(),
        notes: a.notes.unwrap_or_default(),
        asset_class_id: a.asset_class_id.map(|c| c.to_string()).unwrap_or_default(),
        classify_by_holdings: a.classify_by_holdings,
    })
}

/// The account's entry with the latest date.
fn latest_entry(db: &Db, id: AccountId) -> ScreenResult<Option<crate::model::Entry>> {
    Ok(db
        .entries_for_account(id)?
        .into_iter()
        .max_by_key(|e| e.date))
}

/// Saves the account form and returns the account's ID. A new account is
/// created; an existing one keeps its ID, closing date and sort order.
pub fn save_account(db: &mut Db, input: &AccountInput) -> ScreenResult<String> {
    let type_id = parse_id("type_id", &input.type_id)?;
    let currency = parse_currency("currency", &input.currency)?;
    let credit_limit = optional_amount("credit_limit", &input.credit_limit)?;
    if credit_limit.is_some_and(|l| l < Decimal::ZERO) {
        return Err(ScreenError::field("credit_limit", "can't be negative"));
    }
    let existing: Option<AccountId> = optional_id("id", &input.id)?;
    let base = match existing {
        Some(id) => db.account(id)?,
        None => Account::new(String::new(), type_id, currency),
    };
    let account = Account {
        name: input.name.trim().to_string(),
        institution: optional_text(&input.institution),
        type_id,
        tax_treatment_id: optional_id("tax_treatment_id", &input.tax_treatment_id)?,
        group_id: optional_id("group_id", &input.group_id)?,
        currency,
        default_ownership: parse_percent("default_ownership", &input.default_ownership)?,
        credit_limit,
        number_hint: optional_text(&input.number_hint),
        opened_on: optional_date("opened_on", &input.opened_on)?,
        notes: optional_text(&input.notes),
        ..base
    };
    // A liability's class always comes from its type.
    let liability = db.account_type(type_id)?.category == Category::Liability;
    let account = if liability {
        Account {
            asset_class_id: None,
            classify_by_holdings: true,
            ..account
        }
    } else {
        Account {
            asset_class_id: optional_id("asset_class_id", &input.asset_class_id)?,
            classify_by_holdings: input.classify_by_holdings,
            ..account
        }
    };
    // A changed cost basis goes on the latest entry only, leaving the entries
    // before it as they were.
    let mut changed_entry = None;
    if let Some(typed) = input.cost_basis.as_deref()
        && !liability
    {
        let cost_basis = optional_amount("cost_basis", typed)?;
        if let Some(mut entry) = latest_entry(db, account.id)?
            && entry.book_value != cost_basis
        {
            entry.book_value = cost_basis;
            changed_entry = Some(entry);
        }
    }
    let beneficiaries = parse_beneficiaries(&input.beneficiaries)?;
    let is_new = existing.is_none();
    db.write(|w| {
        if is_new {
            w.create_account(&account)?;
        } else {
            w.update_account(&account)?;
        }
        w.set_beneficiaries(account.id, &beneficiaries)?;
        if let Some(entry) = &changed_entry {
            w.save_entry(entry)?;
        }
        Ok(())
    })?;
    Ok(account.id.to_string())
}

/// Closes account `id` on `date` (typed as `YYYY-MM-DD`). From that date the
/// account counts as zero; it is rejected while it has entries on or after it.
pub fn close_account(db: &mut Db, id: &str, date: &str) -> ScreenResult<()> {
    let closed = parse_date("closed_on", date)?;
    let mut account = db.account(parse_id("id", id)?)?;
    account.closed_on = Some(closed);
    db.write(|w| w.update_account(&account))?;
    Ok(())
}

/// Clears account `id`'s closing date.
pub fn reopen_account(db: &mut Db, id: &str) -> ScreenResult<()> {
    let mut account = db.account(parse_id("id", id)?)?;
    account.closed_on = None;
    db.write(|w| w.update_account(&account))?;
    Ok(())
}

/// Deletes account `id`, entered by mistake, with its entries and notes.
pub fn delete_account(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id: AccountId = parse_id("id", id)?;
    db.write(|w| w.delete_account(id))?;
    Ok(())
}

/// Parses an entry ID typed into a command.
pub(super) fn entry_id(id: &str) -> ScreenResult<EntryId> {
    parse_id("id", id)
}
