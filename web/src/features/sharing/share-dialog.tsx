import { useState } from "react";

import { errorCode, errorMessage } from "@/api/errors";
import type { AccessLevel, PageId, PageSharing, SharingMode } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { SecretDialog, type Secret } from "@/features/settings";
import { Button, Callout, Dialog, FormError, Skeleton } from "@/ui";

import { GrantEditor } from "./grant-editor";
import { GuestInviteDialog, GuestInvites } from "./guest-invites";
import { atLeastLevel } from "./levels";
import { isOutOfDate, OutOfDate } from "./out-of-date";
import { PublicPart } from "./public-link";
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

/** What the reader may do here, when it is not everything. The server says it with the list. */
function Rights({ level }: { level: AccessLevel }) {
  const reader = readers[level];
  if (reader === null) return null;
  return (
    <Callout>
      Only people with full access can change who this page is shared with. {reader}
    </Callout>
  );
}

interface SharingProps {
  page: PageId;
  /** How the page is called in a sentence: `“Plan”`, or "this untitled page". */
  named: string;
  sharing: PageSharing;
  state: PageSharingState;
  onReachChange: () => void;
}

/** The list of who can open the page, and for somebody with full access what changes it. */
function Sharing({ page, named, sharing, state, onReachChange }: SharingProps) {
  const me = useMe();
  const workspace = useWorkspace();
  const people = useDirectory();
  const grants = usePageGrants(page);
  const [choosing, setChoosing] = useState(false);
  const [guest, setGuest] = useState<string | null>(null);
  // The one place a link is kept, until its dialog is closed.
  const [secret, setSecret] = useState<Secret | null>(null);
  const restricted = sharing.mode === "restricted";
  // What the server said before the last question went unanswered is no ground for a change.
  const current = !isOutOfDate(state.access);
  const mayChange = atLeastLevel(sharing.mine.level, "full") && current;

  return (
    <div className="flex flex-col gap-4">
      <OutOfDate query={state.access} what="Who can open this page" />
      <GrantEditor
        label="Who can open this page"
        place={{
          name: "this page",
          reach: " and the pages under it",
          added: "Added on this page",
          workspace: workspace.name,
        }}
        lines={sharing.entries}
        people={people}
        me={me.user_id}
        mine={sharing.mine}
        grants={grants}
        editable={mayChange}
        removeLabel="Remove from this page"
        // The refusal says that a page cannot give less than it inherits. This is how it can.
        wayOut={(row) =>
          grants.refusedAs(row) === "inherited_access_is_wider" &&
          !restricted && (
            <span className="mt-2 block">
              <Button size="sm" onClick={() => setChoosing(true)}>
                Restrict this page
              </Button>
            </span>
          )
        }
        onInviteGuest={setGuest}
      >
        <Rights level={sharing.mine.level} />
        <section className="flex flex-col gap-2">
          <h3 className="text-xs font-semibold text-ink-muted">Who can open this page</h3>
          {current && <p className="text-xs text-pretty text-ink-muted">{modes[sharing.mode]}</p>}
          {mayChange && (
            <RestrictSection
              page={page}
              named={named}
              restricted={restricted}
              choosing={choosing}
              onChoosing={setChoosing}
            />
          )}
          {mayChange && !restricted && (
            <p className="text-xs text-pretty text-ink-muted">
              Nobody can get less here than they inherit. To give somebody less, restrict this page.
            </p>
          )}
        </section>
      </GrantEditor>
      {mayChange && (
        <>
          <GuestInvites page={page} invites={state.invites.data ?? []} onShow={setSecret} />
          {state.invites.error !== null && (
            <FormError>
              Could not load the guest invites of this page. {errorMessage(state.invites.error)}
            </FormError>
          )}
        </>
      )}
      {current && (
        <p className="text-xs text-pretty text-ink-muted">
          Everyone here can also open the pages under this one, except restricted ones.
        </p>
      )}
      <PublicPart
        page={page}
        named={named}
        mayChange={mayChange}
        isPublic={current && state.page.data?.node.is_public === true}
        onShow={setSecret}
        onReachChange={onReachChange}
      />
      {guest !== null && (
        <GuestInviteDialog
          page={page}
          named={named}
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

function Body({ page, named, state, onReachChange }: Omit<SharingProps, "sharing">) {
  const { data, error, refetch, isRefetching } = state.access;
  // An answer that says the page is gone outranks the list that was there before it.
  const unknown = data === undefined || errorCode(error) === "not_found";
  if (error !== null && unknown) {
    return <Failed error={error} onRetry={() => void refetch()} retrying={isRefetching} />;
  }
  if (data === undefined) return <Loading />;
  return (
    <Sharing page={page} named={named} sharing={data} state={state} onReachChange={onReachChange} />
  );
}

export interface ShareDialogProps {
  page: PageId;
  /**
   * A public link was made, changed or ended: other pages are public now, or no longer, and no
   * event of the workspace says so. Whoever marks pages as public asks for them again.
   */
  onReachChange: () => void;
  onClose: () => void;
}

/**
 * Who can open a page, why, and what changes it. It shows what the server last said, and asks
 * again after every change and every few seconds: what somebody else changes is not announced.
 * When the server could not be asked, it says that the list may be out of date and offers no
 * change until it could.
 */
export function ShareDialog({ page, onReachChange, onClose }: ShareDialogProps) {
  const state = usePageSharing(page);
  const title = state.page.data?.node.title;
  const named =
    title === undefined ? "this page" : title === "" ? "this untitled page" : `“${title}”`;
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      title={<span className="wrap-anywhere">Share {named}</span>}
    >
      <Body page={page} named={named} state={state} onReachChange={onReachChange} />
    </Dialog>
  );
}
