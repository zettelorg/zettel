import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { joined, nextPart } from "@/api/list";
import { request } from "@/api/request";
import type {
  PageId,
  PublicLinkId,
  PublicLinksAllowed,
  PublicLinksSwitch,
  WorkspacePublicLink,
  WorkspacePublicLinks,
} from "@/api/types";
import { useWorkspace } from "@/app/session";

import { useChange } from "../shared/change";
import { refusals } from "../shared/refusals";
import { settle } from "../shared/settle";

const W = "/api/workspaces/{workspace_id}";

/** Nothing comes before the newest links. */
const newest: PublicLinkId | null = null;

/** Every part that was asked for, as one list, with what the newest answer says of the switch. */
function withSwitch({ pages }: { pages: readonly WorkspacePublicLinks[] }) {
  return {
    allowed: pages.reduce<PublicLinksAllowed | null>((_, part) => part.allowed, null),
    links: joined({ pages }),
  };
}

/** The public links of the workspace, newest first, a part at a time. Their addresses are not in it. */
export function usePublicLinks() {
  const { id } = useWorkspace();
  return useInfiniteQuery({
    queryKey: keys.publicLinks(id),
    queryFn: ({ pageParam, signal }) =>
      request(
        `GET ${W}/public-links`,
        { path: { workspace_id: id }, query: { after: pageParam } },
        signal,
      ),
    initialPageParam: newest,
    getNextPageParam: nextPart,
    select: withSwitch,
  });
}

/** A link of the list whose page the reader can name. Only such a link can be ended from here. */
export interface NamedLink {
  id: PublicLinkId;
  page_id: PageId;
  /** How the link is called in a sentence, with its page: `the public link “Press” of “Plan”`. */
  called: string;
}

/** How a link is called in a sentence: by its name, when it has one, and by its page. */
export function calledOf({ page, link }: WorkspacePublicLink): string {
  const of = page.kind === "page" && page.title !== "" ? `“${page.title}”` : "this page";
  const { name } = link.settings;
  // A page can have several, so one without a name is called that: not "the" link of its page.
  return name === null
    ? `the public link without a name of ${of}`
    : `the public link “${name}” of ${of}`;
}

const endRefusals = refusals(
  [
    "forbidden",
    "Only somebody with full access to that page can end a link of it. Turning public links off ends all of them.",
  ],
  ["not_found", "That link has ended already, or its page is no longer shared with you."],
  ["page_trashed", "That page is in the trash, and its links have ended with that."],
);

/**
 * What a change to the links needs afterwards: the list as it is now. The marks of public pages
 * in the tree follow by themselves: the workspace's connection names every page that a link has
 * begun to show, or has stopped showing.
 */
function useAfter() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  return async (_answer: unknown, error: Error | null) => {
    await settle(client, error, keys.publicLinks(id));
  };
}

/** Ends one link, from its dialog. The row goes when the server says so. */
export function useEndLink() {
  const { id } = useWorkspace();
  return useChange({
    send: ({ page_id, id: link_id }: NamedLink) =>
      request(`DELETE ${W}/pages/{page_id}/public-links/{link_id}`, {
        path: { workspace_id: id, page_id, link_id },
      }),
    row: (link) => link.id,
    // Whether its address works is not known from a refusal: the link of a page in the trash is over.
    notDone: (link) => `You did not end ${link.called}.`,
    known: () => endRefusals,
    settled: useAfter(),
  });
}

const switchWords: Record<PublicLinksSwitch, string> = {
  on: "Public links are still turned off.",
  off: "Public links are still turned on, and no link has ended.",
};

/** Turns public links on or off for the workspace. Turning them off ends every link there is. */
export function useSwitchLinks() {
  const { id } = useWorkspace();
  return useChange({
    send: (public_links: PublicLinksSwitch) =>
      request(`PUT ${W}/public-links`, { path: { workspace_id: id }, body: { public_links } }),
    notDone: (to) => switchWords[to],
    settled: useAfter(),
  });
}
