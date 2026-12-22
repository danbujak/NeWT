//! Update all: the review list of balances (spec 010).
//!
//! Each row is checked as it is typed ([`check_update_row`]) and saved on its
//! own ([`save_update_row`], or [`save_unchanged_row`] for Balance
//! unchanged); a row saved in this visit can be undone
//! ([`undo_update_row`]). Nothing is kept between calls: the screen holds what
//! is typed. Everything shown (differences, errors, net worth, progress) is
//! worked out here, so the UI does no arithmetic.

use std::collections::{BTreeSet, HashMap, HashSet};

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::accounts::{entry_total, signed};
use super::entries::{EntryInput, entry_input};
use super::*;
use crate::calc::Ledger;
use crate::db::Db;
use crate::error::Error;
use crate::fx::{self, RateSource};
use crate::ids::HoldingId;
use crate::model::Holding;
use crate::model::{Account, AccountType, Category, Entry, EntryPart, FxRate, FxSource, PartKind};
use crate::store::Queries;

// ---------------------------------------------------------------------------
// What the screen sends.

/// One account's row as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowInput {
    pub account_id: String,
    /// A percentage: `100`, `50`.
    pub ownership: String,
    /// Empty for none.
    pub book_value: String,
    pub parts: Vec<RowPart>,
    /// The holdings of a holdings row (spec 019); a holdings row has no parts.
    pub holdings: Vec<RowHolding>,
    /// The statement's total, typed to check the holdings against. Never
    /// stored.
    pub statement_total: String,
    /// True for a holdings row, including a plain row switched with Enter
    /// holdings.
    pub use_holdings: bool,
}

/// One holding line of a holdings row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowHolding {
    pub security_id: String,
    /// In the security's currency.
    pub value: String,
    /// Units, for reference; empty for none.
    pub quantity: String,
    /// Added on this screen with "+ Add holding".
    pub added: bool,
}

/// One part field of a row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowPart {
    /// `cash`, `invested` or `other`.
    pub kind: String,
    pub currency: String,
    pub amount: String,
    /// Added on this screen with "+ Add part": its kind and currency can be
    /// changed and it can be removed.
    pub added: bool,
}

/// The "1 USD in CAD" box as the screen holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RateBox {
    /// 1 USD in CAD, as typed or fetched; empty for none.
    pub rate: String,
    /// True once the owner typed over it.
    pub typed: bool,
    /// Where a rate that wasn't typed came from (`bank_of_canada`, `manual`
    /// or `import`); empty for none.
    pub source: String,
    /// The date of that stored rate.
    pub rate_date: String,
    /// The screen date the rate is for, whether fetched or typed.
    pub for_date: String,
}

// ---------------------------------------------------------------------------
// What the screen shows.

/// Everything Update all shows for a date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UpdateAllScreen {
    pub date: String,
    pub today: String,
    pub display_currency: String,
    /// The accounts, grouped by type in list order.
    pub sections: Vec<UpdateSection>,
    pub summary: UpdateSummary,
}

/// One account type's block.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UpdateSection {
    pub type_name: String,
    pub accounts: Vec<UpdateRow>,
}

/// What a row shows, and the values it starts from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UpdateRow {
    pub id: String,
    pub name: String,
    /// Last 4 digits of the account number.
    pub number_hint: Option<String>,
    pub institution: Option<String>,
    pub tax_treatment: Option<String>,
    pub type_name: String,
    /// `asset` or `liability`.
    pub category: String,
    pub currency: String,
    /// The latest entry on or before the screen date, in the account's
    /// currency, before ownership. `None` with no entry, or when an FX rate
    /// is missing.
    pub last_balance: Option<Amount>,
    /// The latest entry's date.
    pub last_on: Option<String>,
    /// Not updated since the last snapshot.
    pub stale: bool,
    /// Balance unchanged can save this row: it is stale and has a latest entry.
    pub offer_unchanged: bool,
    /// Ownership shows only when it starts at something other than 100%.
    pub show_ownership: bool,
    pub show_book_value: bool,
    /// The row is typed as holdings: its latest entry has holdings.
    pub holdings_mode: bool,
    /// A plain asset row can be switched to holdings with Enter holdings.
    pub can_enter_holdings: bool,
    /// The latest entry's holdings, to show "Last: …" beside each line.
    pub holdings: Vec<HoldingRow>,
    pub start: RowInput,
}

/// Progress and net worth, as saved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct UpdateSummary {
    /// Net worth on the screen date. `None` when an FX rate is missing.
    pub net_worth: Option<Amount>,
    /// Pairs with no rate, such as "USD to CAD".
    pub missing_rates: Vec<String>,
    /// The latest snapshot dated before the screen date.
    pub last_snapshot: Option<String>,
    /// `net_worth` minus net worth at `last_snapshot`.
    pub change: Option<Amount>,
    /// Open accounts updated since the last snapshot.
    pub updated: u32,
    pub total: u32,
    /// A snapshot already exists on the screen date.
    pub snapshot_on_date: bool,
}

/// What a typed row gives, worked out on every change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowCheck {
    /// One per part.
    pub parts: Vec<PartPreview>,
    /// One per holding line of a holdings row.
    pub holdings: Vec<HoldingCheck>,
    /// The holdings' total; empty for a plain row.
    pub total: RowTotal,
    /// The typed statement total against the holdings' total.
    pub statement: StatementCheck,
    /// Each names its field relative to the row: `ownership`, `book_value`,
    /// `parts`, `parts.1.amount`, `holdings.1.value`, `rate`. An error on
    /// `statement_total` never stops a save.
    pub errors: Vec<ScreenError>,
    /// Whether `errors` stops a save (any error but one on `statement_total`).
    pub blocked: bool,
    /// Something differs from the row's starting values.
    pub changed: bool,
}

/// One part field's preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct PartPreview {
    /// The amount differs from the latest entry's part of the same kind and
    /// currency (0 when it had none).
    pub changed: bool,
    /// The difference, with a sign: `+250.00`.
    pub difference: Option<Amount>,
}

/// One holding line's preview, as a part's.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HoldingCheck {
    /// The value differs from the latest entry's holding of that security
    /// (0 when it had none).
    pub changed: bool,
    /// The difference in the security's currency, with a sign.
    pub difference: Option<Amount>,
}

/// The total of a holdings row.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowTotal {
    /// Set when every holding can be shown in the account's currency with the
    /// rates in hand.
    pub in_account_currency: Option<Amount>,
    /// Otherwise (and always for a mixed row), each currency's sum.
    pub by_currency: Vec<Amount>,
    /// "Total 19,700.00 CAD", or "14,000.00 USD + 5,000.00 CAD"; empty with
    /// no holdings read.
    pub text: String,
}

/// The statement check of a holdings row.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StatementCheck {
    /// `none`, `matches`, `short`, `over` or `needs_rate`.
    pub state: String,
    /// How far apart, in the account's currency, for `short` and `over`.
    pub difference: Option<Amount>,
    /// What to show: "Matches the statement", "Holdings are 200.00 CAD short
    /// of the statement", and so on; empty for `none`.
    pub message: String,
}

impl Default for StatementCheck {
    fn default() -> Self {
        StatementCheck {
            state: "none".to_string(),
            difference: None,
            message: String::new(),
        }
    }
}

/// What it takes to put a saved row back.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowUndo {
    pub entry_id: String,
    /// The same-day entry as it was before the save; `None` when the save
    /// created the entry.
    pub previous: Option<EntryInput>,
}

/// What a row save wrote.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowSaved {
    pub row: UpdateRow,
    pub summary: UpdateSummary,
    pub undo: RowUndo,
}

/// What an undo left.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RowUndone {
    pub row: UpdateRow,
    pub summary: UpdateSummary,
}

/// The rate box, as the core keeps it, with what to show beside it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct RateView {
    pub rate: RateBox,
    /// "Typed by you", or the rate's source and date: "Bank of Canada, 2026-12-18".
    pub tag: Option<String>,
    /// The rate wasn't typed and the box has none for this date: fetch it.
    pub needs_fetch: bool,
    pub error: Option<ScreenError>,
}

/// A rate fetched for the screen, waiting to be stored. Stays in Rust: the
/// app fetches on a background thread, then applies it under the database
/// lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchedRate {
    pub asked_for: NaiveDate,
    pub published: NaiveDate,
    pub rate: Decimal,
}

// ---------------------------------------------------------------------------
// The accounts a screen date covers.

/// An open account with what its row needs.
pub(super) struct RowAccount {
    pub(super) account: Account,
    pub(super) account_type: AccountType,
    treatment: Option<String>,
    /// The latest entry on or before the screen date.
    pub(super) latest: Option<Entry>,
    show_book_value: bool,
}

impl RowAccount {
    /// The latest entry has holdings, so its row is typed as holdings.
    fn holdings_mode(&self) -> bool {
        self.account_type.category == Category::Asset
            && self.latest.as_ref().is_some_and(|e| !e.holdings.is_empty())
    }

    /// The latest entry's holding of `security`.
    fn was_holding(&self, security: crate::ids::SecurityId) -> Option<&Holding> {
        self.latest
            .as_ref()
            .and_then(|e| e.holdings.iter().find(|h| h.security_id == security))
    }

    /// The row's starting values: the latest entry's parts, ownership and
    /// book value, or one zero part in the type's default kind.
    fn start_input(&self) -> RowInput {
        let (ownership, parts) = match &self.latest {
            Some(e) => (
                e.ownership,
                e.parts
                    .iter()
                    .map(|p| RowPart {
                        kind: p.kind.to_string(),
                        currency: p.value.currency.to_string(),
                        amount: p.value.amount.normalize().to_string(),
                        added: false,
                    })
                    .collect(),
            ),
            None => (
                self.account.default_ownership,
                vec![RowPart {
                    kind: self.account_type.default_part_kind.to_string(),
                    currency: self.account.currency.to_string(),
                    amount: "0".to_string(),
                    added: false,
                }],
            ),
        };
        let holdings_mode = self.holdings_mode();
        let holdings = match (&self.latest, holdings_mode) {
            (Some(e), true) => e
                .holdings
                .iter()
                .map(|h| RowHolding {
                    security_id: h.security_id.to_string(),
                    value: h.value.normalize().to_string(),
                    quantity: h
                        .quantity
                        .map(|q| q.normalize().to_string())
                        .unwrap_or_default(),
                    added: false,
                })
                .collect(),
            _ => Vec::new(),
        };
        RowInput {
            account_id: self.account.id.to_string(),
            ownership: percent_text(ownership.value()),
            book_value: self
                .start_book_value()
                .map_or_else(String::new, |b| b.normalize().to_string()),
            parts: if holdings_mode { Vec::new() } else { parts },
            holdings,
            statement_total: String::new(),
            use_holdings: holdings_mode,
        }
    }

    fn start_ownership(&self) -> Decimal {
        self.latest
            .as_ref()
            .map_or(self.account.default_ownership, |e| e.ownership)
            .value()
    }

    fn start_book_value(&self) -> Option<Decimal> {
        match (&self.latest, self.show_book_value) {
            (Some(e), true) => e.book_value,
            _ => None,
        }
    }

    /// The latest entry's amount for a kind and currency, 0 if it had none.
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

/// Every account open on `date`, in screen order: type list order, then
/// institution (A to Z, none last), then sort order, then name.
fn row_accounts(db: &Db, ledger: &Ledger, date: NaiveDate) -> ScreenResult<Vec<RowAccount>> {
    let types: HashMap<_, _> = db.account_types()?.into_iter().map(|t| (t.id, t)).collect();
    let treatments: HashMap<_, _> = db
        .tax_treatments()?
        .into_iter()
        .map(|t| (t.id, t.name))
        .collect();
    let mut list = Vec::new();
    for account in db.accounts()? {
        if account.closed_on.is_some_and(|c| c <= date) {
            continue;
        }
        let account_type = types
            .get(&account.type_id)
            .cloned()
            .ok_or_else(|| Error::Corrupt(format!("account {} has an unknown type", account.id)))?;
        let latest = ledger.latest_entry(account.id, date).cloned();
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

/// The latest snapshot dated before `date`.
pub(super) fn last_snapshot(ledger: &Ledger, date: NaiveDate) -> Option<NaiveDate> {
    ledger
        .checkin_dates()
        .iter()
        .rev()
        .find(|d| **d < date)
        .copied()
}

/// An account is updated when its latest entry (on or before the screen
/// date) is after the last snapshot, or there is no snapshot.
pub(super) fn is_updated(latest: Option<&Entry>, last_snapshot: Option<NaiveDate>) -> bool {
    match (latest, last_snapshot) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(e), Some(snapshot)) => e.date > snapshot,
    }
}

/// Today's date or earlier, as a date. An empty date means today, so the
/// screen can open without asking the browser what day it is.
pub(super) fn parse_screen_date(date: &str, today: NaiveDate) -> ScreenResult<NaiveDate> {
    if date.trim().is_empty() {
        return Ok(today);
    }
    let date = parse_date("date", date)?;
    if date > today {
        return Err(ScreenError::field("date", "the date can't be after today"));
    }
    Ok(date)
}

/// Everything a call needs about a screen date.
pub(super) struct Context {
    pub(super) ledger: Ledger,
    pub(super) accounts: Vec<RowAccount>,
    pub(super) display: Currency,
    pub(super) date: NaiveDate,
    pub(super) last_snapshot: Option<NaiveDate>,
    /// Every live security, for the holdings rows.
    securities: HashMap<crate::ids::SecurityId, crate::model::Security>,
    /// The holdings of each holdings row's latest entry.
    holding_rows: HashMap<crate::ids::AccountId, Vec<HoldingRow>>,
}

/// Net worth on a date and its change since the last snapshot.
pub(super) struct Valuation {
    pub(super) net_worth: Option<Amount>,
    pub(super) missing_rates: Vec<String>,
    pub(super) change: Option<Amount>,
}

impl Context {
    pub(super) fn load(
        db: &Db,
        date: &str,
        today: NaiveDate,
        display_currency: &str,
    ) -> ScreenResult<Context> {
        let date = parse_screen_date(date, today)?;
        let display = parse_currency("display_currency", display_currency)?;
        let ledger = Ledger::load(db)?;
        let accounts = row_accounts(db, &ledger, date)?;
        let last_snapshot = last_snapshot(&ledger, date);
        let securities = db.securities()?.into_iter().map(|s| (s.id, s)).collect();
        let mut holding_rows = HashMap::new();
        for a in &accounts {
            if let (true, Some(e)) = (a.holdings_mode(), &a.latest) {
                holding_rows.insert(a.account.id, super::accounts::holding_rows(db, e)?);
            }
        }
        Ok(Context {
            ledger,
            accounts,
            display,
            date,
            last_snapshot,
            securities,
            holding_rows,
        })
    }

    pub(super) fn stale(&self, account: &RowAccount) -> bool {
        !is_updated(account.latest.as_ref(), self.last_snapshot)
    }

    pub(super) fn valuation(&self) -> ScreenResult<Valuation> {
        let mut missing: BTreeSet<(Currency, Currency)> = BTreeSet::new();
        let mut net_worth = None;
        let mut change = None;
        match self.ledger.net_worth(self.date, self.display) {
            Ok(v) => net_worth = Some(v.net_worth),
            Err(Error::MissingFxRates { pairs, .. }) => missing.extend(pairs),
            Err(other) => return Err(other.into()),
        }
        if let (Some(now), Some(last)) = (net_worth, self.last_snapshot) {
            change = match self.ledger.net_worth(last, self.display) {
                Ok(v) => Some(signed_amount(now - v.net_worth)),
                Err(Error::MissingFxRates { .. }) => None,
                Err(other) => return Err(other.into()),
            };
        }
        Ok(Valuation {
            net_worth: net_worth.map(Amount::new),
            missing_rates: pair_texts(&missing.into_iter().collect::<Vec<_>>()),
            change,
        })
    }

    fn summary(&self) -> ScreenResult<UpdateSummary> {
        let valuation = self.valuation()?;
        let updated = self.accounts.iter().filter(|a| !self.stale(a)).count();
        Ok(UpdateSummary {
            net_worth: valuation.net_worth,
            missing_rates: valuation.missing_rates,
            last_snapshot: self.last_snapshot.map(|d| d.to_string()),
            change: valuation.change,
            updated: updated as u32,
            total: self.accounts.len() as u32,
            snapshot_on_date: self.ledger.checkin_dates().contains(&self.date),
        })
    }

    fn update_row(&self, a: &RowAccount) -> UpdateRow {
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
        UpdateRow {
            id: a.account.id.to_string(),
            name: a.account.name.clone(),
            number_hint: a.account.number_hint.clone(),
            institution: a.account.institution.clone(),
            tax_treatment: a.treatment.clone(),
            type_name: a.account_type.name.clone(),
            category: a.account_type.category.to_string(),
            currency: a.account.currency.to_string(),
            last_balance,
            last_on: a.latest.as_ref().map(|e| e.date.to_string()),
            stale: self.stale(a),
            offer_unchanged: self.stale(a) && a.latest.is_some(),
            show_ownership: a.start_ownership() != Decimal::ONE,
            show_book_value: a.show_book_value,
            holdings_mode: a.holdings_mode(),
            can_enter_holdings: a.account_type.category == Category::Asset && !a.holdings_mode(),
            holdings: self
                .holding_rows
                .get(&a.account.id)
                .cloned()
                .unwrap_or_default(),
            start: a.start_input(),
        }
    }

    fn sections(&self) -> Vec<UpdateSection> {
        let mut sections: Vec<UpdateSection> = Vec::new();
        for a in &self.accounts {
            let row = self.update_row(a);
            match sections.last_mut() {
                Some(s) if s.type_name == a.account_type.name => s.accounts.push(row),
                _ => sections.push(UpdateSection {
                    type_name: a.account_type.name.clone(),
                    accounts: vec![row],
                }),
            }
        }
        sections
    }

    pub(super) fn account(&self, account_id: &str) -> ScreenResult<&RowAccount> {
        self.accounts
            .iter()
            .find(|a| a.account.id.to_string() == account_id)
            .ok_or_else(|| {
                ScreenError::general(format!(
                    "this account isn't open on {}: reload Update all",
                    self.date
                ))
            })
    }
}

// ---------------------------------------------------------------------------
// Reading a typed row.

/// One row's typed values, read.
struct ReadRow {
    ownership: crate::money::Ownership,
    book_value: Option<Decimal>,
    parts: Vec<EntryPart>,
    /// A holdings row's holdings; its parts are empty.
    holdings: Vec<Holding>,
}

/// Whether an amount in `currency` needs the USD to CAD rate to be shown in
/// `display`.
fn needs_usd_cad(currency: Currency, display: Currency) -> bool {
    currency != display && (currency == Currency::USD || currency == Currency::CAD)
}

/// A row uses the rate when a part, or the book value in the account's
/// currency, is in USD or CAD and that isn't the display currency.
fn uses_rate(read: &ReadRow, account: &RowAccount, display: Currency, context: &Context) -> bool {
    read.parts
        .iter()
        .any(|p| needs_usd_cad(p.value.currency, display))
        || read.holdings.iter().any(|h| {
            context
                .securities
                .get(&h.security_id)
                .is_some_and(|s| needs_usd_cad(s.currency, display))
        })
        || (read.book_value.is_some() && needs_usd_cad(account.account.currency, display))
}

/// Reads a row against its account. Field names are relative to the row.
fn read_row(
    account: &RowAccount,
    row: &RowInput,
) -> (Option<ReadRow>, Vec<PartPreview>, Vec<ScreenError>) {
    let mut errors = Vec::new();
    let mut parts = Vec::with_capacity(row.parts.len());
    let mut previews = Vec::with_capacity(row.parts.len());
    for (j, p) in row.parts.iter().enumerate() {
        let field = |name: &str| format!("parts.{j}.{name}");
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
                errors.extend(kind.err());
                errors.extend(currency.err());
                errors.extend(amount.err());
            }
        }
        previews.push(preview);
    }
    if row.parts.is_empty() {
        errors.push(ScreenError::field(
            "parts",
            "an entry needs at least one part",
        ));
    }
    let mut seen = HashSet::new();
    for part in &parts {
        if !seen.insert((part.kind, part.value.currency)) {
            errors.push(ScreenError::field(
                "parts",
                format!(
                    "two parts are both {} in {}: combine them into one",
                    part.kind, part.value.currency
                ),
            ));
            break;
        }
    }
    let ownership = parse_percent("ownership", &row.ownership);
    let book_value = if account.show_book_value {
        optional_amount("book_value", &row.book_value)
    } else {
        Ok(None)
    };
    let read = match (ownership, book_value) {
        (Ok(ownership), Ok(book_value)) if errors.is_empty() => Some(ReadRow {
            ownership,
            book_value,
            parts,
            holdings: Vec::new(),
        }),
        (ownership, book_value) => {
            errors.extend(ownership.err());
            errors.extend(book_value.err());
            None
        }
    };
    (read, previews, errors)
}

/// Reads a holdings row. Field names are relative to the row (`holdings.1.value`).
/// Returns the row if it reads, one check per line, and the errors.
fn read_holdings_row(
    context: &Context,
    account: &RowAccount,
    row: &RowInput,
) -> (Option<ReadRow>, Vec<HoldingCheck>, Vec<ScreenError>) {
    let mut errors = Vec::new();
    let mut holdings = Vec::with_capacity(row.holdings.len());
    let mut checks = Vec::with_capacity(row.holdings.len());
    let mut seen = HashSet::new();
    for (j, h) in row.holdings.iter().enumerate() {
        let field = |name: &str| format!("holdings.{j}.{name}");
        let mut check = HoldingCheck {
            changed: false,
            difference: None,
        };
        let security = if h.security_id.trim().is_empty() {
            Err(ScreenError::field(field("security"), "choose a security"))
        } else {
            h.security_id
                .trim()
                .parse::<crate::ids::SecurityId>()
                .ok()
                .and_then(|id| context.securities.get(&id))
                .ok_or_else(|| {
                    ScreenError::field(field("security"), "that security no longer exists")
                })
        };
        let value = parse_amount(&field("value"), &h.value);
        let quantity = optional_amount(&field("quantity"), &h.quantity);
        match (&security, &value) {
            (Ok(security), Ok(value)) => {
                if !seen.insert(security.id) {
                    errors.push(ScreenError::field(
                        field("security"),
                        format!("{} is listed twice: combine its holdings", security.name),
                    ));
                }
                let was = account
                    .was_holding(security.id)
                    .map_or(Decimal::ZERO, |w| w.value);
                let difference = *value - was;
                if !difference.is_zero() {
                    check = HoldingCheck {
                        changed: true,
                        difference: Some(signed_amount(Money::new(difference, security.currency))),
                    };
                }
                match &quantity {
                    Ok(Some(q)) if *q < Decimal::ZERO => errors.push(ScreenError::field(
                        field("quantity"),
                        "units can't be negative",
                    )),
                    Ok(Some(_)) if security.kind == crate::model::SecurityKind::Currency => {
                        errors.push(ScreenError::field(field("quantity"), "cash has no units"))
                    }
                    Ok(q) => {
                        let mut holding = Holding::new(security.id, *value);
                        holding.quantity = *q;
                        holdings.push(holding);
                    }
                    Err(e) => errors.push(e.clone()),
                }
            }
            _ => {
                errors.extend(security.err());
                errors.extend(value.err());
                errors.extend(quantity.err());
            }
        }
        checks.push(check);
    }
    if row.holdings.is_empty() {
        errors.push(ScreenError::field("holdings", "Add at least one holding."));
    }
    let ownership = parse_percent("ownership", &row.ownership);
    let book_value = if account.show_book_value {
        optional_amount("book_value", &row.book_value)
    } else {
        Ok(None)
    };
    let read = match (ownership, book_value) {
        (Ok(ownership), Ok(book_value)) if errors.is_empty() => Some(ReadRow {
            ownership,
            book_value,
            parts: Vec::new(),
            holdings,
        }),
        (ownership, book_value) => {
            errors.extend(ownership.err());
            errors.extend(book_value.err());
            None
        }
    };
    (read, checks, errors)
}

/// 1 USD in CAD converts a USD amount to CAD and a CAD amount to USD; the
/// same currency needs no rate; nothing else converts.
fn convert_usd_cad(
    amount: Decimal,
    from: Currency,
    to: Currency,
    rate: Option<Decimal>,
) -> Option<Decimal> {
    if from == to {
        Some(amount)
    } else if (from, to) == (Currency::USD, Currency::CAD) {
        rate.map(|r| amount * r)
    } else if (from, to) == (Currency::CAD, Currency::USD) {
        rate.map(|r| amount / r)
    } else {
        None
    }
}

/// The holdings row's total and its statement check.
fn holdings_total(
    context: &Context,
    account: &RowAccount,
    row: &RowInput,
    holdings: &[Holding],
    rate: Option<Decimal>,
    errors: &mut Vec<ScreenError>,
) -> (RowTotal, StatementCheck) {
    let currency = account.account.currency;
    let mut sums: std::collections::BTreeMap<Currency, Decimal> = Default::default();
    for h in holdings {
        if let Some(s) = context.securities.get(&h.security_id) {
            *sums.entry(s.currency).or_default() += h.value;
        }
    }
    let by_currency: Vec<Amount> = sums
        .iter()
        .map(|(c, v)| Amount::new(Money::new(*v, *c)))
        .collect();
    let converted: Option<Decimal> = sums
        .iter()
        .map(|(c, v)| convert_usd_cad(*v, *c, currency, rate))
        .sum::<Option<Decimal>>();
    let in_account_currency = if holdings.is_empty() {
        None
    } else {
        converted.map(|v| Amount::new(Money::new(v, currency)))
    };
    let text = if holdings.is_empty() {
        String::new()
    } else if let Some(total) = &in_account_currency {
        format!("Total {} {}", total.text, total.currency)
    } else {
        by_currency
            .iter()
            .map(|a| format!("{} {}", a.text, a.currency))
            .collect::<Vec<_>>()
            .join(" + ")
    };
    let total = RowTotal {
        in_account_currency,
        by_currency,
        text,
    };

    let mut statement = StatementCheck::default();
    if !row.statement_total.trim().is_empty() {
        match parse_amount("statement_total", &row.statement_total) {
            Err(e) => errors.push(e),
            Ok(typed) => match (converted, holdings.is_empty()) {
                (_, true) => {}
                (Some(sum), false) => {
                    let difference = typed - sum;
                    let shown = |d: Decimal| Amount::new(Money::new(d.abs(), currency));
                    statement = if difference.abs() < Decimal::new(1, 2) {
                        StatementCheck {
                            state: "matches".into(),
                            difference: None,
                            message: "Matches the statement".into(),
                        }
                    } else {
                        let a = shown(difference);
                        let (state, word) = if difference > Decimal::ZERO {
                            ("short", "short of")
                        } else {
                            ("over", "over")
                        };
                        StatementCheck {
                            state: state.into(),
                            message: format!(
                                "Holdings are {} {} {word} the statement",
                                a.text, a.currency
                            ),
                            difference: Some(a),
                        }
                    };
                }
                (None, false) => {
                    let pair = sums
                        .keys()
                        .any(|c| *c != currency && needs_usd_cad(*c, currency));
                    if pair && rate.is_none() {
                        statement = StatementCheck {
                            state: "needs_rate".into(),
                            difference: None,
                            message: "Needs a USD to CAD rate to compare".to_string(),
                        };
                    } else if !pair {
                        statement = StatementCheck {
                            state: "cannot_compare".into(),
                            difference: None,
                            message: "Can't compare: the holdings are in a currency other than the account's".to_string(),
                        };
                    }
                }
            },
        }
    }
    (total, statement)
}

/// Whether a read row differs from the account's starting values. An added
/// part with amount 0 isn't a change.
fn row_changed(account: &RowAccount, read: &ReadRow) -> bool {
    let holdings_changed = read.holdings.iter().any(|h| {
        account
            .was_holding(h.security_id)
            .is_none_or(|w| w.value != h.value || w.quantity != h.quantity)
    }) || account.latest.as_ref().is_some_and(|e| {
        e.holdings.iter().any(|old| {
            !read
                .holdings
                .iter()
                .any(|h| h.security_id == old.security_id)
        })
    });
    let part_changed = read
        .parts
        .iter()
        .any(|p| p.value.amount != account.was(p.kind, p.value.currency));
    // A holdings row's parts are worked out from its holdings.
    let part_dropped = read.holdings.is_empty()
        && account.latest.as_ref().is_some_and(|e| {
            e.parts.iter().any(|old| {
                !old.value.amount.is_zero()
                    && !read
                        .parts
                        .iter()
                        .any(|p| p.kind == old.kind && p.value.currency == old.value.currency)
            })
        });
    holdings_changed
        || part_changed
        || part_dropped
        || read.ownership.value() != account.start_ownership()
        || read.book_value != account.start_book_value()
}

/// Reads the rate box for `date`. A rate whose `for_date` isn't `date` is
/// cleared, typed or not. Returns the box as it stays, the rate if it reads,
/// and an error on `rate` if it doesn't.
fn read_rate(rate: &RateBox, date: NaiveDate) -> (RateBox, Option<Decimal>, Option<ScreenError>) {
    if rate.for_date != date.to_string() {
        return (RateBox::default(), None, None);
    }
    let kept = rate.clone();
    if kept.rate.trim().is_empty() {
        return (kept, None, None);
    }
    match parse_amount("rate", &kept.rate) {
        Ok(r) if r > Decimal::ZERO => (kept, Some(r), None),
        Ok(_) => (
            kept,
            None,
            Some(ScreenError::field("rate", "must be more than 0")),
        ),
        Err(e) => (kept, None, Some(e)),
    }
}

/// The typed rate to save as `manual` for `date`: only when it is typed, for
/// this date and reads. `None` when there is nothing to save.
pub(super) fn typed_rate(rate: &RateBox, date: NaiveDate) -> Option<Decimal> {
    let (kept, value, _) = read_rate(rate, date);
    if kept.typed { value } else { None }
}

// ---------------------------------------------------------------------------
// The calls the screen makes.

/// Update all as it opens or when its date changes.
pub fn update_all_screen(
    db: &Db,
    date: &str,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<UpdateAllScreen> {
    let context = Context::load(db, date, today, display_currency)?;
    Ok(UpdateAllScreen {
        date: context.date.to_string(),
        today: today.to_string(),
        display_currency: context.display.to_string(),
        sections: context.sections(),
        summary: context.summary()?,
    })
}

/// Reads a row as typed: differences, errors and whether it changed.
pub fn check_update_row(
    db: &Db,
    date: &str,
    row: &RowInput,
    rate: &RateBox,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<RowCheck> {
    let context = Context::load(db, date, today, display_currency)?;
    check(&context, row, rate).map(|(check, _, _)| check)
}

/// The check, with the read row and whether it uses the rate.
fn check(
    context: &Context,
    row: &RowInput,
    rate: &RateBox,
) -> ScreenResult<(RowCheck, Option<ReadRow>, bool)> {
    let account = context.account(&row.account_id)?;
    if !row.use_holdings && account.holdings_mode() {
        return Err(ScreenError::general(
            "this account is split by holdings; change that on its account screen",
        ));
    }
    if row.use_holdings && account.account_type.category != Category::Asset {
        return Err(ScreenError::general(
            "only an asset account can have holdings",
        ));
    }
    let (read, parts, holding_checks, mut errors) = if row.use_holdings {
        let (read, checks, errors) = read_holdings_row(context, account, row);
        (read, Vec::new(), checks, errors)
    } else {
        let (read, parts, errors) = read_row(account, row);
        (read, parts, Vec::new(), errors)
    };
    let uses = read
        .as_ref()
        .is_some_and(|r| uses_rate(r, account, context.display, context));
    let (_, rate_value, rate_error) = read_rate(rate, context.date);
    if uses {
        errors.extend(rate_error);
    }
    let (total, statement) = if row.use_holdings {
        // Whatever holdings read count towards the total, even when another
        // line has an error.
        let mut typed = Vec::new();
        for h in &row.holdings {
            if let (Ok(id), Ok(value)) = (
                h.security_id.trim().parse::<crate::ids::SecurityId>(),
                parse_amount("value", &h.value),
            ) {
                typed.push(Holding::new(id, value));
            }
        }
        holdings_total(context, account, row, &typed, rate_value, &mut errors)
    } else {
        (RowTotal::default(), StatementCheck::default())
    };
    let changed = read.as_ref().is_some_and(|r| row_changed(account, r))
        || parts.iter().any(|p| p.changed)
        || holding_checks.iter().any(|h| h.changed);
    let blocked = errors
        .iter()
        .any(|e| e.field.as_deref() != Some("statement_total"));
    Ok((
        RowCheck {
            parts,
            holdings: holding_checks,
            total,
            statement,
            blocked,
            errors,
            changed,
        },
        read,
        uses,
    ))
}

/// Saves one row as an entry dated `date`, with no check-in. A same-day entry
/// is updated, keeping its ID, notes and check-in. A typed rate is saved as
/// `manual` when the row uses it.
pub fn save_update_row(
    db: &mut Db,
    date: &str,
    row: &RowInput,
    rate: &RateBox,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<RowSaved> {
    let context = Context::load(db, date, today, display_currency)?;
    let (check, read, uses) = check(&context, row, rate)?;
    // The statement total is only a check: it never stops a save.
    if let Some(first) = check
        .errors
        .iter()
        .find(|e| e.field.as_deref() != Some("statement_total"))
        .filter(|_| check.blocked)
    {
        return Err(first.clone());
    }
    if !check.changed {
        return Err(ScreenError::general(
            "nothing to save: this row hasn't changed",
        ));
    }
    let read = read.ok_or_else(|| ScreenError::general("this row can't be read"))?;
    let account = context.account(&row.account_id)?;
    let save_rate = if uses {
        typed_rate(rate, context.date)
    } else {
        None
    };
    let day = context.date;
    let result = db.write(|w| {
        if let Some(rate) = save_rate {
            w.save_fx_rate(&FxRate::new(
                day,
                Currency::USD,
                Currency::CAD,
                rate,
                FxSource::Manual,
            ))?;
        }
        let same_day = w.entry_on(account.account.id, day)?;
        let previous = same_day.as_ref().map(entry_input);
        let mut entry = Entry::new(&account.account, day, read.parts.clone());
        entry.holdings = read.holdings.clone();
        if let Some(old) = same_day {
            entry.id = old.id;
            entry.notes = old.notes;
            entry.checkin_id = old.checkin_id;
        }
        entry.ownership = read.ownership;
        entry.book_value = read.book_value;
        let id = w.save_entry(&entry)?;
        Ok((id, previous))
    });
    let (entry_id, previous) = result.map_err(row_write_error)?;
    let (row, summary) = refreshed(db, date, &row.account_id, today, display_currency)?;
    Ok(RowSaved {
        row,
        summary,
        undo: RowUndo {
            entry_id: entry_id.to_string(),
            previous,
        },
    })
}

/// Maps a failed row write to what the screen shows.
pub(super) fn row_write_error(e: Error) -> ScreenError {
    match e {
        Error::Invalid { field, message }
            if matches!(field, "parts" | "book_value" | "ownership" | "holdings") =>
        {
            ScreenError::field(field, message)
        }
        Error::Invalid { message, .. } => ScreenError::general(message),
        other => other.into(),
    }
}

/// The entry Balance unchanged saves: a copy of the account's latest entry's
/// parts (new part IDs), ownership and book value dated `date`, with no notes
/// and no check-in. `None` when the account has no entry.
pub(super) fn unchanged_copy(account: &RowAccount, date: NaiveDate) -> Option<Entry> {
    let latest = account.latest.as_ref()?;
    // With holdings, the core writes the parts from the copied holdings.
    let parts = if latest.holdings.is_empty() {
        latest
            .parts
            .iter()
            .map(|p| EntryPart::new(p.kind, p.value))
            .collect()
    } else {
        Vec::new()
    };
    let mut entry = Entry::new(&account.account, date, parts);
    entry.holdings = latest
        .holdings
        .iter()
        .map(|h| Holding {
            id: HoldingId::new(),
            ..h.clone()
        })
        .collect();
    entry.ownership = latest.ownership;
    entry.book_value = latest.book_value;
    Some(entry)
}

/// Saves a copy of the account's latest entry dated `date` (Balance
/// unchanged), for a stale account. No check-in, no notes, no rate.
pub fn save_unchanged_row(
    db: &mut Db,
    date: &str,
    account_id: &str,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<RowSaved> {
    let context = Context::load(db, date, today, display_currency)?;
    let account = context.account(account_id)?;
    if account.latest.is_none() {
        return Err(ScreenError::general(
            "nothing to carry forward: this account has no balance yet",
        ));
    }
    if !context.stale(account) {
        return Err(ScreenError::general(
            "already updated since the last snapshot",
        ));
    }
    let entry = unchanged_copy(account, context.date).ok_or_else(|| {
        ScreenError::general("nothing to carry forward: this account has no balance yet")
    })?;
    let entry_id = db
        .write(|w| w.save_entry(&entry))
        .map_err(row_write_error)?;
    let (row, summary) = refreshed(db, date, account_id, today, display_currency)?;
    Ok(RowSaved {
        row,
        summary,
        undo: RowUndo {
            entry_id: entry_id.to_string(),
            previous: None,
        },
    })
}

/// The row and summary as `update_all_screen` would show them now.
fn refreshed(
    db: &Db,
    date: &str,
    account_id: &str,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<(UpdateRow, UpdateSummary)> {
    let context = Context::load(db, date, today, display_currency)?;
    let account = context.account(account_id)?;
    Ok((context.update_row(account), context.summary()?))
}

/// Puts a row saved in this visit back: deletes the entry the save created, or
/// restores the same-day entry it changed. A saved rate stays.
pub fn undo_update_row(
    db: &mut Db,
    date: &str,
    undo: &RowUndo,
    today: NaiveDate,
    display_currency: &str,
) -> ScreenResult<RowUndone> {
    let account_id = match &undo.previous {
        Some(previous) => {
            // A same-day entry that had no holdings before this visit but has
            // some now: delete them and put the parts back in one write.
            let now = db.entry(super::accounts::entry_id(&undo.entry_id)?)?;
            if previous.holdings.is_empty() && !now.holdings.is_empty() {
                let entry = super::entries::build_entry(db, previous)?;
                db.write(|w| {
                    for h in &now.holdings {
                        w.soft_delete_row("entry_holdings", &h.id.to_string())?;
                    }
                    w.save_entry(&entry)
                })
                .map_err(row_write_error)?;
            } else {
                super::entries::save_entry(db, previous)?;
            }
            previous.account_id.clone()
        }
        None => {
            let entry = db.entry(super::accounts::entry_id(&undo.entry_id)?)?;
            super::entries::delete_entry(db, &undo.entry_id)?;
            entry.account_id.to_string()
        }
    };
    let (row, summary) = refreshed(db, date, &account_id, today, display_currency)?;
    Ok(RowUndone { row, summary })
}

/// The rate box as the core keeps it for `date`, with its tag.
pub fn rate_view(date: &str, rate: &RateBox) -> ScreenResult<RateView> {
    let date = parse_date("date", date)?;
    let (rate, _, error) = read_rate(rate, date);
    let tag = if rate.rate.trim().is_empty() {
        None
    } else if rate.typed {
        Some("Typed by you".to_string())
    } else {
        FxSource::parse(&rate.source)
            .ok()
            .map(|s| format!("{}, {}", s.label(), rate.rate_date))
    };
    let needs_fetch = !rate.typed && rate.rate.trim().is_empty();
    Ok(RateView {
        rate,
        tag,
        needs_fetch,
        error,
    })
}

/// Asks the Bank of Canada for the USD to CAD rate on `date`. Only the
/// network: nothing is read or written, so the app can run it without holding
/// the database.
pub fn fetch_update_rate(source: &impl RateSource, date: &str) -> ScreenResult<FetchedRate> {
    let asked_for = parse_date("date", date)?;
    let (published, rate) = fx::bank_rate_for(source, asked_for)
        .map_err(|e| ScreenError::field("rate", e.to_string()))?;
    Ok(FetchedRate {
        asked_for,
        published,
        rate,
    })
}

/// Stores a fetched rate with spec 009's rules and returns the box: the rate
/// in force on `date` with its source and date, or `current` unchanged when
/// it is typed. A fetch for another date than `date` is ignored.
pub fn apply_update_rate(
    db: &mut Db,
    date: &str,
    current: &RateBox,
    fetched: &FetchedRate,
) -> ScreenResult<RateView> {
    let day = parse_date("date", date)?;
    if fetched.asked_for != day {
        return rate_view(date, current);
    }
    let stored = fx::store_bank_rate(db, day, fetched.published, fetched.rate)?;
    let view = rate_view(date, current)?;
    if view.rate.typed {
        return Ok(view);
    }
    let in_force = stored.in_force;
    rate_view(
        date,
        &RateBox {
            rate: in_force.rate.normalize().to_string(),
            typed: false,
            source: in_force.source.to_string(),
            rate_date: in_force.date.to_string(),
            for_date: day.to_string(),
        },
    )
}
