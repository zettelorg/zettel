import { useQuery } from "@tanstack/react-query";
import { useId, useState, type SyntheticEvent } from "react";

import type { ParentRef, TrashedPage } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Confirm, said } from "@/features/settings";
import { spacesQuery } from "@/features/sharing";
import { Button, Dialog, FormError } from "@/ui";

import { DestinationPicker } from "./destination";
import { called, restoreRefusals, type Restore } from "./use-trash";

/** Why a page needs a new place. */
export type NoWayBack = "gone" | "parent_trashed";

const reasons: Record<NoWayBack, string> = {
  gone: "The place it was in is gone or in the trash itself, so it needs a new one.",
  parent_trashed:
    "The page it was under is in the trash too. Choose a new place for this one, or restore that page first.",
};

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
  const attempt = restore.attempts.get(page.id);
  const pending = attempt?.status === "pending";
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
        <DestinationPicker onPick={setParent} exclude={page.id} />
        <FormError>
          {attempt?.status === "failed" && said(attempt.error, restoreRefusals)}
        </FormError>
      </form>
    </Dialog>
  );
}

/** What a place is called in a sentence, as far as it can be named. */
function usePlaceName(parent: ParentRef): string {
  const { id } = useWorkspace();
  const spaces = useQuery(spacesQuery(id));
  switch (parent.in) {
    case "space":
      return spaces.data?.find((space) => space.id === parent.space_id)?.name ?? "that space";
    case "page":
      return "that page";
  }
}

export interface ConsentProps {
  page: TrashedPage;
  parent: ParentRef;
  restore: Restore;
  onClose: () => void;
}

/**
 * The question before a page lands where other people can open it than before. The same is asked
 * before a move that changes who can open a page.
 */
export function AccessConsent({ page, parent, restore, onClose }: ConsentProps) {
  const place = usePlaceName(parent);
  return (
    <Confirm
      tone="default"
      title={`Restoring ${called(page)} here changes who can open it`}
      description={`Everyone who can open ${place} will be able to open it, and the pages under it. Whoever could open it only through the place it was in before can no longer open it. People it was shared with by name keep their access.`}
      confirmLabel="Restore and change access"
      onConfirm={() =>
        restore.mutateAsync({ page, to: { to: "into", parent, access_change: "accept" } })
      }
      refusals={restoreRefusals}
      onClose={onClose}
    />
  );
}
