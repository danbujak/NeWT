import { expect, test } from "@playwright/test";
import { fakeTauri } from "./fakes";

// Flow test for Settings (spec 008): open it from the sidebar, pick a backup,
// see the preview, restore, and go on to Accounts. Commands and the system
// dialogs are faked; all data is made up.
const core = `
const summary = (accounts) => ({ newest_change: '2026-12-20', accounts, entries: 4, checkins: 1 });
handlers['plugin:dialog|open'] = () => '/usb/old.sqlite';
handlers.inspect_backup = () => ({ backup: summary(5), current: summary(6), safety_folder: '/data/backups' });
handlers.restore_backup = ({ path }) => { state.restored = path; return '/data/backups/newt-before-restore.sqlite'; };
handlers.accounts_overview = () => ({ as_of: '2026-12-20', display_currency: 'CAD', open_count: 0,
  net_worth: { amount: '0', currency: 'CAD', text: '0.00' }, missing_rates: [], sections: [] });
`;

test("restore a backup from Settings through the preview", async ({ page }) => {
  await fakeTauri(
    page,
    {
      settings_screen: {
        backup_folder: "/data/backups",
        folder_is_default: true,
        last_backup: "20 Dec 2026, 9:30",
        last_error: null,
      },
      suggested_paths: { backup: "/data/backups/b.sqlite", json: "e.json" },
    },
    core,
  );
  await page.goto("/accounts");
  await page.getByRole("link", { name: "Settings" }).click();
  await expect(page.getByRole("heading", { name: "Settings" })).toBeVisible();
  await expect(page.getByText("Last backup: 20 Dec 2026, 9:30")).toBeVisible();

  await page.getByRole("button", { name: "Restore from backup…" }).click();
  const preview = page.getByRole("region", { name: "Restore preview" });
  await expect(preview).toContainText("Replaces all current data");
  await preview.getByRole("button", { name: "Restore" }).click();
  await expect(page.getByRole("status")).toContainText(
    "Restored. A copy of your previous data is in",
  );

  await page.getByRole("link", { name: "Go to Accounts" }).click();
  await expect(page).toHaveURL(/\/accounts$/);
});
