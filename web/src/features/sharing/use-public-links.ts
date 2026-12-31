import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { keys } from "@/api/keys";
import { limits } from "@/api/limits";
import { request } from "@/api/request";
import type {
  CreatedPublicLink,
  PageId,
  PublicLink,
  PublicLinkId,
  PublicLinkSettings,
} from "@/api/types";
import { useWorkspace } from "@/app/session";
import { publicLinkId, useRemake } from "@/features/changes";
import { refusals, useChange, type Secret } from "@/features/settings";

import { openLinksQuery } from "./queries";
import { useSureChange } from "./sure-change";

const P = "/api/workspaces/{workspace_id}/pages/{page_id}";
const L = `${P}/public-links/{link_id}` as const;

/** What a new link shows unless somebody says otherwise: what a reader expects of a shared page. */
export const fresh: PublicLinkSettings = { name: null, shows: "page_and_below", ends_at: null };

/** How a link is called in a sentence: by its name, when it has one. */
export function called({ settings }: Pick<PublicLink, "settings">): string {
  return settings.name === null ? "the link without a name" : `the link “${settings.name}”`;
}

const forbidden = [
  "forbidden",
  "Public links were turned off in the meantime, or you no longer have full access to this page.",
] as const;
const trashed = [
  "page_trashed",
  "This page is in the trash, and a page in the trash has no public link.",
] as const;

/** Why a new link of a page is refused, each with the way out. */
export const newLinkRefusals = refusals(
  [
    "conflict",
    `This page has ${limits.public_links_per_page} public links, and cannot have more. End one that is not needed any more.`,
  ],
  forbidden,
  trashed,
  ["not_found", "This page was deleted, or it is no longer shared with you."],
);

/** Why a change to one link is refused, each with the way out. */
export const linkRefusals = refusals(forbidden, trashed, [
  "not_found",
  "This link has ended in the meantime, or the page is no longer shared with you.",
]);

export interface PublicLinksOptions {
  /** Takes an address, to show it. It is kept nowhere else. */
  show: (secret: Secret) => void;
}

/** A link and what is to be decided about it from now on. */
export interface Changed {
  link: PublicLink;
  settings: PublicLinkSettings;
}

/**
 * The public links of a page and everything that changes them. Every change is on its way until
 * the server has said what is there now, and nothing is shown as done before that. Which pages are
 * marked as public is not kept here: the workspace's connection names each page that a link has
 * begun to show or has stopped showing, to everybody who has it open, and this browser is one.
 *
 * An address is in no list. The server hands one out when a link is made, when it gets a new
 * address, and again to whoever asks for it by itself: each of them goes to `show` and nowhere
 * else.
 */
export function usePublicLinks(page_id: PageId, { show }: PublicLinksOptions) {
  const { id } = useWorkspace();
  const path = { workspace_id: id, page_id };
  const lists = [keys.publicLink(id, page_id), keys.page(id, page_id)] as const;
  const row = ({ id: link_id }: PublicLink) => link_id;
  const known = () => linkRefusals;
  // The links whose address the server could not show again, although it says that it keeps one.
  const [unshown, setUnshown] = useState<ReadonlySet<PublicLinkId>>(() => new Set());
  const showAddress = ({ link, address }: CreatedPublicLink) => {
    show({
      // One that the server keeps can be copied again, so its dialog holds nobody back.
      kind: link.address === "kept" ? "link_address" : "public_link",
      value: address,
      expiresAt: link.settings.ends_at,
    });
  };

  const links = useQuery(openLinksQuery(id, page_id));
  const remake = useRemake({
    idOf: publicLinkId,
    takeBack: (link_id) => request(`DELETE ${L}`, { path: { ...path, link_id } }),
  });
  const make = useSureChange({
    send: async (settings: PublicLinkSettings) => {
      showAddress(
        await remake.instead(() => request(`POST ${P}/public-links`, { path, body: settings })),
      );
    },
    lists,
    notDone: () => "No public link was made.",
    known: () => newLinkRefusals,
  });
  const change = useSureChange({
    send: ({ link, settings }: Changed) =>
      request(`PUT ${L}`, { path: { ...path, link_id: link.id }, body: settings }),
    lists,
    notDone: ({ link }) => `Nothing was changed about ${called(link)}.`,
    known,
  });
  // It names the link and says nothing else: who answers for it changes. What the link shows and
  // when it ends are what the server has, and never what this row said when it was read.
  const keep = useSureChange({
    send: (link: PublicLink) =>
      request(`POST ${L}/keeper`, { path: { ...path, link_id: link.id } }),
    lists,
    row,
    notDone: (link) => `You do not keep ${called(link)}.`,
    known,
  });
  const renew = useSureChange({
    send: async (link: PublicLink) => {
      showAddress(await request(`POST ${L}/address`, { path: { ...path, link_id: link.id } }));
      setUnshown((was) => new Set([...was].filter((one) => one !== link.id)));
    },
    lists,
    // Not "the old one still works": a refusal can be that the link has ended.
    notDone: () => "No new address was made.",
    known,
  });
  const end = useSureChange({
    send: (link: PublicLink) => request(`DELETE ${L}`, { path: { ...path, link_id: link.id } }),
    lists,
    // Whether its address works is not known from a refusal: a page in the trash has no link.
    notDone: (link) => `You did not end ${called(link)}.`,
    known,
    // Gone already is what was wanted.
    wanted: ["not_found"],
  });
  const endAll = useSureChange({
    send: (_nothing: null) => request(`DELETE ${P}/public-links`, { path }),
    lists,
    notDone: () => "No link was ended.",
    known: () => newLinkRefusals,
  });
  // No change: the server shows what it keeps. It writes down that it did, and who asked. It is
  // asked with a POST, which only a page of this server can send for somebody.
  const copy = useChange({
    send: async (link: PublicLink) => {
      const to = { path: { ...path, link_id: link.id } };
      const shown = await request(`POST ${L}/address/read`, to);
      if (shown.kind === "address") showAddress({ link, address: shown.address });
      else setUnshown((was) => new Set(was).add(link.id));
    },
    row,
    notDone: (link) => `The address of ${called(link)} was not shown.`,
    unknown: (link) => `The address of ${called(link)} could not be asked for.`,
    look: "Try again.",
    known,
  });
  return {
    links,
    make: {
      ...make,
      remakes: remake.needed,
      /** The form of a new link is opened, or was left. */
      reset: () => {
        make.reset();
        remake.letBe();
      },
    },
    change,
    keep,
    renew,
    end,
    endAll,
    copy,
    /** Whether the server could not show the address of this link again. */
    isUnshown: (link: PublicLink) => unshown.has(link.id),
  };
}

export type PublicLinksState = ReturnType<typeof usePublicLinks>;
