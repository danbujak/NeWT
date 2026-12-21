# Lesson 11: Charts, and who decides what they show

Goes with: [spec 011](../specs/011-dashboard.md) (dashboard and charts). Reading time: about 20 minutes. Before this: [lesson 8](08-svelte-screens.md) (Svelte screens) and [lesson 5](05-net-worth-math.md) (net worth math).

## What you'll learn

- How the dashboard's work is split: the core decides every number, the UI maps fields onto a chart, and ECharts draws.
- Why chart values cross to the UI as strings, and the one place numbers become floats on purpose.
- How a chart library that owns a piece of the page fits into a Svelte component: create, update, resize and clean up.
- Why the app imports ECharts in exactly one file.
- How the core picks the dates a chart shows, and what it does when an old date can't be valued.
- How to test charts without drawing them.

## 1. Three jobs, three places

The dashboard shows today's net worth, what it's made of (a ring chart), a big chart of net worth over time stacked by account type, and a row of small trend charts. Every number in them goes through three hands:

| Job | Where | What it does |
| --- | --- | --- |
| Decide what to show | [`screens/dashboard.rs`](../../crates/newt-core/src/screens/dashboard.rs) in the core | Picks the dates, values each one, rounds, words every label and note |
| Map it onto a chart | [`charts.ts`](../../app/src/lib/charts.ts) in the UI | Turns the core's data into an ECharts "option" object: which series, which colours, what the tooltip says |
| Draw it | [ECharts](https://echarts.apache.org/), through [`Chart.svelte`](../../app/src/lib/Chart.svelte) | Turns the option into shapes on screen: axes, stacked areas, hover |

This is lesson 7's rule again ("all rules live in the core"), with one more layer: a third-party library that draws. Each layer can be tested alone, and each knows as little as possible about the others.

## 2. The core decides what the chart shows

One call, `dashboard_screen(db, range, display_currency, today)`, returns everything the screen shows. Most of it is spec 005's arithmetic, called for the dates being charted. The interesting part is which dates.

### Picking the points

```rust
let mut dates: BTreeSet<NaiveDate> = BTreeSet::new();
if let Some(first) = first_entry {
    let start = range_years.and_then(|n| years_before(today, n));
    dates.extend(entry_dates.iter().copied());
    dates.extend(ledger.checkin_dates().iter().copied());
    dates.insert(today);
    dates.retain(|d| *d >= first && *d <= today);
    if let Some(start) = start {
        dates.retain(|d| *d >= start);
        if first < start {
            dates.insert(start);
        }
    }
}
```

- A `BTreeSet` is a set kept in sorted order. Adding a date twice keeps one copy, and walking it gives the dates oldest first, which is exactly what a time chart needs. (A `HashSet` would also drop duplicates, but in no particular order.)
- The points are every date with an entry, every snapshot date, and today. Since spec 010, balances are saved one account at a time between snapshots, so a chart of snapshots only would hide them. Every date is a true valuation because each account carries its latest balance forward (lesson 5).
- `.retain(|d| ...)` keeps only the items the closure says yes to: nothing before the first entry or after today.
- For 1Y, 3Y and 5Y, `years_before(today, n)` is the start of the range. If there's history before it, the start date itself is added, so a 1Y chart begins exactly a year ago instead of at whatever entry happens to come next. `years_before` uses `checked_sub_months(12 * n)`, which turns 29 February into 28 February in a year without one.

### One value per point, and dates that can't be valued

Each date is valued with `Ledger::net_worth` (lesson 5). That can fail: if a USD account had a balance in 2013 and there's no USD to CAD rate on or before that date, NeWT won't guess one. Failing the whole dashboard for one old gap would hide everything, so a small helper, `Valuer`, remembers what failed:

```rust
fn on(&mut self, date: NaiveDate) -> ScreenResult<Option<&Valuation>> {
    if !self.cache.contains_key(&date) {
        let found = match self.ledger.net_worth(date, self.currency) {
            Ok(v) => Some(v),
            Err(Error::MissingFxRates { pairs, .. }) => {
                for pair in pairs {
                    let latest = self.missing.entry(pair).or_insert(date);
                    *latest = (*latest).max(date);
                }
                None
            }
            Err(other) => return Err(other.into()),
        };
        self.cache.insert(date, found);
    }
    Ok(self.cache[&date].as_ref())
}
```

- `Ok(Some(...))` is a value, `Ok(None)` is "this date can't be valued", and `Err` is a real failure (the database broke). Three outcomes, and the types keep them apart.
- `cache` remembers each date's answer, because the trends and the snapshot bars ask for some dates again.
- `self.missing.entry(pair).or_insert(date)` is the `HashMap` (here `BTreeMap`) **entry API**: get the slot for this key, inserting `date` if it's empty. `*latest = (*latest).max(date)` then keeps the latest date the pair was missing on. The `*` reads and writes through the reference the entry API handed back.

Dates that return `None` are left out of the charts, and the core adds a note: "2 dates left out: no USD to CAD rate on or before 2013-06-30." A missing whole date isn't a wrong total; a guessed rate would be.

### Rounded, worded, ready to show

Everything the UI shows comes back finished: the title ("Your net worth is up 12% over the last year"), the trend summaries ("52,000.00 CAD now, +4,000.00 CAD over this range"), the notes. Chart values are `Amount`s (lesson 7): `amount` is the exact decimal as a string, `text` is it formatted for people. Signed changes come from `signed_amount`, whose text starts with "+" for a rise. The UI never adds, subtracts or formats money.

## 3. Why the values are strings

An ECharts series wants numbers. JavaScript numbers are floating point, the kind lesson 1 showed can't hold 0.1 exactly. So how does NeWT draw money without breaking its "no floats for money" rule?

By being precise about where floats are allowed. A point goes to ECharts as the core's string:

```ts
data: chart.points.map((p) => [p.date, p.net_worth.amount])  // ['2026-12-01', '301000.00']
```

ECharts converts `'301000.00'` to a number only to decide where to put a pixel. If that position is off by a billionth, nobody can see it. Everything a person **reads** is the core's text instead: the tooltip builds its lines from `p.net_worth.text`, and **Show as a table** under the chart lists the same points as text. Nothing a person reads, and nothing stored, ever passed through a float.

There is one honest exception. The axis labels ("250k", "1.2M") are positions ECharts chose itself, so the UI formats ECharts' own numbers for them:

```ts
export function compactTick(value: number): string {
	const abs = Math.abs(value);
	const trim = (n: number) => String(Math.round(n * 10) / 10);
	if (abs >= 1_000_000) return `${trim(value / 1_000_000)}M`;
	if (abs >= 1_000) return `${trim(value / 1_000)}k`;
	return String(value);
}
```

That's arithmetic on a float, and it's fine, because a tick label marks a place on an axis, not an amount of money. The spec says so in writing, so a later reader doesn't "fix" it or copy it somewhere it isn't fine.

## 4. Mapping data to an option

ECharts is configured with one big object, the **option**: the axes, the tooltip and a list of series. [`charts.ts`](../../app/src/lib/charts.ts) has one function per chart that builds it from the core's data. The big chart:

```ts
export function netWorthOption(chart: NetWorthChart, resolve: Resolve): EChartsOption {
	const stacks = chart.types.map((type, i) => ({
		name: type.name,
		type: 'line',
		stack: 'types',
		areaStyle: { opacity: 0.85 },
		color: resolve(typeColor(type.name)),
		data: chart.points.map((p) => [p.date, p.by_type[i].amount])
	}));
	// ... a tooltip, then:
	return { /* axes, tooltip, */ series: [...stacks, { name: 'Net worth', type: 'line', /* ... */ }] };
}
```

(Shortened.) One series per account type, all with `stack: 'types'`, which tells ECharts to pile them on top of each other: assets above zero, debts (negative) below. Then net worth as a thick line, not stacked. Stacking is ECharts' arithmetic on pixel positions; the core already says what each type is worth.

These are **pure functions**: data in, object out, nothing else touched. That makes them easy to test (section 7), and it's why the "no rules in the UI" line stays clear. They map fields and pick colours, and a comment at the top says so.

### Tooltips are HTML, so escape them

ECharts shows a tooltip by inserting the string you return as HTML. An account type is text you typed. If its name were `<img src=x onerror=...>`, a tooltip built by gluing strings together would run it. So every piece of text going into a tooltip goes through `esc`, which replaces `<`, `>`, `&` and `"` with their HTML escapes:

```ts
return `<b>${esc(p.date)}</b><br>Net worth ${esc(p.net_worth.text)} ${esc(p.net_worth.currency)}<br>${rows}`;
```

Svelte escapes text for you in markup (lesson 8). A library that takes HTML strings doesn't, so the code has to.

### Colours from CSS

Each account type has a colour, defined once in `app.css` as a CSS variable, and those variables use `light-dark(...)` so they change with the system's dark mode. ECharts can't read CSS variables. So each option function receives `resolve`, which asks the browser what colour a variable is *right now*:

```ts
function resolve(cssVar: string): string {
	const name = cssVar.startsWith('var(') ? cssVar.slice(4, -1) : cssVar;
	probe.style.color = `var(${name})`;
	return getComputedStyle(probe).color;
}
```

`probe` is an invisible `<span>`. Setting its colour to the variable and reading back the **computed** style gives the actual colour, for example `rgb(0, 184, 148)`. One source of colours, in CSS, used by both the tables and the charts.

## 5. A library that owns part of the page

Lesson 8 said Svelte builds and updates the page for you. ECharts wants to do the same inside its own `<div>`: it adds and changes the shapes itself. So the two have to agree on a border. [`Chart.svelte`](../../app/src/lib/Chart.svelte) is that border, and every chart in the app goes through it:

```svelte
<div bind:this={el} role="img" aria-label={label} style="height:{height}px"></div>
```

`bind:this={el}` gives the component the real DOM element, once it exists. Svelte owns the `<div>`; ECharts owns everything inside it. Then two `$effect`s:

```ts
$effect(() => {
	chart = createChart(el);
	const observer = new ResizeObserver(() => chart?.resize());
	observer.observe(el);
	// ... also listen for the system's dark mode changing
	return () => {
		observer.disconnect();
		chart?.dispose();
		chart = null;
	};
});

$effect(() => {
	theme;
	const next = option(resolve);
	chart?.setOption(next, { notMerge: true });
});
```

(Shortened.)

- **Create.** The first effect runs once the `<div>` is on the page and starts a chart in it.
- **Clean up.** The function an effect *returns* runs when the component is removed (you leave the dashboard). It stops watching sizes and calls `dispose()`, which frees what ECharts holds. Forgetting this is a classic leak: every visit to the dashboard would leave a dead chart and its listeners behind.
- **Resize.** A `ResizeObserver` calls back whenever the element's size changes, for example when you resize the window. ECharts doesn't notice that by itself.
- **Update.** The second effect calls the `option` function and hands the result to ECharts. Because `$effect` re-runs when what it reads changes (lesson 8), it runs again whenever the dashboard's data changes (a new range, CAD to USD). `theme;` on its own line just *reads* a counter that is bumped when dark mode switches, so the effect re-runs and `resolve` fetches the new colours. `notMerge: true` replaces the old option instead of merging with it, so a series that disappeared doesn't linger.

`role="img"` and `aria-label` tell a screen reader "this is a picture of net worth over time"; the table under the chart is the readable version.

## 6. One file imports ECharts

[`echarts.ts`](../../app/src/lib/echarts.ts) is the only file that imports the library:

```ts
import { init, use } from 'echarts/core';
import { BarChart, LineChart, PieChart } from 'echarts/charts';
import { GraphicComponent, GridComponent, TooltipComponent } from 'echarts/components';
import { SVGRenderer } from 'echarts/renderers';

use([LineChart, BarChart, PieChart, GridComponent, TooltipComponent, GraphicComponent, SVGRenderer]);

export function createChart(el: HTMLElement): ChartHandle {
	const chart = init(el, null, { renderer: 'svg' });
	return {
		setOption: (option, opts) => chart.setOption(option, opts),
		resize: () => chart.resize(),
		dispose: () => chart.dispose()
	};
}
```

Two reasons:

- **Size.** ECharts has dozens of chart types. Importing from `echarts/core` and registering only the pieces used (`use([...])`) lets the build leave the rest out, so the app ships less code. This is called **tree shaking**: the bundler drops code nothing imports.
- **Tests.** Everything else calls `createChart`, which returns a small `ChartHandle` with three methods. A test can swap this one file for a fake (next section). The rest of the app never knows ECharts exists.

`renderer: 'svg'` draws with SVG (shapes the browser keeps as elements) rather than a canvas (a grid of pixels). SVG stays sharp at any zoom and is easier to inspect.

## 7. Testing charts without drawing them

The component tests run in jsdom, a simulated page with no real drawing (lesson 8). ECharts can't run there. So [`Dashboard.test.ts`](../../app/src/lib/Dashboard.test.ts) replaces `echarts.ts` with a fake that just remembers what it was given:

```ts
const drawn = vi.hoisted(() => ({ options: [] as { option: unknown }[] }));
vi.mock('./echarts.ts', () => ({
	createChart: () => {
		const entry = { option: undefined as unknown };
		drawn.options.push(entry);
		return {
			setOption: (option: unknown) => { entry.option = option; },
			resize: () => {},
			dispose: () => {}
		};
	}
}));
```

`vi.mock` tells Vitest "whenever any file imports `./echarts.ts`, give it this instead". `vi.hoisted` makes `drawn` exist before the mock is set up, because Vitest moves mocks to the top of the file. The test can then check how many charts were made and what options they got, with no pixels involved.

[`charts.test.ts`](../../app/src/lib/charts.test.ts) is simpler still: the option builders are pure functions, so it calls them with made-up data and a fake `resolve` that returns the variable's name, and checks the result:

```ts
const series = seriesOf(netWorthOption(dashboardScreen.chart, resolve));
expect(series.map((s) => s.name)).toEqual(['Cash', 'Property', 'Mortgage', 'Net worth']);
expect(series.slice(0, 3).every((s) => s.stack === 'types')).toBe(true);
// Values are the core's exact strings.
expect(series[2].data[0]).toEqual(['2025-12-01', '-151000.00']);
```

And the core's tests ([`tests/dashboard.rs`](../../crates/newt-core/tests/dashboard.rs)) check the parts that matter most: the exact list of chart dates, that each point's type values add up to its net worth, that a missing old rate leaves that date out with the right note, and that the headline figures equal what the `Ledger` gives for the same dates (the same code behind `newt-cli growth` and `newt-cli networth`).

What none of these tests can tell you is whether the chart *looks* right. That's what the manual check at the end of the milestone is for.

## 8. One small preference: CAD or USD

The CAD / USD switch is remembered with the same table lesson 10 described for device-only values: `local_settings`, key `dashboard_currency`. It's a viewing preference for this computer, not part of your data, so it isn't logged in `changes` and won't sync.

## Recap

- The core decides everything: which dates, each value, every rounded and worded label. `charts.ts` maps fields to an ECharts option. ECharts draws.
- Chart points are entry dates, snapshot dates and today, kept sorted and unique in a `BTreeSet`. A date that can't be valued is left out with a note, never guessed.
- Values travel as exact strings. ECharts turns them into numbers only to place marks; everything a person reads is the core's text. Axis ticks are the one deliberate float.
- Tooltip text is escaped, because ECharts inserts it as HTML.
- `Chart.svelte` is the border between Svelte and ECharts: create in an effect, update in another, resize with a `ResizeObserver`, dispose on the way out.
- Only `echarts.ts` imports ECharts: smaller builds, and one file to fake in tests.

## Exercise: check a chart against the core, then break it

Parts 2 and 3 need the repository built (lesson 2's exercise). Don't commit anything.

1. **Check a point by hand.** Run NeWT. On the dashboard, open **Show as a table** under the big chart and pick a date. In Terminal:

   ```sh
   cargo run -q -p newt-cli -- networth --as-of 2026-12-01
   ```

   (with your chosen date). The total and the per-type amounts match the table row: the same core function made both. Then press **USD**, quit NeWT, open it again: it's still in USD. See where that's kept:

   ```sh
   sqlite3 -readonly "$HOME/Library/Application Support/io.github.danbujak.newt/newt.db" \
     "SELECT value FROM local_settings WHERE key = 'dashboard_currency';"
   ```

   Switch your Mac between light and dark mode (System Settings > Appearance) with the dashboard open, and watch the chart colours follow: that's the `theme` counter re-running the effect. Switch back to CAD when you're done.

2. **Unstack the chart.** In [`app/src/lib/charts.ts`](../../app/src/lib/charts.ts), in `netWorthOption`, change `stack: 'types',` to `stack: undefined,`. Predict what the chart would look like (each type drawn from zero, overlapping, instead of piled up), then in `app/` run `npx vitest run src/lib/charts.test.ts`. One test fails: "the net worth chart stacks one series per type…". If you like, run `npm run tauri dev` to see the broken chart for real. Undo with `git checkout app/src/lib/charts.ts`.

3. **Lose the range start.** In [`crates/newt-core/src/screens/dashboard.rs`](../../crates/newt-core/src/screens/dashboard.rs), comment out the three lines `if first < start { dates.insert(start); }`. Predict what changes on screen (a 1Y chart would start at the first entry inside the year, not exactly a year ago), then run `cargo test -p newt-core --test dashboard`. One test fails: `chart_points_are_entry_dates_check_ins_and_today`, which lists the exact dates it expects. Put the lines back.
