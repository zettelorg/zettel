import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, describe, expect, it, vi } from "vitest";

import { apiFailure, type MockHandlers } from "@/test/api-mock";

import { ShareButton } from "./ShareButton";
import { accessChanged, levelSet } from "@/test/sharing";
import {
  ana,
  anEntry,
  ben,
  cy,
  design,
  general,
  gus,
  inherited,
  P,
  page_id,
  renderInWorkspace,
  restricted,
  serveSharing,
} from "./testing";

const fromGeneral = { from: "space", space_id: general, name: "General" } as const;
const outOfDate =
  "Who can open this page could not be reloaded, so it may be out of date. Nothing can be changed here until it is.";
const unknown = "We don't know if this went through.";

/** The answer never arrives: the connection broke after the request was sent. */
const lost = () => {
  throw new TypeError("Failed to fetch");
};

async function open(user = userEvent.setup()) {
  const view = renderInWorkspace(<ShareButton page={page_id} isPublic={false} />);
  await user.click(await screen.findByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
  await within(dialog).findByRole("list", { name: "Who can open this page" });
  return { user, dialog, ...view };
}

const line = (dialog: HTMLElement, name: string) => {
  const item = within(within(dialog).getByRole("list", { name: "Who can open this page" }))
    .getAllByRole("listitem")
    .find((one) => within(one).queryAllByText(name).length > 0);
  if (item === undefined) throw new Error(`no line for ${name}`);
  return item;
};

async function choose(user: ReturnType<typeof userEvent.setup>, name: string, option: string) {
  await user.click(await screen.findByRole("combobox", { name: `Access for ${name}` }));
  await user.click(await screen.findByRole("option", { name: option }));
}

describe("what a line says somebody can do", () => {
  it("is what they really can, when they inherit more than this page gives them", async () => {
    serveSharing({
      mode: "extended",
      entries: [
        ...inherited.entries,
        anEntry({ kind: "user", user_id: cy }, "Cy", {
          level: "edit",
          source: fromGeneral,
          direct: "view",
        }),
      ],
    });
    const { dialog } = await open();
    const item = line(dialog, "Cy");
    // The level first, and what this page adds apart from it.
    expect(within(item).getByText("Can edit")).toBeInTheDocument();
    expect(item).toHaveTextContent(
      "Inherited from the space “General” · Added here with “Can view”",
    );
    expect(item).toHaveTextContent("Given here by name:");
    expect(within(item).getByRole("combobox", { name: "Access for Cy" })).toHaveTextContent(
      "Can view",
    );
  });

  it("says through which group they get more, as the server says it", async () => {
    serveSharing({
      mode: "restricted",
      entries: [
        anEntry({ kind: "user", user_id: ana }, "Ana", { level: "full", direct: "full" }),
        {
          ...anEntry({ kind: "user", user_id: ben }, "Ben", { direct: "view" }),
          level: "edit",
          source: { from: "group", group_id: design, name: "Design" },
        },
        anEntry({ kind: "group", group_id: design }, "Design"),
      ],
    });
    const { dialog } = await open();
    const item = line(dialog, "Ben");
    expect(within(item).getByText("Can edit")).toBeInTheDocument();
    expect(item).toHaveTextContent("Through the group Design · Added here with “Can view”");
  });

  it("says that a group of guests stops at edit, as the server says it", async () => {
    serveSharing({
      mode: "restricted",
      entries: [
        anEntry({ kind: "user", user_id: ana }, "Ana", { level: "full", direct: "full" }),
        {
          ...anEntry({ kind: "group", group_id: design }, "Design", { direct: "full" }),
          is_capped: true,
        },
        { ...anEntry({ kind: "user", user_id: gus }, "Gus", { direct: "full" }), is_capped: true },
      ],
    });
    const { dialog } = await open();
    const group = line(dialog, "Design");
    expect(within(group).getByText("Can edit")).toBeInTheDocument();
    expect(group).toHaveTextContent(
      "Added here with “Full access” · All its members are guests, who never get more than “Can edit”",
    );
    // Said once: where the line is, and what it gives.
    expect(group).not.toHaveTextContent("Added on this page");
    expect(line(dialog, "Gus")).toHaveTextContent(
      "Given more, but a guest never gets more than “Can edit”",
    );
  });

  it("says of a group that has its level through everyone that its guests may have less", async () => {
    serveSharing({
      mode: "restricted",
      entries: [
        anEntry({ kind: "user", user_id: ana }, "Ana", { level: "full", direct: "full" }),
        {
          ...anEntry({ kind: "group", group_id: design }, "Design", { direct: "view" }),
          level: "edit",
          source: { from: "everyone" },
        },
        anEntry({ kind: "everyone" }, "Family"),
      ],
    });
    const { dialog } = await open();
    const group = line(dialog, "Design");
    expect(group).toHaveTextContent("Through everyone in Family");
    expect(group).toHaveTextContent("Guests in this group may have less");
    // What a group itself is given is not "by name".
    expect(group).toHaveTextContent("Given here:");
    expect(group).not.toHaveTextContent("by name");
  });

  it("works nothing out from the groups: a line says what the server says", async () => {
    // Ben is in Design, which edits. The server says "view", so that is what the line says.
    serveSharing({
      mode: "restricted",
      entries: [
        anEntry({ kind: "user", user_id: ben }, "Ben", { level: "view", direct: "view" }),
        anEntry({ kind: "group", group_id: design }, "Design"),
      ],
    });
    const { dialog } = await open();
    expect(within(line(dialog, "Ben")).getByRole("combobox")).toHaveTextContent("Can view");
    expect(line(dialog, "Ben")).not.toHaveTextContent("Design");
  });
});

describe("a change the server made, and a list that could not be read again", () => {
  it("marks the list as out of date after a restriction ended, and offers no change", async () => {
    let ended = false;
    let down = false;
    const { api } = serveSharing(restricted, {
      [`POST ${P}/access/inherit`]: () => {
        ended = true;
        down = true;
        return accessChanged;
      },
      [`GET ${P}/access`]: () => {
        if (down) return apiFailure("unavailable");
        return ended ? inherited : restricted;
      },
    });
    const { user, dialog } = await open();
    await user.click(within(dialog).getByRole("switch", { name: "Restrict this page" }));
    await user.click(await screen.findByRole("button", { name: "Stop restricting" }));

    expect(await within(dialog).findByText(outOfDate)).toBeInTheDocument();
    // Nothing that was true before is said as if it were true now.
    expect(dialog).not.toHaveTextContent("Only the people in this list can open this page.");
    expect(within(dialog).queryByRole("switch")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("combobox")).not.toBeInTheDocument();
    expect(within(dialog).queryByRole("textbox")).not.toBeInTheDocument();

    down = false;
    await user.click(within(dialog).getByRole("button", { name: "Reload" }));
    const toggle = await within(dialog).findByRole("switch", { name: "Restrict this page" });
    expect(toggle).not.toBeChecked();
    expect(within(dialog).queryByText(outOfDate)).not.toBeInTheDocument();
    expect(api.calls(`POST ${P}/access/inherit`)).toHaveLength(1);
  });

  it("marks the list as out of date after somebody was added", async () => {
    let down = false;
    serveSharing(restricted, {
      [`PUT ${P}/access`]: () => {
        down = true;
        return levelSet;
      },
      [`GET ${P}/access`]: () => (down ? apiFailure("unavailable") : restricted),
    });
    const { user, dialog } = await open();
    await user.type(within(dialog).getByRole("textbox", { name: "Add people or groups" }), "cy");
    await user.click(await within(dialog).findByRole("button", { name: "Add Cy" }));
    expect(await within(dialog).findByText(outOfDate)).toBeInTheDocument();
    expect(within(dialog).queryByRole("textbox")).not.toBeInTheDocument();
  });
});

describe("an answer that never came", () => {
  it("is not said as a refusal when a restriction was to end", async () => {
    let ended = false;
    const handlers: MockHandlers = {
      [`POST ${P}/access/inherit`]: () => {
        ended = true;
        return lost();
      },
      [`GET ${P}/access`]: () => (ended ? inherited : restricted),
    };
    serveSharing(restricted, handlers);
    const { user, dialog } = await open();
    await user.click(within(dialog).getByRole("switch", { name: "Restrict this page" }));
    const confirm = await screen.findByRole("alertdialog");
    await user.click(within(confirm).getByRole("button", { name: "Stop restricting" }));

    expect(await within(confirm).findByRole("alert")).toHaveTextContent(unknown);
    expect(confirm).not.toHaveTextContent("still restricted");
    // Trying again is the one thing not to do before looking.
    expect(within(confirm).getByRole("alert")).not.toHaveTextContent(/try again/i);
    // The list was asked again, and shows what the server did.
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    await waitFor(() =>
      expect(within(dialog).getByRole("switch", { name: "Restrict this page" })).not.toBeChecked(),
    );
  });

  it("is not said as a refusal under a line either", async () => {
    serveSharing(restricted, { [`PUT ${P}/access`]: lost });
    const { user, dialog } = await open();
    await choose(user, "Gus", "Can edit");
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent(
      "We don't know if this went through. The server did not say. What is shown here was asked for again: check it before you do anything else.",
    );
    expect(alert).not.toHaveTextContent("was not changed");
    expect(alert).not.toHaveTextContent(/try again|connection/i);
  });

  it("is not said as a refusal when the server failed inside", async () => {
    serveSharing(restricted, { [`PUT ${P}/access`]: () => apiFailure("internal") });
    const { user, dialog } = await open();
    await choose(user, "Gus", "Can edit");
    expect(await within(dialog).findByRole("alert")).toHaveTextContent(unknown);
  });
});

describe("what somebody else changes", () => {
  afterEach(() => {
    vi.useRealTimers();
  });

  it("is asked for every five seconds while the dialog is open and the window is visible", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { api, change } = serveSharing(restricted);
    const { dialog } = await open(userEvent.setup({ advanceTimers: vi.advanceTimersByTime }));
    const asked = () => api.calls(`GET ${P}/access`).length;
    const before = asked();
    change({ mode: "restricted", entries: restricted.entries.slice(0, 2) });
    await act(() => vi.advanceTimersByTimeAsync(5100));
    await waitFor(() => expect(asked()).toBe(before + 1));
    await waitFor(() => expect(within(dialog).queryByText("Gus")).not.toBeInTheDocument());

    // Nobody is looking: nothing is asked.
    vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    act(() => {
      document.dispatchEvent(new Event("visibilitychange"));
    });
    await act(() => vi.advanceTimersByTimeAsync(11_000));
    expect(asked()).toBe(before + 1);
  });
});
