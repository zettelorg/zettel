import { QueryClientProvider, useQuery } from "@tanstack/react-query";
import { act, render, screen, waitFor } from "@testing-library/react";
import type { ReactNode } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import type { ApiErrorCode } from "@/api/types";
import { deferred } from "@/test/deferred";
import { errorStatuses } from "@/test/error-statuses";
import { freshQueryClient } from "@/test/render-app";
import { UiProvider } from "@/ui";

import { READ_AFTER_MS, useChange, type ChangeOptions } from "./change";
import { Failures } from "./failures";
import { refusals } from "./refusals";

function refused(code: ApiErrorCode): ApiError {
  const body = { code, message: `the server about ${code}`, field: null, made: null };
  return new ApiError(errorStatuses[code], body.message, body);
}

interface Rename {
  id: string;
  name: string;
}

type Options = Partial<ChangeOptions<Rename, null>>;

/** A list with one way to change a row, as the settings screens have it. */
function Rows({ send, options }: { send: (input: Rename) => Promise<null>; options: Options }) {
  const change = useChange({
    send,
    row: ({ id }) => id,
    notDone: ({ name }) => `${name} was not renamed.`,
    ...options,
  });
  return (
    <>
      <Failures of={change.failures} />
      <button type="button" onClick={() => change.mutate({ id: "1", name: "Ana" })}>
        Rename Ana
      </button>
      <button type="button" onClick={() => change.mutate({ id: "2", name: "Ben" })}>
        Rename Ben
      </button>
      <button type="button" onClick={change.forget}>
        Go on
      </button>
      <p>{change.pending("1") ? "Ana is waiting" : "Ana is not waiting"}</p>
      {change.lost !== undefined && <p role="note">{change.lost}</p>}
    </>
  );
}

function show(send: (input: Rename) => Promise<null>, options: Options = {}) {
  const client = freshQueryClient();
  const around = (rows: ReactNode) => (
    <QueryClientProvider client={client}>
      <UiProvider>{rows}</UiProvider>
    </QueryClientProvider>
  );
  const { rerender } = render(around(<Rows send={send} options={options} />));
  // The list goes, as when its page is left. The rest of the app, toasts included, stays.
  return { leave: () => rerender(around(null)) };
}

/** A toast, by its title. Its text is on the page a second time, for screen readers. */
const toasts = (title: string) => screen.queryAllByRole("heading", { name: title, hidden: true });
const click = (name: string) => act(() => screen.getByRole("button", { name }).click());

afterEach(() => {
  vi.useRealTimers();
});

describe("a change whose place is still on the screen", () => {
  it("says there what did not happen, to whom, and why, and not in a toast", async () => {
    show(() => Promise.reject(refused("conflict")));
    click("Rename Ana");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Ana was not renamed. The server about conflict",
    );
    expect(toasts("Ana was not renamed. The server about conflict")).toHaveLength(0);
  });

  it("keeps one row's failure when another row fails as well", async () => {
    show(() => Promise.reject(refused("conflict")));
    click("Rename Ana");
    await screen.findByText(/^Ana was not renamed/);
    click("Rename Ben");
    expect(await screen.findByText(/^Ben was not renamed/)).toBeInTheDocument();
    expect(screen.getByText(/^Ana was not renamed/)).toBeInTheDocument();
  });

  it("says which row is waiting, and takes its failure away when it is tried again", async () => {
    const second = deferred();
    const send = vi
      .fn<(input: Rename) => Promise<null>>()
      .mockRejectedValueOnce(refused("conflict"))
      .mockImplementationOnce(async () => {
        await second.promise;
        return null;
      });
    show(send);
    click("Rename Ana");
    await screen.findByText(/^Ana was not renamed/);

    click("Rename Ana");
    expect(await screen.findByText("Ana is waiting")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    second.resolve();
    expect(await screen.findByText("Ana is not waiting")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("does not say that it was not done when no answer came: nobody knows", async () => {
    show(() => Promise.reject(new TypeError("Failed to fetch")));
    click("Rename Ana");
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("We don't know if this went through.");
    expect(alert).not.toHaveTextContent("was not renamed");
    expect(alert).not.toHaveTextContent(/try again/i);
  });

  it("does not say it either when the server broke over the change", async () => {
    show(() => Promise.reject(refused("internal")));
    click("Rename Ana");
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("We don't know if this went through.");
    expect(alert).not.toHaveTextContent("was not renamed");
  });

  it("says that what is shown was asked for again only when it was", async () => {
    // The list that the change is about, which the server cannot be asked for either.
    const List = () => {
      useQuery({ queryKey: ["names"], queryFn: () => Promise.reject(new Error("away")) });
      return null;
    };
    const client = freshQueryClient();
    render(
      <QueryClientProvider client={client}>
        <UiProvider>
          <List />
          <Rows
            send={() => Promise.reject(new TypeError("Failed to fetch"))}
            options={{ settled: () => client.invalidateQueries({ queryKey: ["names"] }) }}
          />
        </UiProvider>
      </QueryClientProvider>,
    );
    click("Rename Ana");
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(
      "We don't know if this went through. The server did not say, and what is shown here could not be asked for again. Reload the page and check it before you do anything else.",
    );
    expect(alert).not.toHaveTextContent("was asked for again:");
  });

  it("says that it was asked for again when the server answered that", async () => {
    const client = freshQueryClient();
    show(() => Promise.reject(new TypeError("Failed to fetch")), {
      settled: () => client.invalidateQueries(),
    });
    click("Rename Ana");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "We don't know if this went through. The server did not say. What is shown here was asked for again: check it before you do anything else.",
    );
  });

  it("says what to do instead, where nothing on the screen shows whether it was done", async () => {
    show(() => Promise.reject(new TypeError("Failed to fetch")), {
      unknown: ({ name }) => `We don't know if ${name} was renamed.`,
      look: "Ask Ana.",
    });
    click("Rename Ana");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      /^We don't know if Ana was renamed\. Ask Ana\.$/,
    );
  });

  it("hands the form that made it the sentence for an answer that never came, and none for a refusal", async () => {
    const send = vi
      .fn<(input: Rename) => Promise<null>>()
      .mockRejectedValueOnce(refused("conflict"))
      .mockRejectedValueOnce(new TypeError("Failed to fetch"));
    show(send, { unknown: ({ name }) => `We don't know if ${name} was renamed.` });
    click("Rename Ana");
    await screen.findByText(/^Ana was not renamed/);
    expect(screen.queryByRole("note")).not.toBeInTheDocument();
    click("Rename Ana");
    expect(await screen.findByRole("note")).toHaveTextContent(
      /^We don't know if Ana was renamed\. The server did not say\./,
    );
  });

  it("uses the screen's own words, as the screen has them when it is drawn", async () => {
    const own = refusals(["conflict", "The name is taken."]);
    show(() => Promise.reject(refused("conflict")), { known: () => own });
    click("Rename Ana");
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Ana was not renamed. The name is taken.",
    );
  });

  it("says nothing about a refusal that means it is done already", async () => {
    const send = vi.fn(() => Promise.reject(refused("not_found")));
    show(send, { wanted: ["not_found"] });
    click("Rename Ana");
    await waitFor(() => expect(send).toHaveBeenCalledOnce());
    await screen.findByText("Ana is not waiting");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("leaves a session that has ended to the sign-in dialog", async () => {
    const send = vi.fn(() => Promise.reject(refused("unauthenticated")));
    show(send);
    click("Rename Ana");
    await waitFor(() => expect(send).toHaveBeenCalledOnce());
    await screen.findByText("Ana is not waiting");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });
});

describe("a failure, when the person goes on", () => {
  it("stays while nobody can have read it, and goes once it was there long enough", async () => {
    show(() => Promise.reject(refused("conflict")));
    click("Rename Ana");
    await screen.findByText(/^Ana was not renamed/);
    // At once: it has been on the screen for a moment, and going on must not wipe it.
    click("Go on");
    expect(screen.getByText(/^Ana was not renamed/)).toBeInTheDocument();

    vi.useFakeTimers();
    vi.setSystemTime(Date.now() + READ_AFTER_MS);
    click("Go on");
    vi.useRealTimers();
    await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument());
  });

  it("leaves what is still on its way as it is", async () => {
    const answer = deferred();
    show(async () => {
      await answer.promise;
      return null;
    });
    click("Rename Ana");
    await screen.findByText("Ana is waiting");
    vi.useFakeTimers();
    vi.setSystemTime(Date.now() + READ_AFTER_MS);
    click("Go on");
    vi.useRealTimers();
    expect(screen.getByText("Ana is waiting")).toBeInTheDocument();
    answer.resolve();
    expect(await screen.findByText("Ana is not waiting")).toBeInTheDocument();
  });
});

describe("a change whose place has gone", () => {
  it("becomes a toast that still names what it was about", async () => {
    const answer = deferred();
    const { leave } = show(async () => {
      await answer.promise;
      return null;
    });
    click("Rename Ana");
    await screen.findByText("Ana is waiting");

    // The person leaves the page before the server has answered.
    leave();
    answer.reject(refused("conflict"));

    await waitFor(() =>
      expect(toasts("Ana was not renamed. The server about conflict")).toHaveLength(1),
    );
  });

  it("is said again in a toast when it goes before anyone could have read it", async () => {
    const { leave } = show(() => Promise.reject(refused("conflict")));
    click("Rename Ana");
    await screen.findByRole("alert");

    leave();

    await waitFor(() =>
      expect(toasts("Ana was not renamed. The server about conflict")).toHaveLength(1),
    );
  });

  it("is not repeated when it has been on the screen long enough to be read", async () => {
    const { leave } = show(() => Promise.reject(refused("conflict")));
    click("Rename Ana");
    await screen.findByRole("alert");

    vi.useFakeTimers();
    vi.setSystemTime(Date.now() + 5000);
    leave();
    vi.useRealTimers();

    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(toasts("Ana was not renamed. The server about conflict")).toHaveLength(0);
  });

  it("is left to the confirm dialog that asked for it, which says it itself", async () => {
    let failed: unknown = null;
    function Asked() {
      const change = useChange({
        send: (_input: Rename) => Promise.reject<null>(refused("conflict")),
        row: ({ id }) => id,
        notDone: ({ name }) => `${name} was not renamed.`,
      });
      const ask = () => {
        change.confirmed({ id: "1", name: "Ana" }).catch((error: unknown) => {
          failed = change.explain({ id: "1", name: "Ana" }, error);
        });
      };
      return (
        <>
          <Failures of={change.failures} />
          <button type="button" onClick={ask}>
            Confirm
          </button>
        </>
      );
    }
    const client = freshQueryClient();
    const around = (rows: ReactNode) => (
      <QueryClientProvider client={client}>
        <UiProvider>{rows}</UiProvider>
      </QueryClientProvider>
    );
    const { rerender } = render(around(<Asked />));
    click("Confirm");

    // The dialog gets the whole sentence, and the list does not say it as well.
    await waitFor(() => expect(failed).toBe("Ana was not renamed. The server about conflict"));
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    // Nor does a toast when the page goes right after.
    rerender(around(null));
    await new Promise((resolve) => setTimeout(resolve, 30));
    expect(toasts("Ana was not renamed. The server about conflict")).toHaveLength(0);
  });
});
