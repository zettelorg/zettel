import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { ImportLeft, ImportProblem } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { W } from "@/test/workspace";

import {
  anImport,
  done,
  leftPages,
  openImport,
  path,
  running,
  skipped,
  titled,
  withOutcome,
  withRecord,
} from "./testing";

vi.mock("@/api/upload", () => ({ uploadImport: vi.fn() }));

const ONE = `GET ${W}/imports/{import_id}`;
const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 2, name });
const tick = () => act(() => vi.advanceTimersByTimeAsync(2100));

describe("an import that runs", () => {
  it("shows how far it is, and where the pages arrive", async () => {
    await openImport({ imports: [running(1204)] });
    await heading("Importing “notes.zip”");
    const bar = screen.getByRole("progressbar", { name: "Import" });
    expect(bar).toHaveAttribute("aria-valuenow", "1204");
    expect(bar).toHaveAttribute("aria-valuemax", "4212");
    expect(bar).toHaveAttribute("aria-valuetext", "1,204 of 4,212 notes");
    expect(screen.getByRole("link", { name: "“Imported from Trilium”" })).toHaveAttribute(
      "href",
      expect.stringContaining("/w/family/p/imported-from-trilium-"),
    );
    expect(screen.getByText(/does not need this page/)).toBeInTheDocument();
  });

  it("is asked for every two seconds while somebody looks, and not while nobody does", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { api, server, router } = await openImport({ imports: [running(100)] });
    await heading(/^Importing/);
    const asked = () => api.calls(ONE).length;
    const before = asked();
    server.put(running(200));
    await tick();
    await waitFor(() => expect(asked()).toBe(before + 1));
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "200");

    // The window is hidden: nothing is asked.
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    act(() => void document.dispatchEvent(new Event("visibilitychange")));
    await tick();
    await tick();
    expect(asked()).toBe(before + 1);
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("visible");
    act(() => void document.dispatchEvent(new Event("visibilitychange")));

    // Another screen: nothing is asked either. The import goes on without it.
    await act(() => router.navigate({ to: "/w/$slug", params: { slug: "family" } }));
    const away = asked();
    await tick();
    await tick();
    expect(asked()).toBe(away);
  });

  it("says that the server could not be asked, keeps what it knew, and goes on asking", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { api, server } = await openImport({ imports: [running(100)] });
    await heading(/^Importing/);
    api.mock({ [ONE]: () => apiFailure("unavailable") });
    await tick();
    expect(await screen.findByRole("note")).toHaveTextContent(
      "The server could not be asked how far it is just now.",
    );
    expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "100");
    api.mock(server.handlers);
    server.put(running(300));
    await tick();
    await waitFor(() =>
      expect(screen.getByRole("progressbar")).toHaveAttribute("aria-valuenow", "300"),
    );
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
  });

  it("says that it could not be loaded, and not that it is gone, when the server fails the first time", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { api, server } = await openImport({
      imports: [running(100)],
      more: { [ONE]: () => apiFailure("unavailable") },
    });
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not load this import.");
    expect(screen.getByRole("button", { name: "Try again" })).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "This import is not here" })).toBeNull();
    // It is asked for again by itself: a server that was away for a moment has not removed it.
    api.mock(server.handlers);
    await tick();
    expect(await heading(/^Importing/)).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("is gone once the server says so, also when it was on the screen a moment ago", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { api, server } = await openImport({ imports: [running(100)] });
    await heading(/^Importing/);
    server.drop(running(100));
    await tick();
    expect(await heading("This import is not here")).toBeInTheDocument();
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    // Gone is gone: nothing more is asked.
    const asked = api.calls(ONE).length;
    await tick();
    await tick();
    expect(api.calls(ONE)).toHaveLength(asked);
  });

  it("stops only after a question that says what stays, and shows where that is", async () => {
    const { user, api, server } = await openImport({ imports: [running(1204)] });
    api.mock({
      [`DELETE ${W}/imports/{import_id}`]: () => {
        server.put(anImport({ is: "cancelled", left: leftPages(1204) }));
        return null;
      },
    });
    await user.click(await screen.findByRole("button", { name: "Stop import…" }));
    const question = await screen.findByRole("alertdialog", { name: "Stop the import?" });
    expect(question).toHaveTextContent("nothing is taken back");
    expect(api.calls(`DELETE ${W}/imports/{import_id}`)).toHaveLength(0);
    await user.click(within(question).getByRole("button", { name: "Stop import" }));
    expect(await heading("This import was stopped")).toBeInTheDocument();
    expect(screen.getByText(/^1,204 pages had been made until then\./)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "“Imported from Trilium”" })).toBeInTheDocument();
  });
});

describe("the result of an import", () => {
  it("takes the place of the progress when the import is through, with the focus", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { server, api } = await openImport({ imports: [running(4200)] });
    await heading(/^Importing/);
    server.put(done);
    await tick();
    expect(await heading("Your notes are here")).toHaveFocus();
    // It is over, so nothing more is asked, and it does not go back to the start.
    const asked = api.calls(ONE).length;
    await tick();
    await tick();
    expect(api.calls(ONE)).toHaveLength(asked);
    expect(screen.queryByRole("button", { name: "Choose the ZIP file" })).not.toBeInTheDocument();
  });

  it("lets go of an import that got through while it was watched: the start is the start again", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { server } = await openImport({ imports: [running(4200)] });
    await heading(/^Importing/);
    server.put(done);
    await tick();
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    await user.click(await screen.findByRole("button", { name: "Import another export" }));
    // The list was read while it ran. It must not be taken for an import that still waits.
    expect(await heading("Start with an export")).toBeInTheDocument();
    await tick();
    expect(screen.queryByRole("heading", { level: 2, name: "Your notes are here" })).toBeNull();
  });

  it("says what became of every note, in numbers that make the whole", async () => {
    await openImport({ imports: [done], at: `${path}?import=${done.id}` });
    await heading("Your notes are here");
    const became = screen.getByRole("heading", { name: "What became of the notes" }).parentElement;
    if (became === null) throw new Error("no numbers");
    expect([...became.querySelectorAll("dt")].map((line) => line.firstChild?.textContent)).toEqual([
      "Pages that were made",
      "Notes that were here already",
      "Pages without their text",
      "Notes that were left out",
      "Notes in the export",
    ]);
    expect([...became.querySelectorAll("dd")].map((count) => count.textContent)).toEqual([
      "4,200",
      "10",
      "2",
      "88",
      "4,300",
    ]);
    expect(screen.queryByText("These numbers do not add up")).not.toBeInTheDocument();
  });

  it("says so when a note is missing from the numbers", async () => {
    const short = withOutcome({ imported: 4000, existing: 0, skipped: 88, failed: 0 });
    await openImport({ imports: [short], at: `${path}?import=${short.id}` });
    expect(
      await screen.findByText(
        "The export has 4,300 notes, and these lines account for 4,088 of them.",
      ),
    ).toBeInTheDocument();
  });

  it("lists the pages that are empty with links to them, and the notes that were left out", async () => {
    const items = [
      skipped(3),
      skipped(5, {
        note: titled("Broken"),
        note_type: "text",
        state: { is: "failed", page_id: testId("PageId", 77) },
      }),
    ];
    const { user } = await openImport({ imports: [done], items, at: `${path}?import=${done.id}` });
    const empty = await screen.findByRole("list", { name: "Pages without their text" });
    expect(await within(empty).findByRole("link", { name: "Broken" })).toHaveAttribute(
      "href",
      expect.stringContaining("/w/family/p/broken-"),
    );
    await user.click(screen.getByRole("button", { name: "Show the 88 notes one by one" }));
    const left = await screen.findByRole("list", { name: "Notes that were left out" });
    expect(await within(left).findByText("Script 3")).toBeInTheDocument();
  });

  it("deletes what is kept of the export after a question, and says that it is gone", async () => {
    const RECORD = `DELETE ${W}/imports/{import_id}/record`;
    const { user, api, server } = await openImport({
      imports: [done],
      at: `${path}?import=${done.id}`,
    });
    api.mock({
      [RECORD]: () => {
        server.put(withRecord(0));
        return null;
      },
    });
    expect(
      await screen.findByText(/All of it takes up 9 MiB of the workspace\./),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Delete what is kept…" }));
    const question = await screen.findByRole("alertdialog", {
      name: "Delete what is kept of this export?",
    });
    expect(question).toHaveTextContent("The pages stay as they are.");
    expect(api.calls(RECORD)).toHaveLength(0);
    await user.click(within(question).getByRole("button", { name: "Delete" }));
    expect(
      await screen.findByText(/^Nothing is kept of this export any more\./),
    ).toBeInTheDocument();
    expect(api.calls(RECORD)).toHaveLength(1);
    expect(screen.queryByRole("button", { name: "Delete what is kept…" })).toBeNull();
  });

  it("leads back to the start for another export", async () => {
    const { user } = await openImport({ imports: [done], at: `${path}?import=${done.id}` });
    await user.click(await screen.findByRole("button", { name: "Import another export" }));
    expect(await heading("Start with an export")).toHaveFocus();
    expect(screen.getByRole("link", { name: /notes\.zip/ })).toBeInTheDocument();
  });
});

describe("an import that failed", () => {
  const failed = (problem: ImportProblem, left: ImportLeft = { is: "nothing" }) =>
    anImport({ is: "failed", problem, left });

  it("says what was wrong with the file, what to do, and that nothing was changed", async () => {
    const wrong = failed("wrong_format");
    await openImport({ imports: [wrong], at: `${path}?import=${wrong.id}` });
    expect(await heading("This export is in Markdown")).toBeInTheDocument();
    expect(screen.getByText(/was not imported\./)).toBeInTheDocument();
    expect(screen.getByText(/Export again, and choose “Text as HTML”/)).toBeInTheDocument();
    expect(
      screen.getByText("Nothing was imported, and nothing in the workspace was changed."),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Choose another file" })).toBeInTheDocument();
  });

  it("says that nothing was changed when the server was at fault before the start", async () => {
    const fault = failed("internal");
    await openImport({ imports: [fault], at: `${path}?import=${fault.id}` });
    expect(await heading("Something went wrong on the server")).toBeInTheDocument();
    expect(screen.getByText(/nothing in the workspace was changed/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Upload the file again" })).toBeInTheDocument();
  });

  it("says how many pages there are when it failed part-way, and leads to them", async () => {
    const fault = failed("no_room", leftPages(25));
    await openImport({ imports: [fault], at: `${path}?import=${fault.id}` });
    expect(
      await heading("The workspace has no room for the files of this export"),
    ).toBeInTheDocument();
    expect(screen.getByText(/did not get through\./)).toBeInTheDocument();
    expect(screen.queryByText(/nothing in the workspace was changed/)).not.toBeInTheDocument();
    expect(screen.getByText(/^25 pages had been made until then\./)).toBeInTheDocument();
    expect(screen.getByText(/All of it takes up 9 MiB of the workspace\./)).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "“Imported from Trilium”" })).toBeInTheDocument();
  });

  it("says that an import is not there, for one that the address names and the server does not have", async () => {
    await openImport({ at: `${path}?import=${testId("ImportId", 99)}` });
    expect(await heading("This import is not here")).toBeInTheDocument();
  });
});
