import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import type { TagCandidate } from "@/api/types";
import { readStored } from "@/lib/storage";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";
import { mine, W } from "@/test/workspace";

import { noChoices, readChoices } from "./choices";
import { anImport, done, openImport, ready, readyWith, running } from "./testing";

vi.mock("@/api/upload", () => ({ uploadImport: vi.fn() }));

const ONE = `GET ${W}/imports/{import_id}`;
const START = `POST ${W}/imports/{import_id}/start`;
const DELETE = `DELETE ${W}/imports/{import_id}`;
const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 2, name });
const importButton = () => screen.findByRole("button", { name: /^Import [\d,]+ pages/ });
const tick = () => act(() => vi.advanceTimersByTimeAsync(2100));
/** The sentence that says where the pages go. */
const place = () => screen.getByText(/Everything goes under a new page/);
const inEngineering = () => waitFor(() => expect(place()).toHaveTextContent("in Engineering."));

/** So many labels, the first on most pages. */
const manyLabels = (count: number): TagCandidate[] =>
  Array.from({ length: count }, (_, n) => ({ name: `label-${n + 1}`, pages: count - n }));
const withLabels = (count: number) =>
  readyWith({ labels: { is: "shown", tags: manyLabels(count) } });

describe("starting an import", () => {
  it("sends one request, however fast the button is pressed twice", async () => {
    const answer = deferred();
    const { api } = await openImport({
      imports: [ready],
      more: {
        [START]: async () => {
          await answer.promise;
          return running(0);
        },
      },
    });
    const button = await importButton();
    // Both presses arrive before the screen is drawn again, as on a slow device.
    act(() => {
      fireEvent.click(button);
      fireEvent.click(button);
    });
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    answer.resolve();
    expect(await heading(/^Importing/)).toBeInTheDocument();
    expect(api.calls(START)).toHaveLength(1);
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says that nobody knows whether it was started when no answer came, and asks what it is now", async () => {
    const { user, api } = await openImport({
      imports: [ready],
      more: { [START]: () => apiFailure("unavailable") },
    });
    const asked = api.calls(ONE).length;
    await user.click(await importButton());
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "We don't know if the import was started. The server did not say. What is shown here was asked for again: check it before you do anything else.",
    );
    await waitFor(() => expect(api.calls(ONE).length).toBeGreaterThan(asked));
  });

  it("asks before the pages go to where a public link shows them, and starts with the yes", async () => {
    const { user, api } = await openImport({
      imports: [ready],
      more: {
        [START]: ({ query }) =>
          query["public"] === "accept" ? running(0) : apiFailure("would_be_public"),
      },
    });
    await user.click(await importButton());
    const question = await screen.findByRole("alertdialog", {
      name: "Make the imported pages public?",
    });
    expect(question).toHaveTextContent(
      "Anybody with the link of a page above it will be able to read the imported pages, without an account.",
    );
    // A question, and no failure of the import.
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await user.click(within(question).getByRole("button", { name: "Import and make public" }));
    expect(await heading(/^Importing/)).toBeInTheDocument();
    const sent = api.calls(START);
    expect(sent.map(({ query }) => query["public"])).toEqual(["ask", "accept"]);
    // The yes is to what was asked about: the same place and the same labels.
    expect(sent[1]?.body).toEqual(sent[0]?.body);
  });

  it("starts nothing after Cancel at that question, and leaves the import as it was", async () => {
    const { user, api } = await openImport({
      imports: [ready],
      more: { [START]: () => apiFailure("would_be_public") },
    });
    await user.click(await importButton());
    const question = await screen.findByRole("alertdialog");
    await user.click(within(question).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(await heading("What will be imported")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(api.calls(START)).toHaveLength(1);
    expect(await importButton()).toBeEnabled();
  });

  it("is held back while the report may be out of date, and asks until it is not", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    const { api, server } = await openImport({
      imports: [ready],
      more: { [START]: () => apiFailure("import_running") },
    });
    const button = await importButton();
    // The refusal makes the screen ask what the import is now, and the server is away.
    api.mock({ [ONE]: () => apiFailure("unavailable") });
    await user.click(button);
    expect(await screen.findByRole("note")).toHaveTextContent(
      "The server could not be asked whether this is still so just now.",
    );
    expect(await importButton()).toBeDisabled();
    // A report does not move by itself, and is asked for again all the same after a failure.
    api.mock(server.handlers);
    await tick();
    await waitFor(() => expect(screen.queryByRole("note")).not.toBeInTheDocument());
    expect(await importButton()).toBeEnabled();
  });
});

describe("what was chosen for an import", () => {
  /** Unticks a label, leaves the other files out and chooses Engineering. */
  async function choose(user: ReturnType<typeof userEvent.setup>) {
    await user.click(await screen.findByRole("checkbox", { name: "todo" }));
    await user.click(screen.getByRole("radio", { name: "Leave them out" }));
    await user.click(screen.getByRole("button", { name: "Choose another place…" }));
    const picker = await screen.findByRole("dialog", { name: /Where should the imported/ });
    await user.click(await within(picker).findByRole("treeitem", { name: "Engineering" }));
    await inEngineering();
  }

  function expectChosen() {
    expect(screen.getByRole("checkbox", { name: "todo" })).not.toBeChecked();
    expect(screen.getByRole("checkbox", { name: "project" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "Leave them out" })).toBeChecked();
    expect(place()).toHaveTextContent("in Engineering.");
    expect(screen.getByRole("button", { name: "Import 4,212 pages with 2 tags" })).toBeEnabled();
  }

  it("is still chosen after leaving the screen, and after loading the page anew", async () => {
    const first = await openImport({ imports: [ready] });
    await choose(first.user);
    await act(() => first.router.navigate({ to: "/w/$slug", params: { slug: "family" } }));
    await act(() =>
      first.router.navigate({ to: "/w/$slug/settings/import", params: { slug: "family" } }),
    );
    await heading("What will be imported");
    await inEngineering();
    expectChosen();

    first.unmount();
    await openImport({ imports: [ready] });
    await heading("What will be imported");
    await inEngineering();
    expectChosen();
  });

  it("is not the next import's", async () => {
    const first = await openImport({ imports: [ready] });
    await choose(first.user);
    first.unmount();
    await openImport({ imports: [{ ...ready, id: testId("ImportId", 5) }] });
    expect(await screen.findByRole("checkbox", { name: "todo" })).toBeChecked();
    expect(screen.getByRole("radio", { name: "Put them at the end of their page" })).toBeChecked();
    expect(place()).not.toHaveTextContent("Engineering");
  });

  it("stays as it was when another report is only looked at", async () => {
    const first = await openImport({ imports: [ready] });
    await choose(first.user);
    first.unmount();
    // The report that waits in another workspace, say: opened, read, and left.
    const next = await openImport({ imports: [{ ...ready, id: testId("ImportId", 5) }] });
    await screen.findByRole("checkbox", { name: "todo" });
    next.unmount();
    // Nothing was chosen for it, so nothing is kept of it.
    expect(readStored("import-choices")).not.toContain(testId("ImportId", 5));
    expect(readStored("import-choices")).toContain(ready.id);
    await openImport({ imports: [ready] });
    await heading("What will be imported");
    await inEngineering();
    expectChosen();
  });

  it("falls back to the reader's own space when the place that was chosen is gone, and says so", async () => {
    const first = await openImport({ imports: [ready] });
    await choose(first.user);
    first.unmount();
    // Engineering was deleted meanwhile.
    const { user, api } = await openImport({
      imports: [ready],
      spaces: [mine],
      more: { [START]: () => running(0) },
    });
    await heading("What will be imported");
    expect(
      await screen.findByText("The place that you had chosen is not there any more."),
    ).toBeInTheDocument();
    expect(place()).toHaveTextContent("in your private space.");
    expect(place()).not.toHaveTextContent("this space");
    await user.click(await importButton());
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    expect(api.calls(START)[0]?.body).toMatchObject({
      parent: { in: "space", space_id: mine.id },
    });
  });

  it("says that the place is gone, and not the import, when the server does not have the place", async () => {
    const { user } = await openImport({
      imports: [ready],
      more: { [START]: () => apiFailure("not_found") },
    });
    await choose(user);
    await user.click(await importButton());
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(
      "The import was not started. That place is not there any more. Choose another one.",
    );
    expect(alert).not.toHaveTextContent("This import");
    // The import is still there, and goes to the reader's own space unless they choose again.
    expect(await heading("What will be imported")).toBeInTheDocument();
    await waitFor(() => expect(place()).toHaveTextContent("in your private space."));
    expect(readChoices(ready.id).parent).toBeNull();
    expect(screen.getByRole("checkbox", { name: "todo" })).not.toBeChecked();
  });

  it("is forgotten when the list says that the import is over, though its screen is not opened", async () => {
    const first = await openImport({ imports: [ready] });
    await first.user.click(await screen.findByRole("checkbox", { name: "todo" }));
    await waitFor(() => expect(readChoices(ready.id).unticked).toEqual(["todo"]));
    first.unmount();
    // It was discarded elsewhere. The start lists it, and nobody opens it.
    await openImport({ imports: [anImport({ is: "cancelled", left: { is: "nothing" } })] });
    await heading("Start with an export from Trilium");
    await waitFor(() => expect(readChoices(ready.id)).toEqual(noChoices));
  });

  it("is forgotten when the server does not have the import any more", async () => {
    const first = await openImport({ imports: [ready] });
    await first.user.click(await screen.findByRole("checkbox", { name: "todo" }));
    await waitFor(() => expect(readChoices(ready.id).unticked).toEqual(["todo"]));
    first.unmount();
    await openImport({ imports: [], at: `/w/family/settings/import?import=${ready.id}` });
    await heading("This import is not here");
    await waitFor(() => expect(readChoices(ready.id)).toEqual(noChoices));
  });

  it("is forgotten when the import is started", async () => {
    const { user } = await openImport({
      imports: [ready],
      more: { [START]: () => running(0) },
    });
    await user.click(await screen.findByRole("checkbox", { name: "todo" }));
    await waitFor(() => expect(readChoices(ready.id).unticked).toEqual(["todo"]));
    await user.click(await importButton());
    await heading(/^Importing/);
    expect(readChoices(ready.id)).toEqual(noChoices);
  });

  it("is forgotten when the upload is discarded", async () => {
    const { user } = await openImport({ imports: [ready], more: { [DELETE]: () => null } });
    await user.click(await screen.findByRole("checkbox", { name: "todo" }));
    await waitFor(() => expect(readChoices(ready.id).unticked).toEqual(["todo"]));
    await user.click(screen.getByRole("button", { name: "Discard…" }));
    const question = await screen.findByRole("alertdialog", { name: "Discard this upload?" });
    await user.click(within(question).getByRole("button", { name: "Discard upload" }));
    await waitFor(() => expect(readChoices(ready.id)).toEqual(noChoices));
  });

  it("is forgotten when the import turns out to be over", async () => {
    const first = await openImport({ imports: [ready] });
    await first.user.click(await screen.findByRole("checkbox", { name: "todo" }));
    await waitFor(() => expect(readChoices(ready.id).unticked).toEqual(["todo"]));
    first.unmount();
    // It was dropped by the server in the meantime, as an upload is that nobody starts.
    await openImport({
      imports: [anImport({ is: "cancelled", left: { is: "nothing" } })],
      at: `/w/family/settings/import?import=${ready.id}`,
    });
    await heading("This upload was discarded");
    expect(readChoices(ready.id)).toEqual(noChoices);
  });
});

describe("an export with more labels than anybody reads", () => {
  it("draws the ones on most pages, and all of them on request, with the focus on the first new one", async () => {
    const { user } = await openImport({ imports: [withLabels(120)] });
    const list = await screen.findByRole("list", { name: "Labels of the export" });
    expect(within(list).getAllByRole("checkbox")).toHaveLength(30);
    expect(within(list).getByRole("checkbox", { name: "label-30" })).toBeInTheDocument();
    expect(screen.getByText(/The 30 that are on most pages are shown\./)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Show all 120" }));
    await waitFor(() => expect(within(list).getAllByRole("checkbox")).toHaveLength(120));
    await waitFor(() =>
      expect(within(list).getByRole("checkbox", { name: "label-31" }).closest("li")).toHaveFocus(),
    );
    expect(screen.queryByRole("button", { name: /^Show all/ })).not.toBeInTheDocument();
  });

  it("finds one that is not drawn, and sends the ones that are not drawn too", async () => {
    const { user, api } = await openImport({
      imports: [withLabels(120)],
      more: { [START]: () => running(0) },
    });
    await user.type(await screen.findByRole("textbox", { name: "Find a label" }), "label-119");
    const list = screen.getByRole("list", { name: "Labels of the export" });
    await user.click(await within(list).findByRole("checkbox", { name: "label-119" }));
    expect(screen.getByText("119 of 120 are ticked.")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Import 4,212 pages with 119 tags" }));
    await waitFor(() => expect(api.calls(START)).toHaveLength(1));
    // Every label but that one, the ninety that were never drawn among them.
    const others = manyLabels(120).flatMap(({ name }) => (name === "label-119" ? [] : [name]));
    expect(api.calls(START)[0]?.body).toMatchObject({ tags: others });
  });
});

describe("discarding an upload", () => {
  it("takes one that is gone already for discarded: somebody else was quicker", async () => {
    const { user, server, api } = await openImport({
      imports: [ready],
      more: { [DELETE]: () => apiFailure("not_found") },
    });
    await user.click(await screen.findByRole("checkbox", { name: "todo" }));
    await waitFor(() => expect(readChoices(ready.id).unticked).toEqual(["todo"]));
    await user.click(screen.getByRole("button", { name: "Discard…" }));
    const question = await screen.findByRole("alertdialog", { name: "Discard this upload?" });
    server.drop(ready);
    await user.click(within(question).getByRole("button", { name: "Discard upload" }));
    // The question closes without a word about a failure, and the screen says what is so.
    expect(await heading("This import is not here")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(api.calls(DELETE)).toHaveLength(1);
    // It went as it was meant to, so what was chosen for it goes too.
    expect(readChoices(ready.id)).toEqual(noChoices);
  });
});

describe("a step that takes the place of another", () => {
  it("leaves the focus where it is, for somebody who is elsewhere in the app", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { server } = await openImport({ imports: [running(4200)] });
    await heading(/^Importing/);
    const elsewhere = screen.getByRole("link", { name: "Home" });
    act(() => elsewhere.focus());
    expect(elsewhere).toHaveFocus();
    server.put(done);
    await tick();
    await heading("Your notes are here");
    expect(elsewhere).toHaveFocus();
  });
});
