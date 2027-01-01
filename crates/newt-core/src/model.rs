//! The records NeWT stores, as described in spec 001 (data model).
//!
//! These structs mirror the database tables. Building one doesn't check it
//! against the database; the write path in [`crate::store`] does that.

use chrono::NaiveDate;
use rust_decimal::Decimal;

use crate::error::{Error, Result};
use crate::ids::*;
use crate::money::{Currency, Money, Ownership};

macro_rules! text_enum {
    ($(#[$doc:meta])* $name:ident { $($(#[$vdoc:meta])* $variant:ident = $text:literal),* $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
        pub enum $name { $($(#[$vdoc])* $variant),* }

        impl $name {
            /// Every value, in declaration order.
            pub const ALL: &'static [$name] = &[$($name::$variant),*];

            /// The text stored in the database.
            pub fn as_str(&self) -> &'static str {
                match self { $($name::$variant => $text),* }
            }

            /// Reads the stored text back.
            pub fn parse(text: &str) -> Result<Self> {
                match text {
                    $($text => Ok($name::$variant),)*
                    _ => Err(Error::invalid(
                        stringify!($name),
                        format!("\"{text}\" is not one of: {}", [$($text),*].join(", ")),
                    )),
                }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.as_str())
            }
        }
    };
}

text_enum!(
    /// Whether an account adds to net worth or subtracts from it.
    Category {
        Asset = "asset",
        Liability = "liability",
    }
);

text_enum!(
    /// What a slice of an entry holds. A fixed list, because calculations
    /// depend on it: the spreadsheet's Cash and Invest totals are the sums of
    /// `Cash` and `Invested` parts.
    PartKind {
        Cash = "cash",
        Invested = "invested",
        Other = "other",
    }
);

text_enum!(
    /// Where an FX rate came from.
    FxSource {
        Manual = "manual",
        Import = "import",
        BankOfCanada = "bank_of_canada",
    }
);

impl FxSource {
    /// How the source is named beside a rate, for example "Bank of Canada,
    /// 2026-12-18" (spec 009).
    pub fn label(&self) -> &'static str {
        match self {
            FxSource::Manual => "typed by hand",
            FxSource::Import => "imported",
            FxSource::BankOfCanada => "Bank of Canada",
        }
    }
}

text_enum!(
    /// How a tax treatment is taxed, so planning can group a TFSA with a Roth IRA.
    TaxClass {
        TaxFree = "tax_free",
        TaxDeferred = "tax_deferred",
        Taxable = "taxable",
    }
);

/// A row of the editable `account_types` list, for example "Investment".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountType {
    pub id: AccountTypeId,
    pub name: String,
    pub category: Category,
    /// The part kind used when an entry isn't split.
    pub default_part_kind: PartKind,
    pub sort_order: i64,
    /// The asset class an account of this type is in when it names none
    /// (spec 017).
    pub default_asset_class_id: Option<AssetClassId>,
}

/// A row of the editable `tax_treatments` list, for example "TFSA".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaxTreatment {
    pub id: TaxTreatmentId,
    pub name: String,
    pub tax_class: TaxClass,
    pub sort_order: i64,
}

/// Ties related accounts together, for example a property and its mortgage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountGroup {
    pub id: AccountGroupId,
    pub name: String,
    pub notes: Option<String>,
}

/// An account, such as "Example Bank TFSA". Its ID never changes, so renaming
/// it never touches its history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub id: AccountId,
    pub name: String,
    pub institution: Option<String>,
    pub type_id: AccountTypeId,
    pub tax_treatment_id: Option<TaxTreatmentId>,
    pub group_id: Option<AccountGroupId>,
    /// The main currency: the default for new parts, and the currency of
    /// `credit_limit` and of each entry's `book_value`.
    pub currency: Currency,
    /// Copied onto each new entry.
    pub default_ownership: Ownership,
    /// Liabilities only, in `currency`.
    pub credit_limit: Option<Decimal>,
    /// The last 4 digits of the account number, at most.
    pub number_hint: Option<String>,
    pub opened_on: Option<NaiveDate>,
    /// From this date on, the account counts as zero.
    pub closed_on: Option<NaiveDate>,
    pub notes: Option<String>,
    pub sort_order: i64,
    /// Overrides the type's default asset class for this account.
    pub asset_class_id: Option<AssetClassId>,
    /// `true`: an entry with holdings is split by its holdings' classes.
    /// `false`: the whole account counts in its class (spec 017).
    pub classify_by_holdings: bool,
}

impl Account {
    /// A new account with only the required fields set: fully owned, open, no
    /// optional details.
    pub fn new(name: impl Into<String>, type_id: AccountTypeId, currency: Currency) -> Self {
        Account {
            id: AccountId::new(),
            name: name.into(),
            institution: None,
            type_id,
            tax_treatment_id: None,
            group_id: None,
            currency,
            default_ownership: Ownership::FULL,
            credit_limit: None,
            number_hint: None,
            opened_on: None,
            closed_on: None,
            notes: None,
            sort_order: 0,
            asset_class_id: None,
            classify_by_holdings: true,
        }
    }
}

/// One "update all" pass, or one snapshot imported from the spreadsheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkin {
    pub id: CheckinId,
    pub date: NaiveDate,
    pub notes: Option<String>,
}

impl Checkin {
    pub fn new(date: NaiveDate) -> Self {
        Checkin {
            id: CheckinId::new(),
            date,
            notes: None,
        }
    }
}

/// The balance of one account on one date. It is stored as holdings only
/// (spec 027): either the real holdings in `holdings`, or one general holding
/// for each of its `parts`. Its value is the sum of its parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: EntryId,
    pub account_id: AccountId,
    pub date: NaiveDate,
    pub checkin_id: Option<CheckinId>,
    pub ownership: Ownership,
    /// Purchase or book value, in the account's currency. Appreciation is
    /// value minus book value.
    pub book_value: Option<Decimal>,
    /// The balance by kind and currency, worked out from what is stored. At
    /// least one, and no two with the same kind and currency.
    pub parts: Vec<EntryPart>,
    pub notes: Option<String>,
    /// What the account held on `date`, from its statement: real securities
    /// only, never general ones. When not empty, `parts` comes from it (spec
    /// 017); when empty, `parts` is the balance itself.
    pub holdings: Vec<Holding>,
}

impl Entry {
    /// A new entry for `account` on `date` with the given parts, taking the
    /// account's default ownership.
    pub fn new(account: &Account, date: NaiveDate, parts: Vec<EntryPart>) -> Self {
        Entry {
            id: EntryId::new(),
            account_id: account.id,
            date,
            checkin_id: None,
            ownership: account.default_ownership,
            book_value: None,
            parts,
            notes: None,
            holdings: Vec::new(),
        }
    }
}

/// The total of one kind and currency in an entry, such as the cash inside a
/// brokerage account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryPart {
    pub id: EntryPartId,
    pub kind: PartKind,
    pub value: Money,
}

impl EntryPart {
    pub fn new(kind: PartKind, value: Money) -> Self {
        EntryPart {
            id: EntryPartId::new(),
            kind,
            value,
        }
    }
}

text_enum!(
    /// What kind of thing a security is (spec 017).
    SecurityKind {
        /// Plain cash in one currency.
        Currency = "currency",
        /// A money market fund or similar: held like a fund, counted as cash.
        CashLike = "cash_like",
        /// Everything else.
        Invested = "invested",
        /// Neither cash nor an investment, such as a house or a debt. Only
        /// general securities have it (spec 027).
        Other = "other",
    }
);

impl SecurityKind {
    /// The kind of entry part a holding of this kind adds to.
    pub fn part_kind(&self) -> PartKind {
        match self {
            SecurityKind::Currency | SecurityKind::CashLike => PartKind::Cash,
            SecurityKind::Invested => PartKind::Invested,
            SecurityKind::Other => PartKind::Other,
        }
    }
}

/// A category that value is allocated to, such as "US equity". Classes form a
/// tree of two levels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetClass {
    pub id: AssetClassId,
    pub name: String,
    /// `None` for a top-level class.
    pub parent_id: Option<AssetClassId>,
    pub sort_order: i64,
}

impl AssetClass {
    pub fn new(name: impl Into<String>, parent_id: Option<AssetClassId>, sort_order: i64) -> Self {
        AssetClass {
            id: AssetClassId::new(),
            name: name.into(),
            parent_id,
            sort_order,
        }
    }
}

/// Something you can hold: a fund, a stock, a cryptocurrency, or a currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Security {
    pub id: SecurityId,
    pub kind: SecurityKind,
    /// The ticker as the statement shows it. `None` for a currency.
    pub symbol: Option<String>,
    pub exchange: Option<String>,
    pub name: String,
    /// The currency it is valued in.
    pub currency: Currency,
    pub asset_class_id: AssetClassId,
    pub notes: Option<String>,
}

impl Security {
    /// A new security with no exchange or notes.
    pub fn new(
        kind: SecurityKind,
        symbol: Option<&str>,
        name: impl Into<String>,
        currency: Currency,
        asset_class_id: AssetClassId,
    ) -> Self {
        Security {
            id: SecurityId::new(),
            kind,
            symbol: symbol.map(str::to_string),
            exchange: None,
            name: name.into(),
            currency,
            asset_class_id,
            notes: None,
        }
    }
}

/// One security inside one entry: what it was worth on the entry's date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holding {
    pub id: HoldingId,
    pub security_id: SecurityId,
    /// In the security's currency, as on the statement.
    pub value: Decimal,
    /// Units held. Net worth never uses it; Why it changed estimates price
    /// moves from it (spec 041).
    pub quantity: Option<Decimal>,
    /// The total paid for what is held, in the security's currency (spec 047).
    pub cost: Option<Decimal>,
}

impl Holding {
    pub fn new(security_id: SecurityId, value: Decimal) -> Self {
        Holding {
            id: HoldingId::new(),
            security_id,
            value,
            quantity: None,
            cost: None,
        }
    }
}

/// A fraction from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Share(Decimal);

impl Share {
    pub fn new(value: Decimal) -> Result<Share> {
        if value < Decimal::ZERO || value > Decimal::ONE {
            Err(Error::invalid(
                "share",
                format!("{value} is not a share between 0 and 1"),
            ))
        } else {
            Ok(Share(value))
        }
    }

    pub fn value(&self) -> Decimal {
        self.0
    }
}

impl std::fmt::Display for Share {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// The target share of one asset class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetLine {
    pub id: TargetLineId,
    pub asset_class_id: AssetClassId,
    /// A top-level class's share is of net worth; a second-level class's is
    /// of its parent.
    pub share: Share,
}

impl TargetLine {
    pub fn new(asset_class_id: AssetClassId, share: Share) -> Self {
        TargetLine {
            id: TargetLineId::new(),
            asset_class_id,
            share,
        }
    }
}

/// Target shares in force from `effective_on` until the next set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetSet {
    pub id: TargetSetId,
    pub effective_on: NaiveDate,
    pub notes: Option<String>,
    pub lines: Vec<TargetLine>,
}

impl TargetSet {
    pub fn new(effective_on: NaiveDate, lines: Vec<TargetLine>) -> Self {
        TargetSet {
            id: TargetSetId::new(),
            effective_on,
            notes: None,
            lines,
        }
    }
}

/// The rate between two currencies on one date: 1 unit of `from` is `rate`
/// units of `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FxRate {
    pub id: FxRateId,
    pub date: NaiveDate,
    pub from: Currency,
    pub to: Currency,
    pub rate: Decimal,
    pub source: FxSource,
}

impl FxRate {
    pub fn new(
        date: NaiveDate,
        from: Currency,
        to: Currency,
        rate: Decimal,
        source: FxSource,
    ) -> Self {
        FxRate {
            id: FxRateId::new(),
            date,
            from,
            to,
            rate,
            source,
        }
    }
}

/// A dated note that shows on charts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Annotation {
    pub id: AnnotationId,
    pub date: NaiveDate,
    /// `None` means it applies to net worth as a whole.
    pub account_id: Option<AccountId>,
    pub text: String,
}

impl Annotation {
    pub fn new(date: NaiveDate, account_id: Option<AccountId>, text: impl Into<String>) -> Self {
        Annotation {
            id: AnnotationId::new(),
            date,
            account_id,
            text: text.into(),
        }
    }
}

/// One row of the change log, as read back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub id: ChangeId,
    /// Hybrid logical clock value: sorts in the order changes happened.
    pub at: String,
    pub device_id: String,
    pub table_name: String,
    pub row_id: String,
    pub op: ChangeOp,
    /// JSON object of the changed columns before the write; `None` for an insert.
    pub old_values: Option<String>,
    /// JSON object of the changed columns after the write.
    pub new_values: String,
}

text_enum!(
    /// What a change did to its row.
    ChangeOp {
        Insert = "insert",
        Update = "update",
        /// A soft delete: `deleted_at` was set.
        Delete = "delete",
    }
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enums_round_trip_through_their_stored_text() {
        for kind in PartKind::ALL {
            assert_eq!(PartKind::parse(kind.as_str()).unwrap(), *kind);
        }
        for c in Category::ALL {
            assert_eq!(Category::parse(c.as_str()).unwrap(), *c);
        }
        for s in FxSource::ALL {
            assert_eq!(FxSource::parse(s.as_str()).unwrap(), *s);
        }
        for t in TaxClass::ALL {
            assert_eq!(TaxClass::parse(t.as_str()).unwrap(), *t);
        }
        assert!(PartKind::parse("Cash").is_err());
        for k in SecurityKind::ALL {
            assert_eq!(SecurityKind::parse(k.as_str()).unwrap(), *k);
        }
        assert_eq!(SecurityKind::CashLike.part_kind(), PartKind::Cash);
        assert_eq!(SecurityKind::Invested.part_kind(), PartKind::Invested);
    }

    #[test]
    fn a_share_is_between_zero_and_one() {
        use rust_decimal::dec;
        assert!(Share::new(dec!(-0.01)).is_err());
        assert!(Share::new(dec!(1.01)).is_err());
        assert!(Share::new(dec!(0)).is_ok());
        assert!(Share::new(dec!(1)).is_ok());
    }
}
