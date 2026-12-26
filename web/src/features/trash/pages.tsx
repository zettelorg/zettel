import { Trash2 } from "lucide-react";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import type { PageId, ParentRef, RestorePage, TrashedPage } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import {
  Confirm,
  Failures,
  ListSection,
  onSingleClick,
  RowMenu,
  SettingsPage,
  type Column,
} from "@/features/settings";
import {
  atLeastLevel,
  isOutOfDate,
  OutOfDate,
  pageAccessQuery,
  shownName,
} from "@/features/sharing";
import { AccessChangeConfirm } from "@/features/tree";
import { Button, MenuItem } from "@/ui";

import { ChoosePlace, type NoWayBack } from "./restore";
import { shownTitle, TrashRows } from "./rows";
import { called, useDeleteForGood, useRestore, useTrash, type RestoreQuestion } from "./use-trash";

type Asking =
  | { kind: "nothing" }
  | { kind: "place"; page: PageId; why: NoWayBack }
  | { kind: "consent"; page: PageId; parent: ParentRef }
  | { kind: "delete"; page: PageId };

const nothing: Asking = { kind: "nothing" };

/** What to ask the person after the server asked for more. */
function nextQuestion(question: RestoreQuestion, page: PageId, to: RestorePage): Asking {
  switch (question) {
    case "parent_trashed":
      return { kind: "place", page, why: "parent_trashed" };
    case "access_would_change":
      // Only a restore with a place can change who opens the page.
      return to.to === "into" ? { kind: "consent", page, parent: to.parent } : nothing;
  }
}

interface ConsentProps {
  page: TrashedPage;
  parent: ParentRef;
  onConfirm: () => Promise<unknown>;
  onClose: () => void;
}

/**
 * The question before a page leaves the trash for a place that changes who can open it. Whoever
 * the page itself is shared with keeps it there, so they are asked for and named. When the
 * server does not say, the question says that there may be such people.
 */
function RestoreConsent({ page, parent, onConfirm, onClose }: ConsentProps) {
  const { id } = useWorkspace();
  const me = useMe().user_id;
  const access = useQuery(pageAccessQuery(id, page.id));
  const sharedWith = access.data?.entries
    .filter(
      ({ grantee, direct }) =>
        direct !== null && !(grantee.kind === "user" && grantee.user_id === me),
    )
    .map(shownName);
  return (
    <AccessChangeConfirm
      action="restore"
      title={page.title}
      destination={parent}
      sharedWith={access.error === null ? sharedWith : undefined}
      onConfirm={onConfirm}
      onClose={onClose}
    />
  );
}

/** While the trash is empty, loading or could not be loaded, there are no rows to give columns to. */
const noColumns: Column<TrashedPage>[] = [{ id: "page", header: "Page", cell: () => null }];

/** The pages in the trash that the reader can see: restore them, or delete them for good. */
export function TrashPage() {
  const workspace = useWorkspace();
  const trash = useTrash();
  const remove = useDeleteForGood();
  const [asking, setAsking] = useState<Asking>(nothing);
  const restore = useRestore({
    // Not a failure to report, but a question: where should it go, or may its access change?
    onQuestion: (question, { page, to }) => setAsking(nextQuestion(question, page.id, to)),
    onRestored: (page) =>
      setAsking((now) => ("page" in now && now.page === page.id ? nothing : now)),
  });
  const pages = trash.data ?? [];
  const caption = `Pages in the trash of ${workspace.name}`;
  // A next part that did not come leaves what is loaded as the server last said it: that is no
  // reason to lock it. Only a failed reload of what is shown is.
  const reloaded = { ...trash, error: trash.isFetchNextPageError ? null : trash.error };
  // The page a dialog is about, as the list has it now. Gone from the trash, its dialog goes too.
  const asked = "page" in asking ? pages.find(({ id }) => id === asking.page) : undefined;
  const close = () => setAsking(nothing);
  // While a dialog is open about a page, it says what became of that page itself.
  const failed = restore.failures.filter(({ row }) => row !== asked?.id);

  const actions = (page: TrashedPage) => {
    const name = shownTitle(page);
    const busy = restore.pending(page.id);
    return (
      <span className="inline-flex items-center gap-1">
        {page.restore === "original" && (
          <Button
            aria-label={`Restore ${name}`}
            loading={busy}
            // The row below moves up when this one goes: the second click of a double click
            // would land on its button.
            onClick={onSingleClick(() => restore.mutate({ page, to: { to: "original" } }))}
          >
            Restore
          </Button>
        )}
        {page.restore === "not_allowed" && (
          // In the place of the button, so that it is not cut off where a row is narrow.
          <span className="w-36 text-right text-xs text-pretty whitespace-normal text-ink-muted">
            Only an editor of this page can restore it.
          </span>
        )}
        {page.restore === "choose" && (
          <Button
            aria-label={`Restore ${name}`}
            loading={busy}
            onClick={onSingleClick(() => setAsking({ kind: "place", page: page.id, why: "gone" }))}
          >
            Restore…
          </Button>
        )}
        {atLeastLevel(page.level, "full") ? (
          <RowMenu subject={name}>
            <MenuItem tone="danger" onClick={() => setAsking({ kind: "delete", page: page.id })}>
              Delete for good…
            </MenuItem>
          </RowMenu>
        ) : (
          // The room of the menu, so that the buttons of all rows stand in one column.
          <span aria-hidden="true" className="size-control" />
        )}
      </span>
    );
  };

  return (
    <div className="@container mx-auto w-full max-w-[62rem] px-gutter pt-6 pb-24 shell:pt-10">
      <SettingsPage
        title="Trash"
        description={`Pages of ${workspace.name} that were moved to the trash, with the pages under them. Nothing here is deleted until somebody deletes it for good.`}
      >
        <OutOfDate query={reloaded} what="The trash" />
        <Failures of={failed} />
        {trash.data === undefined || pages.length === 0 ? (
          <ListSection
            query={trash}
            what="the trash"
            caption={caption}
            columns={noColumns}
            rowKey={(page) => page.id}
            empty={{
              icon: Trash2,
              title: "The trash is empty",
              description:
                "A page you move to the trash stays here, with the pages under it, until somebody restores it or deletes it for good.",
            }}
          />
        ) : (
          <TrashRows
            caption={caption}
            pages={pages}
            // Nothing is restored or deleted on the strength of a list that may be out of date.
            actions={isOutOfDate(reloaded) ? undefined : actions}
            more={{
              has: trash.hasNextPage,
              loading: trash.isFetchingNextPage,
              failed: trash.isFetchNextPageError ? trash.error : null,
              onMore: () => {
                if (!trash.isFetchingNextPage) void trash.fetchNextPage();
              },
            }}
          />
        )}
      </SettingsPage>
      {asked !== undefined && asking.kind === "place" && (
        <ChoosePlace page={asked} why={asking.why} restore={restore} onClose={close} />
      )}
      {asked !== undefined && asking.kind === "consent" && (
        <RestoreConsent
          page={asked}
          parent={asking.parent}
          onConfirm={() =>
            restore.confirmed({
              page: asked,
              to: { to: "into", parent: asking.parent, access_change: "accept" },
            })
          }
          onClose={close}
        />
      )}
      {asked !== undefined && asking.kind === "delete" && (
        <Confirm
          tone="danger"
          title={`Delete ${called(asked)} for good?`}
          description="It is deleted for everybody, with the pages under it. Pages under it that you do not have full access to are kept, and stay in the trash for the people who can open them. This cannot be undone."
          confirmLabel="Delete for good"
          change={remove}
          input={asked}
          onClose={close}
        />
      )}
    </div>
  );
}
