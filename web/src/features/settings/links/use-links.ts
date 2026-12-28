import { useInfiniteQuery, useQueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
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
import { useReachChanged } from "@/features/tree";

import { useChange } from "../shared/change";
import { refusals } from "../shared/refusals";
import { settle } from "../shared/settle";

const W = "/api/workspaces/{workspace_id}";

/** Nothing comes before the newest links. */
const newest: PublicLinkId | null = null;

/** Every part that was asked for, as one list, with what the newest answer says of the switch. */
function joined({ pages }: { pages: readonly WorkspacePublicLinks[] }) {
  return {
    allowed: pages.reduce<PublicLinksAllowed | null>((_, part) => part.allowed, null),
    links: pages.flatMap((part) => part.links),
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
        { path: { workspace_id: id }, query: { before: pageParam } },
        signal,
      ),
    initialPageParam: newest,
    getNextPageParam: ({ next }) => next ?? undefined,
    select: joined,
  });
}

/** A link of the list whose page the reader can name. Only such a link can be ended from here. */
export interface NamedLink {
  id: PublicLinkId;
  page_id: PageId;
  /** How the page is called in a sentence. */
  called: string;
}

/** How the page of a link is called in a sentence. */
export const calledOf = ({ page }: WorkspacePublicLink): string =>
  page.kind === "page" && page.title !== "" ? `“${page.title}”` : "this page";

const endRefusals = refusals(
  [
    "forbidden",
    "Only somebody with full access to that page can end its link. Turning public links off ends all of them.",
  ],
  ["not_found", "That page is gone, or it is no longer shared with you."],
  ["page_trashed", "That page is in the trash, and its link has ended with that."],
);

/**
 * What a change to the links needs afterwards: the list as it is now, and the marks of public
 * pages in the tree, of which nothing else tells.
 */
function useAfter() {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const reachChanged = useReachChanged();
  return async (_answer: unknown, error: Error | null) => {
    reachChanged();
    await settle(client, error, keys.publicLinks(id));
  };
}

/** Ends one link, from its dialog. The row goes when the server says so. */
export function useEndLink() {
  const { id } = useWorkspace();
  return useChange({
    send: ({ page_id }: NamedLink) =>
      request(`DELETE ${W}/pages/{page_id}/public-link`, { path: { workspace_id: id, page_id } }),
    row: (link) => link.id,
    notDone: (link) => `The public link of ${link.called} was not ended.`,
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
