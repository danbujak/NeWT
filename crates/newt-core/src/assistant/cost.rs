//! The rough cost of a chat billed per use (spec 039), from the token counts
//! the API reports and the list prices of 2026-12-26. All amounts are US
//! dollars.

use rust_decimal::{Decimal, RoundingStrategy};

/// The tokens one model used for one request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tokens {
    /// Input not counting the cached tokens.
    pub input: u64,
    pub output: u64,
    pub cache_write: u64,
    pub cache_read: u64,
}

/// US dollars per million tokens: input, cache write, cache read, output.
struct Price {
    input: Decimal,
    cache_write: Decimal,
    cache_read: Decimal,
    output: Decimal,
}

/// A price given in thousandths of a dollar.
fn price(input: i64, cache_write: i64, cache_read: i64, output: i64) -> Price {
    let dollars = |thousandths| Decimal::new(thousandths, 3);
    Price {
        input: dollars(input),
        cache_write: dollars(cache_write),
        cache_read: dollars(cache_read),
        output: dollars(output),
    }
}

/// Above this prompt size Haiku costs more.
const HAIKU_TIER: u64 = 100_000;

/// Whether `answered` is the model `id`, with or without a date suffix.
fn is(answered: &str, id: &str) -> bool {
    answered
        .strip_prefix(id)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with("-20"))
}

fn price_of(model: &str, prompt: u64) -> Option<Price> {
    Some(if is(model, "claude-opus-5-6") {
        price(4_000, 5_000, 200, 20_000)
    } else if is(model, "claude-sonnet-5-6") {
        price(2_000, 2_500, 100, 10_000)
    } else if is(model, "claude-haiku-5-5") {
        if prompt > HAIKU_TIER {
            price(500, 625, 50, 2_500)
        } else {
            price(100, 125, 10, 500)
        }
    } else if is(model, "claude-opus-4-8") || is(model, "claude-opus-4-7") {
        price(5_000, 6_250, 500, 25_000)
    } else if is(model, "claude-sonnet-5") {
        price(2_000, 2_500, 200, 10_000)
    } else {
        return None;
    })
}

/// What one request cost. `answered` is the model that replied; one that isn't
/// in the table is priced as `chosen`.
pub fn request_cost(chosen: &str, answered: &str, tokens: Tokens) -> Decimal {
    let prompt = tokens
        .input
        .saturating_add(tokens.cache_write)
        .saturating_add(tokens.cache_read);
    let Some(price) = price_of(answered, prompt).or_else(|| price_of(chosen, prompt)) else {
        return Decimal::ZERO;
    };
    let part = |count: u64, per_million: Decimal| Decimal::from(count) * per_million;
    (part(tokens.input, price.input)
        + part(tokens.cache_write, price.cache_write)
        + part(tokens.cache_read, price.cache_read)
        + part(tokens.output, price.output))
        / Decimal::from(1_000_000)
}

/// The line the pane's header shows for a chat that has cost `total`.
pub fn about_usd(total: Decimal) -> String {
    let cents = total.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
    if total < Decimal::new(1, 2) {
        "Under US$0.01".to_string()
    } else {
        format!("About US${cents:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(input: u64, output: u64, cache_write: u64, cache_read: u64) -> Tokens {
        Tokens {
            input,
            output,
            cache_write,
            cache_read,
        }
    }

    fn cost(model: &str, t: Tokens) -> String {
        request_cost(model, model, t).normalize().to_string()
    }

    #[test]
    fn each_model_is_priced_by_hand() {
        // A million of each kind, so the sum is the four prices added.
        let each = tokens(1_000_000, 1_000_000, 1_000_000, 1_000_000);
        assert_eq!(cost("claude-opus-5-6", each), "29.2");
        assert_eq!(cost("claude-sonnet-5-6", each), "14.6");
        assert_eq!(cost("claude-opus-4-8", each), "36.75");
        assert_eq!(cost("claude-opus-4-7", each), "36.75");
        assert_eq!(cost("claude-sonnet-5", each), "14.7");
        // 2,000 in and 500 out: 2,000 x 4 + 500 x 20 = 18,000 per million.
        assert_eq!(cost("claude-opus-5-6", tokens(2_000, 500, 0, 0)), "0.018");
    }

    #[test]
    fn haiku_costs_more_above_100k_of_prompt() {
        // 100,000 x 0.10 + 1,000 x 0.50 = 10,500 per million.
        let at = tokens(40_000, 1_000, 30_000, 30_000);
        // 40,000 x 0.10 + 30,000 x 0.125 + 30,000 x 0.01 + 1,000 x 0.50.
        assert_eq!(cost("claude-haiku-5-5", at), "0.00855");
        let over = tokens(40_001, 1_000, 30_000, 30_000);
        // 40,001 x 0.50 + 30,000 x 0.625 + 30,000 x 0.05 + 1,000 x 2.50.
        assert_eq!(cost("claude-haiku-5-5", over), "0.0427505");
    }

    #[test]
    fn a_fallback_is_priced_as_the_model_that_answered() {
        let t = tokens(1_000_000, 0, 0, 0);
        let fallback = request_cost("claude-opus-5-6", "claude-opus-4-8", t);
        assert_eq!(fallback, Decimal::from(5));
        // A model that isn't in the table is priced as the chosen one, and a
        // date suffix doesn't hide a model.
        let unknown = request_cost("claude-sonnet-5-6", "claude-new-9", t);
        assert_eq!(unknown, Decimal::from(2));
        let dated = request_cost("claude-opus-5-6", "claude-sonnet-5-20260101", t);
        assert_eq!(dated, Decimal::from(2));
    }

    #[test]
    fn the_header_line_is_rounded_to_a_cent() {
        assert_eq!(about_usd(Decimal::ZERO), "Under US$0.01");
        assert_eq!(about_usd(Decimal::new(9_999, 6)), "Under US$0.01");
        assert_eq!(about_usd(Decimal::new(1, 2)), "About US$0.01");
        assert_eq!(about_usd(Decimal::new(35, 3)), "About US$0.04");
        assert_eq!(about_usd(Decimal::new(2, 0)), "About US$2.00");
    }
}
