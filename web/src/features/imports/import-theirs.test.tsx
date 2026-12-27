import { screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import type { Import, ImportStatus } from "@/api/types";
import { testId } from "@/test/ids";
import { W } from "@/test/workspace";

import {
  bens,
  done,
  leftPages,
  named,
  openImport,
  path,
  readyWith,
  root,
  skipped,
} from "./testing";

vi.mock("@/api/upload", () => ({ uploadImport: vi.fn() }));

const DELETE = `DELETE ${W}/imports/{import_id}`;
const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 2, name });

/** Opens somebody else's import as an admin of the workspace. */
function openTheirs(theirs: Import) {
  return openImport({
    imports: [theirs],
    items: [skipped(3)],
    role: "admin",
    at: `${path}?import=${theirs.id}`,
    more: { [DELETE]: () => null },
  });
}

const main = () => screen.getByRole("main");

describe("somebody else's import, for an admin", () => {
  it("says whose it is and how much, and nothing of what it is about", async () => {
    const { status } = readyWith({ labels: { is: "private" } });
    const { api } = await openTheirs(bens(status));
    expect(await heading("An export of Ben waits to be imported")).toBeInTheDocument();
    expect(main()).toHaveTextContent("It is not yours.");
    const numbers = [...main().querySelectorAll("dt")].map((line, at) => [
      line.textContent,
      main().querySelectorAll("dd")[at]?.textContent,
    ]);
    expect(numbers).toEqual([
      ["Notes in the export", "4,300"],
      ["Notes that become pages", "4,212"],
      ["Notes that are left out", "88"],
      ["Files and pictures", "1,203"],
    ]);
    // No choice is the admin's to make, and no note or label is theirs to read.
    expect(screen.queryByRole("button", { name: /^Import / })).not.toBeInTheDocument();
    expect(screen.queryByRole("list", { name: "Labels of the export" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /one by one/ })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Choose/ })).not.toBeInTheDocument();
    expect(api.calls(`GET ${W}/imports/{import_id}/items`)).toHaveLength(0);
  });

  it("never shows the name of the file, even where the server sends it: it is the title of a note", async () => {
    const { status } = readyWith({ labels: { is: "private" } });
    const told = { ...bens(status), file: named("My diagnosis.zip") };
    const { user } = await openTheirs(told);
    await heading("An export of Ben waits to be imported");
    expect(document.body).not.toHaveTextContent("My diagnosis");
    await user.click(screen.getByRole("button", { name: "Back to the start" }));
    expect(await screen.findByRole("link", { name: /An import of Ben/ })).toBeInTheDocument();
    expect(document.body).not.toHaveTextContent("My diagnosis");
  });

  it("can be discarded, after a question that names whose it is", async () => {
    const { status } = readyWith({ labels: { is: "private" } });
    const theirs = bens(status);
    const { user, api } = await openTheirs(theirs);
    await user.click(await screen.findByRole("button", { name: "Discard…" }));
    const question = await screen.findByRole("alertdialog", { name: "Discard the upload of Ben?" });
    expect(api.calls(DELETE)).toHaveLength(0);
    await user.click(within(question).getByRole("button", { name: "Discard upload" }));
    await waitFor(() => expect(api.calls(DELETE)).toHaveLength(1));
    expect(api.calls(DELETE)[0]?.path).toMatchObject({ import_id: theirs.id });
  });

  it("is not said to come from another tab of the admin's while it is uploaded", async () => {
    await openTheirs(bens({ is: "uploading" }));
    expect(await heading("Ben is uploading an export")).toBeInTheDocument();
    expect(main()).not.toHaveTextContent(/another tab|another device/);
    expect(screen.getByRole("button", { name: "Discard…" })).toBeInTheDocument();
  });

  it("shows how far it is while it runs, and can be stopped after a question", async () => {
    const status: ImportStatus = { is: "running", root_page_id: root.id, done: 1204, total: 4212 };
    const { user, api } = await openTheirs(bens(status));
    expect(await heading("An import of Ben is running")).toBeInTheDocument();
    expect(screen.getByRole("progressbar", { name: "Import" })).toHaveAttribute(
      "aria-valuetext",
      "1,204 of 4,212 notes",
    );
    // Where the pages arrive is not the admin's to follow.
    expect(within(main()).queryByRole("link", { name: /Imported from Trilium/ })).toBeNull();
    await user.click(screen.getByRole("button", { name: "Stop import…" }));
    const question = await screen.findByRole("alertdialog", { name: "Stop this import?" });
    await user.click(within(question).getByRole("button", { name: "Stop import" }));
    await waitFor(() => expect(api.calls(DELETE)).toHaveLength(1));
  });

  it("is not called the admin's own when it is done", async () => {
    await openTheirs(bens(done.status));
    expect(await heading("An import of Ben is done")).toBeInTheDocument();
    expect(main()).not.toHaveTextContent(/Your notes are here|notes\.zip/);
    expect(main()).toHaveTextContent("Pages that were made4,200");
    expect(screen.queryByRole("button", { name: /^(Discard|Stop)/ })).not.toBeInTheDocument();
  });

  it("says what went wrong and how much was made, in words that name nothing", async () => {
    await openTheirs(bens({ is: "failed", problem: "no_room", left: leftPages(12) }));
    expect(await heading("An import of Ben failed")).toBeInTheDocument();
    expect(main()).toHaveTextContent(
      "The workspace has no room for the files of this export. 12 pages had been made until then, and stay.",
    );
  });

  it("says so of an import whose owner's account is gone", async () => {
    const orphan = { ...bens({ is: "analysing" }, 11), by: null };
    await openTheirs(orphan);
    expect(
      await heading("Zettel is reading an export of somebody whose account was deleted"),
    ).toBeInTheDocument();
  });

  it("is the reader's own view when it is theirs, whatever their role", async () => {
    await openImport({
      imports: [done],
      role: "admin",
      at: `${path}?import=${done.id}`,
    });
    expect(await heading("Your notes are here")).toBeInTheDocument();
    expect(testId("ImportId", 4)).toBe(done.id);
  });
});
