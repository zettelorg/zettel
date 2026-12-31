import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import { apiFailure } from "@/test/api-mock";
import { testId } from "@/test/ids";
import { W } from "@/test/workspace";

import {
  analysing,
  anImport,
  aZip,
  bens,
  done,
  leftPages,
  named,
  openImport,
  path,
  ready,
  uploadNetwork,
} from "./testing";
import { importUpload } from "./upload-store";

vi.mock("@/api/upload", () => ({ uploadImport: vi.fn() }));

const fileInput = () => screen.findByLabelText("The ZIP file from Trilium");
const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 2, name });

describe("the start of an import", () => {
  it("says how the export is made in Trilium, and that choosing a file imports nothing yet", async () => {
    await openImport();
    expect(await heading("Start with an export from Trilium")).toBeInTheDocument();
    const how = screen.getByRole("heading", { name: "First, in Trilium" }).parentElement;
    if (how === null) throw new Error("no steps");
    const steps = within(how)
      .getAllByRole("listitem")
      .map((step) => step.textContent);
    expect(steps[1]).toBe("Choose Export.");
    expect(steps[2]).toContain("choose the format HTML");
    expect(
      screen.getByText(/Choosing a file uploads it and imports nothing yet\./),
    ).toBeInTheDocument();
  });

  it("is listed in the settings for members, and not for guests, who are told why", async () => {
    await openImport();
    expect(await screen.findByRole("link", { name: "Import" })).toHaveAttribute("href", path);
  });

  it("tells a guest that they cannot import, and asks the server nothing", async () => {
    const { api } = await openImport({ role: "guest" });
    expect(await screen.findByText(/Guests of Family cannot import notes\./)).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Import" })).not.toBeInTheDocument();
    expect(api.calls(`GET ${W}/imports`)).toHaveLength(0);
  });

  it("says that the imports could not be loaded instead of offering a new one", async () => {
    await openImport({ more: { [`GET ${W}/imports`]: () => apiFailure("unavailable") } });
    expect(await screen.findByRole("alert")).toHaveTextContent("Could not load your imports.");
    expect(screen.queryByRole("button", { name: "Choose the ZIP file" })).not.toBeInTheDocument();
  });

  it("shows the import that waits for the reader instead of the start", async () => {
    await openImport({ imports: [ready, bens({ is: "analysing" })] });
    expect(await heading("What will be imported")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Choose the ZIP file" })).not.toBeInTheDocument();
  });

  it("lists the earlier imports, somebody else's by name, each leading to its result", async () => {
    const stopped = anImport(
      { is: "cancelled", left: leftPages(3) },
      { id: testId("ImportId", 2), file: named("old.zip") },
    );
    await openImport({
      imports: [
        done,
        stopped,
        bens({ is: "running", root_page_id: testId("PageId", 41), done: 1, total: 2 }),
      ],
      role: "admin",
    });
    const list = (await screen.findByRole("heading", { name: "Earlier imports" })).parentElement;
    if (list === null) throw new Error("no list");
    const rows = within(list).getAllByRole("link");
    expect(rows.map((row) => row.textContent.replace(/·.*$/, "·"))).toEqual([
      "notes.zipImported ·",
      "old.zipStopped part-way ·",
      "An import of BenRunning ·",
    ]);
    expect(rows[0]).toHaveAttribute("href", `${path}?import=${done.id}`);
    expect(screen.queryByRole("button", { name: "Show more" })).not.toBeInTheDocument();
  });

  it("shows the rest of a long list part by part, and says when a part did not come", async () => {
    const old = anImport(
      { is: "cancelled", left: { is: "nothing" } },
      { id: testId("ImportId", 2), file: named("old.zip") },
    );
    let away = true;
    const { api, user } = await openImport({
      more: {
        [`GET ${W}/imports`]: ({ query }) => {
          if (query["after"] === undefined) return { items: [done], next: done.id };
          return away ? apiFailure("unavailable") : { items: [old], next: null };
        },
      },
    });
    await user.click(await screen.findByRole("button", { name: "Show more" }));
    const again = await screen.findByRole("button", { name: "Try again" });
    expect(screen.getByRole("alert")).toHaveTextContent("The next imports could not be loaded.");
    // What was there stays.
    expect(screen.getByRole("link", { name: /notes\.zip/ })).toBeInTheDocument();
    away = false;
    await user.click(again);
    const next = await screen.findByRole("link", { name: /old\.zip/ });
    await waitFor(() => expect(next).toHaveFocus());
    expect(api.calls(`GET ${W}/imports`).at(-1)?.query).toEqual({ after: done.id });
    expect(screen.queryByRole("button", { name: /Show more|Try again/ })).not.toBeInTheDocument();
  });
});

describe("choosing the file", () => {
  it("refuses a file that is no ZIP before any of it is sent", async () => {
    const network = uploadNetwork();
    await openImport();
    // Dropped, or chosen with "all files": the dialog's filter is no protection.
    const user = userEvent.setup({ applyAccept: false });
    await user.upload(await fileInput(), new File(["%PDF-1.7"], "notes.pdf"));
    expect(await screen.findByRole("alert")).toHaveTextContent("“notes.pdf” is not a ZIP file.");
    expect(network.sent).toHaveLength(0);
  });

  it("shows how much has gone, of how much, and says honestly what is not known yet", async () => {
    const network = uploadNetwork();
    const { user } = await openImport();
    await user.upload(await fileInput(), aZip(2_000_000));
    expect(await heading("Uploading “notes.zip”")).toBeInTheDocument();
    act(() => {
      network.progress(500_000);
    });
    const bar = screen.getByRole("progressbar", { name: "Upload" });
    expect(bar).toHaveAttribute("aria-valuenow", "500000");
    expect(bar).toHaveAttribute("aria-valuemax", "2000000");
    expect(bar).toHaveAttribute("aria-valuetext", "500 kB of 2 MB");
    expect(screen.getByText("Working out how long this takes.")).toBeInTheDocument();

    act(() => {
      network.progress(2_000_000);
    });
    // Sent is not stored: nothing says "done" before the server has.
    expect(
      screen.getByText("All of it has gone. Waiting for the server to say that it has the file."),
    ).toBeInTheDocument();
  });

  it("stops when the person says so, and says that nothing was imported", async () => {
    const network = uploadNetwork();
    const { user } = await openImport();
    await user.upload(await fileInput(), aZip());
    await user.click(await screen.findByRole("button", { name: "Stop upload" }));
    expect(network.sent[0]?.signal.aborted).toBe(true);
    expect(await screen.findByRole("note")).toHaveTextContent(
      "The upload of “notes.zip” did not finishYou stopped the upload. Nothing was imported.",
    );
    // Back at the start, with the focus on its heading: the button that had it is gone.
    expect(await heading("Start with an export from Trilium")).toHaveFocus();
  });

  it("says how far a broken upload had come, and that it starts over", async () => {
    const network = uploadNetwork();
    const { user } = await openImport();
    await user.upload(await fileInput(), aZip(2_000_000));
    await heading(/^Uploading/);
    act(() => {
      network.progress(1_500_000);
    });
    act(() => {
      network.fail(new TypeError("network error"));
    });
    expect(await screen.findByRole("note")).toHaveTextContent(
      "The connection broke off: 1 MB of 2 MB had gone. Nothing was imported. An upload cannot be taken up where it stopped. Choose the file again to start over.",
    );
    // The screen says it, so no toast says it a second time.
    expect(screen.queryByText("The upload of “notes.zip” broke off")).not.toBeInTheDocument();
  });

  it("puts the server's refusal into words that say what to do", async () => {
    const network = uploadNetwork();
    const { user } = await openImport();
    await user.upload(await fileInput(), aZip());
    await heading(/^Uploading/);
    const body = {
      code: "payload_too_large",
      message: "too large",
      field: null,
      made: null,
    } as const;
    act(() => {
      network.fail(new ApiError(413, "too large", body));
    });
    expect(await screen.findByRole("note")).toHaveTextContent(
      "The server did not take the file. The file is larger than this server takes for one import. In Trilium, export a part of your notes at a time. Nothing was imported.",
    );
  });

  it("shows the import that the server got all the same, after an upload that broke off at the end", async () => {
    const network = uploadNetwork();
    const { user, server, api } = await openImport();
    await user.upload(await fileInput(), aZip());
    await heading(/^Uploading/);
    const asked = api.calls(`GET ${W}/imports`).length;
    // The last byte had gone, and the answer was lost on the way back.
    server.put(analysing);
    act(() => {
      network.fail(new TypeError("network error"));
    });
    expect(await heading("Reading the export")).toBeInTheDocument();
    expect(api.calls(`GET ${W}/imports`).length).toBeGreaterThan(asked);
    // What the upload said of its own end is not so, and is not said later either.
    expect(screen.queryByText(/did not finish/)).not.toBeInTheDocument();
    expect(importUpload.get()).toEqual({ is: "idle" });
  });

  it("does not follow the list to what is left of an upload that this tab stopped, until it has got further", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const user = userEvent.setup({ advanceTimers: vi.advanceTimersByTime });
    uploadNetwork();
    const { server, api } = await openImport();
    await user.upload(await fileInput(), aZip());
    await heading(/^Uploading/);
    // The server has not noticed yet that nothing more comes.
    server.put(anImport({ is: "uploading" }));
    await user.click(await screen.findByRole("button", { name: "Stop upload" }));
    expect(await screen.findByRole("note")).toHaveTextContent("You stopped the upload.");
    const asked = () => api.calls(`GET ${W}/imports`).length;
    await waitFor(() => expect(asked()).toBeGreaterThan(1));
    expect(screen.getByRole("heading", { level: 2 })).toHaveTextContent(
      "Start with an export from Trilium",
    );
    // The list is asked until it says what became of it: here the server had all of it.
    const before = asked();
    server.put(analysing);
    await act(() => vi.advanceTimersByTimeAsync(2100));
    await waitFor(() => expect(asked()).toBeGreaterThan(before));
    expect(await heading("Reading the export")).toBeInTheDocument();
  });

  it("shows the export that waits already, when the server refuses another one because of it", async () => {
    const network = uploadNetwork();
    const { user, server } = await openImport();
    await user.upload(await fileInput(), aZip());
    await heading(/^Uploading/);
    server.put(ready);
    const body = {
      code: "import_running",
      message: "one at a time",
      field: null,
      made: null,
    } as const;
    act(() => {
      network.fail(new ApiError(409, "one at a time", body));
    });
    expect(await heading("What will be imported")).toBeInTheDocument();
  });

  it("goes on while the person looks at something else, and is there when they come back", async () => {
    const network = uploadNetwork();
    const { user, router } = await openImport();
    await user.upload(await fileInput(), aZip(2_000_000));
    await heading(/^Uploading/);
    await act(() => router.navigate({ to: "/w/$slug", params: { slug: "family" } }));
    act(() => {
      network.progress(1_000_000);
    });
    expect(network.sent[0]?.signal.aborted).toBe(false);
    await act(() =>
      router.navigate({ to: "/w/$slug/settings/import", params: { slug: "family" } }),
    );
    expect(await screen.findByRole("progressbar", { name: "Upload" })).toHaveAttribute(
      "aria-valuenow",
      "1000000",
    );
  });

  it("tells somebody who went on working that the export is uploaded, and leads to it", async () => {
    const network = uploadNetwork();
    const { user, server, router } = await openImport();
    await user.upload(await fileInput(), aZip());
    await heading(/^Uploading/);
    await act(() => router.navigate({ to: "/w/$slug", params: { slug: "family" } }));
    server.put(analysing);
    act(() => {
      network.answer(analysing);
    });
    expect(await screen.findByText("“notes.zip” is uploaded")).toBeInTheDocument();
    expect(screen.getByText(/Nothing is imported until you start it\./)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Open the import" }));
    expect(await heading("Reading the export")).toBeInTheDocument();
  });

  it("shows the import once the server has the file, with the focus on what comes next", async () => {
    const network = uploadNetwork();
    const { user, server, router } = await openImport();
    await user.upload(await fileInput(), aZip());
    await heading(/^Uploading/);
    server.put(analysing);
    act(() => {
      network.answer(analysing);
    });
    expect(await heading("Reading the export")).toHaveFocus();
    expect(router.state.location.search).toEqual({ import: analysing.id });
    expect(screen.getByText(/nothing is imported until you start it/)).toBeInTheDocument();
  });
});

describe("while the server reads the export", () => {
  it("asks every two seconds, and shows the report as soon as there is one", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { server, api } = await openImport({ imports: [analysing] });
    await heading("Reading the export");
    const asked = () => api.calls(`GET ${W}/imports/{import_id}`).length;
    const before = asked();
    await act(() => vi.advanceTimersByTimeAsync(2100));
    await waitFor(() => expect(asked()).toBe(before + 1));
    server.put(ready);
    await act(() => vi.advanceTimersByTimeAsync(2100));
    expect(await heading("What will be imported")).toHaveFocus();
    // A report does not change by itself, so nothing more is asked.
    const then = asked();
    await act(() => vi.advanceTimersByTimeAsync(6000));
    expect(asked()).toBe(then);
  });

  it("says that another window is uploading, for an upload that is not this tab's", async () => {
    await openImport({ imports: [anImport({ is: "uploading" })] });
    expect(await heading("The export is arriving")).toBeInTheDocument();
    expect(
      screen.getByText(/is being uploaded from another tab or another device/),
    ).toBeInTheDocument();
  });

  it("discards the upload on request, and says what that meant", async () => {
    const { user, server, api } = await openImport({ imports: [analysing] });
    api.mock({
      [`DELETE ${W}/imports/{import_id}`]: () => {
        server.put(anImport({ is: "cancelled", left: { is: "nothing" } }));
        return null;
      },
    });
    await user.click(await screen.findByRole("button", { name: "Discard this upload…" }));
    const question = await screen.findByRole("alertdialog", { name: "Discard this upload?" });
    await user.click(within(question).getByRole("button", { name: "Discard upload" }));
    // The question closes over a step that is gone: the focus is on what took its place.
    await waitFor(async () => expect(await heading("This upload was discarded")).toHaveFocus());
    expect(
      screen.getByText(/^Nothing was imported, and nothing in the workspace was changed/),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Start over" }));
    expect(await heading("Start with an export from Trilium")).toBeInTheDocument();
  });
});
