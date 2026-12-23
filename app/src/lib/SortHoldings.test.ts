import { fireEvent, render, screen } from "@testing-library/svelte";
import { clearMocks } from "@tauri-apps/api/mocks";
import { afterEach, expect, test, vi } from "vitest";
import SortHoldings from "./SortHoldings.svelte";
import { fakeCore, sorting } from "./testing.ts";

afterEach(() => clearMocks());

test("a read answer fills the dropdowns, and saving sends only the chosen", async () => {
  const done = vi.fn();
  const calls = fakeCore({
    sort_screen: sorting,
    read_sort_answer: {
      error: null,
      problems: ["Line 2 of the answer: there is no item 9."],
      answers: [
        { kind: "security", id: "sec-1", bucket_id: "bkt-bonds", note: "" },
      ],
    },
    save_sorting: 1,
  });
  render(SortHoldings, { ondone: done });
  const save = await screen.findByRole("button", { name: "Save" });
  expect(save).toBeDisabled();
  await fireEvent.input(screen.getByLabelText("Pasted answer"), {
    target: { value: "[{}]" },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Read answer" }));
  expect(
    await screen.findByLabelText("Bucket for Example Fund (EXF)"),
  ).toHaveValue("bkt-bonds");
  expect(screen.getByText("Not in the answer.")).toBeInTheDocument();
  expect(screen.getByRole("alert")).toHaveTextContent("no item 9");
  expect(screen.getByRole("status")).toHaveTextContent("1 of 2 have a bucket.");
  expect(screen.getByRole("list", { name: "Left unsorted" })).toHaveTextContent(
    "Chequing (Example Bank): Not in the answer.",
  );
  await fireEvent.click(save);
  await vi.waitFor(() => expect(done).toHaveBeenCalled());
  expect(calls).toContainEqual({
    cmd: "save_sorting",
    args: {
      choices: [{ kind: "security", id: "sec-1", bucket_id: "bkt-bonds" }],
    },
  });
});

test("an unreadable answer says why, and the dropdowns still work", async () => {
  fakeCore({
    sort_screen: sorting,
    read_sort_answer: {
      error: "No JSON was found in the paste.",
      problems: [],
      answers: [],
    },
  });
  render(SortHoldings, { ondone: () => {} });
  await fireEvent.input(await screen.findByLabelText("Pasted answer"), {
    target: { value: "sorry" },
  });
  await fireEvent.click(screen.getByRole("button", { name: "Read answer" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("No JSON");
  await fireEvent.change(
    screen.getByLabelText("Bucket for Chequing (Example Bank)"),
    {
      target: { value: "bkt-home" },
    },
  );
  expect(screen.getByRole("button", { name: "Save" })).toBeEnabled();
});

test('deleting a picked bucket drops the pick', async () => {
	let deleted = false;
	fakeCore({
		sort_screen: () =>
			deleted
				? { ...sorting, buckets: sorting.buckets.filter((b) => b.id !== 'bkt-home') }
				: sorting,
		delete_bucket: () => {
			deleted = true;
		}
	});
	render(SortHoldings, { ondone: () => {} });
	await fireEvent.change(await screen.findByLabelText('Bucket for Chequing (Example Bank)'), {
		target: { value: 'bkt-home' }
	});
	await fireEvent.click(screen.getByRole('button', { name: 'Edit buckets' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete Home' }));
	await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
	await vi.waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled());
});
