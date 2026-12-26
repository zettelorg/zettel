import { Link } from "@tanstack/react-router";
import { UserPlus, Users } from "lucide-react";
import { useState } from "react";

import type { Member, WorkspaceRole, WorkspaceSummary } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import { Badge, FormError, Icon, MenuItem, Select } from "@/ui";

import { Confirm } from "../shared/confirm";
import type { Column } from "../shared/data-table";
import { pageLink, SettingsPage } from "../shared/frame";
import { ListSection } from "../shared/list";
import { Only } from "../only";
import { failureOf } from "../shared/refusals";
import { allowedRoles, atLeast, roleMeans, roleNames } from "../shared/roles";
import { RowMenu, RowTitle } from "../shared/row";
import { When } from "../shared/time";
import {
  removalRefusals,
  roleRefusals,
  useChangeRole,
  useMembers,
  useRemoveMember,
} from "./use-members";

/** What the page is asking the viewer to confirm. */
type Asking =
  | { kind: "nothing" }
  | { kind: "lower_own_role"; role: WorkspaceRole }
  | { kind: "remove"; member: Member };

const nothing: Asking = { kind: "nothing" };

interface RoleCellProps {
  member: Member;
  viewer: WorkspaceRole;
  /** A change of this person's role is on its way. */
  pending: boolean;
  onChange: (role: WorkspaceRole) => void;
}

function RoleCell({ member, viewer, pending, onChange }: RoleCellProps) {
  const offered = allowedRoles(viewer, member.role);
  if (offered.length === 0) return roleNames[member.role];
  return (
    <Select
      label={`Role of ${member.display_name}`}
      hideLabel
      variant="ghost"
      className="w-28"
      value={member.role}
      options={offered.map((role) => ({ value: role, label: roleNames[role] }))}
      disabled={pending}
      onValueChange={onChange}
    />
  );
}

function RemoveDialog({ member, onClose }: { member: Member; onClose: () => void }) {
  const workspace = useWorkspace();
  const remove = useRemoveMember();
  const name = member.display_name;
  return (
    <Confirm
      tone="danger"
      title={`Remove ${name} from ${workspace.name}?`}
      description={`They lose access to every page in ${workspace.name} at once, and invite links they made stop working. Pages they wrote stay. To bring them back, send a new invite.`}
      confirmLabel="Remove from workspace"
      onConfirm={() => remove.mutateAsync(member.user_id)}
      refusals={removalRefusals(name, workspace.name)}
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
  const [asking, setAsking] = useState<Asking>(nothing);
  const refused = roleRefusals(workspace.name);
  const changing = changeRole.isPending ? changeRole.variables.user_id : null;
  const failure = asking.kind === "nothing" ? failureOf(changeRole.error, refused) : null;
  const unchanged = members.data?.find(({ user_id }) => user_id === changeRole.variables?.user_id);

  const askFor = (member: Member, role: WorkspaceRole) => {
    const lowersSelf = member.user_id === me.user_id && !atLeast(role, member.role);
    if (lowersSelf) setAsking({ kind: "lower_own_role", role });
    else changeRole.mutate({ user_id: member.user_id, role });
  };

  const columns: Column<Member>[] = [
    {
      id: "person",
      header: "Name",
      cell: (member) => (
        <RowTitle
          person={member.display_name}
          title={member.display_name}
          detail={member.email}
          badges={member.user_id === me.user_id && <Badge tone="neutral">You</Badge>}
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
          pending={changing === member.user_id}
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
    member.user_id !== me.user_id && allowedRoles(workspace.role, member.role).length > 0;

  return (
    <SettingsPage
      title="Members"
      description={`Everyone in ${workspace.name}, and what their role lets them do.`}
      action={atLeast(workspace.role, "admin") && <InviteLink workspace={workspace} />}
    >
      {failure !== null && unchanged !== undefined && (
        <FormError className="mb-4">
          {unchanged.display_name}'s role was not changed. {failure.message}
        </FormError>
      )}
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
        <RemoveDialog member={asking.member} onClose={() => setAsking(nothing)} />
      )}
      {asking.kind === "lower_own_role" && (
        <Confirm
          tone="danger"
          title={`Lower your own role to ${roleNames[asking.role]}?`}
          description={`You lose what your role lets you do in ${workspace.name} now, these settings included. You cannot undo this yourself: someone with a higher role has to change it back.`}
          confirmLabel="Lower my role"
          onConfirm={() => changeRole.mutateAsync({ user_id: me.user_id, role: asking.role })}
          refusals={refused}
          onClose={() => setAsking(nothing)}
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
