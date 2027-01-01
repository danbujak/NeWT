//! The entry form: one balance for one account on one date, added or edited
//! on its own, outside a check-in.

use serde::{Deserialize, Serialize};

use super::*;
use crate::db::Db;
use crate::ids::AccountId;
use crate::model::{Category, Entry, EntryPart, PartKind};
use crate::store::Queries;
use rust_decimal::Decimal;

/// The entry form's fields, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EntryInput {
    /// Empty for a new entry.
    pub id: String,
    pub account_id: String,
    pub date: String,
    /// A percentage: `100`, `50`.
    pub ownership: String,
    pub notes: String,
    /// The entry as plain balances (spec 027): one for "one balance", several
    /// only for an older entry that has, say, cash and invested. At least one
    /// unless `holdings` is used.
    pub balances: Vec<BalanceInput>,
    /// What the account held, for an entry in holdings mode (spec 019). When
    /// not empty, `balances` is ignored: the holdings are the balance. Saving
    /// holdings over balances, or balances over holdings, replaces them.
    pub holdings: Vec<HoldingInput>,
}

/// One holding row of the entry form, as typed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HoldingInput {
    pub security_id: String,
    /// In the security's currency; may be negative (a margin cash balance).
    pub value: String,
    /// Optional units, for reference only. Empty for none.
    pub quantity: String,
    /// Optional total cost, in the security's currency (spec 047). Empty for none.
    pub cost: String,
}

/// A security the holdings table can pick.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct SecurityChoice {
    pub id: String,
    /// "EXA · Example US Equity ETF (USD)", or "CAD cash".
    pub label: String,
    pub currency: String,
    /// `invested`, `cash_like` or `currency`.
    pub kind: String,
}

/// What an entry's balance will be, worked out from typed holdings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HoldingsPreview {
    pub balances: Vec<HoldingsBalancePreview>,
    /// "Balance: Invested 14,000.00 USD, Cash 1,000.00 CAD", or empty when no
    /// row is complete yet.
    pub summary: String,
    /// "2 holdings have no value yet", or empty.
    pub note: String,
}

/// One kind of value in the preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct HoldingsBalancePreview {
    pub kind_label: String,
    pub amount: Amount,
}

/// One plain balance of the entry form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct BalanceInput {
    /// `cash`, `invested` or `other`.
    pub kind: String,
    pub currency: String,
    pub amount: String,
}

/// The entry form, filled in, and what it should show.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct EntryForm {
    pub input: EntryInput,
    pub account_name: String,
    pub account_currency: String,
    /// `balance` or `holdings`: how the form opens (specs 019 and 027).
    pub mode: String,
    /// True for asset accounts: a liability's entries never have holdings.
    pub can_use_holdings: bool,
    /// True for investment accounts (an asset whose type's balances are
    /// `invested`): a new entry asks how to enter holdings even when the
    /// account has never had any.
    pub holdings_first: bool,
    /// The entry being edited lists real holdings, which can be taken off it.
    pub tracks_holdings: bool,
    pub security_choices: Vec<SecurityChoice>,
    /// Empty balances (the latest entry's kinds in the account's currency,
    /// keeping each one's own when that entry mixes currencies, or the type's
    /// default kind when that entry has holdings or there is none), for switching an entry from holdings back
    /// to one balance.
    pub default_balances: Vec<BalanceInput>,
    /// The currencies a balance can be typed in: the account's, CAD, USD,
    /// then any other the form already holds.
    pub currencies: Vec<String>,
}

/// An entry as the entry form's fields, for editing it or putting it back
/// as it was.
pub fn entry_input(e: &Entry) -> EntryInput {
    EntryInput {
        id: e.id.to_string(),
        account_id: e.account_id.to_string(),
        date: e.date.to_string(),
        ownership: percent_text(e.ownership.value()),
        notes: e.notes.clone().unwrap_or_default(),
        // With holdings, they are the balance: leaving these empty means a
        // form that loses its holding rows is refused, not saved as the old
        // totals.
        balances: e
            .parts
            .iter()
            .filter(|_| e.holdings.is_empty())
            .map(|p| BalanceInput {
                kind: p.kind.to_string(),
                currency: p.value.currency.to_string(),
                amount: p.value.amount.to_string(),
            })
            .collect(),
        holdings: e
            .holdings
            .iter()
            .map(|h| HoldingInput {
                security_id: h.security_id.to_string(),
                value: h.value.to_string(),
                quantity: h.quantity.map(|q| q.to_string()).unwrap_or_default(),
                cost: h.cost.map(|c| c.to_string()).unwrap_or_default(),
            })
            .collect(),
    }
}

const GENERAL: &str = "general:";

/// How the form names a general balance, such as `general:cash:CAD`: the
/// security behind it may not exist until the entry is saved.
pub(super) fn general_id(kind: PartKind, currency: Currency) -> String {
    format!("{GENERAL}{kind}:{currency}")
}

fn parse_general(id: &str) -> Option<(PartKind, Currency)> {
    let (kind, currency) = id.trim().strip_prefix(GENERAL)?.split_once(':')?;
    Some((PartKind::parse(kind).ok()?, Currency::new(currency).ok()?))
}

pub(super) fn general_name(kind: PartKind) -> &'static str {
    match kind {
        PartKind::Cash => "Cash",
        PartKind::Invested => "General Invested",
        PartKind::Other => "General Other",
    }
}

fn general_choice(kind: PartKind, currency: Currency) -> SecurityChoice {
    SecurityChoice {
        id: general_id(kind, currency),
        label: format!("{} ({currency})", general_name(kind)),
        currency: currency.to_string(),
        kind: "general".to_string(),
    }
}

/// The entry with its general holdings named as the form names them.
pub(super) fn form_input(db: &Db, e: &Entry) -> ScreenResult<EntryInput> {
    let general = db.general_securities()?;
    let mut input = entry_input(e);
    for (row, h) in input.holdings.iter_mut().zip(&e.holdings) {
        if let Some((kind, currency)) = general.get(&h.security_id) {
            row.security_id = general_id(*kind, *currency);
        }
    }
    Ok(input)
}

/// On an investment account a plain balance is typed as holdings too: one
/// general row for each of its balances.
pub(super) fn balances_as_holdings(form: &mut EntryForm) {
    if !form.holdings_first {
        return;
    }
    for b in std::mem::take(&mut form.input.balances) {
        let (Ok(kind), Ok(currency)) = (PartKind::parse(&b.kind), Currency::new(&b.currency))
        else {
            continue;
        };
        form.input.holdings.push(HoldingInput {
            security_id: general_id(kind, currency),
            value: b.amount,
            quantity: String::new(),
            cost: String::new(),
        });
    }
    form.mode = "holdings".to_string();
}

/// Adds a choice for each general row the standard ones don't cover, such as
/// a General Other or one in another currency.
pub(super) fn add_general_choices(choices: &mut Vec<SecurityChoice>, rows: &[HoldingInput]) {
    for row in rows {
        if let Some((kind, currency)) = parse_general(&row.security_id)
            && !choices.iter().any(|c| c.id == row.security_id)
        {
            choices.insert(0, general_choice(kind, currency));
        }
    }
}

/// The general balances, for `account_currency`, CAD and USD, then every live
/// security, ordered by class then name.
pub fn security_choices(db: &Db, account_currency: Currency) -> ScreenResult<Vec<SecurityChoice>> {
    let classes = db.asset_classes()?;
    let order: std::collections::HashMap<_, _> = class_choices(&classes)
        .into_iter()
        .enumerate()
        .map(|(i, c)| (c.value, i))
        .collect();
    let mut securities = db.securities()?;
    securities.sort_by_cached_key(|s| {
        (
            order
                .get(&s.asset_class_id.to_string())
                .copied()
                .unwrap_or(usize::MAX),
            s.name.to_lowercase(),
        )
    });
    let mut currencies = vec![account_currency];
    for c in [Currency::CAD, Currency::USD] {
        if c != account_currency {
            currencies.push(c);
        }
    }
    let general = currencies
        .iter()
        .flat_map(|c| [PartKind::Invested, PartKind::Cash].map(|kind| general_choice(kind, *c)));
    Ok(general
        .chain(securities.into_iter().map(|s| SecurityChoice {
            id: s.id.to_string(),
            label: match (&s.symbol, s.kind) {
                (_, crate::model::SecurityKind::Currency) => s.name.clone(),
                (None, _) => format!("{} ({})", s.name, s.currency),
                (Some(symbol), _) => format!("{symbol} · {} ({})", s.name, s.currency),
            },
            currency: s.currency.to_string(),
            kind: s.kind.as_str().to_string(),
        }))
        .collect())
}

/// The currency a new balance of each of these parts starts in: the account's,
/// unless they mix currencies, where each keeps its own.
fn new_currency(parts: &[EntryPart], part: &EntryPart, account: Currency) -> Currency {
    let mixed = parts
        .windows(2)
        .any(|w| w[0].value.currency != w[1].value.currency);
    if mixed { part.value.currency } else { account }
}

fn form_currencies(account: Currency, balances: &[&[BalanceInput]]) -> Vec<String> {
    let mut out = vec![account.to_string()];
    let typed = balances
        .iter()
        .flat_map(|b| b.iter().map(|b| b.currency.clone()));
    for c in ["CAD".to_string(), "USD".to_string()]
        .into_iter()
        .chain(typed)
    {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// The entry form for account `account_id`: filled with entry `entry_id`, or
/// for a new entry dated `today`, with the kinds of the account's latest
/// entry, the account's currency (each balance's own when that entry mixes
/// currencies) and empty amounts (so an old balance can't be saved again by
/// accident).
pub fn entry_form(
    db: &Db,
    account_id: &str,
    entry_id: Option<&str>,
    today: chrono::NaiveDate,
) -> ScreenResult<EntryForm> {
    let account = db.account(parse_id::<AccountId>("account_id", account_id)?)?;
    let account_type = db.account_type(account.type_id)?;
    let latest_entry = db
        .entries_for_account(account.id)?
        .into_iter()
        .max_by_key(|e| e.date);
    let default_balances: Vec<BalanceInput> = match &latest_entry {
        Some(e) if !e.parts.is_empty() && e.holdings.is_empty() => e
            .parts
            .iter()
            .map(|p| BalanceInput {
                kind: p.kind.to_string(),
                currency: new_currency(&e.parts, p, account.currency).to_string(),
                amount: String::new(),
            })
            .collect(),
        _ => vec![BalanceInput {
            kind: account_type.default_part_kind.to_string(),
            currency: account.currency.to_string(),
            amount: String::new(),
        }],
    };
    let mut tracks_holdings = false;
    let input = match entry_id {
        Some(id) => {
            let e = db.entry(super::accounts::entry_id(id)?)?;
            if e.account_id != account.id {
                return Err(ScreenError::general(
                    "that entry belongs to another account",
                ));
            }
            tracks_holdings = !e.holdings.is_empty();
            form_input(db, &e)?
        }
        None => {
            let latest = latest_entry;
            // A new entry starts from the latest entry's holdings, with empty
            // values, as balances start with empty amounts.
            let holdings: Vec<HoldingInput> = match &latest {
                Some(e) => form_input(db, e)?
                    .holdings
                    .into_iter()
                    .map(|h| HoldingInput {
                        value: String::new(),
                        quantity: String::new(),
                        cost: String::new(),
                        ..h
                    })
                    .collect(),
                None => Vec::new(),
            };
            let balances = if holdings.is_empty() {
                default_balances.clone()
            } else {
                Vec::new()
            };
            EntryInput {
                id: String::new(),
                account_id: account.id.to_string(),
                date: today.to_string(),
                ownership: percent_text(account.default_ownership.value()),
                notes: String::new(),
                balances,
                holdings,
            }
        }
    };
    let asset = account_type.category == Category::Asset;
    let mut form = EntryForm {
        mode: if input.holdings.is_empty() {
            "balance"
        } else {
            "holdings"
        }
        .to_string(),
        currencies: form_currencies(account.currency, &[&input.balances, &default_balances]),
        input,
        account_name: account.name,
        account_currency: account.currency.to_string(),
        can_use_holdings: asset,
        holdings_first: asset && account_type.default_part_kind == PartKind::Invested,
        default_balances,
        security_choices: if asset {
            security_choices(db, account.currency)?
        } else {
            Vec::new()
        },
        tracks_holdings,
    };
    balances_as_holdings(&mut form);
    add_general_choices(&mut form.security_choices, &form.input.holdings);
    Ok(form)
}

/// The entry form opened by Update (spec 026): dated `today` and started from
/// the account's latest entry (its balances, holdings and ownership),
/// because the owner pressed Update on purpose. When that entry is itself
/// dated `today` the form edits it (its ID and notes are kept), since a second
/// entry on one date is refused. `amount`, from the pencil, replaces a single
/// balance's amount. An account with no entry gets the empty new-entry form.
pub fn entry_form_from_update(
    db: &Db,
    account_id: &str,
    amount: Option<&str>,
    today: chrono::NaiveDate,
) -> ScreenResult<EntryForm> {
    let mut form = entry_form(db, account_id, None, today)?;
    let latest = db
        .entries_for_account(parse_id::<AccountId>("account_id", account_id)?)?
        .into_iter()
        .filter(|e| e.date <= today)
        .max_by_key(|e| e.date);
    if let Some(latest) = latest {
        let mut input = form_input(db, &latest)?;
        form.tracks_holdings =
            !input.id.is_empty() && !latest.holdings.is_empty() && latest.date == today;
        if latest.date != today {
            input.id = String::new();
            input.date = today.to_string();
            input.notes = String::new();
            // A copied amount is never relabelled: when the balance moves to
            // the account's currency, it starts empty.
            if input.holdings.is_empty() {
                let account: Currency = parse_currency("currency", &form.account_currency)?;
                for (b, part) in input.balances.iter_mut().zip(&latest.parts) {
                    let currency = new_currency(&latest.parts, part, account);
                    if currency != part.value.currency {
                        b.currency = currency.to_string();
                        b.amount = String::new();
                    }
                }
            }
        }
        form.mode = if input.holdings.is_empty() {
            "balance"
        } else {
            "holdings"
        }
        .to_string();
        form.input = input;
    }
    if let Some(typed) = amount.map(str::trim).filter(|t| !t.is_empty()) {
        match (
            form.input.balances.as_mut_slice(),
            form.input.holdings.as_mut_slice(),
        ) {
            // The box it was typed in is in the account's currency.
            ([balance], []) => {
                balance.amount = typed.to_string();
                balance.currency = form.account_currency.clone();
            }
            ([], [row]) if parse_general(&row.security_id).is_some() => {
                row.value = typed.to_string()
            }
            _ => {}
        }
    }
    // An empty new-entry form was turned into rows already.
    if !form.input.balances.is_empty() {
        balances_as_holdings(&mut form);
    }
    add_general_choices(&mut form.security_choices, &form.input.holdings);
    let account = parse_currency("currency", &form.account_currency)?;
    form.currencies = form_currencies(account, &[&form.input.balances, &form.default_balances]);
    Ok(form)
}

/// The holdings typed on the entry form, added up in the account's currency,
/// and how the typed statement total compares (specs 019 and 027). Never
/// blocks a save.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct StatementCheck {
    /// `none`, `matches`, `short`, `over`, `needs_rate` or `cannot_compare`.
    pub state: String,
    /// How far apart, in the account's currency, for `short` and `over`, and
    /// for `matches` when foreign holdings are a little apart.
    pub difference: Option<Amount>,
    /// What to show: "Matches the statement", "Holdings are 200.00 CAD short
    /// of the statement", and so on; empty for `none`.
    pub message: String,
    /// The holdings' total in the account's currency; `None` with no readable
    /// holding, or when one can't be converted.
    pub total: Option<Amount>,
    /// The total in each currency, filled only when `total` can't be.
    pub totals_by_currency: Vec<Amount>,
}

impl Default for StatementCheck {
    fn default() -> Self {
        StatementCheck {
            state: "none".to_string(),
            difference: None,
            message: String::new(),
            total: None,
            totals_by_currency: Vec::new(),
        }
    }
}

/// 1 USD in CAD converts a USD amount to CAD and a CAD amount to USD; the
/// same currency needs no rate; nothing else converts.
pub(super) fn convert_usd_cad(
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

/// Adds up the holdings typed so far in the account's currency, converting
/// with the USD to CAD rate in force on `date`, and checks `statement_total`
/// (in the same currency) against it. An empty statement total gives the
/// total alone. Holdings without a readable security and value are left out.
///
/// The statement matches when it is less than 0.01 away, or, when a holding
/// is in another currency than the account's (the statement's exchange rate
/// can differ a little from ours), within 0.5% of the statement total.
pub fn statement_check(
    db: &Db,
    account_id: &str,
    holdings: &[HoldingInput],
    date: &str,
    statement_total: &str,
) -> ScreenResult<StatementCheck> {
    let account = db.account(parse_id::<AccountId>("account_id", account_id)?)?;
    let typed = if statement_total.trim().is_empty() {
        None
    } else {
        Some(parse_amount("statement_total", statement_total)?)
    };
    let currency = account.currency;
    let mut sums: std::collections::BTreeMap<Currency, Decimal> = Default::default();
    for row in holdings {
        let typed_in = match parse_general(&row.security_id) {
            Some((_, currency)) => Some(currency),
            None => row
                .security_id
                .trim()
                .parse::<crate::ids::SecurityId>()
                .ok()
                .and_then(|id| db.security(id).ok())
                .map(|s| s.currency),
        };
        if let (Some(currency), Ok(value)) = (typed_in, parse_amount("value", &row.value)) {
            *sums.entry(currency).or_default() += value;
        }
    }
    if sums.is_empty() {
        return Ok(StatementCheck::default());
    }
    // A foreign holding worth nothing needs no rate and allows no slack.
    let counted = || sums.iter().filter(|(c, v)| **c == currency || !v.is_zero());
    let foreign = counted().any(|(c, _)| *c != currency);
    // A date half typed only matters once a rate is needed.
    let day = parse_date("date", date).ok();
    let rate = match day {
        Some(day) if foreign => db
            .fx_rate_in_force(day, Currency::USD, Currency::CAD)?
            .map(|r| r.rate),
        _ => None,
    };
    let amount = |value: Decimal, c: Currency| Amount::new(crate::Money::new(value, c));
    let converted: Option<Decimal> = counted()
        .map(|(c, v)| convert_usd_cad(*v, *c, currency, rate))
        .sum::<Option<Decimal>>();
    let Some(sum) = converted else {
        let pair = counted().any(|(c, _)| {
            *c != currency
                && (*c == Currency::USD || *c == Currency::CAD)
                && (currency == Currency::USD || currency == Currency::CAD)
        });
        let (state, message) = match typed {
            None => ("none", ""),
            Some(_) if pair && day.is_none() => {
                ("needs_rate", "Enter the date to convert the currencies")
            }
            Some(_) if pair && rate.is_none() => {
                ("needs_rate", "Needs a USD to CAD rate to compare")
            }
            Some(_) => (
                "cannot_compare",
                "Can't compare: the holdings are in a currency other than the account's",
            ),
        };
        return Ok(StatementCheck {
            state: state.into(),
            message: message.into(),
            totals_by_currency: sums.iter().map(|(c, v)| amount(*v, *c)).collect(),
            ..Default::default()
        });
    };
    let total = Some(amount(sum, currency));
    let Some(typed) = typed else {
        return Ok(StatementCheck {
            total,
            ..Default::default()
        });
    };
    let difference = typed - sum;
    let cent = Decimal::new(1, 2);
    let close = difference.abs() < cent;
    // 0.5% of the statement total.
    let within_rate = foreign && difference.abs() <= typed.abs() * Decimal::new(5, 3);
    let shown = amount(difference.abs(), currency);
    if close || within_rate {
        let message = if close {
            "Matches the statement".to_string()
        } else {
            format!(
                "Matches the statement: {} {} apart, which exchange rates can explain",
                shown.text, shown.currency
            )
        };
        return Ok(StatementCheck {
            state: "matches".into(),
            difference: (!close).then_some(shown),
            message,
            total,
            ..Default::default()
        });
    }
    let (state, word) = if difference > Decimal::ZERO {
        ("short", "short of")
    } else {
        ("over", "over")
    };
    Ok(StatementCheck {
        state: state.into(),
        message: format!(
            "Holdings are {} {} {word} the statement",
            shown.text, shown.currency
        ),
        difference: Some(shown),
        total,
        ..Default::default()
    })
}

/// Saves the entry form and returns the entry's ID. A new entry has no
/// check-in; an edited one keeps its check-in and ID. Unlike the core's
/// `save_entry`, a new entry on a date that already has one is refused
/// rather than merged into it.
///
/// Saving balances over an entry that had holdings removes the holdings in the
/// same write (spec 027), so the form can switch an entry either way.
pub fn save_entry(db: &mut Db, input: &EntryInput) -> ScreenResult<String> {
    let entry = build_entry(db, input)?;
    let id = db.write(|w| write_entry(w, &entry))?;
    Ok(id.to_string())
}

/// An entry form read and checked, not yet written.
pub(super) struct Built {
    entry: Entry,
    /// The general rows typed beside real holdings, whose securities are made
    /// when saving.
    general: Vec<EntryPart>,
    drops_holdings: bool,
}

/// Writes one built entry, inside the caller's write.
pub(super) fn write_entry(
    w: &mut crate::db::Writer,
    built: &Built,
) -> crate::Result<crate::ids::EntryId> {
    if built.drops_holdings {
        w.drop_holdings(built.entry.id)?;
    }
    let mut entry = built.entry.clone();
    // Beside real holdings, a general balance is a holding of its own.
    if !entry.holdings.is_empty() {
        entry.parts.clear();
        for part in &built.general {
            let security = w.ensure_general(part.kind, part.value.currency)?;
            entry
                .holdings
                .push(crate::model::Holding::new(security, part.value.amount));
        }
    }
    w.save_entry(&entry)
}

/// Reads and checks an entry form into the core entry it saves, without
/// writing.
pub(super) fn build_entry(db: &Db, input: &EntryInput) -> ScreenResult<Built> {
    let account = db.account(parse_id::<AccountId>("account_id", &input.account_id)?)?;
    let date = parse_date("date", &input.date)?;
    let ownership = parse_percent("ownership", &input.ownership)?;
    let (holdings, general) = parse_holdings(db, &input.holdings)?;
    if input.balances.is_empty() && holdings.is_empty() && general.is_empty() {
        return Err(ScreenError::field("balances", "enter a balance"));
    }
    let mut parts = Vec::with_capacity(input.balances.len());
    // With holdings, they are the balance.
    let typed = if holdings.is_empty() && general.is_empty() {
        &input.balances[..]
    } else {
        &[]
    };
    for (i, p) in typed.iter().enumerate() {
        let kind = PartKind::parse(p.kind.trim()).map_err(|_| {
            ScreenError::field(
                format!("balances.{i}.kind"),
                "choose cash, invested or other",
            )
        })?;
        let currency = parse_currency(&format!("balances.{i}.currency"), &p.currency)?;
        let amount = parse_amount(&format!("balances.{i}.amount"), &p.amount)?;
        parts.push(EntryPart::new(kind, Money::new(amount, currency)));
    }
    // General rows alone are the plain balance.
    if holdings.is_empty() {
        parts.extend(general.iter().cloned());
    }
    // Real holdings get their parts from the core, general rows included.
    let general = if holdings.is_empty() {
        Vec::new()
    } else {
        general
    };

    let same_day = db.entry_on(account.id, date)?;
    let existing: Option<crate::ids::EntryId> = optional_id("id", &input.id)?;
    let entry = match existing {
        None => {
            if same_day.is_some() {
                return Err(ScreenError::field(
                    "date",
                    format!("this account already has an entry on {date}: edit that one instead"),
                ));
            }
            let mut e = Entry::new(&account, date, parts);
            e.ownership = ownership;
            // The cost basis is typed on the account (spec 007), so a new
            // entry takes it from the entry before it.
            e.book_value = db
                .entries_for_account(account.id)?
                .into_iter()
                .filter(|x| x.date <= date)
                .max_by_key(|x| x.date)
                .and_then(|x| x.book_value);
            e
        }
        Some(id) => {
            let old = db.entry(id)?;
            if old.account_id != account.id {
                return Err(ScreenError::general(
                    "that entry belongs to another account",
                ));
            }
            if same_day.is_some_and(|other| other.id != old.id) {
                return Err(ScreenError::field(
                    "date",
                    format!(
                        "this account already has an entry on {date}: edit or delete that one first"
                    ),
                ));
            }
            Entry {
                date,
                ownership,
                parts,
                ..old
            }
        }
    };
    let entry = Entry {
        notes: optional_text(&input.notes),
        holdings,
        ..entry
    };
    let drops_holdings = entry.holdings.is_empty()
        && !input.id.trim().is_empty()
        && !db.entry(entry.id)?.holdings.is_empty();
    Ok(Built {
        entry,
        general,
        drops_holdings,
    })
}

/// Parses the holdings rows: a security on every row and none twice, a value
/// in each, and units that are not negative and not on cash.
fn parse_holdings(
    db: &Db,
    rows: &[HoldingInput],
) -> ScreenResult<(Vec<crate::model::Holding>, Vec<EntryPart>)> {
    let mut general: Vec<EntryPart> = Vec::new();
    let stored = db.general_securities()?;
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(rows.len());
    for (i, row) in rows.iter().enumerate() {
        let field = |name: &str| format!("holdings.{i}.{name}");
        if row.security_id.trim().is_empty() {
            return Err(ScreenError::field(field("security"), "choose a security"));
        }
        let typed_general = parse_general(&row.security_id).or_else(|| {
            let id = row.security_id.trim().parse().ok()?;
            stored.get(&id).copied()
        });
        if let Some((kind, currency)) = typed_general {
            if general
                .iter()
                .any(|p| p.kind == kind && p.value.currency == currency)
            {
                return Err(ScreenError::field(
                    field("security"),
                    format!(
                        "{} ({currency}) is listed twice: combine its holdings",
                        general_name(kind)
                    ),
                ));
            }
            if !row.quantity.trim().is_empty() {
                return Err(ScreenError::field(
                    field("quantity"),
                    "a general balance has no units",
                ));
            }
            if !row.cost.trim().is_empty() {
                return Err(ScreenError::field(
                    field("cost"),
                    "a general balance has no cost",
                ));
            }
            let value = parse_amount(&field("value"), &row.value)?;
            general.push(EntryPart::new(kind, Money::new(value, currency)));
            continue;
        }
        let id: crate::ids::SecurityId = parse_id(&field("security"), &row.security_id)?;
        let security = db
            .security(id)
            .map_err(|_| ScreenError::field(field("security"), "that security no longer exists"))?;
        if !seen.insert(id) {
            return Err(ScreenError::field(
                field("security"),
                format!("{} is listed twice: combine its holdings", security.name),
            ));
        }
        let value = parse_amount(&field("value"), &row.value)?;
        let quantity = optional_amount(&field("quantity"), &row.quantity)?;
        if let Some(q) = quantity {
            if q < Decimal::ZERO {
                return Err(ScreenError::field(
                    field("quantity"),
                    "units can't be negative",
                ));
            }
            if security.kind == crate::model::SecurityKind::Currency {
                return Err(ScreenError::field(field("quantity"), "cash has no units"));
            }
        }
        let cost = optional_amount(&field("cost"), &row.cost)?;
        if let Some(c) = cost {
            if c < Decimal::ZERO {
                return Err(ScreenError::field(field("cost"), "cost can't be negative"));
            }
            if security.kind == crate::model::SecurityKind::Currency {
                return Err(ScreenError::field(field("cost"), "cash has no cost"));
            }
        }
        let mut holding = crate::model::Holding::new(id, value);
        holding.cost = cost;
        holding.quantity = quantity;
        out.push(holding);
    }
    Ok((out, general))
}

/// What the entry's balance will be from the typed holdings, using the same
/// grouping the core saves with. Rows with no readable value, or no security,
/// are left out and counted in the note.
pub fn holdings_preview(
    db: &Db,
    account_id: &str,
    rows: &[HoldingInput],
) -> ScreenResult<HoldingsPreview> {
    let _account = db.account(parse_id::<AccountId>("account_id", account_id)?)?;
    let mut complete = Vec::new();
    let mut sums: std::collections::BTreeMap<(PartKind, Currency), Decimal> = Default::default();
    let mut incomplete = 0;
    for row in rows {
        let value = parse_amount("value", &row.value).ok();
        if let Some((key, value)) = parse_general(&row.security_id).zip(value) {
            *sums.entry(key).or_default() += value;
            continue;
        }
        let usable = row
            .security_id
            .trim()
            .parse::<crate::ids::SecurityId>()
            .ok()
            .filter(|id| db.security(*id).is_ok())
            .zip(value);
        match usable {
            Some((id, value)) => complete.push(crate::model::Holding::new(id, value)),
            None => incomplete += 1,
        }
    }
    for p in crate::holdings::parts_from_holdings(db, &complete)? {
        *sums.entry((p.kind, p.value.currency)).or_default() += p.value.amount;
    }
    let parts: Vec<EntryPart> = sums
        .into_iter()
        .map(|((kind, currency), amount)| EntryPart::new(kind, Money::new(amount, currency)))
        .collect();
    let kind_label = |k: PartKind| match k {
        PartKind::Cash => "Cash",
        PartKind::Invested => "Invested",
        PartKind::Other => "Other",
    };
    let mut ordered = parts;
    ordered.sort_by_key(|p| {
        (
            match p.kind {
                PartKind::Invested => 0,
                PartKind::Cash => 1,
                PartKind::Other => 2,
            },
            p.value.currency.to_string(),
        )
    });
    let previews: Vec<HoldingsBalancePreview> = ordered
        .iter()
        .map(|p| HoldingsBalancePreview {
            kind_label: kind_label(p.kind).to_string(),
            amount: Amount::new(p.value),
        })
        .collect();
    let summary = if previews.is_empty() {
        String::new()
    } else {
        format!(
            "Balance: {}",
            previews
                .iter()
                .map(|p| format!("{} {} {}", p.kind_label, p.amount.text, p.amount.currency))
                .collect::<Vec<_>>()
                .join(", ")
        )
    };
    Ok(HoldingsPreview {
        balances: previews,
        summary,
        note: match incomplete {
            0 => String::new(),
            1 => "1 holding is incomplete".to_string(),
            n => format!("{n} holdings are incomplete"),
        },
    })
}

/// Takes the holdings off entry `id` in one write, leaving its balance as it
/// is: the entry becomes a plain entry (spec 019).
pub fn clear_entry_holdings(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id = super::accounts::entry_id(id)?;
    db.write(|w| w.clear_holdings(id))?;
    Ok(())
}

/// Deletes entry `id` and its balance.
pub fn delete_entry(db: &mut Db, id: &str) -> ScreenResult<()> {
    let id = super::accounts::entry_id(id)?;
    db.write(|w| w.delete_entry(id))?;
    Ok(())
}
