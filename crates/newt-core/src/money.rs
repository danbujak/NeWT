//! Exact amounts of money and the values that go with them.
//!
//! Every type here checks its value when it is built, so a `Currency`,
//! `Money` or `Ownership` that exists is always valid. Amounts are
//! `rust_decimal::Decimal`, never floating point.

use std::fmt;
use std::ops::{Add, Neg, Sub};
use std::str::FromStr;

use rust_decimal::Decimal;

use crate::error::{Error, Result};

/// The ISO 4217 currency codes NeWT accepts (active codes, 2026).
const ISO_4217: &[&str] = &[
    "AED", "AFN", "ALL", "AMD", "AOA", "ARS", "AUD", "AWG", "AZN", "BAM", "BBD", "BDT", "BGN",
    "BHD", "BIF", "BMD", "BND", "BOB", "BRL", "BSD", "BTN", "BWP", "BYN", "BZD", "CAD", "CDF",
    "CHF", "CLP", "CNY", "COP", "CRC", "CUP", "CVE", "CZK", "DJF", "DKK", "DOP", "DZD", "EGP",
    "ERN", "ETB", "EUR", "FJD", "FKP", "GBP", "GEL", "GHS", "GIP", "GMD", "GNF", "GTQ", "GYD",
    "HKD", "HNL", "HTG", "HUF", "IDR", "ILS", "INR", "IQD", "IRR", "ISK", "JMD", "JOD", "JPY",
    "KES", "KGS", "KHR", "KMF", "KPW", "KRW", "KWD", "KYD", "KZT", "LAK", "LBP", "LKR", "LRD",
    "LSL", "LYD", "MAD", "MDL", "MGA", "MKD", "MMK", "MNT", "MOP", "MRU", "MUR", "MVR", "MWK",
    "MXN", "MYR", "MZN", "NAD", "NGN", "NIO", "NOK", "NPR", "NZD", "OMR", "PAB", "PEN", "PGK",
    "PHP", "PKR", "PLN", "PYG", "QAR", "RON", "RSD", "RUB", "RWF", "SAR", "SBD", "SCR", "SDG",
    "SEK", "SGD", "SHP", "SLE", "SOS", "SRD", "SSP", "STN", "SVC", "SYP", "SZL", "THB", "TJS",
    "TMT", "TND", "TOP", "TRY", "TTD", "TWD", "TZS", "UAH", "UGX", "USD", "UYU", "UZS", "VED",
    "VES", "VND", "VUV", "WST", "XAF", "XCD", "XCG", "XOF", "XPF", "YER", "ZAR", "ZMW", "ZWG",
];

/// A currency, as a three-letter ISO 4217 code such as `CAD` or `USD`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Currency([u8; 3]);

impl Currency {
    /// Canadian dollar.
    pub const CAD: Currency = Currency(*b"CAD");
    /// US dollar.
    pub const USD: Currency = Currency(*b"USD");

    /// Checks `code` against the ISO 4217 list. It must be three uppercase letters.
    pub fn new(code: &str) -> Result<Self> {
        let bytes = code.as_bytes();
        if bytes.len() == 3 && bytes.iter().all(u8::is_ascii_uppercase) && ISO_4217.contains(&code)
        {
            Ok(Currency([bytes[0], bytes[1], bytes[2]]))
        } else {
            Err(Error::invalid(
                "currency",
                format!("\"{code}\" is not an ISO 4217 currency code such as CAD or USD"),
            ))
        }
    }

    /// The three-letter code.
    pub fn code(&self) -> &str {
        // Only ever built from ASCII letters, so this cannot fail.
        std::str::from_utf8(&self.0).unwrap_or("???")
    }
}

impl FromStr for Currency {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Currency::new(s)
    }
}

impl fmt::Display for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.code())
    }
}

impl fmt::Debug for Currency {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Currency({})", self.code())
    }
}

/// An exact amount in one currency.
///
/// Adding or subtracting two amounts in different currencies is an error, never
/// a silent sum: use [`Money::checked_add`], or the `+` operator only where
/// both sides are known to share a currency (it panics otherwise, which is a
/// bug in the caller).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Money {
    pub amount: Decimal,
    pub currency: Currency,
}

impl Money {
    pub fn new(amount: Decimal, currency: Currency) -> Self {
        Money { amount, currency }
    }

    /// Zero in `currency`.
    pub fn zero(currency: Currency) -> Self {
        Money::new(Decimal::ZERO, currency)
    }

    /// Adds two amounts, or fails if their currencies differ.
    pub fn checked_add(self, other: Money) -> Result<Money> {
        self.same_currency(other)?;
        Ok(Money::new(self.amount + other.amount, self.currency))
    }

    /// Subtracts `other`, or fails if the currencies differ.
    pub fn checked_sub(self, other: Money) -> Result<Money> {
        self.same_currency(other)?;
        Ok(Money::new(self.amount - other.amount, self.currency))
    }

    /// Multiplies the amount by a plain number, for example an ownership share.
    pub fn times(self, factor: Decimal) -> Money {
        Money::new(self.amount * factor, self.currency)
    }

    fn same_currency(self, other: Money) -> Result<()> {
        if self.currency == other.currency {
            Ok(())
        } else {
            Err(Error::CurrencyMismatch {
                left: self.currency,
                right: other.currency,
            })
        }
    }
}

impl Add for Money {
    type Output = Money;
    /// Panics if the currencies differ. Use [`Money::checked_add`] when they might.
    fn add(self, other: Money) -> Money {
        match self.checked_add(other) {
            Ok(sum) => sum,
            Err(_) => panic!(
                "added {} to {}: use checked_add for amounts that may differ in currency",
                other.currency, self.currency
            ),
        }
    }
}

impl Sub for Money {
    type Output = Money;
    /// Panics if the currencies differ. Use [`Money::checked_sub`] when they might.
    fn sub(self, other: Money) -> Money {
        match self.checked_sub(other) {
            Ok(diff) => diff,
            Err(_) => panic!(
                "subtracted {} from {}: use checked_sub for amounts that may differ in currency",
                other.currency, self.currency
            ),
        }
    }
}

impl Neg for Money {
    type Output = Money;
    fn neg(self) -> Money {
        Money::new(-self.amount, self.currency)
    }
}

impl fmt::Display for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.currency, self.amount)
    }
}

impl fmt::Debug for Money {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Money({} {})", self.currency, self.amount)
    }
}

/// The share of an entry that is yours: more than 0 and at most 1.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Ownership(Decimal);

impl Ownership {
    /// Fully yours.
    pub const FULL: Ownership = Ownership(Decimal::ONE);

    pub fn new(value: Decimal) -> Result<Self> {
        if value > Decimal::ZERO && value <= Decimal::ONE {
            Ok(Ownership(value))
        } else {
            Err(Error::invalid(
                "ownership",
                format!("{value} must be more than 0 and at most 1"),
            ))
        }
    }

    pub fn value(&self) -> Decimal {
        self.0
    }
}

impl Default for Ownership {
    fn default() -> Self {
        Ownership::FULL
    }
}

impl FromStr for Ownership {
    type Err = Error;
    fn from_str(s: &str) -> Result<Self> {
        Ownership::new(parse_decimal("ownership", s)?)
    }
}

impl fmt::Display for Ownership {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Parses an exact decimal such as `"1250.40"`, naming `field` in the error.
/// Only digits, one optional leading minus and a decimal point are accepted:
/// no spaces, separators or exponents.
pub fn parse_decimal(field: &'static str, text: &str) -> Result<Decimal> {
    let plain = text
        .chars()
        .all(|c| c.is_ascii_digit() || c == '.' || c == '-');
    plain
        .then(|| Decimal::from_str_exact(text).ok())
        .flatten()
        .ok_or_else(|| Error::invalid(field, format!("\"{text}\" is not a decimal number")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal::dec;

    #[test]
    fn currency_accepts_iso_codes_only() {
        assert_eq!(Currency::new("CAD").unwrap(), Currency::CAD);
        assert_eq!(Currency::new("EUR").unwrap().code(), "EUR");
        for bad in ["cad", "CA", "CADD", "XYZ", "", "C$D", "ÉUR"] {
            assert!(Currency::new(bad).is_err(), "{bad} should be rejected");
        }
    }

    #[test]
    fn money_refuses_to_add_different_currencies() {
        let cad = Money::new(dec!(10.00), Currency::CAD);
        let usd = Money::new(dec!(5.00), Currency::USD);
        assert!(matches!(
            cad.checked_add(usd),
            Err(Error::CurrencyMismatch { .. })
        ));
        assert!(cad.checked_sub(usd).is_err());
        assert_eq!(
            cad.checked_add(cad).unwrap(),
            Money::new(dec!(20.00), Currency::CAD)
        );
    }

    #[test]
    #[should_panic(expected = "checked_add")]
    fn money_plus_operator_panics_on_mixed_currencies() {
        let _ = Money::new(dec!(1), Currency::CAD) + Money::new(dec!(1), Currency::USD);
    }

    #[test]
    fn money_math_is_exact() {
        let a = Money::new(dec!(0.10), Currency::CAD);
        let b = Money::new(dec!(0.20), Currency::CAD);
        assert_eq!((a + b).amount, dec!(0.30));
        assert_eq!((-a).amount, dec!(-0.10));
        assert_eq!((b - a).amount, dec!(0.10));
        assert_eq!(b.times(dec!(0.5)).amount, dec!(0.100));
    }

    #[test]
    fn ownership_is_more_than_zero_and_at_most_one() {
        assert!(Ownership::new(dec!(1)).is_ok());
        assert!(Ownership::new(dec!(0.5)).is_ok());
        assert!(Ownership::new(dec!(0.0001)).is_ok());
        assert!(Ownership::new(dec!(0)).is_err());
        assert!(Ownership::new(dec!(-0.5)).is_err());
        assert!(Ownership::new(dec!(1.01)).is_err());
        assert_eq!("0.5".parse::<Ownership>().unwrap().value(), dec!(0.5));
        assert!("half".parse::<Ownership>().is_err());
    }

    #[test]
    fn decimals_parse_strictly() {
        assert_eq!(parse_decimal("amount", "-12.50").unwrap(), dec!(-12.50));
        assert_eq!(
            parse_decimal("amount", "1250.40").unwrap().to_string(),
            "1250.40"
        );
        for bad in [" 1", "1 ", "1_000", "1e3", "1,000", "", "+1"] {
            assert!(parse_decimal("amount", bad).is_err(), "{bad:?}");
        }
    }
}
