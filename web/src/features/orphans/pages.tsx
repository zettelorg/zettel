import { UserRoundCheck } from "lucide-react";
import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import { unknownOutcome } from "@/api/outcome";
import type { AccessListId, OrphanedAccess, OrphanPlace } from "@/api/types";
import { useWorkspace } from "@/app/session";
import {
  atLeast,
  FormDialog,
  ListSection,
  problemIn,
  RowTitle,
  SettingsPage,
  type Column,
} from "@/features/settings";
import { isOutOfDate, OutOfDate } from "@/features/sharing";
import { useFormDraft } from "@/lib/form-draft";
import { Button, Callout, TextField } from "@/ui";

import { pageCount, takeoverRefusals, useOrphans, useTakeover } from "./use-orphans";

const title = "Pages without an owner";

/** What an orphaned list belongs to, and the id to tell it from the others. Never a title. */
function placeOf(place: OrphanPlace): { what: string; id: string } {
  switch (place.kind) {
    case "page":
      return { what: "A page and what is under it", id: place.page_id };
    case "space":
      return { what: "A space", id: place.space_id };
  }
}

const columns: Column<OrphanedAccess>[] = [
  {
    id: "what",
    header: "What",
    cell: ({ place }) => {
      const { what, id } = placeOf(place);
      return <RowTitle title={what} detail={<span className="font-mono">{id}</span>} />;
    },
  },
  {
    id: "owner",
    header: "Last owner",
    cell: ({ last_owner }) =>
      last_owner === null ? (
        <span className="text-ink-muted">Not known</span>
      ) : (
        <bdi>{last_owner.display_name}</bdi>
      ),
  },
  { id: "pages", header: "Holds", cell: ({ page_count }) => pageCount(page_count) },
];

interface TakeoverProps {
  orphan: OrphanedAccess;
  onClose: () => void;
}

/** The reason, which the audit log keeps. Nothing is taken over without one. */
function TakeoverDialog({ orphan, onClose }: TakeoverProps) {
  const workspace = useWorkspace();
  const draft = useFormDraft(`takeover:${orphan.access_list_id}`, (kept) => ({
    reason: kept.text("reason", ""),
  }));
  const { reason } = draft.fields;
  const takeover = useTakeover();
  const problem = problemIn(takeover.error, { inputs: { reason: "reason" } }, takeoverRefusals);
  const typed = reason.trim();
  const { what, id } = placeOf(orphan.place);
  const owner =
    orphan.last_owner === null
      ? "Its last owner is not known."
      : `Its last owner was ${orphan.last_owner.display_name}.`;
  return (
    <FormDialog
      title={
        orphan.place.kind === "space"
          ? "Take over this space?"
          : `Take over ${pageCount(orphan.page_count)}?`
      }
      description={`${what}, ${id}. ${owner} You get full access: you can then open, share and delete what is in it. The audit log of ${workspace.name} records that you did, with your reason.`}
      submitLabel="Take over"
      pending={takeover.isPending}
      ready={typed !== ""}
      error={unknownOutcome(takeover.error) ?? messageAt(problem, "form")}
      onSubmit={() =>
        draft.storedBy(takeover.mutateAsync({ orphan, reason: typed }, { onSuccess: onClose }))
      }
      onClose={onClose}
      draft={draft}
    >
      <TextField
        label="Reason"
        value={reason}
        onValueChange={(next) => draft.change({ reason: next })}
        maxLength={200}
        autoComplete="off"
        description="One line. Admins and owners can read it in the audit log."
        error={messageAt(problem, "reason")}
      />
    </FormDialog>
  );
}

function Orphans() {
  const workspace = useWorkspace();
  const orphans = useOrphans();
  const [asking, setAsking] = useState<AccessListId | null>(null);
  // The list a dialog is about, as the server has it now. Gone from the list, its dialog goes too.
  const asked = orphans.data?.find(({ access_list_id }) => access_list_id === asking);
  return (
    <SettingsPage
      title={title}
      description="When the last person with full access to a page or a space leaves, nobody can share it or delete it for good any more. An admin can take it over here. Titles are not shown."
    >
      <OutOfDate query={orphans} what="This list" />
      <ListSection
        query={orphans}
        what="the pages without an owner"
        caption={`Pages without an owner in ${workspace.name}`}
        columns={columns}
        rowKey={({ access_list_id }) => access_list_id}
        // Nothing is taken over on the strength of a list that may be out of date.
        actions={
          isOutOfDate(orphans)
            ? undefined
            : (orphan) => (
                <Button
                  aria-label={`Take over ${placeOf(orphan.place).id}`}
                  onClick={() => setAsking(orphan.access_list_id)}
                >
                  Take over…
                </Button>
              )
        }
        empty={{
          icon: UserRoundCheck,
          title: "Every page has an owner",
          description:
            "If the last person with full access to a page or a space leaves, it shows up here, so that an admin can take it over.",
        }}
      />
      {asked !== undefined && <TakeoverDialog orphan={asked} onClose={() => setAsking(null)} />}
    </SettingsPage>
  );
}

/** For the workspace's admins: content nobody has full access to, and the way to take it over. */
export function OrphansPage() {
  const workspace = useWorkspace();
  if (atLeast(workspace.role, "admin")) return <Orphans />;
  // Nothing is asked for: the server would refuse, and this says more than a refusal.
  return (
    <SettingsPage title={title}>
      <Callout className="max-w-[64ch]">
        Only admins and owners of {workspace.name} can see and take over pages without an owner. Ask
        one of them if a page you need has lost its owner.
      </Callout>
    </SettingsPage>
  );
}
