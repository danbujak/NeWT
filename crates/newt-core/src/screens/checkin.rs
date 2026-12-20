//! Update all: the check-in screen (spec 010).
//!
//! The draft (everything typed so far) lives in `local_settings` under
//! [`DRAFT_KEY`] and is saved on every change. Each change also returns a
//! preview: differences, errors, progress and net worth with the typed
//! balances, all worked out here so the UI does no arithmetic. Saving writes
//! the check-in, its entries and a typed rate in one transaction and deletes
//! the draft in the same transaction.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::accounts::{entry_total, signed};
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::fx::{self, RateSource};
use crate::model::{
    Account, AccountType, Category, Checkin, Entry, EntryPart, FxRate, FxSource, PartKind,
};
use crate::store::Queries;

/// The `local_settings` key the draft is kept under (spec 001).
pub const DRAFT_KEY: &str = "checkin_draft";

/// The shape of the stored draft. A stored draft with another version is
/// replaced by a fresh one.
pub const DRAFT_VERSION: u32 = 1;

// ---------------------------------------------------------------------------
// The draft.

/// Where a row stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "snake_case")]
pub enum RowStatus {
    /// Not confirmed or skipped yet; editable.
    #[default]
    Open,
    /// Will be saved as an entry; locked.
    Confirmed,
    /// Won't be saved; locked.
    Skipped,
}

/// Everything typed into Update all so far.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CheckinDraft {
    /// [`DRAFT_VERSION`].
    pub version: u32,
    /// The check-in date, `YYYY-MM-DD` as typed.
    pub date: String,
    /// 1 USD in CAD, as typed or fetched; empty for none.
    pub fx_rate: String,
    /// True once the owner typed over the rate.
    pub fx_typed: bool,
    /// Where a rate that wasn't typed came from (`bank_of_canada`, `manual`
    /// or `import`); empty for none.
    pub fx_source: String,
    /// The date of that stored rate.
    pub fx_rate_date: String,
    /// The check-in date the rate was looked up for.
    pub fx_for: String,
    /// One per open account, in screen order.
    pub rows: Vec<DraftRow>,
}

/// One account's row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DraftRow {
    pub account_id: String,
    pub status: RowStatus,
    /// A percentage: `100`, `50`.
    pub ownership: String,
    /// Empty for none.
    pub book_value: String,
    pub parts: Vec<DraftPart>,
}

/// One part field of a row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct DraftPart {
    /// `cash`, `invested` or `other`.
    pub kind: String,
    pub currency: String,
    pub amount: String,
    /// Added in this draft with "+ Add part": its kind and currency can be
    /// changed and it can be removed.
    pub added: bool,
}

// ---------------------------------------------------------------------------
// What the screen shows.

/// Everything Update all shows when it opens.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CheckinScreen {
    pub display_currency: String,
    pub today: String,
    /// The accounts, grouped by type in list order.
    pub sections: Vec<CheckinSection>,
    pub draft: CheckinDraft,
    pub preview: CheckinPreview,
}

/// One account type's block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CheckinSection {
    pub type_name: String,
    pub accounts: Vec<CheckinAccount>,
}

/// What a row shows that doesn't change as you type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CheckinAccount {
    /// Index of this account's row in `draft.rows`.
    pub row: u32,
    pub id: String,
    pub name: String,
    pub institution: Option<String>,
    pub tax_treatment: Option<String>,
    pub type_name: String,
    /// `asset` or `liability`.
    pub category: String,
    pub currency: String,
    /// The latest entry in the account's currency, before ownership. `None`
    /// with no entry, or when an FX rate is missing.
    pub last_balance: Option<Amount>,
    /// The latest entry's date.
    pub last_on: Option<String>,
    /// Ownership shows only when it starts at something other than 100%.
    pub show_ownership: bool,
    pub show_book_value: bool,
}

/// The draft as the core keeps it, and its preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CheckinState {
    pub draft: CheckinDraft,
    pub preview: CheckinPreview,
}

/// What the typed values give, worked out on every change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct CheckinPreview {
    /// One per draft row.
    pub rows: Vec<RowPreview>,
    /// Each names its field: `date`, `fx_rate`, `rows.3`, `rows.3.ownership`,
    /// `rows.3.book_value`, `rows.3.parts`, `rows.3.parts.1.amount`.
    pub errors: Vec<ScreenError>,
    pub confirmed: u32,
    pub skipped: u32,
    /// Rows not confirmed or skipped.
    pub left: u32,
    /// Net worth with these balances, as of the check-in date. `None` when
    /// the date doesn't read or an FX rate is missing.
    pub net_worth: Option<Amount>,
    /// `net_worth` minus net worth at `last_checkin`.
    pub change: Option<Amount>,
    /// The latest check-in dated before the check-in date.
    pub last_checkin: Option<String>,
    /// Pairs with no rate, such as "USD to CAD".
    pub missing_rates: Vec<String>,
    /// "Typed by you", or the rate's source and date: "Bank of Canada, 2026-12-18".
    pub fx_tag: Option<String>,
    /// A confirmed row has an amount that needs the USD to CAD rate.
    pub rate_needed: bool,
    /// The rate wasn't typed and the box has none for this date: fetch it.
    pub rate_needs_fetch: bool,
    /// Save check-in can be pressed.
    pub ready: bool,
    /// What is left before saving, for the bottom bar. `None` when ready.
    pub to_do: Option<String>,
}

/// One row's preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowPreview {
    /// The row's status as the core keeps it (a confirmed row with an error
    /// goes back to open).
    pub status: RowStatus,
    /// One per draft part.
    pub parts: Vec<PartPreview>,
}

/// One part field's preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PartPreview {
    /// The amount differs from the last entry's part of the same kind and
    /// currency (0 when it had none).
    pub changed: bool,
    /// The difference, with a sign: `+250.00`.
    pub difference: Option<Amount>,
}

/// What a save wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SavedCheckin {
    pub checkin_id: String,
    pub date: String,
    pub entries: u32,
    pub skipped: u32,
}

/// A rate fetched for a draft, waiting to be stored. Stays in Rust: the app
/// fetches on a background thread, then applies it under the database lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchedRate {
    pub asked_for: NaiveDate,
    pub published: NaiveDate,
    pub rate: Decimal,
}

// ---------------------------------------------------------------------------
// The accounts a check-in covers.

/// An open account with what its row needs.
struct RowAccount {
    account: Account,
    account_type: AccountType,
    treatment: Option<String>,
    latest: Option<Entry>,
    show_book_value: bool,
}

impl RowAccount {
    /// The fresh row: the latest entry's parts, ownership and book value.
    fn fresh_row(&self) -> DraftRow {
        let (ownership, parts) = match &self.latest {
            Some(e) => (
                e.ownership,
                e.parts
                    .iter()
                    .map(|p| DraftPart {
                        kind: p.kind.to_string(),
                        currency: p.value.currency.to_string(),
                        amount: p.value.amount.normalize().to_string(),
                        added: false,
                    })
                    .collect(),
            ),
            None => (
                self.account.default_ownership,
                vec![DraftPart {
                    kind: self.account_type.default_part_kind.to_string(),
                    currency: self.account.currency.to_string(),
                    amount: "0".to_string(),
                    added: false,
                }],
            ),
        };
        let book_value = match (&self.latest, self.show_book_value) {
            (Some(e), true) => e
                .book_value
                .map(|b| b.normalize().to_string())
                .unwrap_or_default(),
            _ => String::new(),
        };
        DraftRow {
            account_id: self.account.id.to_string(),
            status: RowStatus::Open,
            ownership: percent_text(ownership.value()),
            book_value,
            parts,
        }
    }

    /// The last entry's amount for a kind and currency, 0 if it had none.
    fn was(&self, kind: PartKind, currency: Currency) -> Decimal {
        self.latest
            .as_ref()
            .and_then(|e| {
                e.parts
                    .iter()
                    .find(|p| p.kind == kind && p.value.currency == currency)
            })
            .map_or(Decimal::ZERO, |p| p.value.amount)
    }
}

/// Every account open on `today`, in screen order: type list order, then
/// institution (A to Z, none last), then sort order, then name.
fn row_accounts(db: &Db, ledger: &Ledger, today: NaiveDate) -> ScreenResult<Vec<RowAccount>> {
    let types: HashMap<_, _> = db.account_types()?.into_iter().map(|t| (t.id, t)).collect();
    let treatments: HashMap<_, _> = db
        .tax_treatments()?
        .into_iter()
        .map(|t| (t.id, t.name))
        .collect();
    let mut list = Vec::new();
    for account in db.accounts()? {
        if account.closed_on.is_some_and(|c| c <= today) {
            continue;
        }
        let account_type = types
            .get(&account.type_id)
            .cloned()
            .ok_or_else(|| Error::Corrupt(format!("account {} has an unknown type", account.id)))?;
        let latest = ledger.latest_entry(account.id, NaiveDate::MAX).cloned();
        let show_book_value = account_type.category == Category::Asset
            && (latest.as_ref().is_some_and(|e| e.book_value.is_some())
                || account_type.default_part_kind == PartKind::Other);
        list.push(RowAccount {
            treatment: account
                .tax_treatment_id
                .and_then(|id| treatments.get(&id).cloned()),
            account,
            account_type,
            latest,
            show_book_value,
        });
    }
    list.sort_by_cached_key(|r| {
        (
            r.account_type.sort_order,
            r.account_type.name.clone(),
            r.account.institution.is_none(),
            r.account
                .institution
                .as_deref()
                .unwrap_or_default()
                .to_lowercase(),
            r.account.sort_order,
            r.account.name.to_lowercase(),
            r.account.id,
        )
    });
    Ok(list)
}

/// A fresh draft dated `today`, with no rate.
fn fresh_draft(accounts: &[RowAccount], today: NaiveDate) -> CheckinDraft {
    CheckinDraft {
        version: DRAFT_VERSION,
        date: today.to_string(),
        rows: accounts.iter().map(RowAccount::fresh_row).collect(),
        ..CheckinDraft::default()
    }
}

/// The stored draft brought up to date with the accounts: rows of accounts
/// that are gone or closed are dropped, new accounts get a fresh row, and
/// rows are put in screen order.
fn reconcile(mut draft: CheckinDraft, accounts: &[RowAccount]) -> CheckinDraft {
    let mut stored: HashMap<String, DraftRow> = draft
        .rows
        .drain(..)
        .map(|r| (r.account_id.clone(), r))
        .collect();
    draft.rows = accounts
        .iter()
        .map(|a| {
            stored
                .remove(&a.account.id.to_string())
                .unwrap_or_else(|| a.fresh_row())
        })
        .collect();
    draft
}

/// The stored draft, if there is one in the current shape.
fn stored_draft(db: &Db) -> ScreenResult<Option<CheckinDraft>> {
    Ok(db
        .local_setting(DRAFT_KEY)?
        .and_then(|json| serde_json::from_str::<CheckinDraft>(&json).ok())
        .filter(|d| d.version == DRAFT_VERSION))
}

// ---------------------------------------------------------------------------
// Reading the draft.

/// One row's typed values, read.
struct ReadRow {
    ownership: crate::money::Ownership,
    book_value: Option<Decimal>,
    parts: Vec<EntryPart>,
}

/// Whether an amount in `currency` needs the USD to CAD rate to be shown in
/// `display`.
fn needs_usd_cad(currency: Currency, display: Currency) -> bool {
    currency != display && (currency == Currency::USD || currency == Currency::CAD)
}

/// Everything worked out from a draft, used by the preview and by saving.
struct Reading {
    date: Option<NaiveDate>,
    rate: Option<Decimal>,
    /// Per row, its values when they all read (skipped rows aren't read).
    rows: Vec<Option<ReadRow>>,
    errors: Vec<ScreenError>,
    preview_rows: Vec<RowPreview>,
}

/// Reads the draft against the accounts. Puts a confirmed row with an error
/// back to open (in `draft` itself).
fn read_draft(
    draft: &mut CheckinDraft,
    accounts: &HashMap<String, &RowAccount>,
) -> ScreenResult<Reading> {
    let mut errors = Vec::new();
    let date = match parse_date("date", &draft.date) {
        Ok(d) => Some(d),
        Err(e) => {
            errors.push(e);
            None
        }
    };
    // A rate that wasn't typed belongs to the date it was looked up for.
    if !draft.fx_typed && draft.fx_for != draft.date {
        draft.fx_rate.clear();
        draft.fx_source.clear();
        draft.fx_rate_date.clear();
        draft.fx_for.clear();
    }
    let rate = if draft.fx_rate.trim().is_empty() {
        None
    } else {
        match parse_amount("fx_rate", &draft.fx_rate) {
            Ok(r) if r > Decimal::ZERO => Some(r),
            Ok(_) => {
                errors.push(ScreenError::field("fx_rate", "must be more than 0"));
                None
            }
            Err(e) => {
                errors.push(e);
                None
            }
        }
    };

    let mut rows = Vec::with_capacity(draft.rows.len());
    let mut preview_rows = Vec::with_capacity(draft.rows.len());
    for (i, row) in draft.rows.iter_mut().enumerate() {
        let Some(account) = accounts.get(&row.account_id) else {
            errors.push(ScreenError::field(
                format!("rows.{i}"),
                "this account was closed or deleted: press Start over",
            ));
            rows.push(None);
            preview_rows.push(RowPreview {
                status: row.status,
                parts: row
                    .parts
                    .iter()
                    .map(|_| PartPreview {
                        changed: false,
                        difference: None,
                    })
                    .collect(),
            });
            continue;
        };
        let mut row_errors = Vec::new();
        let mut parts = Vec::with_capacity(row.parts.len());
        let mut part_previews = Vec::with_capacity(row.parts.len());
        for (j, p) in row.parts.iter().enumerate() {
            let field = |name: &str| format!("rows.{i}.parts.{j}.{name}");
            let kind = PartKind::parse(p.kind.trim())
                .map_err(|_| ScreenError::field(field("kind"), "choose cash, invested or other"));
            let currency = parse_currency(&field("currency"), &p.currency);
            let amount = parse_amount(&field("amount"), &p.amount);
            let mut preview = PartPreview {
                changed: false,
                difference: None,
            };
            match (kind, currency, amount) {
                (Ok(kind), Ok(currency), Ok(amount)) => {
                    let difference = amount - account.was(kind, currency);
                    if !difference.is_zero() {
                        preview = PartPreview {
                            changed: true,
                            difference: Some(signed_amount(Money::new(difference, currency))),
                        };
                    }
                    parts.push(EntryPart::new(kind, Money::new(amount, currency)));
                }
                (kind, currency, amount) => {
                    row_errors.extend(kind.err());
                    row_errors.extend(currency.err());
                    row_errors.extend(amount.err());
                }
            }
            part_previews.push(preview);
        }
        if row.parts.is_empty() {
            row_errors.push(ScreenError::field(
                format!("rows.{i}.parts"),
                "an entry needs at least one part",
            ));
        }
        let mut seen = HashSet::new();
        for part in &parts {
            if !seen.insert((part.kind, part.value.currency)) {
                row_errors.push(ScreenError::field(
                    format!("rows.{i}.parts"),
                    format!(
                        "two parts are both {} in {}: combine them into one",
                        part.kind, part.value.currency
                    ),
                ));
                break;
            }
        }
        let ownership = parse_percent(&format!("rows.{i}.ownership"), &row.ownership);
        let book_value = if account.show_book_value {
            optional_amount(&format!("rows.{i}.book_value"), &row.book_value)
        } else {
            Ok(None)
        };
        let read = match (ownership, book_value) {
            (Ok(ownership), Ok(book_value)) if row_errors.is_empty() => Some(ReadRow {
                ownership,
                book_value,
                parts,
            }),
            (ownership, book_value) => {
                row_errors.extend(ownership.err());
                row_errors.extend(book_value.err());
                None
            }
        };

        if row.status == RowStatus::Skipped {
            rows.push(None);
        } else {
            if row.status == RowStatus::Confirmed && read.is_none() {
                row.status = RowStatus::Open;
                row_errors.push(ScreenError::field(
                    format!("rows.{i}"),
                    "fix this row before confirming",
                ));
            }
            errors.extend(row_errors);
            rows.push(read);
        }
        preview_rows.push(RowPreview {
            status: row.status,
            parts: part_previews,
        });
    }
    Ok(Reading {
        date,
        rate,
        rows,
        errors,
        preview_rows,
    })
}

/// An amount with its sign shown: `+250.00`, `-12.00`.
fn signed_amount(money: Money) -> Amount {
    let mut amount = Amount::new(money);
    if money.amount > Decimal::ZERO {
        amount.text = format!("+{}", amount.text);
    }
    amount
}

/// "1 field to fix", "3 fields to fix".
fn count_text(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Everything needed to read and preview a draft.
struct Context {
    ledger: Ledger,
    accounts: Vec<RowAccount>,
    display: Currency,
}

impl Context {
    fn load(db: &Db, today: NaiveDate, display_currency: &str) -> ScreenResult<Context> {
        let display = parse_currency("display_currency", display_currency)?;
        let ledger = Ledger::load(db)?;
        let accounts = row_accounts(db, &ledger, today)?;
        Ok(Context {
            ledger,
            accounts,
            display,
        })
    }

    fn by_id(&self) -> HashMap<String, &RowAccount> {
        self.accounts
            .iter()
            .map(|a| (a.account.id.to_string(), a))
            .collect()
    }

    /// Reads `draft` and works out its preview.
    fn preview(&self, draft: &mut CheckinDraft) -> ScreenResult<(CheckinPreview, Reading)> {
        let reading = read_draft(draft, &self.by_id())?;
        let by_id = self.by_id();

        let confirmed = count(draft, RowStatus::Confirmed);
        let skipped = count(draft, RowStatus::Skipped);
        let left = draft.rows.len() as u32 - confirmed - skipped;

        let rate_needed = draft.rows.iter().zip(&reading.rows).any(|(row, read)| {
            let (Some(read), Some(account)) = (read, by_id.get(&row.account_id)) else {
                return false;
            };
            row.status == RowStatus::Confirmed
                && (read
                    .parts
                    .iter()
                    .any(|p| needs_usd_cad(p.value.currency, self.display))
                    || (read.book_value.is_some()
                        && needs_usd_cad(account.account.currency, self.display)))
        });

        let mut missing: BTreeSet<(Currency, Currency)> = BTreeSet::new();
        let mut net_worth = None;
        let mut change = None;
        let mut last_checkin = None;
        if let Some(date) = reading.date {
            let unsaved: Vec<Entry> = draft
                .rows
                .iter()
                .zip(&reading.rows)
                .filter_map(|(row, read)| {
                    let read = read.as_ref()?;
                    let account = by_id.get(&row.account_id)?;
                    Some(Entry {
                        ownership: read.ownership,
                        book_value: read.book_value,
                        ..Entry::new(&account.account, date, read.parts.clone())
                    })
                })
                .collect();
            let rates: Vec<FxRate> = reading
                .rate
                .map(|r| FxRate::new(date, Currency::USD, Currency::CAD, r, FxSource::Manual))
                .into_iter()
                .collect();
            let previewed = self.ledger.clone().with_unsaved(unsaved, &rates);
            match previewed.net_worth(date, self.display) {
                Ok(v) => net_worth = Some(v.net_worth),
                Err(Error::MissingFxRates { pairs, .. }) => missing.extend(pairs),
                Err(other) => return Err(other.into()),
            }
            let last = self
                .ledger
                .checkin_dates()
                .iter()
                .rev()
                .find(|d| **d < date)
                .copied();
            last_checkin = last.map(|d| d.to_string());
            if let (Some(now), Some(last)) = (net_worth, last) {
                change = match self.ledger.net_worth(last, self.display) {
                    Ok(v) => Some(signed_amount(now - v.net_worth)),
                    Err(Error::MissingFxRates { .. }) => None,
                    Err(other) => return Err(other.into()),
                };
            }
        }

        let fx_tag = if draft.fx_rate.trim().is_empty() {
            None
        } else if draft.fx_typed {
            Some("Typed by you".to_string())
        } else {
            FxSource::parse(&draft.fx_source)
                .ok()
                .map(|s| format!("{}, {}", s.label(), draft.fx_rate_date))
        };
        let rate_needs_fetch =
            !draft.fx_typed && (draft.fx_rate.trim().is_empty() || draft.fx_for != draft.date);

        let to_do = if !reading.errors.is_empty() {
            Some(count_text(
                reading.errors.len(),
                "field to fix",
                "fields to fix",
            ))
        } else if left > 0 {
            Some(format!("{left} to confirm or skip"))
        } else if confirmed == 0 {
            Some("Confirm at least one account".to_string())
        } else if rate_needed && reading.rate.is_none() {
            Some("Type the USD to CAD rate, or fetch it".to_string())
        } else {
            None
        };

        let preview = CheckinPreview {
            rows: reading.preview_rows.clone(),
            errors: reading.errors.clone(),
            confirmed,
            skipped,
            left,
            net_worth: net_worth.map(Amount::new),
            change,
            last_checkin,
            missing_rates: pair_texts(&missing.into_iter().collect::<Vec<_>>()),
            fx_tag,
            rate_needed,
            rate_needs_fetch,
            ready: to_do.is_none(),
            to_do,
        };
        Ok((preview, reading))
    }

    fn sections(&self) -> ScreenResult<Vec<CheckinSection>> {
        let mut sections: Vec<CheckinSection> = Vec::new();
        for (row, a) in self.accounts.iter().enumerate() {
            let last_balance = a.latest.as_ref().and_then(|e| {
                let mut missing = BTreeSet::new();
                entry_total(
                    &self.ledger,
                    e,
                    e.date,
                    Decimal::ONE,
                    a.account.currency,
                    &mut missing,
                )
                .map(|total| Amount::new(signed(a.account_type.category, total)))
            });
            let start_ownership = a
                .latest
                .as_ref()
                .map_or(a.account.default_ownership, |e| e.ownership);
            let account = CheckinAccount {
                row: row as u32,
                id: a.account.id.to_string(),
                name: a.account.name.clone(),
                institution: a.account.institution.clone(),
                tax_treatment: a.treatment.clone(),
                type_name: a.account_type.name.clone(),
                category: a.account_type.category.to_string(),
                currency: a.account.currency.to_string(),
                last_balance,
                last_on: a.latest.as_ref().map(|e| e.date.to_string()),
                show_ownership: start_ownership.value() != Decimal::ONE,
                show_book_value: a.show_book_value,
            };
            match sections.last_mut() {
                Some(s) if s.type_name == a.account_type.name => s.accounts.push(account),
                _ => sections.push(CheckinSection {
                    type_name: a.account_type.name.clone(),
                    accounts: vec![account],
                }),
            }
        }
        Ok(sections)
    }
}

fn count(draft: &CheckinDraft, status: RowStatus) -> u32 {
    draft.rows.iter().filter(|r| r.status == status).count() as u32
}

fn save_draft(db: &mut Db, draft: &CheckinDraft) -> ScreenResult<()> {
    let json = serde_json::to_string(draft).map_err(Error::from)?;
    db.write(|w| w.set_local_setting(DRAFT_KEY, &json))?;
    Ok(())
}

// ---------------------------------------------------------------------------
// The calls the screen makes.

/// Update all as it opens: the stored draft brought up to date with the
/// accounts, or a fresh one dated `today`.
pub fn checkin_screen(
    db: &Db,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<CheckinScreen> {
    let context = Context::load(db, today, display_currency)?;
    let mut draft = match stored_draft(db)? {
        Some(stored) => reconcile(stored, &context.accounts),
        None => fresh_draft(&context.accounts, today),
    };
    let (preview, _) = context.preview(&mut draft)?;
    Ok(CheckinScreen {
        display_currency: context.display.to_string(),
        today: today.to_string(),
        sections: context.sections()?,
        draft,
        preview,
    })
}

/// Saves the draft and returns it, as the core keeps it, with its preview.
pub fn update_checkin_draft(
    db: &mut Db,
    mut draft: CheckinDraft,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<CheckinState> {
    let context = Context::load(db, today, display_currency)?;
    draft.version = DRAFT_VERSION;
    let (preview, _) = context.preview(&mut draft)?;
    save_draft(db, &draft)?;
    Ok(CheckinState { draft, preview })
}

/// Deletes the draft (Start over).
pub fn discard_checkin_draft(db: &mut Db) -> ScreenResult<()> {
    db.write(|w| w.delete_local_setting(DRAFT_KEY))?;
    Ok(())
}

/// Asks the Bank of Canada for the USD to CAD rate on the draft's date. Only
/// the network: nothing is read or written, so the app can run it without
/// holding the database.
pub fn fetch_checkin_rate(source: &impl RateSource, date: &str) -> ScreenResult<FetchedRate> {
    let asked_for = parse_date("date", date)?;
    let (published, rate) = fx::bank_rate_for(source, asked_for)
        .map_err(|e| ScreenError::field("fx_rate", e.to_string()))?;
    Ok(FetchedRate {
        asked_for,
        published,
        rate,
    })
}

/// Stores a fetched rate with spec 009's rules and puts the rate in force for
/// the check-in date into the draft, with its source and date. A fetch for a
/// date the draft no longer has is ignored.
pub fn apply_checkin_rate(
    db: &mut Db,
    mut draft: CheckinDraft,
    fetched: &FetchedRate,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<CheckinState> {
    if parse_date("date", &draft.date).ok() == Some(fetched.asked_for) {
        let stored = fx::store_bank_rate(db, fetched.asked_for, fetched.published, fetched.rate)?;
        draft.fx_rate = stored.in_force.rate.normalize().to_string();
        draft.fx_typed = false;
        draft.fx_source = stored.in_force.source.to_string();
        draft.fx_rate_date = stored.in_force.date.to_string();
        draft.fx_for = draft.date.clone();
    }
    update_checkin_draft(db, draft, today, display_currency)
}

/// Saves the check-in: one check-in record, one entry per confirmed row, a
/// typed rate as `manual`, and deletes the draft, all in one transaction.
pub fn save_checkin(
    db: &mut Db,
    mut draft: CheckinDraft,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<SavedCheckin> {
    let context = Context::load(db, today, display_currency)?;
    let (preview, reading) = context.preview(&mut draft)?;
    if let Some(first) = preview.errors.first() {
        return Err(first.clone());
    }
    if preview.left > 0 {
        return Err(ScreenError::general(format!(
            "{} still need Confirm or Skip",
            count_text(preview.left as usize, "account", "accounts")
        )));
    }
    if preview.confirmed == 0 {
        return Err(ScreenError::general(
            "confirm at least one account, or press Start over",
        ));
    }
    if preview.rate_needed && reading.rate.is_none() {
        return Err(ScreenError::field(
            "fx_rate",
            "type the USD to CAD rate, or fetch it",
        ));
    }
    let date = reading
        .date
        .ok_or_else(|| ScreenError::field("date", "enter a date"))?;
    let by_id = context.by_id();
    // A typed rate is saved as an override. A fetched or stored one should
    // already be in the database; if it isn't (it was deleted since), save
    // the rate the preview used, so the saved check-in adds up the same.
    let save_rate = match reading.rate {
        Some(rate) if draft.fx_typed => Some(rate),
        Some(rate)
            if preview.rate_needed
                && context
                    .ledger
                    .fx()
                    .rate(date, Currency::USD, Currency::CAD)
                    .is_none() =>
        {
            Some(rate)
        }
        _ => None,
    };

    let mut failing: Option<usize> = None;
    let result = db.write(|w| {
        if let Some(rate) = save_rate {
            w.save_fx_rate(&FxRate::new(
                date,
                Currency::USD,
                Currency::CAD,
                rate,
                FxSource::Manual,
            ))?;
        }
        let checkin_id = match w.checkins()?.into_iter().find(|c| c.date == date) {
            Some(existing) => existing.id,
            None => w.create_checkin(&Checkin::new(date))?,
        };
        let mut entries = 0;
        for (i, (row, read)) in draft.rows.iter().zip(&reading.rows).enumerate() {
            if row.status != RowStatus::Confirmed {
                continue;
            }
            let (Some(read), Some(account)) = (read, by_id.get(&row.account_id)) else {
                continue;
            };
            failing = Some(i);
            let same_day = w.entry_on(account.account.id, date)?;
            let mut entry = Entry::new(&account.account, date, read.parts.clone());
            if let Some(old) = same_day {
                entry.id = old.id;
                entry.notes = old.notes;
            }
            entry.checkin_id = Some(checkin_id);
            entry.ownership = read.ownership;
            entry.book_value = read.book_value;
            w.save_entry(&entry)?;
            entries += 1;
        }
        failing = None;
        w.delete_local_setting(DRAFT_KEY)?;
        Ok((checkin_id, entries))
    });
    match result {
        Ok((checkin_id, entries)) => Ok(SavedCheckin {
            checkin_id: checkin_id.to_string(),
            date: date.to_string(),
            entries,
            skipped: preview.skipped,
        }),
        Err(Error::Invalid { field, message }) if failing.is_some() => {
            let i = failing.unwrap_or_default();
            let field = match field {
                "parts" | "book_value" | "ownership" => format!("rows.{i}.{field}"),
                _ => format!("rows.{i}"),
            };
            Err(ScreenError::field(field, message))
        }
        Err(other) => Err(other.into()),
    }
}
