import { screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";

import type { PagePublicLinks, PublicLink } from "@/api/types";
import type { apiFailure, MockHandlers } from "@/test/api-mock";
import { daysFromNow, testId } from "@/test/ids";
import { aPublicLink } from "@/test/sharing";

import { ShareButton } from "./ShareButton";
import { aPage, ben, inherited, P, page_id, renderInWorkspace, serveSharing } from "./testing";

export const SECRET = "ab".repeat(32);
export const ADDRESS = `https://notes.example.org/shared/${SECRET}`;
export const L = `${P}/public-links/{link_id}`;
export const fresh = { name: null, shows: "page_and_below", ends_at: null } as const;

/** The link "Press", which Ben keeps: it shows the page alone, ends in five days, and was opened. */
export const press = aPublicLink({
  id: testId("PublicLinkId", 2),
  settings: { name: "Press", shows: "page", ends_at: daysFromNow(5) },
  kept_by: { user_id: ben, display_name: "Ben" },
  opened: 3,
  last_opened_at: daysFromNow(-1),
});
export const plain = aPublicLink();

export const asked = (links: PublicLink[] = [], changes: Partial<PagePublicLinks> = {}) => ({
  allowed: "yes" as const,
  items: links,
  next: null,
  above: [],
  ...changes,
});

/** The share dialog of "Plan" for Ana, who has full access, with what the server says of its links. */
export async function open(
  links: () => PagePublicLinks | ReturnType<typeof apiFailure>,
  more: MockHandlers = {},
) {
  const user = userEvent.setup();
  const { api } = serveSharing(inherited, { [`GET ${P}/public-links`]: links, ...more }, aPage());
  const { queryClient } = renderInWorkspace(<ShareButton page={page_id} isPublic={false} />);
  await user.click(await screen.findByRole("button", { name: "Share" }));
  const dialog = await screen.findByRole("dialog", { name: "Share “Plan”" });
  const part = await within(dialog).findByRole("region", { name: "Public links" });
  const row = async (name: string) =>
    (await within(part).findAllByRole("listitem")).find((item) =>
      item.textContent.startsWith(name),
    ) ?? Promise.reject(new Error(`no link ${name}`));
  const act = async (subject: string, action: string) => {
    await user.click(within(part).getByRole("button", { name: `Actions for ${subject}` }));
    await user.click(await screen.findByRole("menuitem", { name: action }));
  };
  return { user, api, part, row, act, queryClient };
}
