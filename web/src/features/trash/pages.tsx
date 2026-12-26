import { FileText, Trash2 } from "lucide-react";
import { useState } from "react";

import type { PageId, ParentRef, RestorePage, TrashedPage } from "@/api/types";
import { useWorkspace } from "@/app/session";
import {
  Confirm,
  failures,
  ListSection,
  RowMenu,
  RowTitle,
  said,
  SettingsPage,
  When,
  type Column,
} from "@/features/settings";
import { atLeastLevel } from "@/features/sharing";
import { Button, FormError, Icon, MenuItem } from "@/ui";

import { AccessConsent, ChoosePlace, type NoWayBack } from "./restore";
import {
  called,
  deleteRefusals,
  restoreRefusals,
  useDeleteForGood,
  useRestore,
  useTrash,
  type RestoreQuestion,
} from "./use-trash";

/** The most pages the server lists. */
const mostListed = 500;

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
  // What a dialog said about its page is not said again above the list once it is closed.
  const close = () => {
    if ("page" in asking) restore.forget(asking.page);
    setAsking(nothing);
  };
  const failed = failures(restore.attempts).filter(([id]) => id !== asked?.id);

  const actions = (page: TrashedPage) => {
    const name = shownTitle(page);
    const busy = restore.attempts.get(page.id)?.status === "pending";
    return (
      <span className="inline-flex items-center gap-1">
        {page.restore === "original" && (
          <Button
            aria-label={`Restore ${name}`}
            loading={busy}
            onClick={() => restore.mutate({ page, to: { to: "original" } })}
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
            onClick={() => setAsking({ kind: "place", page: page.id, why: "gone" })}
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
        <div className="mb-4 flex flex-col gap-2 empty:hidden">
          {failed.map(([id, error]) => {
            const page = pages.find((one) => one.id === id);
            return (
              <FormError key={id}>
                {page === undefined ? "A page" : called(page)} was not restored.{" "}
                {said(error, restoreRefusals)}
              </FormError>
            );
          })}
        </div>
        <ListSection
          query={trash}
          what="the trash"
          caption={`Pages in the trash of ${workspace.name}`}
          columns={columns}
          rowKey={(page) => page.id}
          actions={actions}
          empty={{
            icon: Trash2,
            title: "The trash is empty",
            description:
              "A page you move to the trash stays here, with the pages under it, until somebody restores it or deletes it for good.",
          }}
        />
        {pages.length >= mostListed && (
          <p className="mt-4 text-sm text-ink-muted">
            These are the {mostListed} pages that went to the trash last. Older ones show when these
            are restored or deleted.
          </p>
        )}
      </SettingsPage>
      {asked !== undefined && asking.kind === "place" && (
        <ChoosePlace page={asked} why={asking.why} restore={restore} onClose={close} />
      )}
      {asked !== undefined && asking.kind === "consent" && (
        <AccessConsent page={asked} parent={asking.parent} restore={restore} onClose={close} />
      )}
      {asked !== undefined && asking.kind === "delete" && (
        <Confirm
          tone="danger"
          title={`Delete ${called(asked)} for good?`}
          description="It is deleted for everybody, with the pages under it. Pages under it that you do not have full access to are kept, and stay in the trash for the people who can open them. This cannot be undone."
          confirmLabel="Delete for good"
          onConfirm={() => remove.mutateAsync(asked.id)}
          refusals={deleteRefusals}
          onClose={close}
        />
      )}
    </div>
  );
}
