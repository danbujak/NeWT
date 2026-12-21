import { fireEvent, render, screen, within } from "@testing-library/svelte";
import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach, expect, test } from "vitest";
import SnapshotsList from "./SnapshotsList.svelte";
import { fakeCore, noSnapshots, snapshotsScreen } from "./testing.ts";

afterEach(() => clearMocks());

const rowOf = async (date: string) =>
  (await screen.findByText(date)).closest("tr")!;

test("lists snapshots newest first with net worth, change, notes and the import label", async () => {
  fakeCore({ snapshots_screen: snapshotsScreen });
  render(SnapshotsList);
  const newest = await rowOf("2026-12-01");
  expect(newest).toHaveTextContent("302,550.00 CAD");
  expect(newest).toHaveTextContent("+250.00 CAD");
  expect(newest).toHaveTextContent("year end");
  expect(newest).not.toHaveTextContent("From the import");
  expect(await rowOf("2026-09-30")).toHaveTextContent(
    "From the import · 2 balances",
  );
  expect(await rowOf("2026-06-30")).toHaveTextContent("No rate");
  expect(screen.getByText(/missing a rate: USD to CAD/)).toBeInTheDocument();
  const dates = screen
    .getAllByRole("row")
    .slice(1)
    .map((r) => r.textContent);
  expect(dates[0]).toContain("2026-12-01");
  expect(dates[2]).toContain("2026-06-30");
});

test("editing an imported snapshot locks its date and sends the notes", async () => {
  const calls = fakeCore({
    snapshots_screen: snapshotsScreen,
    update_snapshot: snapshotsScreen,
  });
  render(SnapshotsList);
  await fireEvent.click(
    within(await rowOf("2026-09-30")).getByRole("button", { name: "Edit" }),
  );
  const form = screen.getByRole("form", { name: "Edit snapshot" });
  expect(within(form).getByLabelText("Date")).toHaveAttribute("readonly");
  expect(
    within(form).getByText("Its date comes from the import"),
  ).toBeInTheDocument();
  await fireEvent.input(within(form).getByLabelText("Notes"), {
    target: { value: "checked" },
  });
  await fireEvent.click(within(form).getByRole("button", { name: "Save" }));
  await screen.findByText("2026-12-01");
  expect(calls).toContainEqual({
    cmd: "update_snapshot",
    args: {
      input: { id: "ck2", date: "2026-09-30", notes: "checked" },
      displayCurrency: "CAD",
    },
  });
  expect(screen.queryByRole("form", { name: "Edit snapshot" })).toBeNull();
});

test("a recorded snapshot can change its date, and a refused date shows beside the date", async () => {
  const calls = fakeCore({
    snapshots_screen: snapshotsScreen,
    update_snapshot: () => {
      throw {
        field: "date",
        message: "A snapshot is already recorded on 2026-09-30",
      };
    },
  });
  render(SnapshotsList);
  await fireEvent.click(
    within(await rowOf("2026-12-01")).getByRole("button", { name: "Edit" }),
  );
  const form = screen.getByRole("form", { name: "Edit snapshot" });
  const date = within(form).getByLabelText("Date");
  expect(date).not.toHaveAttribute("readonly");
  await fireEvent.input(date, { target: { value: "2026-09-30" } });
  await fireEvent.click(within(form).getByRole("button", { name: "Save" }));
  expect(await within(form).findByRole("alert")).toHaveTextContent(
    "already recorded on 2026-09-30",
  );
  expect(calls).toContainEqual({
    cmd: "update_snapshot",
    args: {
      input: { id: "ck3", date: "2026-09-30", notes: "year end" },
      displayCurrency: "CAD",
    },
  });
  await fireEvent.click(within(form).getByRole("button", { name: "Cancel" }));
  expect(screen.queryByRole("form", { name: "Edit snapshot" })).toBeNull();
});

test("delete asks in the row, Cancel sends nothing and Delete sends the id", async () => {
  const calls = fakeCore({
    snapshots_screen: snapshotsScreen,
    delete_snapshot: {
      ...snapshotsScreen,
      rows: snapshotsScreen.rows.slice(1),
    },
  });
  render(SnapshotsList);
  await fireEvent.click(
    within(await rowOf("2026-12-01")).getByRole("button", { name: "Delete" }),
  );
  let row = await rowOf("2026-12-01");
  expect(row).toHaveTextContent("Delete the snapshot of 2026-12-01?");
  expect(row).toHaveTextContent("Account balances are kept.");
  expect(row).not.toHaveTextContent("import again");
  await fireEvent.click(within(row).getByRole("button", { name: "Cancel" }));
  expect(calls.some((c) => c.cmd === "delete_snapshot")).toBe(false);

  await fireEvent.click(
    within(await rowOf("2026-12-01")).getByRole("button", { name: "Delete" }),
  );
  row = await rowOf("2026-12-01");
  await fireEvent.click(within(row).getByRole("button", { name: "Delete" }));
  await screen.findByText("2026-09-30");
  expect(screen.queryByText("2026-12-01")).toBeNull();
  expect(calls).toContainEqual({
    cmd: "delete_snapshot",
    args: { id: "ck3", displayCurrency: "CAD" },
  });
});

test("deleting an imported snapshot says the import brings it back", async () => {
  fakeCore({ snapshots_screen: snapshotsScreen });
  render(SnapshotsList);
  await fireEvent.click(
    within(await rowOf("2026-09-30")).getByRole("button", { name: "Delete" }),
  );
  expect(await rowOf("2026-09-30")).toHaveTextContent(
    "Running the import again brings it back.",
  );
});

test("shows the empty state", async () => {
  fakeCore({ snapshots_screen: noSnapshots });
  render(SnapshotsList);
  expect(
    await screen.findByText(
      "No snapshots yet. Record one from Update all or the dashboard.",
    ),
  ).toBeInTheDocument();
});
