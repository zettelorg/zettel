import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it } from "vitest";

import type { PageSharing } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";

import { ShareButton } from "./ShareButton";
import {
  anEntry,
  aPage,
  aSpace,
  ben,
  design,
  gus,
  inherited,
  P,
  page_id,
  renderInWorkspace,
  restricted,
  serveSharing,
  W,
} from "./testing";

async function open(user = userEvent.setup()) {
  const view = renderInWorkspace(
    <ShareButton page={page_id} isPublic={false} onReachChange={() => undefined} />,
  );
  await user.click(await screen.findByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
  await within(dialog).findByRole("list", { name: "Who can open this page" });
  return { user, dialog, ...view };
}

async function choose(user: ReturnType<typeof userEvent.setup>, name: string, option: string) {
  await user.click(await screen.findByRole("combobox", { name: `Access for ${name}` }));
  await user.click(await screen.findByRole("option", { name: option }));
}

describe("a change that is more than it looks like", () => {
  const throughDesign = { from: "group", group_id: design, name: "Design" } as const;

  /** Ben, whom the server says keeps "view" through Design without his own line. */
  const benStays: PageSharing = {
    ...restricted,
    entries: restricted.entries.map((entry) =>
      entry.name === "Ben" && entry.direct !== null
        ? {
            ...entry,
            direct: { ...entry.direct, without: { level: "view", source: throughDesign } },
          }
        : entry,
    ),
  };

  it("asks before removing somebody the server says stays in, and says so afterwards", async () => {
    const { api, change } = serveSharing(benStays, {
      [`PUT ${P}/access`]: () => {
        change({
          mode: "restricted",
          entries: restricted.entries.filter(({ name }) => name !== "Ben"),
        });
        return null;
      },
    });
    const { user, dialog } = await open();
    await choose(user, "Ben", "Remove from this page");
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(0);
    const confirm = await screen.findByRole("alertdialog", { name: "Remove Ben from this page?" });
    const still = "Ben can still open this page with “Can view”, through the group Design.";
    expect(confirm).toHaveTextContent(still);
    await user.click(within(confirm).getByRole("button", { name: "Remove what was given here" }));

    await waitFor(() => expect(api.calls(`PUT ${P}/access`)).toHaveLength(1));
    expect(api.calls(`PUT ${P}/access`)[0]?.body).toEqual({
      grantee: { kind: "user", user_id: ben },
      change: { change: "remove" },
    });
    // His line is gone, and he is not: the dialog keeps saying so.
    expect(
      await within(dialog).findByText(`Ben is no longer on the list by name. ${still}`),
    ).toBeInTheDocument();
  });

  it("drops what it said about somebody who was removed as soon as the list changes again", async () => {
    const afterBen = {
      mode: "restricted",
      entries: restricted.entries.filter(({ name }) => name !== "Ben"),
    } as const;
    let puts = 0;
    const { change } = serveSharing(benStays, {
      [`PUT ${P}/access`]: () => {
        puts += 1;
        // First Ben goes. Then the group he was said to stay in through gets another level.
        change(
          puts === 1
            ? afterBen
            : {
                ...afterBen,
                entries: afterBen.entries.map((entry) =>
                  entry.name === "Design" && entry.direct !== null
                    ? { ...entry, level: "full", direct: { ...entry.direct, level: "full" } }
                    : entry,
                ),
              },
        );
        return null;
      },
    });
    const { user, dialog } = await open();
    await choose(user, "Ben", "Remove from this page");
    await user.click(await screen.findByRole("button", { name: "Remove what was given here" }));
    const note = /Ben is no longer on the list by name\./;
    expect(await within(dialog).findByText(note)).toBeInTheDocument();

    await choose(user, "Design", "Full access");
    await waitFor(() =>
      expect(within(dialog).getByRole("combobox", { name: "Access for Design" })).toHaveTextContent(
        "Full access",
      ),
    );
    // "…with Can view" is no longer what the list says, so it is no longer said.
    expect(within(dialog).queryByText(note)).not.toBeInTheDocument();
  });

  it("asks before everyone gets more, and not before everyone gets less", async () => {
    const withEveryone = (level: "view" | "edit"): PageSharing => ({
      mode: "restricted",
      mine: { level: "full", source: { from: "here" } },
      entries: [
        anEntry({ kind: "user", user_id: gus }, "Gus", { level: "view", direct: "view" }),
        anEntry({ kind: "everyone" }, "Family", { level, direct: level }),
      ],
    });
    const { api } = serveSharing(withEveryone("edit"), { [`PUT ${P}/access`]: () => null });
    const { user } = await open();
    await choose(user, "Everyone in Family", "Full access");
    const confirm = await screen.findByRole("alertdialog", {
      name: "Give everyone in Family “Full access”?",
    });
    expect(confirm).toHaveTextContent(
      "Every member, now and later, will be able to share, restrict and delete this page and the pages under it.",
    );
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(0);
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());

    await choose(user, "Everyone in Family", "Can view");
    await waitFor(() => expect(api.calls(`PUT ${P}/access`)).toHaveLength(1));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("removes at once somebody the server says is out without their line", async () => {
    // Ben is in Design, which is on the list. The browser draws no conclusion from that.
    const { api } = serveSharing(restricted, { [`PUT ${P}/access`]: () => null });
    const { user } = await open();
    await choose(user, "Ben", "Remove from this page");
    await waitFor(() => expect(api.calls(`PUT ${P}/access`)).toHaveLength(1));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  /** Ana has full access, and the server says that she keeps `left` without Design's line. */
  const throughGroup = (left: "view" | "full" | null): PageSharing => ({
    mode: "restricted",
    mine: { level: "full", source: throughDesign },
    entries: [
      {
        ...anEntry({ kind: "group", group_id: design }, "Design", { level: "full" }),
        direct: { level: "full", without: null, mine_without: left },
      },
      anEntry({ kind: "user", user_id: gus }, "Gus", { level: "view", direct: "view" }),
    ],
  });

  it("asks before the reader lowers the line that gives them their own full access", async () => {
    const { api } = serveSharing(throughGroup(null), { [`PUT ${P}/access`]: () => null });
    const { user } = await open();
    await choose(user, "Design", "Can comment");
    const confirm = await screen.findByRole("alertdialog", {
      name: "Give up your own full access?",
    });
    expect(confirm).toHaveTextContent("Your full access to this page comes from this line.");
    // The level that stays on the line is theirs too.
    expect(confirm).toHaveTextContent("You will still be able to view and comment on this page.");
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(0);
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(0);
  });

  it("says that the reader is out altogether when removing the line leaves them nothing", async () => {
    serveSharing(throughGroup(null));
    const { user } = await open();
    await choose(user, "Design", "Remove from this page");
    expect(await screen.findByRole("alertdialog")).toHaveTextContent(
      "You will no longer be able to open this page.",
    );
  });

  it("says what the reader keeps from elsewhere when that is more than the line will give", async () => {
    serveSharing(throughGroup("view"));
    const { user } = await open();
    await choose(user, "Design", "Remove from this page");
    expect(await screen.findByRole("alertdialog")).toHaveTextContent(
      "You will still be able to view this page.",
    );
  });

  it("does not ask when the server says the reader keeps full access without the line", async () => {
    const { api } = serveSharing(throughGroup("full"), { [`PUT ${P}/access`]: () => null });
    const { user } = await open();
    await choose(user, "Design", "Can view");
    await waitFor(() => expect(api.calls(`PUT ${P}/access`)).toHaveLength(1));
  });
});

describe("what the add field says about an address", () => {
  it("says that somebody is on the list already, and offers no guest invite", async () => {
    serveSharing(restricted);
    const { user, dialog } = await open();
    await user.type(
      within(dialog).getByRole("textbox", { name: "Add people or groups" }),
      "gus@example.org",
    );
    expect(
      await within(dialog).findByText("Gus is on the list already. Change the level there."),
    ).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: /as a guest/ })).not.toBeInTheDocument();
    expect(dialog).not.toHaveTextContent("Nobody here has this address");
  });

  it("does not say that an address is nobody's while the members are not known", async () => {
    const answer = deferred();
    serveSharing(restricted, {
      [`GET ${W}/members`]: async () => {
        await answer.promise;
        return apiFailure("unavailable");
      },
    });
    const { user, dialog } = await open();
    const field = within(dialog).getByRole("textbox", { name: "Add people or groups" });
    await user.type(field, "dee@example.org");
    expect(await within(dialog).findByText("Looking up people and groups…")).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: /as a guest/ })).not.toBeInTheDocument();

    answer.resolve();
    expect(
      await within(dialog).findByText(/Whether it is somebody here is not known\./),
    ).toBeInTheDocument();
    expect(within(dialog).queryByRole("button", { name: /as a guest/ })).not.toBeInTheDocument();
    expect(dialog).not.toHaveTextContent("Nobody here has this address");
  });
});

describe("what the dialog says about the reader", () => {
  it("takes what they may do from the list, and not from the page, which may be older", async () => {
    // The page still says "full". The list, which is asked every few seconds, says "edit".
    serveSharing({ ...restricted, mine: { level: "edit", source: { from: "everyone" } } });
    const { dialog } = await open();
    expect(dialog).toHaveTextContent(
      "Only people with full access can change who this page is shared with. You can edit this page.",
    );
    expect(within(dialog).queryByRole("switch")).not.toBeInTheDocument();
  });

  it("says what is true of the pages under this one", async () => {
    serveSharing(restricted);
    const { dialog } = await open();
    expect(dialog).toHaveTextContent(
      "Everyone here can also open the pages under this one, except restricted ones.",
    );
    expect(dialog).not.toHaveTextContent("sharing of their own");
  });

  it("calls a page without a title that, in the dialog and in its questions", async () => {
    serveSharing(restricted, {
      [`GET ${P}`]: () => aPage({ title: "", placement: { at: "root" } }),
      [`GET ${W}/spaces`]: () => [aSpace()],
    });
    const user = userEvent.setup();
    renderInWorkspace(
      <ShareButton page={page_id} isPublic={false} onReachChange={() => undefined} />,
    );
    await user.click(await screen.findByRole("button", { name: "Share" }));
    const dialog = await screen.findByRole("dialog", { name: "Share this untitled page" });
    await user.click(await within(dialog).findByRole("switch", { name: "Restrict this page" }));
    expect(
      await screen.findByRole("alertdialog", { name: "Stop restricting this untitled page?" }),
    ).toBeInTheDocument();
  });
});

describe("going to another page", () => {
  it("closes the dialog, with what was ticked in it", async () => {
    serveSharing(inherited);
    const user = userEvent.setup();
    const other = testId("PageId", 11);
    function Screen({ page }: { page: typeof page_id }) {
      return <ShareButton page={page} isPublic={false} onReachChange={() => undefined} />;
    }
    let show: (page: typeof page_id) => void = () => undefined;
    function Pages() {
      const [page, setPage] = useState(page_id);
      show = setPage;
      return <Screen page={page} />;
    }
    renderInWorkspace(<Pages />);
    await user.click(await screen.findByRole("button", { name: "Share" }));
    const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
    await user.click(await within(dialog).findByRole("switch", { name: "Restrict this page" }));
    await user.click(await screen.findByRole("radio", { name: "Only me" }));

    act(() => show(other));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.queryByRole("radio")).not.toBeInTheDocument();
  });
});
