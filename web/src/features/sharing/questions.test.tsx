import { act, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it } from "vitest";

import type { Group, PageSharing } from "@/api/types";
import { apiFailure } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";

import { ShareButton } from "./ShareButton";
import {
  ana,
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
  const view = renderInWorkspace(<ShareButton page={page_id} />);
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
  it("asks before removing somebody who still gets in through a group, and says so afterwards", async () => {
    const without: PageSharing = {
      mine: restricted.mine,
      mode: "restricted",
      entries: restricted.entries.filter(({ name }) => name !== "Ben"),
    };
    const { api, change } = serveSharing(restricted, {
      [`PUT ${P}/access`]: () => {
        change(without);
        return null;
      },
    });
    const { user, dialog } = await open();
    await choose(user, "Ben", "Remove from this page");
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(0);
    const confirm = await screen.findByRole("alertdialog", { name: "Remove Ben from this page?" });
    const still = "Ben can still open this page through the group Design, with “Can view”.";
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

  it("removes at once somebody who gets in no other way", async () => {
    const { api } = serveSharing(restricted, { [`PUT ${P}/access`]: () => null });
    const { user } = await open();
    await choose(user, "Gus", "Remove from this page");
    await waitFor(() => expect(api.calls(`PUT ${P}/access`)).toHaveLength(1));
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("asks before the reader lowers the group that gives them their own full access", async () => {
    const mine: Group[] = [{ id: design, name: "Design", member_ids: [ana, ben] }];
    const { api } = serveSharing(
      {
        mode: "restricted",
        entries: [
          anEntry({ kind: "group", group_id: design }, "Design", { level: "full", direct: "full" }),
          anEntry({ kind: "user", user_id: gus }, "Gus", { level: "view", direct: "view" }),
        ],
      },
      { [`GET ${W}/groups`]: () => mine, [`PUT ${P}/access`]: () => null },
    );
    const { user } = await open();
    await choose(user, "Design", "Can view");
    const confirm = await screen.findByRole("alertdialog", {
      name: "Give up your own full access?",
    });
    expect(confirm).toHaveTextContent("You have full access to this page through Design.");
    expect(confirm).toHaveTextContent("You will still be able to view this page.");
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(0);
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(api.calls(`PUT ${P}/access`)).toHaveLength(0);
  });

  it("does not ask when the reader keeps full access by name", async () => {
    const mine: Group[] = [{ id: design, name: "Design", member_ids: [ana, ben] }];
    const { api } = serveSharing(
      {
        mode: "restricted",
        entries: [
          anEntry({ kind: "user", user_id: ana }, "Ana", { level: "full", direct: "full" }),
          anEntry({ kind: "group", group_id: design }, "Design", { level: "full", direct: "full" }),
        ],
      },
      { [`GET ${W}/groups`]: () => mine, [`PUT ${P}/access`]: () => null },
    );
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
  it("claims nothing about their rights while the page is on its way, or could not be asked", async () => {
    const answer = deferred();
    serveSharing(restricted, {
      [`GET ${P}`]: async () => {
        await answer.promise;
        return apiFailure("unavailable");
      },
    });
    const user = userEvent.setup();
    renderInWorkspace(<ShareButton page={page_id} />);
    await user.click(await screen.findByRole("button", { name: "Share" }));
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByText("Checking what you can change here…")).toBeVisible();
    expect(dialog).not.toHaveTextContent("Only people with full access");

    answer.resolve();
    expect(
      await within(dialog).findByText(
        /Could not check whether you can change who this page is shared with\./,
      ),
    ).toBeInTheDocument();
    expect(dialog).not.toHaveTextContent("Only people with full access");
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
    renderInWorkspace(<ShareButton page={page_id} />);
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
      return <ShareButton page={page} />;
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
