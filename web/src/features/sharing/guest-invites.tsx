import { useId, useState } from "react";

import { messageAt } from "@/api/form-problem";
import type { GuestLevel, Invite, InviteLifetime, PageId } from "@/api/types";
import {
  Confirm,
  Failures,
  FormDialog,
  problemIn,
  RowMenu,
  When,
  type Secret,
} from "@/features/settings";
import { MenuItem, Select, Tag, TextField } from "@/ui";

import { guestLevels, levelMeans, levelNames } from "./levels";
import {
  called,
  modeRefusals,
  renewRefusals,
  revokeRefusals,
  useCreateGuestInvite,
  useRemoveGuestInvite,
  useRenewGuestLink,
  useRevokeGuestInvite,
} from "./use-page-sharing";

const lifetimes: Record<InviteLifetime, string> = {
  day: "1 day",
  week: "7 days",
  month: "30 days",
};

const lifetimeOptions = (["day", "week", "month"] as const satisfies InviteLifetime[]).map(
  (value) => ({ value, label: lifetimes[value] }),
);

const levelOptions = guestLevels.map((value) => ({ value, label: levelNames[value] }));

export interface GuestInviteDialogProps {
  page: PageId;
  title: string;
  /** The address that was typed. It becomes the note that tells the invite from others. */
  email: string;
  /** Takes the link of the invite that was made, and closes this form. */
  onCreated: (secret: Secret) => void;
  onClose: () => void;
}

/** What a guest may do, a note and how long the link works. A guest never gets full access. */
export function GuestInviteDialog({
  page,
  title,
  email,
  onCreated,
  onClose,
}: GuestInviteDialogProps) {
  const [level, setLevel] = useState<GuestLevel>("view");
  const [label, setLabel] = useState(email);
  const [lifetime, setLifetime] = useState<InviteLifetime>("week");
  const create = useCreateGuestInvite(page, onCreated);
  const problem = problemIn(create.error, { inputs: { label: "label" } }, modeRefusals);
  return (
    <FormDialog
      title="Invite a guest"
      description={`Makes a link that lets one person open “${title}” and the pages under it, and nothing else. Nothing is sent: copy the link and give it to them. Anyone who has it can use it, once.`}
      submitLabel="Create invite"
      pending={create.isPending}
      error={messageAt(problem, "form")}
      onSubmit={() => create.mutate({ level, label: label.trim(), lifetime })}
      onClose={onClose}
    >
      <Select
        label="The guest"
        value={level}
        onValueChange={setLevel}
        options={levelOptions}
        description={levelMeans[level]}
      />
      <TextField
        label="Note"
        value={label}
        onValueChange={setLabel}
        maxLength={100}
        autoComplete="off"
        description="Tells this invite from others in the list. Only people with full access to the page see it."
        error={messageAt(problem, "label")}
      />
      <Select
        label="The link works for"
        value={lifetime}
        onValueChange={setLifetime}
        options={lifetimeOptions}
      />
    </FormDialog>
  );
}

type Asking =
  | { kind: "nothing" }
  | { kind: "renew"; invite: Invite }
  | { kind: "revoke"; invite: Invite };

const nothing: Asking = { kind: "nothing" };

/** What the invite gives. This list holds only invites to one page. */
function levelOf({ grant }: Invite): string {
  switch (grant.kind) {
    case "page":
      return levelNames[grant.level];
    case "workspace":
      return "Joins the workspace";
  }
}

interface LineProps {
  invite: Invite;
  onAsk: (asking: Asking) => void;
  onRemove: () => void;
}

function InviteLine({ invite, onAsk, onRemove }: LineProps) {
  const pending = invite.status.status === "pending";
  return (
    <li className="flex min-w-0 items-center gap-2.5 py-1.5">
      <div className="min-w-0 flex-1">
        <p className="flex min-w-0 items-center gap-1.5 text-sm font-medium text-ink">
          <bdi className="truncate">
            {invite.label === "" ? <span className="text-ink-muted">No note</span> : invite.label}
          </bdi>
          {!pending && <Tag color="amber">Ran out</Tag>}
        </p>
        <p className="text-xs text-ink-muted">
          {levelOf(invite)} · {pending ? "works until" : "ran out on"}{" "}
          <When at={invite.expires_at} form="date" />
        </p>
      </div>
      <RowMenu subject={called(invite)}>
        {pending ? (
          <>
            <MenuItem onClick={() => onAsk({ kind: "renew", invite })}>Make a new link…</MenuItem>
            <MenuItem tone="danger" onClick={() => onAsk({ kind: "revoke", invite })}>
              Revoke…
            </MenuItem>
          </>
        ) : (
          <MenuItem onClick={onRemove}>Remove from the list</MenuItem>
        )}
      </RowMenu>
    </li>
  );
}

export interface GuestInvitesProps {
  page: PageId;
  /** The invites of the page as the server lists them. */
  invites: readonly Invite[];
  /** Takes a new link, to show it once. */
  onShow: (secret: Secret) => void;
}

/**
 * The guest invites of a page that nobody has used yet. An accepted one is not here: that guest
 * is in the list of who can open the page.
 */
export function GuestInvites({ page, invites, onShow }: GuestInvitesProps) {
  const [asking, setAsking] = useState<Asking>(nothing);
  const renew = useRenewGuestLink(page, onShow);
  const revoke = useRevokeGuestInvite(page);
  const remove = useRemoveGuestInvite(page);
  const open = invites.filter(({ status }) => status.status !== "accepted");
  const close = () => setAsking(nothing);
  const headingId = useId();
  if (open.length === 0) return null;
  return (
    <section className="flex flex-col">
      <h3 id={headingId} className="text-xs font-semibold text-ink-muted">
        Guest invites nobody has used yet
      </h3>
      <ul aria-labelledby={headingId} className="flex flex-col">
        {open.map((invite) => (
          <InviteLine
            key={invite.id}
            invite={invite}
            onAsk={setAsking}
            onRemove={() => remove.mutate(invite)}
          />
        ))}
      </ul>
      <Failures of={remove.failures} />
      {asking.kind === "renew" && (
        <Confirm
          tone="default"
          title={`Make a new link for ${called(asking.invite)}?`}
          description="The link you gave out before stops working at once. The invite still ends on the same day, and from now on it counts as made by you."
          confirmLabel="Make new link"
          notDone="No new link was made."
          onConfirm={() => renew.mutateAsync(asking.invite)}
          refusals={renewRefusals}
          onClose={close}
        />
      )}
      {asking.kind === "revoke" && (
        <Confirm
          tone="danger"
          title={
            asking.invite.label === ""
              ? "Revoke this invite?"
              : `Revoke the invite ${called(asking.invite)}?`
          }
          description="Its link stops working at once. This cannot be undone: to invite the person after all, make a new invite."
          confirmLabel="Revoke invite"
          notDone="The invite was not revoked."
          onConfirm={() => revoke.mutateAsync(asking.invite)}
          refusals={revokeRefusals}
          onClose={close}
        />
      )}
    </section>
  );
}
