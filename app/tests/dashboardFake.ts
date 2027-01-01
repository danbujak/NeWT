// The fake core behind the dashboard's flow tests. All data is made up.
export const dashboardCore = `
const amt = (n, c) => ({ amount: String(n), currency: c, text: Number(n).toLocaleString('en-US', { minimumFractionDigits: 2, maximumFractionDigits: 2 }) });
state.currency = 'CAD';
const FX = { CAD: 1, USD: 0.8 };
handlers.dashboard_currency = () => state.currency;
handlers.set_dashboard_currency = ({ currency }) => { state.currency = currency; return null; };
// The hidden cards are kept in localStorage, so they survive a reload as the
// per-computer setting does.
const hiddenCards = () => JSON.parse(localStorage.getItem('hidden') ?? '[]');
handlers.set_dashboard_hidden_charts = ({ hidden }) => { localStorage.setItem('hidden', JSON.stringify(hidden)); return null; };
handlers.set_dashboard_hover_values = ({ on }) => { localStorage.setItem('hover', String(on)); return null; };
handlers.dashboard_screen = ({ range, trendsRange, displayCurrency }) => {
  const c = displayCurrency, k = FX[c];
  const a = (n) => amt(Math.round(n * k), c);
  const all = [['2025-12-01', 250000], ['2026-06-01', 280000], ['2026-12-01', 301000]];
  const pts = (range === '1y' ? all.slice(1) : all).map(([date, n]) => ({
    date, net_worth: a(n), by_type: [a(n * 0.01), a(n * 0.99 + 150000), a(-150000)] }));
  const row = (type_name, category, n, share, in_ring) => ({ type_name, category, value: a(n), less_loans: null, partly_netted: false, share, in_ring });
  return { today: '2026-12-20', display_currency: c, range, trends_range: trendsRange, has_accounts: true, has_entries: true,
    title: 'Your net worth is up 12% over the last year', last_snapshot: '2026-12-01',
    net_worth: a(301000), since_last_snapshot: a(1234),
    growth: { date: '2026-12-01', since_previous: a(5000), over_year: a(33000), per_month_2y: a(2500), per_month_all_time: null, unavailable: false },
    composition: { net_worth: a(301000), rows: [
      row('Cash', 'asset', 1000, '0%', true), row('Property', 'asset', 450000, '100%', true), row('Mortgage', 'liability', -150000, null, false)] },
    chart: { types: [{ name: 'Cash', category: 'asset' }, { name: 'Property', category: 'asset' }, { name: 'Mortgage', category: 'liability' }], points: pts, left_out: 0 },
    trends: [{ key: 'type:cash', title: 'Cash', kind: 'line', type_name: 'Cash', latest: a(1000),
      points: (trendsRange === '1y' ? all.slice(1) : all).map(([date]) => ({ date, value: a(1000), since: null })) }].filter((t) => !hiddenCards().includes(t.key)),
    extra_charts: {
      yoy: hiddenCards().includes('yoy') ? null : { summary: '12.3% over the year before the last snapshot',
        bars: pts.map((p) => ({ date: p.date, percent: '5.0', text: '+5.0%', change: a(1000), positive: true })) },
      appreciation: null,
      allocation_pie: { currency: c, total: a(451000), excluded: null, missing_rate: null, slices: [
        { label: 'Equities', amount: a(300000), share: '0.66', share_text: '66.5%', color_index: 0 },
        { label: 'Cash', amount: a(151000), share: '0.33', share_text: '33.5%', color_index: 2 }] },
      allocation_time: null },
    hover_values: localStorage.getItem('hover') !== 'false',
    chart_choices: [
      { key: 'type:cash', title: 'Cash', shown: !hiddenCards().includes('type:cash'), has_data: true },
      { key: 'yoy', title: 'Year-over-year growth', shown: !hiddenCards().includes('yoy'), has_data: true },
      { key: 'appreciation', title: 'Assets and appreciation', shown: true, has_data: false },
      { key: 'allocation-pie', title: 'Allocation by class', shown: true, has_data: true }],
    missing_rates: [], notes: [] };
};
handlers.income_screen = () => ({ currency: 'CAD', columns: [], rows: [], charts: { years: [] } });
// The Charts screen: every card, hidden or not, above an empty projection.
handlers.charts_screen = (args) => {
  const was = localStorage.getItem('hidden');
  localStorage.removeItem('hidden');
  const screen = handlers.dashboard_screen(args);
  if (was) localStorage.setItem('hidden', was);
  return screen;
};
handlers.projection_screen = () => ({ input: { target: '', saving: '', growth: '', birth_year: '' }, display_currency: state.currency, today_value: null, reach_saving: null, reach_coast: null, note: null, chart: null });
`;
