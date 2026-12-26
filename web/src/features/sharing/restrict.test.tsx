import { screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";

import type { PageSharing } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { deferred } from "@/test/deferred";
import { testId } from "@/test/ids";

import { ShareButton } from "./ShareButton";
import {
  aPage,
  aSpace,
  inherited,
  P,
  page_id,
  renderInWorkspace,
  restricted,
  serveSharing,
  W,
  workspace_id,
} from "./testing";

const roadmap = testId("PageId", 9);

async function open() {
  const user = userEvent.setup();
  renderInWorkspace(<ShareButton page={page_id} />);
  await user.click(await screen.findByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
  const toggle = await within(dialog).findByRole("switch", { name: "Restrict this page" });
  return { user, dialog, toggle };
}

const question = "Who keeps access when this page stops inheriting?";

describe("restricting a page", () => {
  it("asks who keeps access before anything changes", async () => {
    const { api } = serveSharing(inherited);
    const { user, toggle } = await open();
    expect(toggle).not.toBeChecked();
    await user.click(toggle);

    const choice = await screen.findByRole("group", { name: question });
    expect(within(choice).getByRole("radio", { name: "Only me" })).not.toBeChecked();
    expect(
      within(choice).getByRole("radio", { name: "Keep the people who have access now" }),
    ).not.toBeChecked();
    expect(choice).toHaveTextContent("Everybody else loses access as soon as you confirm");
    expect(choice).toHaveTextContent("Nobody loses access now.");
    expect(choice).toHaveTextContent(
      "Pages under this one that are shared separately keep only the people added there.",
    );
    expect(screen.getByRole("button", { name: "Restrict page" })).toBeDisabled();
    // The switch says what the server says, and the server has not been asked.
    expect(toggle).not.toBeChecked();
    expect(api.calls(`POST ${P}/access/restrict`)).toHaveLength(0);
  });

  it.each([
    ["Only me", "only_me"],
    ["Keep the people who have access now", "current_people"],
  ] as const)("sends the choice “%s” as it is", async (label, keep) => {
    const { api, change } = serveSharing(inherited, {
      [`POST ${P}/access/restrict`]: () => {
        change(restricted);
        return null;
      },
    });
    const { user, toggle } = await open();
    await user.click(toggle);
    await user.click(await screen.findByRole("radio", { name: label }));
    await user.click(screen.getByRole("button", { name: "Restrict page" }));

    await waitFor(() => expect(toggle).toBeChecked());
    expect(api.calls(`POST ${P}/access/restrict`)[0]).toMatchObject({
      path: { workspace_id, page_id },
      body: { keep },
    });
    expect(screen.queryByRole("group", { name: question })).not.toBeInTheDocument();
  });

  it("does not show the page as restricted while the server has not answered", async () => {
    const answer = deferred();
    serveSharing(inherited, {
      [`POST ${P}/access/restrict`]: async () => {
        await answer.promise;
        return null;
      },
    });
    const { user, toggle } = await open();
    await user.click(toggle);
    await user.click(await screen.findByRole("radio", { name: "Only me" }));
    await user.click(screen.getByRole("button", { name: "Restrict page" }));

    await waitFor(() =>
      expect(screen.getByRole("button", { name: "Restrict page" })).toHaveAttribute(
        "aria-busy",
        "true",
      ),
    );
    expect(toggle).not.toBeChecked();
    answer.resolve();
  });

  it("leaves everything as it was after Cancel", async () => {
    const { api } = serveSharing(inherited);
    const { user, toggle } = await open();
    await user.click(toggle);
    await user.click(await screen.findByRole("radio", { name: "Only me" }));
    await user.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("group", { name: question })).not.toBeInTheDocument();
    expect(toggle).not.toBeChecked();
    expect(api.calls(`POST ${P}/access/restrict`)).toHaveLength(0);
  });

  it("keeps the question open and says why when the server refuses", async () => {
    serveSharing(inherited, { [`POST ${P}/access/restrict`]: () => apiFailure("page_trashed") });
    const { user, toggle } = await open();
    await user.click(toggle);
    await user.click(await screen.findByRole("radio", { name: "Only me" }));
    await user.click(screen.getByRole("button", { name: "Restrict page" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "This page is in the trash. Restore it before you change who it is shared with.",
    );
    expect(toggle).not.toBeChecked();
  });
});

describe("ending a restriction", () => {
  const underRoadmap: MockHandlers = {
    [`GET ${P}`]: ({ path }) =>
      path.page_id === roadmap
        ? aPage({ id: roadmap, title: "Roadmap", placement: { at: "root" } })
        : aPage(),
  };

  async function stop(sharing: PageSharing, more: MockHandlers) {
    const served = serveSharing(sharing, more);
    const { user, toggle } = await open();
    expect(toggle).toBeChecked();
    await user.click(toggle);
    const confirm = await screen.findByRole("alertdialog", { name: "Stop restricting “Plan”?" });
    return { ...served, user, toggle, confirm };
  }

  it("warns who gets access back, by the name of the page above", async () => {
    const { api, confirm, toggle } = await stop(restricted, underRoadmap);
    await waitFor(() =>
      expect(confirm).toHaveTextContent(
        "Everyone with access to “Roadmap” will be able to open this page again",
      ),
    );
    expect(confirm).toHaveTextContent(
      "whoever is on it keeps access only if they can open “Roadmap”. That goes for you too.",
    );
    expect(toggle).toBeChecked();
    expect(api.calls(`POST ${P}/access/inherit`)).toHaveLength(0);
  });

  it("names the space for a page at the top of one", async () => {
    const { confirm } = await stop(restricted, {
      [`GET ${P}`]: () => aPage({ placement: { at: "root" } }),
      [`GET ${W}/spaces`]: () => [aSpace()],
    });
    await waitFor(() =>
      expect(confirm).toHaveTextContent("Everyone with access to the space “General”"),
    );
  });

  it("still warns when the place above cannot be named", async () => {
    const { confirm } = await stop(restricted, {
      [`GET ${P}`]: () => aPage({ placement: { at: "detached" }, space_id: null }),
    });
    expect(confirm).toHaveTextContent("Everyone with access to the place this page is in");
  });

  it("asks the server only after the confirmation, and then shows what it says", async () => {
    const { api, change, user, confirm, toggle } = await stop(restricted, {
      ...underRoadmap,
      [`POST ${P}/access/inherit`]: () => {
        change(inherited);
        return null;
      },
    });
    await user.click(within(confirm).getByRole("button", { name: "Stop restricting" }));
    await waitFor(() => expect(toggle).not.toBeChecked());
    expect(api.calls(`POST ${P}/access/inherit`)[0]).toMatchObject({
      path: { workspace_id, page_id },
      body: null,
    });
  });

  it("says why the page stays restricted when nobody above it could change its sharing", async () => {
    const { user, confirm, toggle } = await stop(restricted, {
      ...underRoadmap,
      [`POST ${P}/access/inherit`]: () => apiFailure("last_full_access"),
    });
    await user.click(within(confirm).getByRole("button", { name: "Stop restricting" }));
    expect(await within(confirm).findByRole("alert")).toHaveTextContent(
      "The page is still restricted. Nobody would be left who can change who this page is shared with: nobody has full access to the place it is in. Give somebody full access there first.",
    );
    expect(toggle).toBeChecked();
  });

  it("changes nothing after Cancel", async () => {
    const { api, user, confirm, toggle } = await stop(restricted, underRoadmap);
    await user.click(within(confirm).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    expect(toggle).toBeChecked();
    expect(api.calls(`POST ${P}/access/inherit`)).toHaveLength(0);
  });
});
