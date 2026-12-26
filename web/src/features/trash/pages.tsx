import { FileText, Trash2 } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import type { PageId, ParentRef, RestorePage, TrashedPage } from "@/api/types";
import { useWorkspace } from "@/app/session";
import {
  Confirm,
  Failures,
  ListSection,
  onSingleClick,
  RowMenu,
  RowTitle,
  SettingsPage,
  When,
  type Column,
} from "@/features/settings";
import { atLeastLevel, isOutOfDate, OutOfDate } from "@/features/sharing";
import { AccessChangeConfirm } from "@/features/tree";
import { Button, Icon, MenuItem } from "@/ui";

import { ChoosePlace, type NoWayBack } from "./restore";
import { called, useDeleteForGood, useRestore, useTrash, type RestoreQuestion } from "./use-trash";

interface MoreProps {
  /** Asks for the next part. */
  onMore: () => void;
  loading: boolean;
}

/**
 * Under the last row while the server has more: the next part is asked for when this comes near
 * the window, and by its button, for whoever gets there another way. It names no number, because
 * the server gives none.
 */
function More({ onMore, loading }: MoreProps) {
  const mark = useRef<HTMLDivElement>(null);
  const latest = useRef(onMore);
  useEffect(() => {
    latest.current = onMore;
  });
  useEffect(() => {
    const element = mark.current;
    if (element === null || !("IntersectionObserver" in window)) return;
    const near = new IntersectionObserver(
      (entries) => {
        if (entries.some(({ isIntersecting }) => isIntersecting)) latest.current();
      },
      { rootMargin: "600px" },
    );
    near.observe(element);
    return () => near.disconnect();
  }, []);
  return (
    <div ref={mark} className="mt-4 flex items-center gap-3 text-sm text-ink-muted">
      <Button onClick={onMore} loading={loading}>
        Show more
      </Button>
      There are older pages in the trash.
    </div>
  );
}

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

const shownTitle = ({ title }: TrashedPage) => (title === "" ? "Untitled" : title);

function PageCell({ page }: { page: TrashedPage }) {
  return (
    <span className="flex min-w-0 items-center gap-3">
      <span aria-hidden="true" className="grid size-6 shrink-0 place-items-center text-ink-muted">
        {page.icon ?? <Icon icon={FileText} />}
      </span>
      <RowTitle
        title={shownTitle(page)}
        detail={
          <>
            Moved to the trash <When at={page.at} form="relative" /> by{" "}
            {page.by === null ? "an account that was deleted" : <bdi>{page.by.display_name}</bdi>}
          </>
        }
      />
    </span>
  );
}

const columns: Column<TrashedPage>[] = [
  { id: "page", header: "Page", cell: (page) => <PageCell page={page} /> },
];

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
            Only somebody who can edit this page can restore it.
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
        <OutOfDate query={trash} what="The trash" />
        <Failures of={failed} />
        <ListSection
          query={trash}
          what="the trash"
          caption={`Pages in the trash of ${workspace.name}`}
          columns={columns}
          rowKey={(page) => page.id}
          // Nothing is restored or deleted on the strength of a list that may be out of date.
          actions={isOutOfDate(trash) ? undefined : actions}
          empty={{
            icon: Trash2,
            title: "The trash is empty",
            description:
              "A page you move to the trash stays here, with the pages under it, until somebody restores it or deletes it for good.",
          }}
        />
        {trash.hasNextPage && !isOutOfDate(trash) && (
          <More
            onMore={() => {
              if (!trash.isFetchingNextPage) void trash.fetchNextPage();
            }}
            loading={trash.isFetchingNextPage}
          />
        )}
      </SettingsPage>
      {asked !== undefined && asking.kind === "place" && (
        <ChoosePlace page={asked} why={asking.why} restore={restore} onClose={close} />
      )}
      {asked !== undefined && asking.kind === "consent" && (
        <AccessChangeConfirm
          action="restore"
          title={asked.title}
          destination={asking.parent}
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
