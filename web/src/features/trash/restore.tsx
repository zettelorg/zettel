import { useQuery } from "@tanstack/react-query";
import { useId, useState, type SyntheticEvent } from "react";

import type { ParentRef, TrashedPage } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { PagePicker, spacesQuery, useTree } from "@/features/tree";
import { Button, Dialog, FormError } from "@/ui";

import { called, type Restore } from "./use-trash";

/** Why a page needs a new place. */
export type NoWayBack = "gone" | "parent_trashed";

const reasons: Record<NoWayBack, string> = {
  gone: "The place it was in is gone or in the trash itself, so it needs a new one.",
  parent_trashed:
    "The page it was under is in the trash too. Choose a new place for this one, or restore that page first.",
};

/** The place that was picked, by name, so that the button says where "here" is. */
function usePickedName(parent: ParentRef | null): string | null {
  const { id } = useWorkspace();
  const spaces = useQuery({ ...spacesQuery(id), enabled: false }).data;
  const tree = useTree();
  if (parent === null) return null;
  if (parent.in === "space") {
    const space = spaces?.find((one) => one.id === parent.space_id);
    return space === undefined ? "the space you picked" : `the top of ${space.name}`;
  }
  const title = tree.status === "ready" ? tree.tree.byId.get(parent.page_id)?.title : undefined;
  return title === undefined || title === "" ? "the page you picked" : `“${title}”`;
}

export interface ChoosePlaceProps {
  page: TrashedPage;
  why: NoWayBack;
  restore: Restore;
  onClose: () => void;
}

/**
 * Picks where a page goes when it cannot go back. Nothing moves before "Restore here". Its owner
 * closes it when the page is restored, and asks the next question when the server has one.
 */
export function ChoosePlace({ page, why, restore, onClose }: ChoosePlaceProps) {
  const formId = useId();
  const [parent, setParent] = useState<ParentRef | null>(null);
  const picked = usePickedName(parent);
  const pending = restore.pending(page.id);
  const failure = restore.failures.find(({ row }) => row === page.id);
  const submit = (event: SyntheticEvent) => {
    event.preventDefault();
    if (parent === null || pending) return;
    restore.mutate({ page, to: { to: "into", parent, access_change: "ask" } });
  };
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open && !pending) onClose();
      }}
      size="sm"
      title={<span className="wrap-anywhere">Restore {called(page)}</span>}
      description={reasons[why]}
      footer={
        <>
          <Button onClick={onClose} disabled={pending}>
            Cancel
          </Button>
          <Button
            type="submit"
            form={formId}
            variant="primary"
            loading={pending}
            disabled={parent === null}
          >
            Restore here
          </Button>
        </>
      }
    >
      <form id={formId} noValidate onSubmit={submit} className="flex flex-col gap-4">
        <PagePicker onPick={setParent} exclude={page.id} />
        <p role="status" className="text-sm text-ink-muted">
          {picked === null
            ? "Pick a space or a page. Enter or a click picks it."
            : `It will go to ${picked}.`}
        </p>
        <FormError>{failure?.message}</FormError>
      </form>
    </Dialog>
  );
}
