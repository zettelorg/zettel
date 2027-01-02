import { useQueryClient } from "@tanstack/react-query";
import { useRouter } from "@tanstack/react-router";
import { useMemo, useState } from "react";

import { keys } from "@/api/keys";
import type { RestoreTo } from "@/api/place";
import type { PageId, PageNode, PageState, ParentRef, TrashedPage } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Confirm, Failures, When } from "@/features/settings";
import { atLeastLevel, isOutOfDate, OutOfDate, type Asked } from "@/features/sharing";
import {
  called,
  ChoosePlace,
  restoreAsk,
  useDeleteForGood,
  useRestore,
  type RestoreQuestion,
} from "@/features/trash";
import {
  AccessChangeConfirm,
  PublicConfirm,
  unlessAskedToPublish,
  type PublicPlace,
} from "@/features/tree";
import { Button, Callout } from "@/ui";

type Asking =
  | { kind: "nothing" }
  | { kind: "place" }
  | { kind: "consent"; parent: ParentRef }
  | { kind: "public"; place: PublicPlace; to: RestoreTo }
  | { kind: "delete" };

const nothing: Asking = { kind: "nothing" };

/** What to ask the person after the server asked for more. */
function nextQuestion(question: RestoreQuestion, page: PageId, to: RestoreTo): Asking {
  const next = restoreAsk(question, page, to);
  if (next === null) return nothing;
  switch (next.ask) {
    case "place":
      return { kind: "place" };
    case "consent":
      return { kind: "consent", parent: next.parent };
    case "public":
      return { kind: "public", place: next.place, to };
  }
}

export interface TrashedBannerProps {
  node: PageNode;
  state: Extract<PageState, { state: "trashed" }>;
  /** The request the page was read with: nothing is offered on an answer that may be out of date. */
  asked: Asked;
}

/**
 * Says that the page is in the trash, and offers the two ways out of it to who may take them:
 * restoring needs edit access, deleting for good full access. The page is restored to where it
 * was when that place is still there. The server says when it is not, and then a place is chosen,
 * with the trash's own dialogs. Nothing on the screen changes before the server has done it.
 */
export function TrashedBanner({ node, state, asked }: TrashedBannerProps) {
  const { id, slug } = useWorkspace();
  const client = useQueryClient();
  const router = useRouter();
  const [asking, setAsking] = useState<Asking>(nothing);
  // The page as the trash lists it. Whether its old place is still there is not known here: the
  // server says so when restoring is tried.
  const page = useMemo<TrashedPage>(() => {
    const mayRestore = atLeastLevel(node.level, "edit");
    return {
      id: node.id,
      title: node.title,
      icon: node.icon,
      kind: node.kind,
      at: state.at,
      by: state.by,
      level: node.level,
      restore: mayRestore ? "original" : "not_allowed",
    };
  }, [node, state]);
  const restore = useRestore({
    onQuestion: (question, { to }) => setAsking(nextQuestion(question, node.id, to)),
    onRestored: () => {
      setAsking(nothing);
      void client.invalidateQueries({ queryKey: keys.page(id, node.id) });
    },
  });
  const remove = useDeleteForGood();
  const close = () => setAsking(nothing);
  /** Deleted: there is nothing left to show, and no way back to it. */
  const deleted = async () => {
    await remove.confirmed(page);
    await router.navigate({ to: "/w/$slug/trash", params: { slug }, replace: true });
  };
  const current = !isOutOfDate(asked);

  return (
    <div className="mb-8">
      <OutOfDate query={asked} what="This page" />
      {/* While a dialog is open about the page, it says itself what became of it. */}
      {asking.kind === "nothing" && <Failures of={restore.failures} />}
      <Callout tone="warn" title="This page is in the trash">
        <p>
          It was moved there <When at={state.at} form="relative" /> by{" "}
          {state.by === null ? "an account that was deleted" : <bdi>{state.by.display_name}</bdi>},
          with the {node.kind === "database" ? "rows" : "pages"} inside it.{" "}
          {page.restore === "not_allowed"
            ? "Only somebody who can edit it can restore it."
            : "Restore it to change it."}
        </p>
        {current && (
          <div className="mt-2.5 flex flex-wrap gap-2 empty:hidden">
            {page.restore !== "not_allowed" && (
              <Button
                loading={restore.pending(page.id)}
                onClick={() => restore.mutate({ page, to: { to: "original" } })}
              >
                Restore
              </Button>
            )}
            {atLeastLevel(node.level, "full") && (
              <Button variant="ghost" onClick={() => setAsking({ kind: "delete" })}>
                Delete for good…
              </Button>
            )}
          </div>
        )}
      </Callout>
      {asking.kind === "place" && (
        <ChoosePlace page={page} why="parent_trashed" restore={restore} onClose={close} />
      )}
      {asking.kind === "consent" && (
        <AccessChangeConfirm
          action="restore"
          title={page.title}
          destination={asking.parent}
          // A yes here may bring the question about a public link: that one is asked next.
          onConfirm={() =>
            unlessAskedToPublish(
              restore.confirmed({
                page,
                to: { to: "into", parent: asking.parent, access_change: "accept" },
              }),
            )
          }
          onClose={() => setAsking((now) => (now.kind === "consent" ? nothing : now))}
        />
      )}
      {asking.kind === "public" && (
        <PublicConfirm
          action="restore"
          named={called(page)}
          place={asking.place}
          onConfirm={() => restore.confirmed({ page, to: asking.to, public: "accept" })}
          onClose={close}
        />
      )}
      {asking.kind === "delete" && (
        <Confirm
          tone="danger"
          title={`Delete ${called(page)} for good?`}
          description="It is deleted for everybody, with the pages under it. Pages under it that you do not have full access to are kept, and stay in the trash for the people who can open them. This cannot be undone."
          confirmLabel="Delete for good"
          change={{ confirmed: deleted, explain: remove.explain }}
          input={page}
          onClose={close}
        />
      )}
    </div>
  );
}
