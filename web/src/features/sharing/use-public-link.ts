import { useQuery } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { PageId, PublicLink, PublicLinkSettings } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { refusals, type Secret } from "@/features/settings";

import { openLinkQuery } from "./queries";
import { useSureChange } from "./sure-change";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";

/** What a new link shows unless somebody says otherwise: what a reader expects of a shared page. */
export const fresh: PublicLinkSettings = { shows: "page_and_below", ends_at: null };

/** Why a change to the public link of a page is refused, each with the way out. */
export const linkRefusals = refusals(
  [
    "conflict",
    "This page has a public link already: somebody made one in the meantime. Its address was shown to them. Ask them for it, or make a new address.",
  ],
  [
    "forbidden",
    "Public links were turned off in the meantime, or you no longer have full access to this page.",
  ],
  ["page_trashed", "This page is in the trash, and a page in the trash has no public link."],
  ["not_found", "This page was deleted, or it is no longer shared with you."],
);

export interface PublicLinkOptions {
  /** Takes a new address, to show it once. It is kept nowhere else. */
  show: (secret: Secret) => void;
  /** Says that other pages may be public now, or no longer: whoever marks them asks again. */
  onReachChange: () => void;
}

/**
 * The public link of a page and everything that changes it. Every change is on its way until the
 * server has said what is there now, and nothing is shown as done before that.
 */
export function usePublicLink(page_id: PageId, { show, onReachChange }: PublicLinkOptions) {
  const { id } = useWorkspace();
  const path = { workspace_id: id, page_id };
  const lists = [keys.publicLink(id, page_id), keys.page(id, page_id)] as const;
  const known = () => linkRefusals;
  const showAddress = ({ link, address }: { link: PublicLink; address: string }) => {
    show({ kind: "public_link", value: address, expiresAt: link.settings.ends_at });
  };

  const link = useQuery(openLinkQuery(id, page_id));
  const make = useSureChange({
    send: async (settings: PublicLinkSettings) => {
      showAddress(await request(`POST ${P}/public-link`, { path, body: settings }));
    },
    lists,
    settled: onReachChange,
    notDone: () => "No public link was made.",
    known,
  });
  const change = useSureChange({
    send: (settings: PublicLinkSettings) =>
      request(`PUT ${P}/public-link`, { path, body: settings }),
    lists,
    settled: onReachChange,
    notDone: () => "The public link was not changed.",
    known,
  });
  // The same request as a change, with other words: it changes who answers for the link.
  const keep = useSureChange({
    send: (settings: PublicLinkSettings) =>
      request(`PUT ${P}/public-link`, { path, body: settings }),
    lists,
    notDone: () => "The link is not kept by you.",
    known,
  });
  const renew = useSureChange({
    send: async (_nothing: null) => {
      showAddress(await request(`POST ${P}/public-link/address`, { path }));
    },
    lists,
    notDone: () => "No new address was made: the old one still works.",
    known,
  });
  const end = useSureChange({
    send: (_nothing: null) => request(`DELETE ${P}/public-link`, { path }),
    lists,
    settled: onReachChange,
    notDone: () => "The public link was not ended.",
    known,
  });
  return { link, make, change, keep, renew, end };
}

export type PublicLinkState = ReturnType<typeof usePublicLink>;
