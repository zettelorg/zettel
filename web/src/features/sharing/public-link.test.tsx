import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";

import { timestamp } from "@/api/boundary";
import { keys } from "@/api/keys";
import type { PagePublicLink } from "@/api/types";
import { apiFailure, type MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { aPublicLink } from "@/test/sharing";

import { dayOf, endOf, today } from "./end-day";
import { ShareButton } from "./ShareButton";
import {
  aPage,
  ben,
  inherited,
  P,
  page_id,
  renderInWorkspace,
  serveSharing,
  workspace_id,
} from "./testing";

const ADDRESS = `https://notes.example.org/shared/${"ab".repeat(32)}`;
const fresh = { shows: "page_and_below", ends_at: null } as const;

const aLink = aPublicLink;

const asked = (changes: Partial<PagePublicLink> = {}): PagePublicLink => ({
  allowed: "yes",
  link: null,
  above: [],
  ...changes,
});

/** The share dialog of "Plan" for Ana, who has full access, with what the server says of its link. */
async function open(
  link: () => PagePublicLink | ReturnType<typeof apiFailure>,
  more: MockHandlers = {},
  page = aPage(),
) {
  const user = userEvent.setup();
  const reach = vi.fn<() => void>();
  const { api } = serveSharing(inherited, { [`GET ${P}/public-link`]: link, ...more }, page);
  const { queryClient } = renderInWorkspace(
    <ShareButton page={page_id} isPublic={false} onReachChange={reach} />,
  );
  await user.click(await screen.findByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
  const part = await within(dialog).findByRole("region", { name: "Public link" });
  return { user, api, reach, dialog, part, queryClient };
}

describe("the day on which a link ends", () => {
  it("is the last moment of the day that was picked, where the person is", () => {
    expect(endOf("2030-05-17")).toBe(timestamp(new Date(2030, 4, 17, 23, 59, 59, 999)));
    expect(dayOf(timestamp(new Date(2030, 4, 17, 23, 59, 59, 999)))).toBe("2030-05-17");
    expect(dayOf(timestamp(new Date(2030, 4, 17, 0, 0, 0, 0)))).toBe("2030-05-17");
  });

  it.each(["", "2030-5-17", "2030-02-31", "17.05.2030", "2030-13-01"])(
    "is none for %j, which is no day",
    (text) => {
      expect(endOf(text)).toBeNull();
    },
  );

  it("can be today", () => {
    const end = endOf(today());
    expect(end !== null && end > timestamp(new Date())).toBe(true);
  });
});

describe("the public link of a page, for somebody with full access", () => {
  it("makes a link, shows its address once, and shows the switch on when the server says so", async () => {
    let now = asked();
    const { user, api, reach, part } = await open(() => now, {
      [`POST ${P}/public-link`]: () => {
        now = asked({ link: aLink() });
        return { link: aLink(), address: ADDRESS };
      },
    });
    const turn = within(part).getByRole("switch", { name: "Share with a public link" });
    expect(turn).not.toBeChecked();
    expect(part).toHaveTextContent(
      "Anybody with the link can read this page. Pages below it that are restricted are not shown.",
    );
    await user.click(turn);

    const shown = await screen.findByRole("dialog", { name: "Copy the public link" });
    expect(within(shown).getByLabelText("Public link")).toHaveValue(ADDRESS);
    expect(shown).toHaveTextContent("This address is shown only this once.");
    expect(shown).toHaveTextContent("Works until somebody ends it.");
    expect(api.calls(`POST ${P}/public-link`)[0]?.body).toEqual(fresh);
    await waitFor(() => expect(turn).toBeChecked());
    expect(reach).toHaveBeenCalled();

    await user.click(within(shown).getByRole("button", { name: "I have copied it" }));
    await waitFor(() => expect(screen.queryByDisplayValue(ADDRESS)).not.toBeInTheDocument());
    expect(part).toHaveTextContent("The address was shown when the link was made");
    expect(document.body).not.toHaveTextContent("ab".repeat(32));
  });

  it("leaves the switch off and says why when the server refuses", async () => {
    const { user, part } = await open(() => asked(), {
      [`POST ${P}/public-link`]: () => apiFailure("forbidden"),
    });
    const turn = within(part).getByRole("switch", { name: "Share with a public link" });
    await user.click(turn);
    expect(await within(part).findByRole("alert")).toHaveTextContent(
      "No public link was made. Public links were turned off in the meantime, or you no longer have full access to this page.",
    );
    expect(turn).not.toBeChecked();
    expect(screen.queryByRole("dialog", { name: "Copy the public link" })).not.toBeInTheDocument();
  });

  it("says who made the link, how often it was opened and who keeps it", async () => {
    const link = aLink({
      kept_by: { user_id: ben, display_name: "Ben" },
      opened: 3,
      last_opened_at: daysFromNow(-1),
    });
    let now = asked({ link });
    const { user, api, part } = await open(() => now, {
      [`PUT ${P}/public-link`]: () => {
        now = asked({ link: aLink({ opened: 3, last_opened_at: daysFromNow(-1) }) });
        return aLink();
      },
    });
    expect(part).toHaveTextContent(/Made by Ana on .+\. Opened 3 times, the last time/);
    expect(part).toHaveTextContent(
      "Kept by Ben. The link ends when they lose full access to this page.",
    );
    await user.click(within(part).getByRole("button", { name: "Keep it yourself" }));
    await waitFor(() => expect(part).toHaveTextContent("Kept by you."));
    // The settings are sent as they are: only who answers for the link changes.
    expect(api.calls(`PUT ${P}/public-link`)[0]?.body).toEqual(fresh);
    expect(
      within(part).queryByRole("button", { name: "Keep it yourself" }),
    ).not.toBeInTheDocument();
  });

  it("changes what the link shows, and shows what the server has when that is refused", async () => {
    let now = asked({ link: aLink() });
    const { user, api, reach, part } = await open(() => now, {
      [`PUT ${P}/public-link`]: () => apiFailure("page_trashed"),
    });
    const shows = within(part).getByRole("combobox", { name: "Shows" });
    expect(shows).toHaveTextContent("This page and the pages below it");
    await user.click(shows);
    await user.click(screen.getByRole("option", { name: "Only this page" }));
    expect(await within(part).findByRole("alert")).toHaveTextContent(
      "The public link was not changed. This page is in the trash",
    );
    expect(shows).toHaveTextContent("This page and the pages below it");

    api.mock({
      [`PUT ${P}/public-link`]: ({ body }) => {
        now = asked({ link: aLink({ settings: body }) });
        return aLink({ settings: body });
      },
    });
    await user.click(shows);
    await user.click(await screen.findByRole("option", { name: "Only this page" }));
    await waitFor(() => expect(shows).toHaveTextContent("Only this page"));
    expect(api.calls(`PUT ${P}/public-link`)[1]?.body).toEqual({ shows: "page", ends_at: null });
    expect(reach).toHaveBeenCalled();
  });

  it("ends on the day that is picked, at its last moment, and never without one", async () => {
    let now = asked({ link: aLink() });
    const { api, part } = await open(() => now, {
      [`PUT ${P}/public-link`]: ({ body }) => {
        now = asked({ link: aLink({ settings: body }) });
        return aLink({ settings: body });
      },
    });
    const day = within(part).getByLabelText("Ends on");
    expect(day).toHaveValue("");
    expect(day).toHaveAttribute("min", today());
    fireEvent.change(day, { target: { value: "2090-05-17" } });
    await waitFor(() => expect(api.calls(`PUT ${P}/public-link`)).toHaveLength(1));
    expect(api.calls(`PUT ${P}/public-link`)[0]?.body).toEqual({
      shows: "page_and_below",
      ends_at: timestamp(new Date(2090, 4, 17, 23, 59, 59, 999)),
    });
    await waitFor(() => expect(day).toHaveValue("2090-05-17"));

    const user = userEvent.setup();
    await user.click(within(part).getByRole("button", { name: "No end day" }));
    await waitFor(() => expect(api.calls(`PUT ${P}/public-link`)).toHaveLength(2));
    expect(api.calls(`PUT ${P}/public-link`)[1]?.body).toEqual(fresh);
    await waitFor(() => expect(day).toHaveValue(""));
  });

  it("sends no day that is over, and says so once the field is left", async () => {
    const { api, part } = await open(() => asked({ link: aLink() }));
    const day = within(part).getByLabelText("Ends on");
    fireEvent.change(day, { target: { value: "2001-01-01" } });
    fireEvent.blur(day);
    expect(await within(part).findByText("A link cannot end on a day that is over.")).toBeVisible();
    expect(api.calls(`PUT ${P}/public-link`)).toHaveLength(0);
  });

  it("asks before it ends the link, and says that an ended link never works again", async () => {
    let now = asked({ link: aLink() });
    const { user, api, reach, part } = await open(() => now, {
      [`DELETE ${P}/public-link`]: () => {
        now = asked();
        return null;
      },
    });
    const turn = within(part).getByRole("switch", { name: "Share with a public link" });
    expect(turn).toBeChecked();
    await user.click(turn);
    const question = await screen.findByRole("alertdialog", {
      name: "End the public link of “Plan”?",
    });
    expect(question).toHaveTextContent("an ended link never works again");
    // Nothing is sent before the answer.
    expect(api.calls(`DELETE ${P}/public-link`)).toHaveLength(0);
    expect(turn).toBeChecked();
    await user.click(within(question).getByRole("button", { name: "End link" }));
    await waitFor(() => expect(turn).not.toBeChecked());
    expect(api.calls(`DELETE ${P}/public-link`)).toHaveLength(1);
    expect(reach).toHaveBeenCalled();
    expect(within(part).queryByRole("combobox", { name: "Shows" })).not.toBeInTheDocument();
  });

  it("makes a new address after a question, and shows it once", async () => {
    const { user, part } = await open(
      () => asked({ link: aLink({ settings: { shows: "page", ends_at: daysFromNow(5) } }) }),
      {
        [`POST ${P}/public-link/address`]: () => ({
          link: aLink({ settings: { shows: "page", ends_at: daysFromNow(5) } }),
          address: ADDRESS,
        }),
      },
    );
    await user.click(within(part).getByRole("button", { name: "New address…" }));
    const question = await screen.findByRole("alertdialog", {
      name: "Make a new address for the link of “Plan”?",
    });
    expect(question).toHaveTextContent("The address you gave out before stops working at once");
    await user.click(within(question).getByRole("button", { name: "Make new address" }));
    const shown = await screen.findByRole("dialog", { name: "Copy the public link" });
    expect(within(shown).getByLabelText("Public link")).toHaveValue(ADDRESS);
    expect(shown).toHaveTextContent(/Works until .+\./);
  });

  it.each([
    ["off_in_workspace", "Public links are turned off in this workspace."],
    ["off_on_server", "Public links are turned off on this server."],
  ] as const)("offers no switch and says why when links are %s", async (allowed, why) => {
    const { part } = await open(() => asked({ allowed }));
    expect(part).toHaveTextContent(why);
    expect(within(part).queryByRole("switch")).not.toBeInTheDocument();
  });

  it("says that a link of a page above shows this page too", async () => {
    const { part } = await open(() =>
      asked({ above: [{ kind: "page", page_id: testId("PageId", 9), title: "Roadmap" }] }),
    );
    expect(part).toHaveTextContent(
      "This page is public already: the link of “Roadmap” shows it. A link of its own changes nothing about that, and ending one does not hide this page.",
    );
  });

  it("does not name a page above that the reader cannot open", async () => {
    const { part } = await open(() => asked({ above: [{ kind: "hidden_page" }] }));
    expect(part).toHaveTextContent("the link of a page above it shows it");
  });

  it("offers no change while it could not ask what is there now", async () => {
    let fails = false;
    const { part, queryClient } = await open(() =>
      fails ? apiFailure("unavailable") : asked({ link: aLink() }),
    );
    await within(part).findByRole("combobox", { name: "Shows" });
    fails = true;
    await queryClient.invalidateQueries({ queryKey: keys.publicLink(workspace_id, page_id) });
    await waitFor(() =>
      expect(part).toHaveTextContent("The public link of this page could not be reloaded"),
    );
    expect(within(part).getByRole("switch", { name: "Share with a public link" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    expect(within(part).queryByRole("combobox", { name: "Shows" })).not.toBeInTheDocument();
  });
});

describe("the public link of a page, for somebody without full access", () => {
  const reader = { ...inherited, mine: { level: "edit", source: { from: "here" } } } as const;

  async function openAs(isPublic: boolean) {
    const user = userEvent.setup();
    const { api } = serveSharing(reader, {}, aPage({ level: "edit", is_public: isPublic }));
    renderInWorkspace(
      <ShareButton page={page_id} isPublic={false} onReachChange={() => undefined} />,
    );
    await user.click(await screen.findByRole("button", { name: "Share" }));
    const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
    await within(dialog).findByRole("list", { name: "Who can open this page" });
    return { api, dialog };
  }

  it("says that the page is public, offers nothing, and does not ask for the link", async () => {
    const { api, dialog } = await openAs(true);
    expect(dialog).toHaveTextContent(
      "This page is public. Anybody with the link can read this page. Pages below it that are restricted are not shown. Only people with full access can end that.",
    );
    expect(within(dialog).queryByRole("switch", { name: /public link/i })).not.toBeInTheDocument();
    expect(api.calls(`GET ${P}/public-link`)).toHaveLength(0);
  });

  it("says nothing of public links for a page that has none", async () => {
    const { dialog } = await openAs(false);
    expect(dialog).not.toHaveTextContent("public");
  });
});
