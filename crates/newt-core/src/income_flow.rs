//! The money-flow diagrams (spec 036, "The diagrams"): one year's lines as
//! boxes joined by bands whose width is the amount.

use std::collections::BTreeMap;

use rust_decimal::{Decimal, RoundingStrategy};

use crate::ids::IncomeCategoryId;
use crate::income_lines::{Category, CategoryType, CountsAs, Direction};

/// What a box or band is, which picks its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FlowTone {
    Source,
    Deductions,
    Saving,
    Spending,
    /// What balances a diagram, and money that left an income category.
    Balance,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowBox {
    /// Unique within its diagram, unlike the name.
    pub id: String,
    pub name: String,
    /// From the left, starting at 0.
    pub column: u32,
    pub tone: FlowTone,
    pub value: Decimal,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowBand {
    pub from: String,
    pub to: String,
    pub tone: FlowTone,
    pub value: Decimal,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Flow {
    /// In the order they stack within a column.
    pub boxes: Vec<FlowBox>,
    /// In the same order as the boxes they lead to or from.
    pub bands: Vec<FlowBand>,
}

impl Flow {
    fn push(&mut self, id: &str, name: &str, column: u32, tone: FlowTone, value: Decimal) {
        self.boxes.push(FlowBox {
            id: id.to_string(),
            name: name.to_string(),
            column,
            tone,
            value,
        });
    }

    fn join(&mut self, from: &str, to: &str, tone: FlowTone, value: Decimal) {
        self.bands.push(FlowBand {
            from: from.to_string(),
            to: to.to_string(),
            tone,
            value,
        });
    }
}

/// Each category's amounts added into one, to the cent. Those that net to zero
/// are left out. The order is that of `categories`.
fn netted<'a>(
    categories: &'a [Category],
    amounts: &[(IncomeCategoryId, Decimal)],
    wanted: impl Fn(CategoryType) -> bool,
) -> Vec<(&'a Category, Decimal)> {
    let mut sums: BTreeMap<IncomeCategoryId, Decimal> = BTreeMap::new();
    for &(id, amount) in amounts {
        let sum = sums.entry(id).or_default();
        *sum = sum.saturating_add(amount);
    }
    categories
        .iter()
        .filter(|c| wanted(c.kind))
        .filter_map(|c| {
            let sum = sums
                .get(&c.id)?
                .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
            (!sum.is_zero()).then_some((c, sum))
        })
        .collect()
}

fn total(values: impl IntoIterator<Item = Decimal>) -> Decimal {
    values
        .into_iter()
        .fold(Decimal::ZERO, |a, b| a.saturating_add(b))
}

/// A source's name: money back from a category money usually goes out to says so.
fn source_name(category: &Category) -> String {
    match category.direction {
        Direction::Out => format!("{} (money back)", category.name),
        Direction::In => category.name.clone(),
    }
}

/// What came in less what went out, without rental; `None` when there is
/// nothing to draw.
pub fn left_over(
    categories: &[Category],
    amounts: &[(IncomeCategoryId, Decimal)],
) -> Option<Decimal> {
    let found = netted(categories, amounts, |kind| kind != CategoryType::Rental);
    (!found.is_empty()).then(|| total(found.iter().map(|f| f.1)))
}

const BANK: &str = "Change in bank balance";
const SMALL: &str = "Small differences";

/// Everything but rental: sources, Income, the three groups and their
/// categories. `amounts` are signed, money in positive, in one currency.
/// `bank` is how much of what is left over the bank balances account for
/// (negative when money was taken from them); the rest is then small
/// differences. `None` when there is nothing to draw.
pub fn main_flow(
    categories: &[Category],
    amounts: &[(IncomeCategoryId, Decimal)],
    bank: Option<Decimal>,
) -> Option<Flow> {
    let found = netted(categories, amounts, |kind| kind != CategoryType::Rental);
    if found.is_empty() {
        return None;
    }
    let came_in = total(found.iter().map(|f| f.1).filter(|v| v.is_sign_positive()));
    let went_out = -total(found.iter().map(|f| f.1).filter(|v| v.is_sign_negative()));
    let left = came_in - went_out;
    // What balances the diagram: positive parts end it, negative ones feed it.
    let balance: Vec<(&str, &str, Decimal)> = match bank {
        Some(bank) => {
            let bank = bank.round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero);
            vec![("bank", BANK, bank), ("small", SMALL, left - bank)]
        }
        None if left < Decimal::ZERO => vec![("short", "From savings", left)],
        None => vec![("left", "Left over", left)],
    };
    let hub = came_in + total(balance.iter().filter(|b| b.2 < Decimal::ZERO).map(|b| -b.2));
    let mut flow = Flow::default();

    for &(c, value) in found.iter().filter(|f| f.1 > Decimal::ZERO) {
        let id = c.id.to_string();
        flow.push(&id, &source_name(c), 0, FlowTone::Source, value);
        flow.join(&id, "income", FlowTone::Source, value);
    }
    for &(id, name, value) in balance.iter().filter(|b| b.2 < Decimal::ZERO) {
        flow.push(id, name, 0, FlowTone::Balance, -value);
        flow.join(id, "income", FlowTone::Balance, -value);
    }
    flow.push("income", "Income", 1, FlowTone::Source, hub);

    for (kind, id, name, tone) in [
        (
            CategoryType::Deductions,
            "deductions",
            "Deductions",
            FlowTone::Deductions,
        ),
        (CategoryType::Saving, "saving", "Saving", FlowTone::Saving),
        (
            CategoryType::Spending,
            "spending",
            "Spending",
            FlowTone::Spending,
        ),
    ] {
        let out: Vec<(&Category, Decimal)> = found
            .iter()
            .filter(|(c, v)| c.kind == kind && *v < Decimal::ZERO)
            .map(|&(c, v)| (c, -v))
            .collect();
        if out.is_empty() {
            continue;
        }
        let sum = total(out.iter().map(|o| o.1));
        flow.push(id, name, 2, tone, sum);
        flow.join("income", id, tone, sum);
        for (c, value) in out {
            let child = c.id.to_string();
            flow.push(&child, &c.name, 3, tone, value);
            flow.join(id, &child, tone, value);
        }
    }
    // An income category that nets out hangs straight off Income.
    for &(c, value) in found
        .iter()
        .filter(|(c, v)| c.kind == CategoryType::Income && *v < Decimal::ZERO)
    {
        let id = c.id.to_string();
        flow.push(&id, &c.name, 2, FlowTone::Balance, -value);
        flow.join("income", &id, FlowTone::Balance, -value);
    }
    for &(id, name, value) in balance.iter().filter(|b| b.2 > Decimal::ZERO) {
        flow.push(id, name, 2, FlowTone::Balance, value);
        flow.join("income", id, FlowTone::Balance, value);
    }
    Some(flow)
}

/// Rental alone: what came in, Rental income, and where it went. `None` when
/// there is nothing to draw.
pub fn rental_flow(
    categories: &[Category],
    amounts: &[(IncomeCategoryId, Decimal)],
) -> Option<Flow> {
    let found = netted(categories, amounts, |kind| kind == CategoryType::Rental);
    if found.is_empty() {
        return None;
    }
    let came_in = total(found.iter().map(|f| f.1).filter(|v| v.is_sign_positive()));
    let went_out = -total(found.iter().map(|f| f.1).filter(|v| v.is_sign_negative()));
    let hub = came_in.max(went_out);
    let mut flow = Flow::default();

    for &(c, value) in found.iter().filter(|f| f.1 > Decimal::ZERO) {
        let id = c.id.to_string();
        flow.push(&id, &source_name(c), 0, FlowTone::Source, value);
        flow.join(&id, "rental", FlowTone::Source, value);
    }
    if went_out > came_in {
        let short = went_out - came_in;
        flow.push("short", "Shortfall", 0, FlowTone::Balance, short);
        flow.join("short", "rental", FlowTone::Balance, short);
    }
    flow.push("rental", "Rental income", 1, FlowTone::Source, hub);

    for &(c, value) in found.iter().filter(|f| f.1 < Decimal::ZERO) {
        // Costs and tax are red; anything else, such as a prepayment, is kept.
        let tone = match c.counts_as {
            CountsAs::RentalCost | CountsAs::RentalTax => FlowTone::Deductions,
            _ => FlowTone::Saving,
        };
        let id = c.id.to_string();
        flow.push(&id, &c.name, 2, tone, -value);
        flow.join("rental", &id, tone, -value);
    }
    if came_in > went_out {
        let left = came_in - went_out;
        flow.push("left", "Cash", 2, FlowTone::Balance, left);
        flow.join("rental", "left", FlowTone::Balance, left);
    }
    Some(flow)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn category(name: &str, kind: CategoryType, direction: Direction) -> Category {
        Category {
            id: IncomeCategoryId::new(),
            name: name.to_string(),
            kind,
            counts_as: CountsAs::Nothing,
            direction,
            sort_order: 0,
        }
    }

    fn dec(value: i64) -> Decimal {
        Decimal::from(value)
    }

    /// Every box's inflow equals its outflow, or it is an end box.
    fn balances(flow: &Flow) {
        for b in &flow.boxes {
            let into = total(flow.bands.iter().filter(|x| x.to == b.id).map(|x| x.value));
            let out = total(
                flow.bands
                    .iter()
                    .filter(|x| x.from == b.id)
                    .map(|x| x.value),
            );
            for side in [into, out] {
                assert!(
                    side.is_zero() || side == b.value,
                    "{}: {into} {out}",
                    b.name
                );
            }
            assert!(!into.is_zero() || !out.is_zero(), "{} is alone", b.name);
        }
    }

    fn shape(flow: &Flow) -> Vec<(u32, &str, Decimal)> {
        flow.boxes
            .iter()
            .map(|b| (b.column, b.name.as_str(), b.value))
            .collect()
    }

    #[test]
    fn nets_categories_and_leaves_the_rest_over() {
        use CategoryType::{Deductions, Income, Saving, Spending};
        use Direction::{In, Out};
        let all = [
            category("Salary", Income, In),
            category("Trades", Income, In),
            category("Income tax", Deductions, Out),
            category("Investments", Saving, Out),
            category("Food", Spending, Out),
            category("Gifts", Spending, Out),
        ];
        let lines = [
            (all[0].id, dec(1000)),
            (all[1].id, dec(-50)),
            (all[2].id, dec(-300)),
            (all[2].id, dec(100)),
            (all[3].id, dec(-200)),
            (all[4].id, dec(40)),
            (all[5].id, dec(-10)),
            (all[5].id, dec(10)),
        ];
        let flow = main_flow(&all, &lines, None).unwrap();
        balances(&flow);
        assert_eq!(
            shape(&flow),
            vec![
                (0, "Salary", dec(1000)),
                (0, "Food (money back)", dec(40)),
                (1, "Income", dec(1040)),
                (2, "Deductions", dec(200)),
                (3, "Income tax", dec(200)),
                (2, "Saving", dec(200)),
                (3, "Investments", dec(200)),
                (2, "Trades", dec(50)),
                (2, "Left over", dec(590)),
            ]
        );
    }

    #[test]
    fn spending_more_than_came_in_is_supplied_from_savings() {
        let all = [
            category("Salary", CategoryType::Income, Direction::In),
            category("Food", CategoryType::Spending, Direction::Out),
        ];
        let flow = main_flow(&all, &[(all[0].id, dec(100)), (all[1].id, dec(-130))], None).unwrap();
        balances(&flow);
        assert_eq!(shape(&flow)[1], (0, "From savings", dec(30)));
        assert_eq!(shape(&flow)[2], (1, "Income", dec(130)));
        assert!(!flow.boxes.iter().any(|b| b.name == "Left over"));
    }

    #[test]
    fn the_bank_change_takes_the_place_of_what_is_left_over() {
        let all = [
            category("Salary", CategoryType::Income, Direction::In),
            category("Food", CategoryType::Spending, Direction::Out),
        ];
        let lines = [(all[0].id, dec(1000)), (all[1].id, dec(-400))];
        let ends = |bank: i64| {
            let flow = main_flow(&all, &lines, Some(dec(bank))).unwrap();
            balances(&flow);
            shape(&flow)
                .into_iter()
                .filter(|b| b.1 == BANK || b.1 == SMALL)
                .map(|(column, name, value)| (column, name.to_string(), value))
                .collect::<Vec<_>>()
        };
        let bank = |column, value| (column, BANK.to_string(), dec(value));
        let small = |column, value| (column, SMALL.to_string(), dec(value));
        assert_eq!(ends(500), vec![bank(2, 500), small(2, 100)]);
        assert_eq!(ends(600), vec![bank(2, 600)]);
        // More in the bank than is left over: the difference feeds Income.
        assert_eq!(ends(700), vec![small(0, 100), bank(2, 700)]);
        // The bank fell: it feeds Income, and more is unexplained.
        assert_eq!(ends(-50), vec![bank(0, 50), small(2, 650)]);
        assert_eq!(ends(0), vec![small(2, 600)]);
    }

    #[test]
    fn rental_is_drawn_apart_with_cash_or_a_shortfall() {
        let mut all = [
            category("Rent", CategoryType::Rental, Direction::In),
            category("Repairs", CategoryType::Rental, Direction::Out),
            category("Prepayment", CategoryType::Rental, Direction::Out),
        ];
        all[1].counts_as = CountsAs::RentalCost;
        let mut lines = vec![
            (all[0].id, dec(100)),
            (all[1].id, dec(-30)),
            (all[2].id, dec(-20)),
        ];
        assert_eq!(main_flow(&all, &lines, None), None);
        let flow = rental_flow(&all, &lines).unwrap();
        balances(&flow);
        assert_eq!(
            shape(&flow),
            vec![
                (0, "Rent", dec(100)),
                (1, "Rental income", dec(100)),
                (2, "Repairs", dec(30)),
                (2, "Prepayment", dec(20)),
                (2, "Cash", dec(50)),
            ]
        );
        assert_eq!(flow.boxes[2].tone, FlowTone::Deductions);
        assert_eq!(flow.boxes[3].tone, FlowTone::Saving);

        lines.push((all[1].id, dec(-90)));
        let flow = rental_flow(&all, &lines).unwrap();
        balances(&flow);
        assert_eq!(shape(&flow)[1], (0, "Shortfall", dec(40)));
    }

    #[test]
    fn nothing_to_draw_is_no_diagram() {
        let all = [category("Food", CategoryType::Spending, Direction::Out)];
        assert_eq!(main_flow(&all, &[], None), None);
        assert_eq!(
            main_flow(&all, &[(all[0].id, dec(5)), (all[0].id, dec(-5))], None),
            None
        );
        assert_eq!(rental_flow(&all, &[(all[0].id, dec(5))]), None);
    }
}
