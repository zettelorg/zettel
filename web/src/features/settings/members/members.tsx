import { Link } from "@tanstack/react-router";
import { UserPlus, Users } from "lucide-react";
import { useState } from "react";

import type { Member, WorkspaceRole, WorkspaceSummary } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { Badge, Callout, FormError, Icon, MenuItem, Select, Spinner } from "@/ui";

import { Only } from "../only";
import { failures } from "../shared/attempts";
import { Confirm, type Question } from "../shared/confirm";
import type { Column } from "../shared/data-table";
import { pageLink, SettingsPage } from "../shared/frame";
import { ListSection } from "../shared/list";
import { failureOf } from "../shared/refusals";
import {
  allowedRoles,
  atLeast,
  ownersOf,
  roleMeans,
  roleNames,
  type Owners,
} from "../shared/roles";
import { RowMenu, RowTitle } from "../shared/row";
import { When } from "../shared/time";
import {
  removalRefusals,
  roleRefusals,
  useChangeRole,
  useMembers,
  useProviderNames,
  useRemoveMember,
} from "./use-members";

/** What the page is asking the viewer to confirm. */
type Asking =
  | { kind: "nothing" }
  | { kind: "lower"; member: Member; role: WorkspaceRole; question: Question }
  | { kind: "remove"; member: Member };

const nothing: Asking = { kind: "nothing" };

interface Lowering {
  member: Member;
  /** The role they are to get. */
  role: WorkspaceRole;
  /** Whether the member is the viewer. */
  own: boolean;
  workspace: string;
}

/**
 * The question before a role is lowered, when lowering it loses something: the viewer's own
 * rights, or the open invites of someone who stops being an admin. `null` for a change that the
 * same click could undo.
 */
function loweringQuestion({ member, role, own, workspace }: Lowering): Question | null {
  if (atLeast(role, member.role)) return null;
  const endsInvites = atLeast(member.role, "admin") && !atLeast(role, "admin");
  if (own) {
    const invites = endsInvites ? " The invites you made that are still open stop working." : "";
    return {
      tone: "danger",
      title: `Lower your own role to ${roleNames[role]}?`,
      description: `You lose what your role lets you do in ${workspace} now, these settings included.${invites} You cannot undo this yourself: someone with a higher role has to change it back.`,
      confirmLabel: "Lower my role",
    };
  }
  if (!endsInvites) return null;
  return {
    tone: "danger",
    title: `Lower the role of ${member.display_name} to ${roleNames[role]}?`,
    description:
      "The invites they made that are still open stop working at once. You can give the role back, but not those invites.",
    confirmLabel: "Lower role",
  };
}

interface RoleCellProps {
  member: Member;
  viewer: WorkspaceRole;
  owners: Owners;
  /** A change of this person's role is on its way. */
  pending: boolean;
  onChange: (role: WorkspaceRole) => void;
}

function RoleCell({ member, viewer, owners, pending, onChange }: RoleCellProps) {
  const offered = allowedRoles(viewer, member.role, owners);
  if (offered.length === 0) return roleNames[member.role];
  return (
    <span className="inline-flex items-center gap-2">
      {/* Not disabled while it waits: that would take the focus away from whoever chose. */}
      <Select
        label={`Role of ${member.display_name}`}
        hideLabel
        variant="ghost"
        className="w-28"
        value={member.role}
        options={offered.map((role) => ({ value: role, label: roleNames[role] }))}
        onValueChange={(role) => {
          if (!pending && role !== member.role) onChange(role);
        }}
      />
      {pending && <Spinner size="sm" label={`Changing the role of ${member.display_name}`} />}
    </span>
  );
}

interface RemoveDialogProps {
  member: Member;
  /** The sign-in providers of this server, by name. */
  providers: readonly string[];
  onClose: () => void;
}

/** What a removal does not undo: a rule at a provider that puts people into this workspace. */
function comesBack(providers: readonly string[]): string {
  if (providers.length === 0) return "";
  return ` If a group at ${providers.join(" or ")} adds them here, take them out of that group first, or they are back at their next sign-in.`;
}

function RemoveDialog({ member, providers, onClose }: RemoveDialogProps) {
  const workspace = useWorkspace();
  const remove = useRemoveMember();
  const person = member.display_name;
  return (
    <Confirm
      tone="danger"
      title={`Remove ${person} from ${workspace.name}?`}
      description={`They lose access to every page in ${workspace.name} at once, and invite links they made stop working. Pages they wrote stay. To bring them back, send a new invite.${comesBack(providers)}`}
      confirmLabel="Remove from workspace"
      onConfirm={() => remove.mutateAsync(member.user_id)}
      refusals={removalRefusals.about({ person, workspace: workspace.name })}
      onClose={onClose}
    />
  );
}

const legend = ["owner", "admin", "member", "guest"] as const satisfies WorkspaceRole[];

function RoleLegend() {
  return (
    <dl className="mt-8 grid max-w-[64ch] grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
      {legend.map((role) => (
        <div key={role} className="col-span-2 grid grid-cols-subgrid">
          <dt className="font-medium text-ink">{roleNames[role]}</dt>
          <dd className="text-ink-muted">{roleMeans[role]}</dd>
        </div>
      ))}
    </dl>
  );
}

function InviteLink({ workspace }: { workspace: WorkspaceSummary }) {
  return (
    <Link to="/w/$slug/settings/invites" params={{ slug: workspace.slug }} className={pageLink}>
      <Icon icon={UserPlus} />
      Invite people
    </Link>
  );
}

function Members() {
  const workspace = useWorkspace();
  const me = useMe();
  const members = useMembers();
  const changeRole = useChangeRole();
  // Asked for with the list, so that the sentence is there when the dialog opens.
  const providers = useProviderNames();
  const [asking, setAsking] = useState<Asking>(nothing);
  const close = () => setAsking(nothing);
  // Until the list is there, nothing says that the owners are locked out.
  const owners = members.data === undefined ? "can_sign_in" : ownersOf(members.data);
  const about = (member: Member) =>
    roleRefusals.about({ person: member.display_name, workspace: workspace.name });

  const askFor = (member: Member, role: WorkspaceRole) => {
    const own = member.user_id === me.user_id;
    const question = loweringQuestion({ member, role, own, workspace: workspace.name });
    if (question === null) changeRole.mutate({ user_id: member.user_id, role });
    else setAsking({ kind: "lower", member, role, question });
  };

  // Every refused change, person by person: a second one does not take the first one's away.
  const refused = failures(changeRole.attempts).flatMap(([user_id, error]) => {
    const member = members.data?.find((one) => one.user_id === user_id);
    const failure = member === undefined ? null : failureOf(error, about(member));
    return member === undefined || failure === null ? [] : [{ member, failure }];
  });

  const columns: Column<Member>[] = [
    {
      id: "person",
      header: "Name",
      cell: (member) => (
        <RowTitle
          person={member.display_name}
          title={member.display_name}
          detail={member.email}
          badges={
            <>
              {member.user_id === me.user_id && <Badge tone="neutral">You</Badge>}
              {member.account === "disabled" && <Badge tone="warn">Account disabled</Badge>}
            </>
          }
        />
      ),
    },
    {
      id: "role",
      header: "Role",
      cell: (member) => (
        <RoleCell
          member={member}
          viewer={workspace.role}
          owners={owners}
          pending={changeRole.attempts.get(member.user_id)?.status === "pending"}
          onChange={(role) => askFor(member, role)}
        />
      ),
    },
    {
      id: "joined",
      header: "Joined",
      show: "wide",
      cell: (member) => <When at={member.joined_at} form="date" />,
    },
  ];

  const canRemove = (member: Member) =>
    member.user_id !== me.user_id && allowedRoles(workspace.role, member.role, owners).length > 0;

  return (
    <SettingsPage
      title="Members"
      description={`Everyone in ${workspace.name}, and what their role lets them do.`}
      action={atLeast(workspace.role, "admin") && <InviteLink workspace={workspace} />}
    >
      {owners === "locked_out" && workspace.role === "admin" && (
        <Callout tone="warn" className="mb-4 max-w-[64ch]">
          No owner of {workspace.name} can sign in: their accounts are disabled. Until one can, you
          may make someone else an owner, with the role next to their name.
        </Callout>
      )}
      {refused.map(({ member, failure }) => (
        <FormError key={member.user_id} className="mb-4">
          {member.display_name}'s role was not changed. {failure.message}
        </FormError>
      ))}
      <ListSection
        query={members}
        what="the members"
        caption={`Members of ${workspace.name}`}
        columns={columns}
        rowKey={(member) => member.user_id}
        actions={(member) =>
          canRemove(member) && (
            <RowMenu subject={member.display_name}>
              <MenuItem tone="danger" onClick={() => setAsking({ kind: "remove", member })}>
                Remove from workspace…
              </MenuItem>
            </RowMenu>
          )
        }
        empty={{ icon: Users, title: "Nobody here yet" }}
      />
      <RoleLegend />
      {asking.kind === "remove" && (
        <RemoveDialog member={asking.member} providers={providers} onClose={close} />
      )}
      {asking.kind === "lower" && (
        <Confirm
          {...asking.question}
          onConfirm={() =>
            changeRole.mutateAsync({ user_id: asking.member.user_id, role: asking.role })
          }
          refusals={about(asking.member)}
          onClose={close}
        />
      )}
    </SettingsPage>
  );
}

/** Who is in the workspace. Admins and owners change roles and remove people here. */
export function MembersPage() {
  return (
    <Only
      page="members"
      title="Members"
      what="who else is in it"
      next="An admin can make you a member."
    >
      <Members />
    </Only>
  );
}
