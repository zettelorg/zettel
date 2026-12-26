import { useQueryClient } from "@tanstack/react-query";
import { useState } from "react";

import { errorCode, errorMessage } from "@/api/errors";
import { keys } from "@/api/keys";
import type { AccessLevel, PageId, PageSharing, SharingMode, WorkspaceEvent } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { SecretDialog, type Secret } from "@/features/settings";
import { Button, Callout, Dialog, FormError, Skeleton } from "@/ui";

import { AccessLines } from "./access-lines";
import { AddPeople } from "./add-people";
import { grantEditing } from "./editing";
import { useWorkspaceEvents } from "./events";
import { GuestInviteDialog, GuestInvites } from "./guest-invites";
import { pageLine } from "./lines";
import { useDirectory } from "./queries";
import { RestrictSection } from "./restrict";
import { usePageGrants, usePageSharing, type PageSharingState } from "./use-page-sharing";

/** How the page is shared, in one sentence above the list. */
const modes: Record<SharingMode, string> = {
  inherited: "This page is shared like the place it is in. Everyone in this list can open it.",
  extended:
    "This page is shared like the place it is in, and with the people added on this page as well.",
  restricted: "Only the people in this list can open this page. Nothing is inherited.",
};

const gone = "This page was deleted, or it is no longer shared with you.";

/** What somebody without full access is told instead of the controls. */
const readers: Record<AccessLevel, string | null> = {
  view: "You can view this page.",
  comment: "You can view this page and comment on it.",
  edit: "You can edit this page.",
  full: null,
};

interface FailedProps {
  error: Error;
  onRetry: () => void;
  retrying: boolean;
}

/** The list is not known. Nothing below is offered then: every action would assume it is empty. */
function Failed({ error, onRetry, retrying }: FailedProps) {
  if (errorCode(error) === "not_found") return <Callout tone="warn">{gone}</Callout>;
  return (
    <div className="flex flex-col items-start gap-3">
      <FormError>Could not load who can open this page. {errorMessage(error)}</FormError>
      <Button onClick={onRetry} loading={retrying}>
        Try again
      </Button>
    </div>
  );
}

function Loading() {
  return (
    <div aria-busy="true" className="flex flex-col gap-4 py-2">
      <span className="sr-only">Loading who can open this page</span>
      {["w-40", "w-56", "w-32"].map((width) => (
        <Skeleton key={width} className={width} />
      ))}
    </div>
  );
}

interface SharingProps {
  page: PageId;
  title: string;
  sharing: PageSharing;
  state: PageSharingState;
}

/** The dialog for somebody with full access: the list with its controls, and what changes it. */
function Sharing({ page, title, sharing, state }: SharingProps) {
  const me = useMe();
  const people = useDirectory();
  const grants = usePageGrants(page);
  const [choosing, setChoosing] = useState(false);
  const [guest, setGuest] = useState<string | null>(null);
  // The one place a link is kept, until its dialog is closed.
  const [secret, setSecret] = useState<Secret | null>(null);
  const lines = sharing.entries.map(pageLine);
  const restricted = sharing.mode === "restricted";

  const { listed, taken, editing, add } = grantEditing(lines, grants, {
    removeLabel: "Remove from this page",
    // The refusal says that a page cannot give less than it inherits. This is the way to do it.
    wayOut: (row) =>
      grants.refusedAs(row) === "inherited_access_is_wider" &&
      !restricted && (
        <span className="mt-2 block">
          <Button size="sm" onClick={() => setChoosing(true)}>
            Restrict this page
          </Button>
        </span>
      ),
  });

  return (
    <div className="flex flex-col gap-4">
      {state.mayChange ? (
        <AddPeople
          people={people}
          taken={taken}
          listed={listed}
          pending={grants.pending}
          failures={grants.failures}
          onAdd={add}
          onInviteGuest={setGuest}
        />
      ) : (
        <Callout>
          Only people with full access can change who this page is shared with.{" "}
          {state.page.data !== undefined && readers[state.page.data.node.level]}
        </Callout>
      )}
      <section className="flex flex-col gap-1">
        <h3 className="text-xs font-semibold text-ink-muted">Who can open this page</h3>
        <p className="text-xs text-pretty text-ink-muted">{modes[sharing.mode]}</p>
        <AccessLines
          label="Who can open this page"
          lines={lines}
          directory={people.directory}
          me={me.user_id}
          editing={state.mayChange ? editing : null}
        />
        {state.mayChange && !restricted && (
          <p className="text-xs text-pretty text-ink-muted">
            Nobody can get less here than they inherit. To give somebody less, restrict this page.
          </p>
        )}
      </section>
      {state.mayChange && (
        <>
          <RestrictSection
            page={page}
            title={title}
            restricted={restricted}
            choosing={choosing}
            onChoosing={setChoosing}
          />
          <GuestInvites page={page} invites={state.invites.data ?? []} onShow={setSecret} />
          {state.invites.error !== null && (
            <FormError>
              Could not load the guest invites of this page. {errorMessage(state.invites.error)}
            </FormError>
          )}
        </>
      )}
      <p className="text-xs text-pretty text-ink-muted">
        Pages under this one are shared the same way, unless they have sharing of their own.
      </p>
      {guest !== null && (
        <GuestInviteDialog
          page={page}
          title={title}
          email={guest}
          onCreated={(link) => {
            setSecret(link);
            setGuest(null);
          }}
          onClose={() => setGuest(null)}
        />
      )}
      <SecretDialog secret={secret} onClose={() => setSecret(null)} />
    </div>
  );
}

/** Which events mean that who can open the page may have changed. */
function concerns(page: PageId, event: WorkspaceEvent): boolean {
  switch (event.type) {
    case "ready":
    case "resync":
    case "access_changed":
    case "tree_changed":
    case "members_changed":
      return true;
    case "pages_changed":
    case "pages_removed":
      return event.page_ids.includes(page);
    case "spaces_changed":
    case "workspace_changed":
    case "favorites_changed":
      return false;
  }
}

interface BodyProps {
  page: PageId;
  title: string;
  state: PageSharingState;
}

function Body({ page, title, state }: BodyProps) {
  const { data, error, refetch, isRefetching } = state.access;
  // An answer that says the page is gone outranks the list that was there before it.
  const unknown = data === undefined || errorCode(error) === "not_found";
  if (error !== null && unknown) {
    return <Failed error={error} onRetry={() => void refetch()} retrying={isRefetching} />;
  }
  if (data === undefined) return <Loading />;
  return <Sharing page={page} title={title} sharing={data} state={state} />;
}

export interface ShareDialogProps {
  page: PageId;
  onClose: () => void;
}

/**
 * Who can open a page, why, and what changes it. It shows what the server says: after every
 * change, and whenever the workspace announces one, the list is asked for again.
 */
export function ShareDialog({ page, onClose }: ShareDialogProps) {
  const { id } = useWorkspace();
  const client = useQueryClient();
  const state = usePageSharing(page);
  useWorkspaceEvents(id, (event) => {
    if (!concerns(page, event)) return;
    for (const queryKey of [
      keys.access(id, page),
      keys.page(id, page),
      keys.pageInvites(id, page),
    ]) {
      void client.invalidateQueries({ queryKey });
    }
  });
  const title = state.page.data?.node.title ?? "";
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={
        <span className="wrap-anywhere">Share {title === "" ? "this page" : `“${title}”`}</span>
      }
    >
      <Body page={page} title={title} state={state} />
    </Dialog>
  );
}
