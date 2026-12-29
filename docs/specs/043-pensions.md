# 043: Pensions and other retirement income

Status: Done
Phase: 3
Depends on: [031 retirement levels](031-retirement-levels.md), [030 projections](030-projections.md) (birth year), [032 display currency](032-display-currency.md)
Last updated: 2026-12-29

## Goal

Income the owner will get from an age, such as a government pension, a company pension or an annuity, counts on the Retirement screen beside what their money pays.

## Scope

In: a list of incomes with a start and optional end age; a choice of age on the Retirement screen.

Out: tax; other effects of age on what the money is worth (savings are those of today); the projection, whose target is a typed net worth; net worth and Allocation, since a pension can't be sold. A pension with a balance (defined contribution, group RRSP, 401(k)) is an account, not an income. A pension being paid is recorded on Income like any other.

## Design

### Data (migration 0019; every write logged)

| Table or row | Holds |
| --- | --- |
| `retirement_incomes` | `name`, `amount` (a year, before tax; CAD, or marked `USD`), `start_age`, `end_age` (optional), `indexed`, `deleted_at` |
| `settings` row `retirement_inflation` | A fraction; 2% when not set |
| `settings` row `projection_birth_year` | The year of birth, shared with the projection |

The name is required, the amount above zero, the ages from 0 to 120 with the end after the start, inflation from 0% to 20%. The JSON and CSV exports include the table (format 17). `import-retirement` leaves incomes alone.

### What counts

- The age today is this year minus the birth year. An income is paid at an age from its start age up to, not including, its end age.
- **Today** counts the incomes paid at today's age. A later age counts those paid then. Without a birth year none count.
- An income that **rises with inflation** is typed in today's money and counts as typed. One that doesn't counts as `amount ÷ (1 + inflation)^(age shown − age today)`, to cents.
- A USD amount is converted at today's rate.

The total counted is added to every one of the four ways of spec 031: levels, statuses, progress bars, milestones and current retirement income all include it. Level names, source rates and source values don't change. **Required NW** covers only what the incomes don't: `home + (net worth − home) × (desired − incomes) ÷ (sources pay)`, without the home part for + Primary Residence. When the incomes alone reach the desired income it is the home (nothing for + Primary Residence). "Share used" stays the desired income divided by everything paid.

### Screen

- **Show me:** Today, then "From N" for each later age at which what is paid changes (a start or an end). Hidden when there is none. It opens on Today.
- On a later age the first card is headed "Retirement income from age N" and says how much comes from investments and real estate and how much from pensions and other income.
- Each bar of "What your money pays a year" starts with the incomes in their own colour.
- **Pensions and other income**, after that chart: name, amount a year in its own currency, ages, rises with inflation, what it counts as at the age shown, Edit and Delete (asks first), and a total. **+** adds one. Below the table: Birth year and Inflation % fields, saved when left, and **Details…**. Without a birth year: "Add your birth year to count these."

### Command line and chat

`newt-cli retirement` lists the incomes with what each counts as today. The chat assistant's retirement lookup returns them. The sample database has two made-up ones.

## Acceptance criteria

- [x] Core tests with made-up round numbers: start and end ages, inflation, required net worth, no birth year, refused input
- [x] Incomes can be added, changed and deleted on the screen, and the age chosen
- [x] `cargo fmt`, `cargo clippy -- -D warnings`, `cargo test --workspace`, `npm run check` and `npm run test` pass
- [x] Docs updated

## Open questions

None.
