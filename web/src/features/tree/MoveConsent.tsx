import { useEffect, useState, useSyncExternalStore } from "react";

import type { PageId, ParentRef } from "@/api/types";
import { useMe } from "@/app/session";

import { AccessChangeConfirm, AccessChangeConfirmSeveral } from "./AccessChangeConfirm";
import { isMoveQuestion } from "./batch";
import { parentKey } from "./model";
import { called, countedPages, isOwnSpace } from "./names";
import { useSpaces } from "./places";
import { belowPage, PublicConfirm } from "./PublicConfirm";
import { useLive, useTree } from "./tree";
import { useTreeActions } from "./use-tree-actions";

/**
 * Whether each of the pages is at the top of the private space of the reader, which nobody else can open: then nobody loses
 * them by a move. One that is below another page there may have readers by that one.
 */
function useAtTopOfPrivate(): (pages: readonly PageId[]) => boolean {
  const state = useTree();
  const me = useMe().user_id;
  const own = useSpaces()?.find((space) => isOwnSpace(space, me));
  return (pages) =>
    own !== undefined &&
    state.status === "ready" &&
    pages.every((page) => state.tree.byId.get(page)?.space_id === own.id);
}

interface AccessQuestionProps {
  title: string;
  pages: readonly PageId[];
  destination: ParentRef;
  onConfirm: () => Promise<unknown>;
  onClose: () => void;
}

/**
 * Who loses the pages is decided by where they are when the question opens. After the yes the tree shows them where they
 * go, and the question would say something else about them while it is being answered.
 */
function AccessQuestion({ title, pages, ...question }: AccessQuestionProps) {
  const atTopOfPrivate = useAtTopOfPrivate();
  const [fromPrivate] = useState(() => atTopOfPrivate(pages));
  return pages.length === 1 ? (
    <AccessChangeConfirm {...question} action="move" title={title} fromPrivate={fromPrivate} />
  ) : (
    <AccessChangeConfirmSeveral {...question} count={pages.length} fromPrivate={fromPrivate} />
  );
}

/**
 * Asks before a move that changes who can open pages, or that puts them where a public link shows
 * them, and sends it when the person agrees. One question at a time, the oldest first: each names
 * its own page, or says how many went together, and its answer moves those and no others.
 */
export function MoveConsent() {
  const { asking } = useLive();
  const [asked] = useSyncExternalStore(asking.subscribe, asking.get);
  const state = useTree();
  const { accept } = useTreeActions();
  // A page that is gone cannot be moved any more: its question goes with it, unasked.
  const moves = (asked?.moves ?? []).filter(
    ({ page }) => state.status !== "ready" || state.tree.byId.has(page),
  );
  const gone = asked !== undefined && moves.length === 0;
  useEffect(() => {
    if (gone) asking.set(asking.get().filter((one) => one !== asked));
  }, [gone, asking, asked]);
  const [first] = moves;
  if (asked === undefined || first === undefined) return null;
  const { page, parent } = first;
  const title = state.status === "ready" ? (state.tree.byId.get(page)?.title ?? "") : "";
  const count = moves.length;
  const dialog = {
    // The yes to one question may bring the other: that one is put, and this dialog is done.
    onConfirm: () =>
      accept({ ...asked, moves }).catch((error: unknown) => {
        if (!isMoveQuestion(error)) throw error;
      }),
    onClose: () => asking.set(asking.get().filter((one) => one !== asked)),
  } as const;
  // A new dialog for the next question, with nothing left of the last one.
  const key = `${asked.moves.map((move) => move.page).join(" ")} ${parentKey(parent)} ${asked.about}`;
  switch (asked.about) {
    case "access_change":
      return (
        <AccessQuestion
          key={key}
          {...dialog}
          title={title}
          pages={moves.map((move) => move.page)}
          destination={parent}
        />
      );
    case "public":
      return (
        <PublicConfirm
          key={key}
          {...dialog}
          action={count === 1 ? "move" : "move_several"}
          named={count === 1 ? called({ title }) : countedPages(count)}
          place={belowPage(parent.in === "page" ? parent.page_id : null)}
        />
      );
  }
}
