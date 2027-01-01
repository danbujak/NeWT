//! Net worth, rollups, appreciation and growth metrics (spec 005).
//!
//! [`Ledger::load`] reads everything once; the calculations then run in
//! memory, so a chart with dozens of dates doesn't re-read the database for
//! each one. Nothing here writes, and nothing is rounded: screens round for
//! display, apart from each line's value, which is rounded to
//! [`VALUE_DECIMAL_PLACES`] so that totals add up exactly.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::{Months, NaiveDate};
use rust_decimal::Decimal;

use crate::error::{Error, Result};
use crate::ids::*;
use crate::model::*;
use crate::money::{Currency, Money};
use crate::past_mix::PastMixPeriod;
use crate::store::Queries;

/// A `local_settings` key set only in the throwaway copy behind an old
/// snapshot's PDF (spec 045): the real today, for the past asset mix.
pub(crate) const MIX_TODAY_KEY: &str = "mix_today";

/// Growth "per month" means per 30 days, as in the spreadsheet's History tab.
pub const DAYS_PER_MONTH: i64 = 30;
/// How far after the day growth looks back to a snapshot may still be and count
/// for it, so check-ins a few days off don't stretch a year by a whole quarter,
/// and a gap in check-ins doesn't shrink it to weeks.
const SNAPSHOT_DRIFT_DAYS: i64 = 31;

/// Each line's value is rounded to this many decimal places (far below a
/// cent), so that totals added in any order are exactly equal: an inverse
/// rate has 28 significant digits, and sums of such products would otherwise
/// differ in the last digit depending on the order they are added.
pub const VALUE_DECIMAL_PLACES: u32 = 10;

/// Net worth smaller than this (half a cent) counts as zero when dividing by it.
const NEGLIGIBLE: Decimal = Decimal::from_parts(5, 0, 0, false, 3);

fn rounded(amount: Decimal) -> Decimal {
    amount.round_dp(VALUE_DECIMAL_PLACES)
}

// ---------------------------------------------------------------------------
// FX rates.

/// A rate found for a conversion, and where it came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FxQuote {
    /// 1 unit of the `from` currency is `rate` units of the `to` currency.
    pub rate: Decimal,
    /// The date of the stored rate that was used (on or before the date asked
    /// about). `None` when the two currencies are the same, or when a zero
    /// amount was converted without a stored rate.
    pub rate_date: Option<NaiveDate>,
    /// True when the rate is the inverse of a stored rate for the opposite pair.
    pub inverted: bool,
}

/// The stored FX rates, ready for lookups.
#[derive(Clone, Debug, Default)]
pub struct FxTable {
    /// Rates for each (from, to) pair, sorted by date.
    by_pair: HashMap<(Currency, Currency), Vec<(NaiveDate, Decimal)>>,
}

impl FxTable {
    pub fn new(rates: &[FxRate]) -> FxTable {
        let mut by_pair: HashMap<(Currency, Currency), Vec<(NaiveDate, Decimal)>> = HashMap::new();
        for r in rates {
            by_pair
                .entry((r.from, r.to))
                .or_default()
                .push((r.date, r.rate));
        }
        for list in by_pair.values_mut() {
            list.sort_by_key(|(date, _)| *date);
        }
        FxTable { by_pair }
    }

    /// Adds `rate`, replacing a rate stored for the same date and pair (as
    /// saving it would).
    pub fn insert(&mut self, rate: &FxRate) {
        let list = self.by_pair.entry((rate.from, rate.to)).or_default();
        list.retain(|(date, _)| *date != rate.date);
        let at = list.partition_point(|(date, _)| *date < rate.date);
        list.insert(at, (rate.date, rate.rate));
    }

    /// The rate for converting `amount` from `from` to `to` on `date`. A zero
    /// amount is zero in any currency, so when no rate is stored it still
    /// converts, with a rate of 1 and no rate date.
    fn rate_for(
        &self,
        date: NaiveDate,
        amount: Decimal,
        from: Currency,
        to: Currency,
    ) -> Option<FxQuote> {
        self.rate(date, from, to).or_else(|| {
            amount.is_zero().then_some(FxQuote {
                rate: Decimal::ONE,
                rate_date: None,
                inverted: false,
            })
        })
    }

    /// The latest stored rate on or before `date` for exactly this pair.
    fn latest(
        &self,
        date: NaiveDate,
        from: Currency,
        to: Currency,
    ) -> Option<(NaiveDate, Decimal)> {
        let list = self.by_pair.get(&(from, to))?;
        let after = list.partition_point(|(d, _)| *d <= date);
        after.checked_sub(1).map(|i| list[i])
    }

    /// The rate for converting `from` into `to` as of `date`: the latest rate
    /// stored on or before `date` for that pair, or the inverse of the latest
    /// rate for the opposite pair, whichever is more recent (the pair itself
    /// when both have the same date). `None` if neither exists.
    pub fn rate(&self, date: NaiveDate, from: Currency, to: Currency) -> Option<FxQuote> {
        if from == to {
            return Some(FxQuote {
                rate: Decimal::ONE,
                rate_date: None,
                inverted: false,
            });
        }
        let direct = self.latest(date, from, to);
        let opposite = self.latest(date, to, from);
        match (direct, opposite) {
            // Both exist and the pair itself is at least as recent.
            (Some((d, rate)), Some((o, _))) if d >= o => Some(FxQuote {
                rate,
                rate_date: Some(d),
                inverted: false,
            }),
            // Only the opposite pair exists, or it is more recent.
            (_, Some((o, rate))) => Some(FxQuote {
                rate: Decimal::ONE / rate,
                rate_date: Some(o),
                inverted: true,
            }),
            (Some((d, rate)), None) => Some(FxQuote {
                rate,
                rate_date: Some(d),
                inverted: false,
            }),
            (None, None) => None,
        }
    }
}

// ---------------------------------------------------------------------------
// A valuation: net worth as of one date, with every line that makes it up.

/// One part of one entry, as it counts toward net worth.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub account_id: AccountId,
    pub entry_id: EntryId,
    /// The date of the entry used (the latest on or before the valuation date).
    pub entry_date: NaiveDate,
    pub kind: PartKind,
    pub category: Category,
    pub type_id: AccountTypeId,
    pub tax_treatment_id: Option<TaxTreatmentId>,
    pub tax_class: Option<TaxClass>,
    pub institution: Option<String>,
    pub group_id: Option<AccountGroupId>,
    /// The part as stored, in its own currency.
    pub amount: Money,
    /// The entry's ownership share.
    pub ownership: Decimal,
    /// The rate used to convert the part into the valuation currency.
    pub fx: FxQuote,
    /// Your share in the valuation currency, before the liability sign is
    /// applied (a liability's amount owed is positive here). Rounded to
    /// [`VALUE_DECIMAL_PLACES`].
    pub value: Money,
    /// What it adds to net worth: `value` for assets, minus `value` for
    /// liabilities.
    pub net: Money,
}

/// An asset entry that has a book value, for appreciation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookLine {
    pub account_id: AccountId,
    pub entry_id: EntryId,
    /// Your share of the book value, in the valuation currency.
    pub book_value: Money,
    /// Your share of the entry's value (all its parts), in the valuation currency.
    pub value: Money,
}

impl BookLine {
    /// Value minus book value.
    pub fn appreciation(&self) -> Money {
        Money::new(
            self.value.amount - self.book_value.amount,
            self.value.currency,
        )
    }
}

/// A debt counted against an asset in What it's made of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NettedLoan {
    pub account_id: AccountId,
    pub loan_type: AccountTypeId,
    /// The type of the assets it comes off.
    pub asset_type: AccountTypeId,
    /// What it adds to net worth, so below zero.
    pub net: Decimal,
}

/// Cash inside another asset type's account, counted as Cash in What it's made
/// of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CashInAccount {
    pub account_id: AccountId,
    /// The account's own type.
    pub from_type: AccountTypeId,
    /// The Cash type it counts in.
    pub to_type: AccountTypeId,
    /// What it adds to net worth.
    pub net: Decimal,
}

/// What to total by in [`Valuation::rollup`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RollupBy {
    Category,
    AccountType,
    TaxTreatment,
    TaxClass,
    Institution,
    /// The currency each part is held in.
    Currency,
    Group,
    PartKind,
    Account,
}

/// One bucket of a rollup. `None` inside a variant means "not set", for
/// example accounts with no tax treatment.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RollupKey {
    Category(Category),
    AccountType(AccountTypeId),
    TaxTreatment(Option<TaxTreatmentId>),
    TaxClass(Option<TaxClass>),
    Institution(Option<String>),
    Currency(Currency),
    Group(Option<AccountGroupId>),
    PartKind(PartKind),
    Account(AccountId),
}

/// One account's part of a [`Valuation`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountValue {
    pub account_id: AccountId,
    /// The date of the entry used.
    pub entry_date: NaiveDate,
    pub category: Category,
    /// The entry's ownership share.
    pub ownership: Decimal,
    /// The entry's parts as stored, in their own currencies (the whole
    /// account, before the ownership share).
    pub parts: Vec<Money>,
    /// Your share in the valuation currency; for a liability, the amount
    /// owed as a positive number.
    pub value: Money,
    /// What it adds to net worth: negative for a liability.
    pub net: Money,
}

/// Net worth as of one date in one currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Valuation {
    pub date: NaiveDate,
    pub currency: Currency,
    /// Assets minus liabilities.
    pub net_worth: Money,
    /// Every part that counts, in account then part order.
    pub lines: Vec<Line>,
    /// Every counted asset entry with a book value.
    pub book_lines: Vec<BookLine>,
}

impl Valuation {
    /// The total of assets.
    pub fn assets(&self) -> Money {
        self.sum(|l| l.category == Category::Asset, |l| l.value)
    }

    /// The total owed on liabilities, as a positive amount.
    pub fn liabilities(&self) -> Money {
        self.sum(|l| l.category == Category::Liability, |l| l.value)
    }

    /// Totals that add up to net worth (liabilities negative), one per bucket,
    /// sorted by key. Buckets with nothing in them are left out.
    pub fn rollup(&self, by: RollupBy) -> Vec<(RollupKey, Money)> {
        let mut totals: BTreeMap<RollupKey, Money> = BTreeMap::new();
        for line in &self.lines {
            let key = match by {
                RollupBy::Category => RollupKey::Category(line.category),
                RollupBy::AccountType => RollupKey::AccountType(line.type_id),
                RollupBy::TaxTreatment => RollupKey::TaxTreatment(line.tax_treatment_id),
                RollupBy::TaxClass => RollupKey::TaxClass(line.tax_class),
                RollupBy::Institution => RollupKey::Institution(line.institution.clone()),
                RollupBy::Currency => RollupKey::Currency(line.amount.currency),
                RollupBy::Group => RollupKey::Group(line.group_id),
                RollupBy::PartKind => RollupKey::PartKind(line.kind),
                RollupBy::Account => RollupKey::Account(line.account_id),
            };
            let total = totals.entry(key).or_insert(Money::zero(self.currency));
            total.amount += line.net.amount;
        }
        totals.into_iter().collect()
    }

    /// The total of the book values of counted asset entries that have one.
    pub fn book_value(&self) -> Money {
        Money::new(
            self.book_lines.iter().map(|b| b.book_value.amount).sum(),
            self.currency,
        )
    }

    /// Value minus book value, over every counted asset entry with a book value.
    pub fn appreciation(&self) -> Money {
        Money::new(
            self.book_lines
                .iter()
                .map(|b| b.appreciation().amount)
                .sum(),
            self.currency,
        )
    }

    /// One row per counted account, in account order: the entry used, its
    /// parts as stored, and the account's share in the valuation currency.
    pub fn accounts(&self) -> Vec<AccountValue> {
        let mut out: Vec<AccountValue> = Vec::new();
        for line in &self.lines {
            match out.last_mut() {
                Some(row) if row.account_id == line.account_id => {
                    row.parts.push(line.amount);
                    row.value.amount += line.value.amount;
                    row.net.amount += line.net.amount;
                }
                _ => out.push(AccountValue {
                    account_id: line.account_id,
                    entry_date: line.entry_date,
                    category: line.category,
                    ownership: line.ownership,
                    parts: vec![line.amount],
                    value: line.value,
                    net: line.net,
                }),
            }
        }
        out
    }

    fn sum(&self, keep: impl Fn(&Line) -> bool, pick: impl Fn(&Line) -> Money) -> Money {
        Money::new(
            self.lines
                .iter()
                .filter(|l| keep(l))
                .map(|l| pick(l).amount)
                .sum(),
            self.currency,
        )
    }
}

// ---------------------------------------------------------------------------
// Growth metrics.

/// Net worth at one check-in, with the spreadsheet's growth metrics. A metric
/// is `None` when it can't be computed yet (for example YoY in the first year).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryRow {
    /// The check-in date. Several check-ins on one date make one row.
    pub date: NaiveDate,
    pub net_worth: Money,
    /// Net worth now minus at the previous check-in date.
    pub change_since_previous: Option<Money>,
    /// Net worth now minus at the snapshot for the same date one year
    /// earlier.
    pub yoy_change: Option<Money>,
    /// `yoy_change` as a fraction of net worth a year earlier (0.25 is 25%).
    /// `None` when net worth a year earlier was zero.
    pub yoy_percent: Option<Decimal>,
    /// Change since the first check-in, per 30 days.
    pub avg_monthly_since_start: Option<Money>,
    /// Change over the last two years, per 30 days.
    pub avg_monthly_2y: Option<Money>,
    /// Change since the previous check-in, per 30 days.
    pub current_monthly: Option<Money>,
}

/// The growth figures of one check-in, as in [`HistoryRow`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Growth {
    pub yoy_change: Option<Money>,
    pub yoy_percent: Option<Decimal>,
    pub avg_monthly_since_start: Option<Money>,
    pub avg_monthly_2y: Option<Money>,
    pub current_monthly: Option<Money>,
}

// ---------------------------------------------------------------------------
// Allocation (spec 017, "Allocation as of a date").

/// Where an amount of net worth is placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AllocationClass {
    Class(AssetClassId),
    /// Value placed on a top-level class itself rather than on one of its
    /// children, shown at the second level as "<class> (not split)".
    NotSplit(AssetClassId),
    Unclassified,
}

/// One class's part of an allocation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassAmount {
    pub class: AllocationClass,
    /// In the valuation currency, signed (liabilities count against it).
    pub amount: Money,
    /// Share of net worth (top level) or of the parent's amount (second
    /// level). `None` when that base is zero or negative.
    pub share: Option<Decimal>,
    /// Some of the amount comes from the past mix (spec 040).
    pub estimated: bool,
}

/// One top-level class (or Unclassified) with the classes below it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AllocationRow {
    pub top: ClassAmount,
    /// Second-level classes with value, then "(not split)" if any.
    pub children: Vec<ClassAmount>,
}

/// One account's, or one of its holdings', part of one class.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AllocationSource {
    /// Where [`Ledger::allocation`] placed it: `Class`, or `Unclassified`.
    /// A second-level class for value on one; a top-level class for value
    /// placed on it directly.
    pub class: AllocationClass,
    pub account_id: AccountId,
    /// `None` for a balance that isn't listed as a holding.
    pub security_id: Option<SecurityId>,
    /// Signed, in the valuation currency.
    pub amount: Money,
    /// Some of the amount comes from the past mix (spec 040).
    pub estimated: bool,
}

/// What is placed on each class, by account and security: the amount, and
/// whether any of it is estimated.
type Sources = BTreeMap<(Option<AssetClassId>, AccountId, Option<SecurityId>), (Decimal, bool)>;

/// Net worth on a date split by asset class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Allocation {
    pub date: NaiveDate,
    pub currency: Currency,
    pub net_worth: Money,
    /// In class sort order, Unclassified last; classes with no value are left out.
    pub rows: Vec<AllocationRow>,
    /// The live asset classes, in sort order, for comparing with targets.
    pub classes: Vec<AssetClass>,
    /// What makes up the rows: one per class, account and holding, with
    /// nothing at zero. Those of a class add up to its amount.
    pub sources: Vec<AllocationSource>,
}

/// One class's target set against what it is now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetRow {
    pub class: AssetClassId,
    /// 1 for a top-level class, 2 below one.
    pub level: u8,
    pub target_share: Share,
    pub actual_amount: Money,
    pub actual_share: Option<Decimal>,
    /// Target share times net worth. At the second level, target share times
    /// what the parent holds (times the parent's target amount when it holds
    /// nothing). `None` when net worth (or, without a parent target, the
    /// parent's amount) is zero or negative.
    pub target_amount: Option<Money>,
    /// Target amount minus actual amount: positive means buy.
    pub to_move: Option<Money>,
}

/// The targets in force against an allocation.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TargetComparison {
    pub lines: Vec<TargetRow>,
}

/// Compares `allocation` with `set`. `None`, or a set with no lines, gives an
/// empty comparison. Classes with a target but no value still appear.
pub fn compare_with_targets(allocation: &Allocation, set: Option<&TargetSet>) -> TargetComparison {
    let Some(set) = set else {
        return TargetComparison::default();
    };
    let currency = allocation.currency;
    let share_of = |id: AssetClassId| {
        set.lines
            .iter()
            .find(|l| l.asset_class_id == id)
            .map(|l| l.share)
    };
    let amount_of = |id: AssetClassId| {
        allocation
            .rows
            .iter()
            .find_map(|r| match r.top.class {
                AllocationClass::Class(c) if c == id => Some(r.top.amount.amount),
                _ => r
                    .children
                    .iter()
                    .find(|ch| ch.class == AllocationClass::Class(id))
                    .map(|ch| ch.amount.amount),
            })
            .unwrap_or(Decimal::ZERO)
    };
    let mut lines = Vec::new();
    let positive = |base: Decimal| (base > Decimal::ZERO).then_some(base);
    for top in allocation.classes.iter().filter(|c| c.parent_id.is_none()) {
        let top_amount = amount_of(top.id);
        let net_worth = positive(allocation.net_worth.amount);
        let top_share = share_of(top.id);
        // What a child's target is a share of: what the parent holds, so
        // that under on percentage is always buy and over is always sell.
        // A parent holding nothing has no percentages to agree with, so its
        // own target stands in, to show what there is to buy.
        let child_target_base = match top_share {
            Some(share) => {
                net_worth.map(|n| positive(top_amount).unwrap_or_else(|| share.value() * n))
            }
            None => positive(top_amount),
        };
        if let Some(share) = top_share {
            lines.push(target_row(
                top.id, 1, share, top_amount, net_worth, net_worth, currency,
            ));
        }
        for child in allocation
            .classes
            .iter()
            .filter(|c| c.parent_id == Some(top.id))
        {
            if let Some(share) = share_of(child.id) {
                lines.push(target_row(
                    child.id,
                    2,
                    share,
                    amount_of(child.id),
                    positive(top_amount),
                    child_target_base,
                    currency,
                ));
            }
        }
    }
    TargetComparison { lines }
}

fn target_row(
    class: AssetClassId,
    level: u8,
    share: Share,
    actual: Decimal,
    share_base: Option<Decimal>,
    target_base: Option<Decimal>,
    currency: Currency,
) -> TargetRow {
    let target_amount = target_base.map(|b| share.value() * b);
    TargetRow {
        class,
        level,
        target_share: share,
        actual_amount: Money::new(actual, currency),
        actual_share: share_base.and_then(|b| actual.checked_div(b)),
        target_amount: target_amount.map(|t| Money::new(t, currency)),
        to_move: target_amount.map(|t| Money::new(t - actual, currency)),
    }
}

// ---------------------------------------------------------------------------
// The ledger.

/// One piece of a valuation line: its class (`None` is Unclassified), the
/// holding's security if it is one, and the signed value.
pub(crate) type Placed = (Option<AssetClassId>, Option<SecurityId>, Decimal);

/// An asset type that holds cash.
pub(crate) fn is_cash_type(t: &AccountType) -> bool {
    t.category == Category::Asset && t.default_part_kind == PartKind::Cash
}

/// Everything the calculations need, read once from the database.
#[derive(Clone, Debug)]
pub struct Ledger {
    accounts: Vec<Account>,
    types: HashMap<AccountTypeId, AccountType>,
    treatments: HashMap<TaxTreatmentId, TaxTreatment>,
    /// Each account's live entries, oldest first.
    entries: HashMap<AccountId, Vec<Entry>>,
    /// The distinct check-in dates, oldest first.
    checkin_dates: Vec<NaiveDate>,
    fx: FxTable,
    /// The live asset classes, in sort order.
    classes: Vec<AssetClass>,
    securities: HashMap<SecurityId, Security>,
    general: HashMap<SecurityId, (PartKind, Currency)>,
    /// The live cash security of each currency, by currency.
    currency_securities: HashMap<Currency, Security>,
    /// The past asset mix (spec 040).
    past_mix: Vec<PastMixPeriod>,
    /// Set in a PDF's copy ([`MIX_TODAY_KEY`]).
    mix_today: Option<NaiveDate>,
}

impl Ledger {
    /// Reads accounts, lists, entries, check-ins and FX rates.
    pub fn load(q: &impl Queries) -> Result<Ledger> {
        let mut ledger = Ledger::with_entries(q, q.entries()?)?;
        ledger.past_mix = q.past_mix()?;
        ledger.mix_today = q.local_setting(MIX_TODAY_KEY)?.and_then(|d| d.parse().ok());
        Ok(ledger)
    }

    /// [`Ledger::load`] with the entries already read, for the conversion's
    /// check (spec 027).
    pub(crate) fn with_entries(q: &impl Queries, all: Vec<Entry>) -> Result<Ledger> {
        let accounts = q.accounts()?;
        let types = q.account_types()?.into_iter().map(|t| (t.id, t)).collect();
        let treatments = q.tax_treatments()?.into_iter().map(|t| (t.id, t)).collect();
        let mut entries: HashMap<AccountId, Vec<Entry>> = HashMap::new();
        for entry in all {
            entries.entry(entry.account_id).or_default().push(entry);
        }
        for list in entries.values_mut() {
            list.sort_by_key(|e| e.date);
        }
        let checkin_dates: BTreeSet<NaiveDate> =
            q.checkins()?.into_iter().map(|c| c.date).collect();
        let securities = q.securities()?;
        let currency_securities = securities
            .iter()
            .filter(|s| s.kind == SecurityKind::Currency)
            .map(|s| (s.currency, s.clone()))
            .collect();
        Ok(Ledger {
            accounts,
            types,
            treatments,
            entries,
            checkin_dates: checkin_dates.into_iter().collect(),
            fx: FxTable::new(&q.fx_rates()?),
            classes: q.asset_classes()?,
            securities: securities.into_iter().map(|s| (s.id, s)).collect(),
            general: q.general_securities()?,
            currency_securities,
            past_mix: Vec::new(),
            mix_today: None,
        })
    }

    /// The same ledger as if `periods` were the past mix. Nothing is written.
    /// Used to preview an import.
    pub fn with_past_mix(mut self, periods: Vec<PastMixPeriod>) -> Ledger {
        self.past_mix = periods;
        self
    }

    /// The same ledger as if `entries` and `rates` were saved: an entry
    /// replaces the account's entry on the same date, a rate replaces the
    /// rate for the same date and pair. Nothing is written. Used to preview
    /// a check-in before it is saved (spec 010).
    pub fn with_unsaved(mut self, entries: Vec<Entry>, rates: &[FxRate]) -> Ledger {
        for entry in entries {
            let list = self.entries.entry(entry.account_id).or_default();
            list.retain(|e| e.date != entry.date);
            let at = list.partition_point(|e| e.date < entry.date);
            list.insert(at, entry);
        }
        for rate in rates {
            self.fx.insert(rate);
        }
        self
    }

    /// The same ledger as if the entries with these IDs were deleted. Nothing
    /// is written. Used to preview a bulk delete (spec 028).
    pub fn without_entries(mut self, ids: &std::collections::HashSet<EntryId>) -> Ledger {
        for list in self.entries.values_mut() {
            list.retain(|e| !ids.contains(&e.id));
        }
        self
    }

    /// The distinct check-in dates, oldest first.
    pub fn checkin_dates(&self) -> &[NaiveDate] {
        &self.checkin_dates
    }

    /// Every date with a live entry on any account, oldest first.
    pub fn entry_dates(&self) -> BTreeSet<NaiveDate> {
        self.entries
            .values()
            .flat_map(|list| list.iter().map(|e| e.date))
            .collect()
    }

    /// The FX rates, for lookups.
    pub fn fx(&self) -> &FxTable {
        &self.fx
    }

    /// `amount` converted into `to` at the rate for `date`, unrounded, the
    /// same way [`Ledger::net_worth`] converts a part (a zero amount needs no
    /// rate). `None` when no rate is stored.
    pub fn convert(&self, date: NaiveDate, amount: Money, to: Currency) -> Option<Money> {
        self.fx
            .rate_for(date, amount.amount, amount.currency, to)
            .map(|fx| Money::new(amount.amount * fx.rate, to))
    }

    /// Net worth as of `date` in `currency` (spec 001, "Net worth as of a
    /// date"): each account's latest entry on or before `date`, unless the
    /// account closed on or before `date`; each part times the entry's
    /// ownership, converted at the rate for `date`; assets add, liabilities
    /// subtract. Fails with [`Error::MissingFxRates`] naming every pair that
    /// has no rate, rather than guessing.
    pub fn net_worth(&self, date: NaiveDate, currency: Currency) -> Result<Valuation> {
        let mut lines = Vec::new();
        let mut book_lines = Vec::new();
        let mut missing = BTreeSet::new();
        for account in &self.accounts {
            if account.closed_on.is_some_and(|closed| closed <= date) {
                continue;
            }
            let Some(entry) = self.latest_entry(account.id, date) else {
                continue;
            };
            let account_type = self.types.get(&account.type_id).ok_or_else(|| {
                Error::Corrupt(format!("account {} has an unknown type", account.id))
            })?;
            let tax_class = match account.tax_treatment_id {
                Some(id) => Some(
                    self.treatments
                        .get(&id)
                        .ok_or_else(|| {
                            Error::Corrupt(format!(
                                "account {} has an unknown tax treatment",
                                account.id
                            ))
                        })?
                        .tax_class,
                ),
                None => None,
            };
            let ownership = entry.ownership.value();
            let mut entry_value = Decimal::ZERO;
            let mut entry_complete = true;
            for part in &entry.parts {
                let Some(fx) =
                    self.fx
                        .rate_for(date, part.value.amount, part.value.currency, currency)
                else {
                    missing.insert((part.value.currency, currency));
                    entry_complete = false;
                    continue;
                };
                let value = Money::new(rounded(part.value.amount * ownership * fx.rate), currency);
                entry_value += value.amount;
                let net = match account_type.category {
                    Category::Asset => value,
                    Category::Liability => -value,
                };
                lines.push(Line {
                    account_id: account.id,
                    entry_id: entry.id,
                    entry_date: entry.date,
                    kind: part.kind,
                    category: account_type.category,
                    type_id: account.type_id,
                    tax_treatment_id: account.tax_treatment_id,
                    tax_class,
                    institution: account.institution.clone(),
                    group_id: account.group_id,
                    amount: part.value,
                    ownership,
                    fx,
                    value,
                    net,
                });
            }
            if let Some(book) = entry.book_value
                && account_type.category == Category::Asset
            {
                match self.fx.rate_for(date, book, account.currency, currency) {
                    Some(fx) if entry_complete => book_lines.push(BookLine {
                        account_id: account.id,
                        entry_id: entry.id,
                        book_value: Money::new(rounded(book * ownership * fx.rate), currency),
                        value: Money::new(entry_value, currency),
                    }),
                    Some(_) => {}
                    None => {
                        missing.insert((account.currency, currency));
                    }
                }
            }
        }
        if !missing.is_empty() {
            return Err(Error::MissingFxRates {
                date,
                pairs: missing.into_iter().collect(),
            });
        }
        let net_worth = Money::new(lines.iter().map(|l| l.net.amount).sum(), currency);
        Ok(Valuation {
            date,
            currency,
            net_worth,
            lines,
            book_lines,
        })
    }

    /// Net worth on `date` in `currency` split by asset class (spec 017): each
    /// valuation line is placed in the class of its holdings, or of its
    /// account, or by its cash currency, so the classes add up to net worth
    /// exactly. A missing FX rate is reported, as for [`Ledger::net_worth`].
    pub fn allocation(&self, date: NaiveDate, currency: Currency) -> Result<Allocation> {
        self.split_by_class(date, currency, None)
    }

    /// [`Ledger::allocation`], with the Unclassified money of a date before
    /// `today` shared out by the past mix in force then (spec 040). Only that
    /// money moves, and what it reaches is marked as estimated.
    pub fn allocation_with_past_mix(
        &self,
        date: NaiveDate,
        currency: Currency,
        today: NaiveDate,
    ) -> Result<Allocation> {
        let today = self.mix_today.unwrap_or(today);
        let mix = self
            .past_mix
            .iter()
            .find(|p| date < today && p.from <= date && date <= p.to);
        self.split_by_class(date, currency, mix)
    }

    fn split_by_class(
        &self,
        date: NaiveDate,
        currency: Currency,
        mix: Option<&PastMixPeriod>,
    ) -> Result<Allocation> {
        let valuation = self.net_worth(date, currency)?;
        let mut by_source: Sources = BTreeMap::new();
        for line in &valuation.lines {
            for (class, security, amount) in self.place_line(line, date)? {
                // A class that is not in the tree counts as no class.
                let class = class.filter(|id| self.classes.iter().any(|c| c.id == *id));
                by_source
                    .entry((class, line.account_id, security))
                    .or_default()
                    .0 += amount;
            }
        }
        let net_worth = valuation.net_worth.amount;
        if let Some(mix) = mix
            && net_worth > Decimal::ZERO
        {
            self.fill_unclassified(mix, net_worth, &mut by_source);
        }
        let mut placed: BTreeMap<AssetClassId, (Decimal, bool)> = BTreeMap::new();
        for ((class, ..), (amount, estimated)) in &by_source {
            if let Some(class) = class {
                let total = placed.entry(*class).or_default();
                total.0 += amount;
                total.1 |= estimated;
            }
        }
        let sources = by_source
            .into_iter()
            .filter(|(_, (amount, _))| !amount.is_zero())
            .map(
                |((class, account_id, security_id), (amount, estimated))| AllocationSource {
                    class: class.map_or(AllocationClass::Unclassified, AllocationClass::Class),
                    account_id,
                    security_id,
                    amount: Money::new(amount, currency),
                    estimated,
                },
            )
            .collect();
        let own = |id: AssetClassId| placed.get(&id).map_or(Decimal::ZERO, |p| p.0);
        let estimated = |id: AssetClassId| placed.get(&id).is_some_and(|p| p.1);
        let share = |amount: Decimal, base: Decimal| {
            if base > Decimal::ZERO {
                amount.checked_div(base)
            } else {
                None
            }
        };
        let mut rows = Vec::new();
        for top in self.classes.iter().filter(|c| c.parent_id.is_none()) {
            let kids: Vec<&AssetClass> = self
                .classes
                .iter()
                .filter(|c| c.parent_id == Some(top.id))
                .collect();
            let top_own = own(top.id);
            let total = top_own + kids.iter().map(|k| own(k.id)).sum::<Decimal>();
            if total.is_zero() && top_own.is_zero() && kids.iter().all(|k| own(k.id).is_zero()) {
                continue;
            }
            let mut children: Vec<ClassAmount> = kids
                .iter()
                .filter(|k| !own(k.id).is_zero())
                .map(|k| ClassAmount {
                    class: AllocationClass::Class(k.id),
                    amount: Money::new(own(k.id), currency),
                    share: share(own(k.id), total),
                    estimated: estimated(k.id),
                })
                .collect();
            if !top_own.is_zero() && !kids.is_empty() {
                children.push(ClassAmount {
                    class: AllocationClass::NotSplit(top.id),
                    amount: Money::new(top_own, currency),
                    share: share(top_own, total),
                    estimated: estimated(top.id),
                });
            }
            rows.push(AllocationRow {
                top: ClassAmount {
                    class: AllocationClass::Class(top.id),
                    amount: Money::new(total, currency),
                    share: share(total, net_worth),
                    estimated: estimated(top.id) || kids.iter().any(|k| estimated(k.id)),
                },
                children,
            });
        }
        // Anything placed on a class that is not in the tree goes to
        // Unclassified, so the rows always add up to net worth.
        let in_rows: Decimal = rows.iter().map(|r| r.top.amount.amount).sum();
        let unclassified = net_worth - in_rows;
        if !unclassified.is_zero() {
            rows.push(AllocationRow {
                top: ClassAmount {
                    class: AllocationClass::Unclassified,
                    amount: Money::new(unclassified, currency),
                    share: share(unclassified, net_worth),
                    estimated: false,
                },
                children: Vec::new(),
            });
        }
        Ok(Allocation {
            date,
            currency,
            net_worth: valuation.net_worth,
            rows,
            classes: self.classes.clone(),
            sources,
        })
    }

    /// Shares the Unclassified sources among the classes of `mix`, in
    /// proportion to how far each is below its share of `net_worth` (spec 040,
    /// "Filling Unclassified"). Both the sources' amounts and each class's
    /// total stay exact.
    fn fill_unclassified(&self, mix: &PastMixPeriod, net_worth: Decimal, by_source: &mut Sources) {
        let unclassified: Vec<(AccountId, Option<SecurityId>, Decimal)> = by_source
            .iter()
            .filter(|((class, ..), _)| class.is_none())
            .map(|(&(_, account, security), &(amount, _))| (account, security, amount))
            .collect();
        let to_share: Decimal = unclassified.iter().map(|u| u.2).sum();
        let mix_total: Decimal = mix.shares.iter().map(|s| s.1).sum();
        if to_share <= Decimal::ZERO || mix_total <= Decimal::ZERO {
            return;
        }
        let own = |id: AssetClassId| -> Decimal {
            by_source
                .iter()
                .filter(|((class, ..), _)| *class == Some(id))
                .map(|(_, (amount, _))| *amount)
                .sum()
        };
        let named = |id: AssetClassId| mix.shares.iter().any(|s| s.0 == id);
        // Each named class's gap: its wanted amount less what it has.
        let mut gaps: Vec<(&AssetClass, Decimal)> = self
            .classes
            .iter()
            .filter_map(|class| {
                let share = mix.shares.iter().find(|s| s.0 == class.id)?.1;
                let wanted = rounded(share * net_worth / mix_total);
                let has = own(class.id)
                    + self
                        .classes
                        .iter()
                        .filter(|c| c.parent_id == Some(class.id) && !named(c.id))
                        .map(|c| own(c.id))
                        .sum::<Decimal>();
                Some((class, (wanted - has).max(Decimal::ZERO)))
            })
            .collect();
        // Money on a parent itself counts towards the named classes below it.
        for parent in self.classes.iter().filter(|c| !named(c.id)) {
            let below = |g: &(&AssetClass, Decimal)| g.0.parent_id == Some(parent.id);
            let total: Decimal = gaps.iter().filter(|g| below(g)).map(|g| g.1).sum();
            let cut = own(parent.id).min(total);
            if cut > Decimal::ZERO {
                for gap in gaps.iter_mut().filter(|g| below(g)) {
                    gap.1 = rounded(gap.1 * (total - cut) / total);
                }
            }
        }
        gaps.retain(|g| !g.1.is_zero());
        let gap_total: Decimal = gaps.iter().map(|g| g.1).sum();
        // The class with the largest gap and the largest source take what
        // rounding leaves over.
        let Some(big_class) = (0..gaps.len()).max_by_key(|&i| gaps[i].1) else {
            return;
        };
        let Some(big_source) = (0..unclassified.len()).max_by_key(|&i| unclassified[i].2.abs())
        else {
            return;
        };
        let mut fills: Vec<Decimal> = gaps
            .iter()
            .map(|g| rounded(to_share * g.1 / gap_total))
            .collect();
        let rest = to_share - fills.iter().sum::<Decimal>();
        fills[big_class] += rest;
        // What the other sources have not yet taken of each class.
        let mut left = fills.clone();
        let others = (0..unclassified.len()).filter(|&i| i != big_source);
        for i in others.chain([big_source]) {
            let (account, security, amount) = unclassified[i];
            let mut pieces: Vec<Decimal> = if i == big_source {
                left.clone()
            } else {
                gaps.iter()
                    .map(|g| rounded(amount * g.1 / gap_total))
                    .collect()
            };
            let rest = amount - pieces.iter().sum::<Decimal>();
            pieces[big_class] += rest;
            for ((class, _), (piece, left)) in gaps.iter().zip(pieces.iter().zip(&mut left)) {
                *left -= piece;
                if !piece.is_zero() {
                    let source = by_source
                        .entry((Some(class.id), account, security))
                        .or_default();
                    source.0 += piece;
                    source.1 = true;
                }
            }
            by_source.remove(&(None, account, security));
        }
    }

    /// The debts that What it's made of takes off assets (spec 011), by the
    /// rule Allocation uses: a debt counts in an asset class. It comes off the
    /// asset type holding the most in the same top-level class, holdings
    /// placed as Allocation places them. A debt in the class of a Cash type is
    /// never netted, so card balances stay as debts.
    pub fn netted_loans(&self, v: &Valuation) -> Result<Vec<NettedLoan>> {
        let top = |id: AssetClassId| self.top_class(id);
        let cash = self.cash_classes();
        // What each asset type holds in each class.
        let mut held: BTreeMap<(AssetClassId, AccountTypeId), Decimal> = BTreeMap::new();
        // Each debt account's type, class and balance.
        let mut debts: Vec<(AccountId, AccountTypeId, Option<AssetClassId>, Decimal)> = Vec::new();
        for line in &v.lines {
            let pieces = self.place_line(line, v.date)?;
            match line.category {
                Category::Asset => {
                    for (class, _, amount) in pieces {
                        if let Some(class) = class.and_then(top) {
                            *held.entry((class, line.type_id)).or_default() += amount;
                        }
                    }
                }
                Category::Liability => match debts.last_mut() {
                    Some(debt) if debt.0 == line.account_id => debt.3 += line.net.amount,
                    _ => debts.push((
                        line.account_id,
                        line.type_id,
                        pieces.first().and_then(|p| p.0).and_then(top),
                        line.net.amount,
                    )),
                },
            }
        }
        Ok(debts
            .into_iter()
            // A liability that is owed to the owner stays as it is.
            .filter(|(.., net)| *net < Decimal::ZERO)
            .filter_map(|(account_id, loan_type, class, net)| {
                let class = class.filter(|c| !cash.contains(c))?;
                let ((_, asset_type), _) = held
                    .iter()
                    .filter(|((c, _), value)| *c == class && **value > Decimal::ZERO)
                    .max_by_key(|(_, value)| **value)?;
                Some(NettedLoan {
                    account_id,
                    loan_type,
                    asset_type: *asset_type,
                    net,
                })
            })
            .collect())
    }

    /// The cash that What it's made of counts as Cash though it sits in an
    /// account of another asset type, such as a brokerage's (spec 011). It
    /// counts in the first asset type, in list order, that holds cash.
    pub fn cash_in_accounts(&self, v: &Valuation) -> Vec<CashInAccount> {
        let Some(to) = self.first_cash_type() else {
            return Vec::new();
        };
        let mut found: Vec<CashInAccount> = Vec::new();
        for line in &v.lines {
            if !self.is_cash_elsewhere(line) {
                continue;
            }
            match found.last_mut() {
                Some(last) if last.account_id == line.account_id => last.net += line.net.amount,
                _ => found.push(CashInAccount {
                    account_id: line.account_id,
                    from_type: line.type_id,
                    to_type: to.id,
                    net: line.net.amount,
                }),
            }
        }
        found.retain(|c| !c.net.is_zero());
        found
    }

    /// Whether a line is cash inside an asset account of another type than
    /// Cash, money market funds included. It counts as Cash: the dashboard, its
    /// filtered lists and Allocation all go by this. A Cash account is cash by
    /// its type already (and keeps a class it was given); a liability stays in
    /// its account's class.
    fn is_cash_elsewhere(&self, line: &Line) -> bool {
        line.category == Category::Asset
            && line.kind == PartKind::Cash
            && !self.types.get(&line.type_id).is_some_and(is_cash_type)
    }

    fn first_cash_type(&self) -> Option<&AccountType> {
        self.types
            .values()
            .filter(|t| is_cash_type(t))
            .min_by_key(|t| (t.sort_order, &t.name))
    }

    /// The class cash counts in when its own is not a Cash one: the first Cash
    /// type's, else that of the currency's cash security.
    fn cash_class(&self, currency: Currency) -> Option<AssetClassId> {
        self.types
            .values()
            .filter(|t| is_cash_type(t) && t.default_asset_class_id.is_some())
            .min_by_key(|t| (t.sort_order, &t.name))
            .and_then(|t| t.default_asset_class_id)
            .or_else(|| {
                self.currency_securities
                    .get(&currency)
                    .map(|s| s.asset_class_id)
            })
    }

    /// Takes every rate to `to` as 1, in place of the stored ones: enough to
    /// say which class each piece of money is in, which no rate changes.
    pub(crate) fn at_par(&mut self, to: Currency) {
        let first = NaiveDate::MIN;
        let rates: Vec<FxRate> = self
            .entries
            .values()
            .flatten()
            .flat_map(|e| &e.parts)
            .map(|p| p.value.currency)
            .filter(|from| *from != to)
            .map(|from| FxRate::new(first, from, to, Decimal::ONE, FxSource::Manual))
            .collect();
        self.fx = FxTable::new(&rates);
    }

    pub(crate) fn security(&self, id: SecurityId) -> Option<&Security> {
        self.securities.get(&id)
    }

    /// The top-level class `id` is in.
    fn top_class(&self, id: AssetClassId) -> Option<AssetClassId> {
        let class = self.classes.iter().find(|c| c.id == id)?;
        Some(class.parent_id.unwrap_or(class.id))
    }

    /// The top-level classes of the asset types that hold cash.
    fn cash_classes(&self) -> Vec<AssetClassId> {
        self.types
            .values()
            .filter(|t| is_cash_type(t))
            .filter_map(|t| self.top_class(t.default_asset_class_id?))
            .collect()
    }

    /// Where one valuation line goes: pieces that add up to `line.net`
    /// exactly, each on a class (`None` is Unclassified).
    ///
    /// Cash in an account of another type than Cash is in a Cash class,
    /// whatever class its account or security has (spec 017).
    pub(crate) fn place_line(&self, line: &Line, date: NaiveDate) -> Result<Vec<Placed>> {
        let mut pieces = self.place_by_class(line, date)?;
        if self.is_cash_elsewhere(line) {
            let mut cash = self.cash_classes();
            // With no class set on a Cash type, the currency's cash security
            // says which class is cash.
            if cash.is_empty() {
                cash.extend(
                    self.currency_securities
                        .values()
                        .filter_map(|s| self.top_class(s.asset_class_id)),
                );
            }
            let fallback = self.cash_class(line.amount.currency);
            for (class, ..) in &mut pieces {
                let is_one = class
                    .and_then(|c| self.top_class(c))
                    .is_some_and(|c| cash.contains(&c));
                if !is_one {
                    *class = fallback.or(*class);
                }
            }
        }
        Ok(pieces)
    }

    /// [`Ledger::place_line`] by the account's and holdings' classes alone.
    fn place_by_class(&self, line: &Line, date: NaiveDate) -> Result<Vec<Placed>> {
        let account = self
            .accounts
            .iter()
            .find(|a| a.id == line.account_id)
            .ok_or_else(|| Error::Corrupt(format!("account {} is missing", line.account_id)))?;
        let account_class = account.asset_class_id.or_else(|| {
            self.types
                .get(&account.type_id)
                .and_then(|t| t.default_asset_class_id)
        });
        // Where a balance goes without holdings, and a general one beside them.
        let fallback = account_class.or_else(|| {
            (line.kind == PartKind::Cash)
                .then(|| self.currency_securities.get(&line.amount.currency))
                .flatten()
                .map(|s| s.asset_class_id)
        });
        if account.classify_by_holdings {
            let mut pieces: Vec<Placed> = self
                .holding_pieces(line, date)
                .into_iter()
                .map(|(security, value)| (Some(security.asset_class_id), Some(security.id), value))
                .collect();
            if !pieces.is_empty() {
                let sum: Decimal = pieces.iter().map(|(_, _, v)| *v).sum();
                if self.has_general(line, date) {
                    pieces.push((fallback, None, line.net.amount - sum));
                } else if let Some(last) = pieces.last_mut() {
                    last.2 += line.net.amount - sum;
                }
                return Ok(pieces);
            }
        }
        Ok(vec![(fallback, None, line.net.amount)])
    }

    /// Whether a general balance is listed beside the holdings of `line`.
    pub(crate) fn has_general(&self, line: &Line, date: NaiveDate) -> bool {
        self.latest_entry(line.account_id, date).is_some_and(|e| {
            // A row of nothing takes no residue, or it would show as a sliver.
            e.holdings.iter().any(|h| {
                !h.value.is_zero()
                    && self.general.get(&h.security_id) == Some(&(line.kind, line.amount.currency))
            })
        })
    }

    /// For an account that lists holdings on `date`: whether what isn't in a
    /// security is cash only. `None` without holdings.
    pub(crate) fn holds_beside_cash(&self, id: AccountId, date: NaiveDate) -> Option<bool> {
        let entry = self
            .latest_entry(id, date)
            .filter(|e| !e.holdings.is_empty())?;
        Some(entry.holdings.iter().all(|h| {
            self.general
                .get(&h.security_id)
                .is_none_or(|(kind, _)| *kind == PartKind::Cash)
        }))
    }

    /// The holdings that make up a valuation line, with each one's signed
    /// value in the line's display currency. Empty for a balance without
    /// holdings.
    pub(crate) fn holding_pieces(&self, line: &Line, date: NaiveDate) -> Vec<(&Security, Decimal)> {
        let Some(entry) = self.latest_entry(line.account_id, date) else {
            return Vec::new();
        };
        entry
            .holdings
            .iter()
            .filter_map(|h| {
                let security = self.securities.get(&h.security_id)?;
                if security.kind.part_kind() != line.kind
                    || security.currency != line.amount.currency
                {
                    return None;
                }
                let value = rounded(h.value * line.ownership * line.fx.rate);
                let signed = match line.category {
                    Category::Asset => value,
                    Category::Liability => -value,
                };
                Some((security, signed))
            })
            .collect()
    }

    /// Net worth and growth metrics at every check-in date, oldest first.
    pub fn history(&self, currency: Currency) -> Result<Vec<HistoryRow>> {
        self.history_of(&self.checkin_dates, currency)
    }

    /// The history rows for `dates` (check-in dates, oldest first).
    fn history_of(&self, dates: &[NaiveDate], currency: Currency) -> Result<Vec<HistoryRow>> {
        let Some(&start) = dates.first() else {
            return Ok(Vec::new());
        };
        // Every date a figure compares with is a check-in date on or before the
        // row's own, so all of them are valued first.
        let mut worth_on: HashMap<NaiveDate, Money> = HashMap::new();
        for &date in std::iter::once(&start).chain(dates) {
            if let std::collections::hash_map::Entry::Vacant(slot) = worth_on.entry(date) {
                slot.insert(self.net_worth(date, currency)?.net_worth);
            }
        }
        let mut rows: Vec<HistoryRow> = Vec::with_capacity(dates.len());
        for &date in dates {
            let now = worth_on[&date];
            let previous = rows.last().map(|r| (r.date, r.net_worth));
            let Growth {
                yoy_change,
                yoy_percent,
                avg_monthly_since_start,
                avg_monthly_2y,
                current_monthly,
            } = self.growth_from(date, previous.map(|(d, _)| d), |d| {
                worth_on.get(&d).copied()
            });
            rows.push(HistoryRow {
                date,
                net_worth: now,
                change_since_previous: previous.map(|(_, w)| now - w),
                yoy_change,
                yoy_percent,
                avg_monthly_since_start,
                avg_monthly_2y,
                current_monthly,
            });
        }
        Ok(rows)
    }

    /// The growth figures of check-in `date`, from net worth as `worth` gives
    /// it on check-in dates. A figure that needs a date with no value is
    /// `None`. `previous` is the check-in date before.
    pub fn growth_from(
        &self,
        date: NaiveDate,
        previous: Option<NaiveDate>,
        worth: impl Fn(NaiveDate) -> Option<Money>,
    ) -> Growth {
        let mut growth = Growth::default();
        let Some(now) = worth(date) else {
            return growth;
        };
        // What it was on `then`, and the change since.
        let since = |then: Option<NaiveDate>| {
            let then = then?;
            let was = worth(then)?;
            Some((then, was, now - was))
        };
        growth.current_monthly = since(previous).and_then(|(d, _, c)| per_month(c, d, date));
        let start = self.checkin_dates.first().copied().filter(|s| *s < date);
        growth.avg_monthly_since_start = since(start).and_then(|(d, _, c)| per_month(c, d, date));
        if let Some((_, was, change)) = since(self.snapshot_years_before(date, 1)) {
            growth.yoy_change = Some(change);
            if was.amount.abs() >= NEGLIGIBLE {
                growth.yoy_percent = change.amount.checked_div(was.amount);
            }
        }
        growth.avg_monthly_2y =
            since(self.snapshot_years_before(date, 2)).and_then(|(d, _, c)| per_month(c, d, date));
        growth
    }

    /// The snapshot that `date` is compared with for growth over `years`: the
    /// last one on or before the same day that many years earlier, or one up
    /// to [`SNAPSHOT_DRIFT_DAYS`] after that day when it is nearer. Balances
    /// are entered over several days, so a date between snapshots can hold
    /// half of an update. `None` when that day is before the first check-in.
    fn snapshot_years_before(&self, date: NaiveDate, years: u32) -> Option<NaiveDate> {
        let target = years_before(date, years)?;
        if target < *self.checkin_dates.first()? {
            return None;
        }
        self.checkin_dates
            .iter()
            .copied()
            .take_while(|d| *d < date && (*d - target).num_days() <= SNAPSHOT_DRIFT_DAYS)
            .min_by_key(|d| (*d - target).num_days().abs())
    }

    /// Net worth at check-in `date` against a year earlier: the change and its
    /// fraction, as in [`HistoryRow`]. `None` when the year-earlier date is
    /// before the first check-in. Needs rates on only these two dates, so an
    /// old missing rate doesn't stop later check-ins.
    pub fn yearly_change(
        &self,
        date: NaiveDate,
        currency: Currency,
    ) -> Result<Option<(Money, Option<Decimal>)>> {
        let Some(year_ago) = self.snapshot_years_before(date, 1) else {
            return Ok(None);
        };
        let now = self.net_worth(date, currency)?.net_worth;
        let then = self.net_worth(year_ago, currency)?.net_worth;
        let change = now - then;
        let percent = if then.amount.abs() < NEGLIGIBLE {
            None
        } else {
            change.amount.checked_div(then.amount)
        };
        Ok(Some((change, percent)))
    }

    /// The history row for the latest check-in on or before `date`, if any.
    pub fn growth(&self, date: NaiveDate, currency: Currency) -> Result<Option<HistoryRow>> {
        let cutoff = self.checkin_dates.partition_point(|d| *d <= date);
        if cutoff == 0 {
            return Ok(None);
        }
        Ok(self
            .history_of(&self.checkin_dates[..cutoff], currency)?
            .pop())
    }

    /// The account's latest live entry on or before `date`, whether or not
    /// the account has closed since.
    /// Each account with its type's name and category, and its entries, oldest
    /// first.
    pub(crate) fn accounts_with_entries(
        &self,
    ) -> impl Iterator<Item = (&Account, &str, Category, &[Entry])> {
        self.accounts.iter().filter_map(|account| {
            let account_type = self.types.get(&account.type_id)?;
            Some((
                account,
                account_type.name.as_str(),
                account_type.category,
                self.entries.get(&account.id).map_or(&[][..], Vec::as_slice),
            ))
        })
    }

    pub fn latest_entry(&self, account: AccountId, date: NaiveDate) -> Option<&Entry> {
        let list = self.entries.get(&account)?;
        let after = list.partition_point(|e| e.date <= date);
        after.checked_sub(1).map(|i| &list[i])
    }
}

/// `change` spread over the days from `from` to `to`, per 30 days.
fn per_month(change: Money, from: NaiveDate, to: NaiveDate) -> Option<Money> {
    let days = (to - from).num_days();
    (days > 0).then(|| {
        Money::new(
            change.amount * Decimal::from(DAYS_PER_MONTH) / Decimal::from(days),
            change.currency,
        )
    })
}

/// The same calendar date `years` earlier (29 February becomes 28 February).
pub fn years_before(date: NaiveDate, years: u32) -> Option<NaiveDate> {
    date.checked_sub_months(Months::new(12 * years))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::dec;

    fn d(text: &str) -> NaiveDate {
        text.parse().unwrap()
    }

    fn rate(date: &str, from: Currency, to: Currency, r: Decimal) -> FxRate {
        FxRate::new(d(date), from, to, r, FxSource::Manual)
    }

    #[test]
    fn same_currency_needs_no_rate() {
        let fx = FxTable::new(&[]);
        assert_eq!(
            fx.rate(d("2026-01-01"), Currency::CAD, Currency::CAD)
                .unwrap()
                .rate,
            Decimal::ONE
        );
        assert_eq!(fx.rate(d("2026-01-01"), Currency::USD, Currency::CAD), None);
    }

    #[test]
    fn uses_the_latest_rate_on_or_before_the_date() {
        let fx = FxTable::new(&[
            rate("2026-11-01", Currency::USD, Currency::CAD, dec!(1.40)),
            rate("2026-10-01", Currency::USD, Currency::CAD, dec!(1.35)),
        ]);
        let q = |day| fx.rate(d(day), Currency::USD, Currency::CAD);
        assert_eq!(q("2026-09-30"), None);
        assert_eq!(q("2026-10-01").unwrap().rate, dec!(1.35));
        assert_eq!(q("2026-10-31").unwrap().rate, dec!(1.35));
        assert_eq!(q("2026-11-15").unwrap().rate, dec!(1.40));
        assert_eq!(q("2026-11-15").unwrap().rate_date, Some(d("2026-11-01")));
    }

    #[test]
    fn inverts_the_opposite_pair_when_it_is_more_recent() {
        let fx = FxTable::new(&[
            rate("2026-01-01", Currency::USD, Currency::CAD, dec!(1.25)),
            rate("2026-06-01", Currency::CAD, Currency::USD, dec!(0.8)),
        ]);
        let q = fx
            .rate(d("2026-07-01"), Currency::USD, Currency::CAD)
            .unwrap();
        assert_eq!(q.rate, dec!(1.25));
        assert!(q.inverted);
        let back = fx
            .rate(d("2026-03-01"), Currency::CAD, Currency::USD)
            .unwrap();
        assert_eq!(back.rate, dec!(0.8));
        assert!(back.inverted);
        // On the same date, the pair itself wins.
        let both = FxTable::new(&[
            rate("2026-01-01", Currency::USD, Currency::CAD, dec!(1.25)),
            rate("2026-01-01", Currency::CAD, Currency::USD, dec!(0.5)),
        ]);
        let q = both
            .rate(d("2026-01-01"), Currency::USD, Currency::CAD)
            .unwrap();
        assert_eq!((q.rate, q.inverted), (dec!(1.25), false));
    }

    #[test]
    fn per_month_uses_30_day_months() {
        let m = per_month(
            Money::new(dec!(3650), Currency::CAD),
            d("2025-01-01"),
            d("2026-01-01"),
        )
        .unwrap();
        assert_eq!(m.amount, dec!(300));
        assert_eq!(
            per_month(Money::zero(Currency::CAD), d("2026-01-01"), d("2026-01-01")),
            None
        );
    }

    #[test]
    fn years_before_handles_leap_days() {
        assert_eq!(years_before(d("2024-02-29"), 1), Some(d("2023-02-28")));
        assert_eq!(years_before(d("2026-10-01"), 2), Some(d("2024-10-01")));
    }
}
