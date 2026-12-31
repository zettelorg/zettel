import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { TagCandidate } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { engineering, mine, W } from "@/test/workspace";

import { anImport, openImport, ready, readyWith, running, skipped, titled } from "./testing";

vi.mock("@/api/upload", () => ({ uploadImport: vi.fn() }));

const START = `POST ${W}/imports/{import_id}/start`;
const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 2, name });
const labels = (tags: TagCandidate[]) => ({ labels: { is: "shown", tags } }) as const;

/** The cells of each row of the table of types, as text. */
function typeRows(): string[][] {
  const table = screen.getByRole("table", { name: "Notes of the export by their type" });
  return within(table)
    .getAllByRole("row")
    .map((row) => [...row.children].map((cell) => cell.textContent));
}

describe("the report before an import", () => {
  it("says in one sentence what the export holds, what comes and what does not", async () => {
    await openImport({ imports: [ready] });
    await heading("What will be imported");
    expect(
      screen.getByText(
        (_text, element) =>
          element?.tagName === "P" &&
          element.textContent ===
            "“notes.zip” holds 4,300 notes. 4,212 become pages, and 88 are left out.",
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText("These numbers do not add up")).not.toBeInTheDocument();
  });

  it("lists the notes by type in words, with totals that are the report's", async () => {
    await openImport({ imports: [ready] });
    await heading("What will be imported");
    expect(typeRows()).toEqual([
      ["Type", "Become pages", "Left out"],
      ["Text notes", "4,100", "2"],
      ["Code notes", "112", "60"],
      ["Rendered notes", "0", "20"],
      ["Notes of the type “geoMap”", "0", "6"],
      ["All notes", "4,212", "88"],
    ]);
    expect(screen.getByText("Files and pictures that come along").parentElement).toHaveTextContent(
      "1,203",
    );
    expect(screen.getByText("Links to notes that are not imported")).toBeInTheDocument();
    expect(screen.getByText("Their text stays, without the link.")).toBeInTheDocument();
  });

  it("says how many files no page shows, and how many of them are only copies", async () => {
    await openImport({
      imports: [readyWith({ unlinked_attachments: 40, copied_attachments: 10_000 })],
    });
    const line = (await screen.findByText("Files that no page shows")).parentElement;
    expect(line).toHaveTextContent("10,040");
    expect(line).toHaveTextContent(
      "10,000 of them are copies of something that the same note does show.",
    );
    // The question is about the others, and the usual answer loses nothing.
    expect(
      screen.getByText(/^40 files are attached to a note without being shown/),
    ).toBeInTheDocument();
    expect(screen.getByRole("radio", { name: "Put them at the end of their page" })).toBeChecked();
  });

  it("says so when the numbers do not add up, instead of showing a sum that is none", async () => {
    await openImport({ imports: [readyWith({ notes_in_export: 4310 })] });
    const note = await screen.findByRole("note", { name: "These numbers do not add up" });
    expect(note).toHaveTextContent("The other 10 are not accounted for.");
  });

  it("says why notes are left out with the numbers first, and asks for the notes only when somebody opens them", async () => {
    const { api } = await openImport({ imports: [ready], items: [skipped(3)] });
    // The report has the numbers of the whole, the most frequent reason first.
    expect(
      await screen.findByRole("list", { name: "How many are left out for each reason" }),
    ).toHaveTextContent(
      "Import the export again to bring it along as code.80It is protected in Trilium",
    );
    // The notes themselves are folded away: thousands of them would stand before the choices.
    const fold = screen.getByRole("button", { name: "Show the 88 notes one by one" });
    expect(fold).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("list", { name: "Notes that are left out" })).not.toBeInTheDocument();
    expect(api.calls(`GET ${W}/imports/{import_id}/items`)).toHaveLength(0);
    expect(screen.getByRole("button", { name: /^Import 4,212 pages/ })).toBeInTheDocument();
  });

  it("says the reason with its number also when there is one reason, or one note", async () => {
    await openImport({
      imports: [readyWith({ skipped: 1, skipped_by: [{ reason: "protected", notes: 1 }] })],
    });
    expect(
      await screen.findByRole("list", { name: "How many are left out for each reason" }),
    ).toHaveTextContent(/^It is protected in Trilium.*1$/);
    expect(screen.getByRole("button", { name: "Show the 1 note one by one" })).toBeInTheDocument();
  });

  it("lists the notes that are left out with the reason in words, part by part", async () => {
    const items = [
      skipped(3),
      skipped(8, {
        note: titled("Secret"),
        note_type: "text",
        state: { is: "skipped", reason: "protected" },
      }),
      skipped(9, { note: titled("") }),
    ];
    const { user, api } = await openImport({ imports: [ready], items });
    await user.click(await screen.findByRole("button", { name: "Show the 88 notes one by one" }));
    const list = await screen.findByRole("list", { name: "Notes that are left out" });
    await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(2));
    expect(within(list).getAllByRole("listitem")[1]).toHaveTextContent(
      "SecretText notesIt is protected in Trilium, and the export holds only a placeholder for it.",
    );
    await user.click(screen.getByRole("button", { name: "Show more" }));
    await waitFor(() => expect(within(list).getAllByRole("listitem")).toHaveLength(3));
    expect(within(list).getAllByRole("listitem")[2]).toHaveTextContent("Untitled");
    expect(api.calls(`GET ${W}/imports/{import_id}/items`).map(({ query }) => query)).toEqual([
      { state: "skipped" },
      { state: "skipped", after: "8" },
    ]);
    // The button is gone with the last part: the focus is on the first note that came.
    expect(screen.queryByRole("button", { name: "Show more" })).not.toBeInTheDocument();
    await waitFor(() => expect(within(list).getAllByRole("listitem")[2]).toHaveFocus());
    // And they fold away again.
    await user.click(screen.getByRole("button", { name: "Hide the notes" }));
    expect(screen.queryByRole("list", { name: "Notes that are left out" })).not.toBeInTheDocument();
  });

  it("says in words what will differ, the gravest first, with how often", async () => {
    await openImport({ imports: [ready] });
    const differ = (
      await screen.findByRole("heading", { name: "What will differ from the original" })
    ).parentElement;
    if (differ === null) throw new Error("no warnings");
    expect(
      within(differ)
        .getAllByRole("heading", { level: 4 })
        .map((group) => group.textContent),
    ).toEqual(["Empty and damaged pages", "Kept, and different from the original"]);
    expect(
      within(differ)
        .getAllByRole("listitem")
        .map((line) => line.textContent),
    ).toEqual([
      "Notes or pages that are damaged in the export. What can be read of them is there.2× times",
      "Formatting that Zettel does not have, such as subscript or a font size. The text is kept.312× timesin 41 notes",
      "To-do items in a state other than open and done. They become open.40× timesin 1 note",
    ]);
  });
});

describe("an import of notes that are here already", () => {
  it("says how many they are, and makes no page for them", async () => {
    await openImport({ imports: [readyWith({}, { existing: 4200 })] });
    expect(
      await screen.findByRole("button", { name: "Import 12 pages with 3 tags" }),
    ).toBeEnabled();
    expect(screen.getByText("Notes that are here already").parentElement).toHaveTextContent(
      "4,200",
    );
  });

  it("is not started when nothing would be new", async () => {
    await openImport({ imports: [readyWith({}, { existing: 4212 })] });
    expect(await screen.findByRole("button", { name: /^Import 0 pages/ })).toBeDisabled();
  });
});

describe("an import that does not fit", () => {
  it("is not started, and says what is missing, unless the other files are left out", async () => {
    const room = { files_mib: 300, unlinked_files_mib: 20, free_mib: 310 };
    const { user } = await openImport({ imports: [readyWith({}, { room })] });
    const start = await screen.findByRole("button", { name: /^Import 4,212 pages/ });
    expect(start).toBeDisabled();
    expect(
      screen.getByRole("note", { name: "The workspace has no room for these files" }),
    ).toHaveTextContent("They need 320 MiB, and 310 MiB are free.");
    await user.click(screen.getByRole("radio", { name: "Leave them out" }));
    expect(start).toBeEnabled();
  });
});

describe("the choices of an import", () => {
  it("starts with every label ticked, the files kept and the reader's private space", async () => {
    const { user, api, server } = await openImport({ imports: [ready] });
    api.mock({
      [START]: () => {
        server.put(running(0));
        return running(0);
      },
    });
    const start = await screen.findByRole("button", { name: "Import 4,212 pages with 3 tags" });
    expect(screen.getByText(/Everything goes under a new page/)).toHaveTextContent(
      "Everything goes under a new page “Imported from Trilium” in your private space. Only you can open it there, until you move or share it.",
    );
    await user.click(start);
    expect(await heading("Importing “notes.zip”")).toHaveFocus();
    expect(api.calls(START)[0]?.body).toEqual({
      parent: { in: "space", space_id: mine.id },
      tags: ["project", "todo", "recipe"],
      unlinked_attachments: "append",
    });
  });

  it("sends the labels that are still ticked, and says how many in the button", async () => {
    const { user, api } = await openImport({ imports: [ready] });
    api.mock({ [START]: () => running(0) });
    const labels = await screen.findByRole("list", { name: "Labels of the export" });
    expect(within(labels).getAllByRole("listitem")[1]).toHaveTextContent("todo30 pages");
    await user.click(within(labels).getByRole("checkbox", { name: "todo" }));
    expect(screen.getByText("2 of 3 are ticked.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Import 4,212 pages with 2 tags" }));
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    expect(api.calls(START)[0]?.body).toMatchObject({ tags: ["project", "recipe"] });
  });

  it("ticks all of them again with one button, and finds one by a part of its name", async () => {
    const many = Array.from({ length: 14 }, (_, n) => ({ name: `label-${n}`, pages: n + 1 }));
    await openImport({ imports: [readyWith(labels(many))] }).then(async ({ user }) => {
      await user.click(await screen.findByRole("button", { name: "Tick none" }));
      expect(screen.getByText("0 of 14 are ticked.")).toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "Tick all" }));
      expect(screen.getByText("All are ticked.")).toBeInTheDocument();
      await user.type(screen.getByRole("textbox", { name: "Find a label" }), "LABEL-13");
      const labels = screen.getByRole("list", { name: "Labels of the export" });
      expect(within(labels).getAllByRole("listitem")).toHaveLength(1);
      expect(labels).toHaveTextContent("label-1314 pages");
    });
  });

  it("makes no tag when none is ticked", async () => {
    const { user, api } = await openImport({ imports: [ready] });
    api.mock({ [START]: () => running(0) });
    await user.click(await screen.findByRole("button", { name: "Tick none" }));
    await user.click(screen.getByRole("button", { name: "Import 4,212 pages" }));
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    expect(api.calls(START)[0]?.body).toMatchObject({ tags: [] });
  });

  it("asks about the files that no note shows only when there are some", async () => {
    const { user, api } = await openImport({ imports: [ready] });
    api.mock({ [START]: () => running(0) });
    const files = await screen.findByRole("group", { name: /^5 files are attached to a note/ });
    expect(
      within(files).getByRole("radio", { name: "Put them at the end of their page" }),
    ).toBeChecked();
    await user.click(within(files).getByRole("radio", { name: "Leave them out" }));
    await user.click(screen.getByRole("button", { name: /^Import 4,212 pages/ }));
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    expect(api.calls(START)[0]?.body).toMatchObject({ unlinked_attachments: "leave" });
  });

  it("does not ask about such files when the export has none", async () => {
    await openImport({ imports: [readyWith({ unlinked_attachments: 0, ...labels([]) })] });
    await screen.findByRole("button", { name: "Import 4,212 pages" });
    expect(screen.queryByRole("radio")).not.toBeInTheDocument();
    expect(screen.queryByRole("list", { name: "Labels of the export" })).not.toBeInTheDocument();
  });

  it("puts everything where the person chooses, and says who will see it there", async () => {
    const { user, api } = await openImport({ imports: [ready] });
    api.mock({ [START]: () => running(0) });
    await user.click(await screen.findByRole("button", { name: "Choose another place…" }));
    const dialog = await screen.findByRole("dialog", {
      name: "Where should the imported pages go?",
    });
    await user.click(await within(dialog).findByRole("treeitem", { name: "Engineering" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.getByText(/Everything goes under a new page/)).toHaveTextContent(
      "in Engineering. Whoever can open that place sees the pages as they arrive.",
    );
    await user.click(screen.getByRole("button", { name: /^Import 4,212 pages/ }));
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    expect(api.calls(START)[0]?.body).toMatchObject({
      parent: { in: "space", space_id: engineering.id },
    });
  });

  it("keeps the report and the choices when another import is in the way, and says so", async () => {
    const { user } = await openImport({
      imports: [ready],
      more: { [START]: () => apiFailure("import_running") },
    });
    await user.click(await screen.findByRole("button", { name: "Tick none" }));
    await user.click(screen.getByRole("button", { name: "Import 4,212 pages" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The import was not started. Another import is running in this workspace, and one runs at a time. Yours stays ready: start it when the other one is done.",
    );
    expect(screen.getByText("0 of 3 are ticked.")).toBeInTheDocument();
    expect(await heading("What will be imported")).toBeInTheDocument();
  });

  it("starts nothing from an export without a note that becomes a page", async () => {
    await openImport({ imports: [readyWith({ importable: 0, skipped: 4300, ...labels([]) })] });
    expect(await screen.findByRole("button", { name: "Import 0 pages" })).toBeDisabled();
  });

  it("discards the upload only after a question, and then without importing anything", async () => {
    const { user, api, server } = await openImport({ imports: [ready] });
    api.mock({
      [`DELETE ${W}/imports/{import_id}`]: () => {
        server.put(anImport({ is: "cancelled", left: { is: "nothing" } }));
        return null;
      },
    });
    await user.click(await screen.findByRole("button", { name: "Discard…" }));
    // One press beside "Import" must not throw away what took an hour to send.
    const question = await screen.findByRole("alertdialog", { name: "Discard this upload?" });
    expect(question).toHaveTextContent("To import it later it has to be uploaded again");
    expect(api.calls(`DELETE ${W}/imports/{import_id}`)).toHaveLength(0);
    await user.click(within(question).getByRole("button", { name: "Discard upload" }));
    // The question closes over a step that is gone: the focus is on what took its place.
    await waitFor(async () => expect(await heading("This upload was discarded")).toHaveFocus());
    expect(api.calls(START)).toHaveLength(0);
  });
});
