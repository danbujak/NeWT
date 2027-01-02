//! Made-up history and round numbers.

use super::*;

fn d(text: &str) -> Decimal {
    text.parse().unwrap()
}

fn year(n: i32, stocks: &str) -> Year {
    Year {
        year: n,
        stocks: d(stocks),
        bonds: d("0"),
        bills: d("0"),
        gold: d("0"),
        homes: d("0"),
        inflation: d("0"),
    }
}

/// Made-up years from 2001, one per stock return.
fn years(stocks: &[&str]) -> Vec<Year> {
    (2001..).zip(stocks).map(|(n, s)| year(n, s)).collect()
}

fn all_stocks() -> Mix {
    Mix {
        shares: vec![(Behaviour::UsStocks, Decimal::ONE)],
        ..Mix::default()
    }
}

/// Age 60, retiring now, money to last to 65, 100,000 saved, 10,000 a year.
fn plan() -> Inputs {
    Inputs {
        age: 60,
        retire_age: 60,
        last_age: 65,
        savings: d("100000"),
        saving: d("0"),
        must: d("10000"),
        nice: d("0"),
        tax_rate: d("0"),
        taxed_share: d("1"),
        inflation: d("0"),
        pensions: Vec::new(),
        cut: None,
        mix: all_stocks(),
    }
}

fn path(inputs: &Inputs, returns: &[&str]) -> Path {
    walk(
        inputs,
        &inputs.draws(),
        inputs.age,
        inputs.savings,
        returns.iter().map(|r| d(r)),
        inputs.cut,
    )
}

#[test]
fn a_year_saves_then_grows_and_later_draws_then_grows() {
    let inputs = Inputs {
        retire_age: 61,
        last_age: 63,
        saving: d("20000"),
        ..plan()
    };
    let p = path(&inputs, &["0.1", "-0.5"]);
    // (100,000 + 20,000) × 1.1, then (132,000 − 10,000) × 0.5.
    assert_eq!(p.savings, [d("100000"), d("132000"), d("61000")]);
    assert_eq!(p.out_at, None);
}

#[test]
fn the_money_runs_out_in_the_year_the_draw_takes_it_all() {
    let inputs = Inputs {
        savings: d("20000"),
        ..plan()
    };
    let p = path(&inputs, &["0", "0", "0", "0", "0"]);
    assert_eq!(p.out_at, Some(61));
    assert_eq!(p.left(), d("0"));
    assert_eq!(p.savings.len(), 6);
}

#[test]
fn nice_to_have_is_cut_while_well_below_the_high() {
    let inputs = Inputs {
        nice: d("10000"),
        cut: Some(Cut {
            by: d("0.5"),
            below: d("0.2"),
        }),
        ..plan()
    };
    // 100,000 → draw 20,000 → ×0.75 = 60,000: 40% down, so cut, draw 15,000
    // → ×1 = 45,000, still cut → ×3 = 90,000: 10% down, full again, then
    // 70,000: 30% below the 100,000 high, cut once more.
    let p = path(&inputs, &["-0.25", "0", "2", "0", "0"]);
    assert_eq!(
        p.savings[..5],
        [d("100000"), d("60000"), d("45000"), d("90000"), d("70000")]
    );
    assert_eq!((p.cut_years, p.longest_cut), (3, 2));
}

#[test]
fn tax_raises_the_draw_and_pensions_lower_it_by_their_after_tax_amount() {
    let inputs = Inputs {
        tax_rate: d("0.25"),
        taxed_share: d("0.8"),
        inflation: d("0.25"),
        pensions: vec![
            Pension {
                amount: d("4000"),
                start_age: 61,
                end_age: Some(63),
                indexed: true,
            },
            Pension {
                amount: d("5000"),
                start_age: 62,
                end_age: None,
                indexed: false,
            },
        ],
        ..plan()
    };
    // 10,000 ÷ (1 − 0.25 × 0.8) = 12,500.
    assert_eq!(inputs.draw(60, d("10000")), d("12500"));
    // At 61 the pension is 3,000 after tax: 7,000 ÷ 0.8.
    assert_eq!(inputs.draw(61, d("10000")), d("8750"));
    // The fixed one is 5,000 ÷ 1.25² = 3,200 at 62.
    assert_eq!(inputs.pensions_at(62), d("7200"));
    assert_eq!(inputs.pensions_at(63), d("2560"));
    // Never below zero.
    assert_eq!(inputs.draw(62, d("1000")), d("0"));
}

#[test]
fn a_pension_that_covers_the_spending_leaves_savings_alone() {
    let inputs = Inputs {
        tax_rate: d("0.25"),
        pensions: vec![Pension {
            amount: d("16000"),
            start_age: 60,
            end_age: None,
            indexed: true,
        }],
        nice: d("2000"),
        cut: Some(Cut {
            by: d("0.5"),
            below: d("0.2"),
        }),
        ..plan()
    };
    // 12,000 after tax covers 10,000 and 2,000, so nothing is drawn, and a
    // fall brings no cut years: there is nothing to cut.
    assert_eq!(inputs.draw(60, d("12000")), d("0"));
    let p = path(&inputs, &["-0.5", "0", "0", "0", "0"]);
    assert_eq!((p.cut_years, p.longest_cut), (0, 0));
}

#[test]
fn drawing_down_before_retiring_can_run_out() {
    let inputs = Inputs {
        retire_age: 64,
        savings: d("25000"),
        saving: d("-10000"),
        ..plan()
    };
    let p = path(&inputs, &["0", "0", "0", "0", "0"]);
    assert_eq!(p.out_at, Some(62));
    assert_eq!(p.savings[3..], [d("0"), d("0"), d("0")]);
}

#[test]
fn a_mix_takes_one_year_for_every_class_less_inflation() {
    let history = [
        Year {
            bonds: d("0.05"),
            homes: d("0.02"),
            inflation: d("0.25"),
            ..year(2001, "0.5")
        },
        year(2002, "-0.25"),
    ];
    let mix = Mix {
        shares: vec![
            (Behaviour::UsStocks, d("0.5")),
            (Behaviour::HomeAndRent, d("0.5")),
        ],
        rent: d("0.03"),
        lower: d("0.01"),
    };
    // (0.25 + 0.025) is 27.5% nominal: 1.275 ÷ 1.25 − 1 − 0.01.
    assert_eq!(mix.returns(&history), [d("0.01"), d("-0.12")]);
    // Swings are half as large again around the mean of 12.5%.
    let swings = Mix {
        shares: vec![(Behaviour::BiggerSwings, Decimal::ONE)],
        ..Mix::default()
    };
    assert_eq!(swings.returns(&history)[1], d("-0.4375"));
}

#[test]
fn past_markets_try_every_start_with_enough_years_and_rank_them() {
    // Seven years, five needed: 2001, 2002 and 2003 can start.
    let history = years(&["-0.5", "-0.5", "0", "0", "0", "0", "0.5"]);
    let inputs = Inputs {
        must: d("22000"),
        ..plan()
    };
    let returns = inputs.mix.returns(&history);
    let result = past(&inputs, &history, &returns, d("100000"));
    let order: Vec<(i32, Option<u32>)> = result
        .runs
        .iter()
        .map(|r| (r.year, r.path.out_at))
        .collect();
    assert_eq!(
        order,
        [(2001, Some(62)), (2002, Some(62)), (2003, Some(64))]
    );
    assert_eq!((result.years, result.lasted), (5, 0));
    assert_eq!(result.worst().unwrap().year, 2001);
    assert_eq!(result.best().unwrap().year, 2003);

    let recent = picked_year(&inputs, &history, 2006, d("100000")).unwrap();
    assert_eq!((recent.year, recent.covered), (2006, 2));
    assert_eq!(recent.path.savings.len(), 3);
    assert_eq!(picked_year(&inputs, &history, 1990, d("1")), None);
}

#[test]
fn random_markets_give_the_same_answer_for_the_same_inputs() {
    let history = years(&["0.2", "-0.3", "0.1", "0.05", "-0.1", "0.3", "0"]);
    let inputs = Inputs {
        age: 50,
        retire_age: 55,
        last_age: 90,
        saving: d("5000"),
        must: d("6000"),
        nice: d("3000"),
        cut: Some(Cut {
            by: d("0.5"),
            below: d("0.2"),
        }),
        ..plan()
    };
    let first = simulate(&inputs, &history, 200).unwrap();
    assert_eq!(first, simulate(&inputs, &history, 200).unwrap());
    let r = &first.random;
    assert!(r.chance > d("0") && r.chance < d("1"), "{}", r.chance);
    assert!(r.chance >= r.chance_without_cuts);
    assert_eq!(r.bands.len(), 41);
    assert!(
        r.bands
            .iter()
            .all(|b| b.bad <= b.typical && b.typical <= b.good)
    );
    assert_eq!(r.at_retirement, r.bands[5].typical);
}

#[test]
fn a_block_is_five_years_in_a_row_wrapping_round() {
    let picked = blocks(&mut Random(1), 7, 12);
    assert_eq!(picked.len(), 12);
    for block in picked.chunks(5) {
        assert!(block.windows(2).all(|w| w[1] == (w[0] + 1) % 7));
    }
}

#[test]
fn the_grid_moves_nice_to_have_first_and_skips_ages_gone_by() {
    let history = years(&["0"]);
    let inputs = Inputs {
        age: 58,
        last_age: 70,
        must: d("10000"),
        nice: d("2000"),
        ..plan()
    };
    let cells = grid(&inputs, &history, 1);
    assert_eq!(cells.len(), 5);
    let ages: Vec<u32> = cells.iter().map(|row| row[0].retire_age).collect();
    assert_eq!(ages, [55, 58, 60, 63, 65]);
    assert!(cells[0].iter().all(|c| c.chance.is_none()));
    let spending: Vec<Decimal> = cells[2].iter().map(|c| c.spending).collect();
    assert_eq!(spending[0], d("10000"));
    assert_eq!(spending[4], d("14000"));
    // 100,000 pays 10,000 a year for the ten years from 60 but not more.
    assert_eq!(cells[2][2].chance, Some(d("0")));
    assert_eq!(cells[4][0].chance, Some(d("1")));
}

#[test]
fn nothing_to_simulate_gives_nothing() {
    let history = years(&["0"]);
    assert!(simulate(&plan(), &[], 10).is_none());
    let over = Inputs {
        retire_age: 65,
        ..plan()
    };
    assert!(simulate(&over, &history, 10).is_none());
}

#[test]
fn the_history_runs_from_1928_without_gaps() {
    let all = history();
    assert_eq!(all.first().map(|y| y.year), Some(1928));
    assert_eq!(all.last().map(|y| y.year), Some(2025));
    assert_eq!(all.len(), HISTORY.len());
    // Figures anyone can look up.
    let of = |year: i32| *all.iter().find(|y| y.year == year).unwrap();
    assert_eq!(of(2008).stocks.round_dp(4), d("-0.3655"));
    assert_eq!(of(2022).bonds.round_dp(4), d("-0.1783"));
    assert_eq!(of(1979).inflation.round_dp(3), d("0.133"));
    assert_eq!(of(1974).gold.round_dp(4), d("0.6615"));
    assert_eq!(of(2021).homes.round_dp(4), d("0.1886"));
}
