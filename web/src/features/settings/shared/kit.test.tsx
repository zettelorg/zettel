import { QueryClientProvider, useQuery } from "@tanstack/react-query";
import {
  createBrowserHistory,
  createMemoryHistory,
  createRootRoute,
  createRouter,
  RouterProvider,
  type RouterHistory,
} from "@tanstack/react-router";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { Users } from "lucide-react";
import { useState, type ReactNode } from "react";
import { describe, expect, it, vi } from "vitest";

import { ApiError } from "@/api/errors";
import { testTime } from "@/test/ids";
import { freshQueryClient } from "@/test/render-app";
import { ALERT_DIALOG_PATIENCE_MS, TextField } from "@/ui";

import { FormDialog } from "./form-dialog";
import { ListSection } from "./list";
import { SecretDialog, type Secret } from "./secret";

interface Row {
  id: string;
  name: string;
}

function Rows({ load }: { load: () => Promise<Row[]> }) {
  const query = useQuery({ queryKey: ["rows"], queryFn: load });
  return (
    <ListSection
      query={query}
      what="the rows"
      caption="Rows"
      columns={[
        { id: "name", header: "Name", cell: (row: Row) => row.name },
        { id: "id", header: "Id", show: "wide", cell: (row: Row) => row.id },
      ]}
      rowKey={(row) => row.id}
      actions={(row) => <button type="button">Remove {row.name}</button>}
      empty={{ icon: Users, title: "No rows yet", description: "Make the first one." }}
    />
  );
}

const freshClient = freshQueryClient();

function renderRows(load: () => Promise<Row[]>) {
  freshQueryClient();
  return render(
    <QueryClientProvider client={freshClient}>
      <Rows load={load} />
    </QueryClientProvider>,
  );
}

describe("ListSection", () => {
  it("is a table with the first column as each row's header", async () => {
    renderRows(() => Promise.resolve([{ id: "1", name: "Ana" }]));
    const table = await screen.findByRole("table", { name: "Rows" });
    expect(within(table).getByRole("columnheader", { name: "Name" })).toBeInTheDocument();
    expect(within(table).getByRole("columnheader", { name: "Actions" })).toBeInTheDocument();
    expect(within(table).getByRole("rowheader", { name: "Ana" })).toBeInTheDocument();
    expect(within(table).getByRole("button", { name: "Remove Ana" })).toBeInTheDocument();
  });

  it("is marked busy while the rows are on their way", () => {
    renderRows(() => new Promise(() => undefined));
    expect(screen.getByRole("table", { name: "Rows, loading" })).toHaveAttribute(
      "aria-busy",
      "true",
    );
  });

  it("says what an empty list is for, instead of an empty table", async () => {
    renderRows(() => Promise.resolve([]));
    expect(await screen.findByText("No rows yet")).toBeInTheDocument();
    expect(screen.getByText("Make the first one.")).toBeInTheDocument();
    expect(screen.queryByRole("table")).not.toBeInTheDocument();
  });

  it("keeps its rows when asking again fails", async () => {
    const load = vi
      .fn<() => Promise<Row[]>>()
      .mockResolvedValueOnce([{ id: "1", name: "Ana" }])
      .mockRejectedValue(new Error("offline"));
    renderRows(load);
    await screen.findByRole("rowheader", { name: "Ana" });

    await freshClient.refetchQueries({ queryKey: ["rows"] });

    expect(load).toHaveBeenCalledTimes(2);
    expect(screen.getByRole("rowheader", { name: "Ana" })).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("says what could not be loaded, and loads it again when asked", async () => {
    const user = userEvent.setup();
    const body = {
      code: "unavailable",
      message: "database unreachable",
      field: null,
      made: null,
    } as const;
    const load = vi
      .fn<() => Promise<Row[]>>()
      .mockRejectedValueOnce(new ApiError(503, "unavailable", body))
      .mockResolvedValue([{ id: "1", name: "Ana" }]);
    renderRows(load);

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Could not load the rows. Something went wrong on the server. Try again.",
    );
    await user.click(screen.getByRole("button", { name: "Try again" }));
    expect(await screen.findByRole("rowheader", { name: "Ana" })).toBeInTheDocument();
  });
});

const link: Secret = {
  kind: "invite_link",
  value: "https://notes.example.org/invite#" + "ab".repeat(32),
  expiresAt: testTime("2027-01-01T12:00:00Z"),
};

/** The dialog holds the address still while it is open, so it needs a router around it. */
async function renderAtAnAddress(ui: ReactNode, history: RouterHistory = createMemoryHistory()) {
  const router = createRouter({
    routeTree: createRootRoute({ component: () => ui }),
    history,
  });
  render(<RouterProvider router={router} />);
  await screen.findByRole("dialog");
}

function Shown({ onClose }: { onClose: () => void }) {
  const [secret, setSecret] = useState<Secret | null>(link);
  return (
    <SecretDialog
      secret={secret}
      onClose={() => {
        setSecret(null);
        onClose();
      }}
    />
  );
}

describe("SecretDialog", () => {
  it("shows the link to copy, and says that it will not be shown again", async () => {
    await renderAtAnAddress(<SecretDialog secret={link} onClose={() => undefined} />);
    const dialog = screen.getByRole("dialog", { name: "Copy the invite link" });
    expect(within(dialog).getByLabelText("Invite link")).toHaveValue(link.value);
    expect(within(dialog).getByRole("note")).toHaveTextContent(
      "This link is shown only this once. Copy it now and send it to the person you are inviting. If it gets lost, make a new link for this invite.",
    );
    expect(within(dialog).getByText(/^Works until .*2027/)).toBeInTheDocument();
  });

  it("says of the address of a public link what it lets anybody do, and that it has no end of its own", async () => {
    const address = `https://notes.example.org/shared/${"cd".repeat(32)}`;
    await renderAtAnAddress(
      <SecretDialog
        secret={{ kind: "public_link", value: address, expiresAt: null }}
        onClose={() => undefined}
      />,
    );
    const dialog = screen.getByRole("dialog", { name: "Copy the public link" });
    expect(within(dialog).getByLabelText("Public link")).toHaveValue(address);
    expect(within(dialog).getByRole("note")).toHaveTextContent(
      "This address is shown only this once. Copy it now and give it to whoever should read the page. Anybody who has it can read the page, without an account. If it gets lost, make a new address for the link. The old one then stops working.",
    );
    expect(within(dialog).getByText("Works until somebody ends it.")).toBeInTheDocument();
  });

  it("closes with the button that says it was copied", async () => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    await renderAtAnAddress(<Shown onClose={onClose} />);
    await user.click(screen.getByRole("button", { name: "I have copied it" }));
    expect(onClose).toHaveBeenCalledOnce();
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it.each([
    ["Escape", (user: ReturnType<typeof userEvent.setup>) => user.keyboard("{Escape}")],
    [
      "the close button",
      (user: ReturnType<typeof userEvent.setup>) =>
        user.click(screen.getByRole("button", { name: "Close" })),
    ],
  ])("asks before %s loses it", async (_way, leave) => {
    const user = userEvent.setup();
    const onClose = vi.fn();
    await renderAtAnAddress(<Shown onClose={onClose} />);

    await leave(user);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Close without the link? It cannot be shown again.",
    );
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByLabelText("Invite link")).toHaveValue(link.value);

    await user.click(screen.getByRole("button", { name: "Keep it open" }));
    expect(screen.getByRole("button", { name: "I have copied it" })).toBeInTheDocument();

    await user.keyboard("{Escape}");
    await user.click(await screen.findByRole("button", { name: "Close anyway" }));
    expect(onClose).toHaveBeenCalledOnce();
  });

  // The dialog can open where the button that asked for the secret was a moment ago.
  it("does not take the second tap of a double tap for 'I have copied it'", async () => {
    const onClose = vi.fn();
    await renderAtAnAddress(<Shown onClose={onClose} />);
    fireEvent.click(screen.getByRole("button", { name: "I have copied it" }), { detail: 2 });
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByLabelText("Invite link")).toHaveValue(link.value);
  });

  it("makes the browser ask before the tab is closed or reloaded", async () => {
    const leave = () => {
      const event = new Event("beforeunload", { cancelable: true });
      window.dispatchEvent(event);
      return event.defaultPrevented;
    };
    // Only the history of a real address bar listens to the window.
    const history = createBrowserHistory();
    try {
      expect(leave()).toBe(false);
      const user = userEvent.setup();
      await renderAtAnAddress(<Shown onClose={() => undefined} />, history);
      expect(leave()).toBe(true);

      await user.click(screen.getByRole("button", { name: "I have copied it" }));
      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      expect(leave()).toBe(false);
    } finally {
      history.destroy();
    }
  });

  it("is not there without a secret", () => {
    render(<SecretDialog secret={null} onClose={() => undefined} />);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});

describe("FormDialog", () => {
  function renderForm(props: { pending?: boolean; ready?: boolean; error?: string }) {
    const onSubmit = vi.fn();
    const onClose = vi.fn();
    render(
      <FormDialog
        title="New group"
        submitLabel="Create group"
        pending={props.pending ?? false}
        ready={props.ready ?? true}
        error={props.error ?? null}
        onSubmit={onSubmit}
        onClose={onClose}
      >
        <TextField label="Name" />
      </FormDialog>,
    );
    return { onSubmit, onClose };
  }

  it("sends with its button", async () => {
    const user = userEvent.setup();
    const { onSubmit } = renderForm({});
    await user.click(screen.getByRole("button", { name: "Create group" }));
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("sends with Enter in a field", async () => {
    const user = userEvent.setup();
    const { onSubmit } = renderForm({});
    await user.type(screen.getByLabelText("Name"), "x{Enter}");
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  // Whatever was to be sent did not start a request, so nothing is on its way.
  it("is not stuck after a send that started no request", () => {
    vi.useFakeTimers();
    try {
      const { onSubmit } = renderForm({});
      const form = screen.getByRole("dialog").querySelector("form");
      if (form === null) throw new Error("no form");
      fireEvent.submit(form);
      vi.advanceTimersByTime(1500);
      fireEvent.submit(form);
      expect(onSubmit).toHaveBeenCalledTimes(2);
    } finally {
      vi.useRealTimers();
    }
  });

  it("starts in its first field", async () => {
    renderForm({});
    await waitFor(() => expect(screen.getByLabelText("Name")).toHaveFocus());
  });

  it("does not send twice while the request is on its way", async () => {
    const user = userEvent.setup();
    const { onSubmit } = renderForm({ pending: true });
    await user.type(screen.getByLabelText("Name"), "x{Enter}");
    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Create group" })).toHaveAttribute(
      "aria-busy",
      "true",
    );
  });

  // A slow device draws the busy button only after the second press of a double click.
  it("sends once when it is pressed twice before it is drawn again", () => {
    const { onSubmit } = renderForm({});
    const form = screen.getByRole("dialog").querySelector("form");
    if (form === null) throw new Error("no form");
    fireEvent.submit(form);
    fireEvent.submit(form);
    expect(onSubmit).toHaveBeenCalledTimes(1);
  });

  it("can be sent again once its request has ended", () => {
    const onSubmit = vi.fn();
    const form = (pending: boolean) => (
      <FormDialog
        title="New group"
        submitLabel="Create group"
        pending={pending}
        onSubmit={onSubmit}
        onClose={vi.fn()}
      >
        <TextField label="Name" />
      </FormDialog>
    );
    const { rerender } = render(form(false));
    const send = () => {
      const sent = screen.getByRole("dialog").querySelector("form");
      if (sent !== null) fireEvent.submit(sent);
    };
    send();
    rerender(form(true));
    send();
    expect(onSubmit).toHaveBeenCalledTimes(1);
    // It failed, say, and the person tries again.
    rerender(form(false));
    send();
    expect(onSubmit).toHaveBeenCalledTimes(2);
  });

  it("does not send a form that is not ready", async () => {
    const user = userEvent.setup();
    const { onSubmit } = renderForm({ ready: false });
    await user.type(screen.getByLabelText("Name"), "x{Enter}");
    expect(onSubmit).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Create group" })).toBeDisabled();
  });

  // A request that was sent cannot be called back, so nothing may look as if it had been.
  it("stays while its request is on its way, whatever is pressed", async () => {
    const user = userEvent.setup();
    const { onClose } = renderForm({ pending: true });
    expect(screen.getByRole("button", { name: "Cancel" })).toBeDisabled();
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Close" }));
    expect(onClose).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog", { name: "New group" })).toBeInTheDocument();
  });

  it("lets go of a request that takes too long, and says that it may still go through", () => {
    vi.useFakeTimers();
    try {
      const { onClose } = renderForm({ pending: true });
      act(() => {
        vi.advanceTimersByTime(ALERT_DIALOG_PATIENCE_MS);
      });
      expect(screen.getByRole("status")).toHaveTextContent(
        "This is taking longer than usual. You can close this, but the request may still go through.",
      );
      const [leave] = screen.getAllByRole("button", { name: "Close" });
      expect(leave).toBeEnabled();
      if (leave !== undefined) fireEvent.click(leave);
      expect(onClose).toHaveBeenCalledOnce();
    } finally {
      vi.useRealTimers();
    }
  });

  it("shows a failure and closes with Cancel", async () => {
    const user = userEvent.setup();
    const { onClose } = renderForm({ error: "A group called Design exists already." });
    expect(screen.getByRole("alert")).toHaveTextContent("A group called Design exists already.");
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(onClose).toHaveBeenCalledOnce();
  });
});
