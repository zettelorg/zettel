import { Plus, UsersRound } from "lucide-react";
import { useState } from "react";

import { messageAt } from "@/api/form-problem";
import type { Group, GroupId, Member } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { useFormDraft } from "@/lib/form-draft";
import { AvatarGroup, Button, Icon, MenuItem, TextField } from "@/ui";

import { useMembers } from "../members/use-members";
import { Only } from "../only";
import { Confirm } from "../shared/confirm";
import type { Column } from "../shared/data-table";
import { FormDialog } from "../shared/form-dialog";
import { SettingsPage } from "../shared/frame";
import { ListSection } from "../shared/list";
import { problemIn } from "../shared/refusals";
import { atLeast } from "../shared/roles";
import { RowMenu, RowTitle } from "../shared/row";
import { useWhileHere } from "../shared/viewer";
import { GroupMembersDialog } from "./group-members";
import { nameRefusals, useDeleteGroup, useGroups, useSaveGroup } from "./use-groups";

/** What the page is showing above the list. A group is held by its id: the list may change. */
type Asking =
  | { kind: "nothing" }
  | { kind: "create" }
  | { kind: "rename"; group: Group }
  | { kind: "delete"; group: Group }
  | { kind: "members"; group: GroupId };

const nothing: Asking = { kind: "nothing" };

function headcount(count: number): string {
  if (count === 0) return "Nobody yet";
  return count === 1 ? "1 member" : `${count} members`;
}

/** Whether people here decide who is in it, and what it is called. */
const isOurs = (group: Group) => group.filling.by === "people";

function detailOf(group: Group): string {
  const count = headcount(group.member_ids.length);
  return isOurs(group) ? count : `${count}, filled by the sign-in provider`;
}

/** The name of a new group, or a new name for `group`. */
function NameDialog({ group, onClose }: { group: Group | null; onClose: () => void }) {
  const workspace = useWorkspace();
  const about = group === null ? `new-group:${workspace.id}` : `group:${group.id}`;
  const was = group?.name ?? "";
  const draft = useFormDraft(about, (kept) => ({ name: kept.text("name", was) }));
  const { name } = draft.fields;
  const save = useSaveGroup(group);
  const whileHere = useWhileHere();
  const typed = name.trim();
  const problem = problemIn(
    save.error,
    { inputs: { name: "name" }, unknown: save.lost },
    whileHere(nameRefusals.about({ name: save.variables ?? typed, group })),
  );
  return (
    <FormDialog
      title={group === null ? "New group" : `Rename ${group.name}`}
      description={
        group === null
          ? "A group is a set of members that pages and spaces can be shared with in one step."
          : undefined
      }
      submitLabel={group === null ? "Create group" : "Save name"}
      pending={save.isPending}
      ready={typed !== "" && typed !== group?.name}
      error={messageAt(problem, "form")}
      onSubmit={() => draft.storedBy(save.mutateAsync(typed, { onSuccess: onClose }))}
      draft={draft}
      onClose={onClose}
    >
      <TextField
        label="Name"
        value={name}
        onValueChange={(next) => draft.change({ name: next })}
        maxLength={100}
        autoComplete="off"
        error={messageAt(problem, "name")}
      />
    </FormDialog>
  );
}

function DeleteDialog({ group, onClose }: { group: Group; onClose: () => void }) {
  const remove = useDeleteGroup();
  const count = group.member_ids.length;
  const who = count === 1 ? "Its 1 member loses" : `Its ${count} members lose`;
  return (
    <Confirm
      tone="danger"
      title={`Delete the group ${group.name}?`}
      description={`${who} access to every page that is shared with them only through ${group.name}. This cannot be undone.`}
      confirmLabel="Delete group"
      change={remove}
      input={group}
      onClose={onClose}
    />
  );
}

function faces(group: Group, people: readonly Member[]) {
  return people
    .filter(({ user_id }) => group.member_ids.includes(user_id))
    .map(({ display_name }) => ({ name: display_name }));
}

function Groups() {
  const workspace = useWorkspace();
  const groups = useGroups();
  // Asked for with the groups, not after them: the names are needed as soon as a row is opened.
  const members = useMembers();
  const [asking, setAsking] = useState<Asking>(nothing);
  const close = () => setAsking(nothing);
  const admin = atLeast(workspace.role, "admin");
  const people = members.data ?? [];
  const opened =
    asking.kind === "members" ? groups.data?.find(({ id }) => id === asking.group) : undefined;

  const newGroup = admin && (
    <Button
      variant="primary"
      iconStart={<Icon icon={Plus} />}
      onClick={() => setAsking({ kind: "create" })}
    >
      New group
    </Button>
  );

  const columns: Column<Group>[] = [
    {
      id: "name",
      header: "Name",
      cell: (group) => <RowTitle title={group.name} detail={detailOf(group)} />,
    },
    {
      id: "people",
      header: "People",
      show: "wide",
      cell: (group) =>
        faces(group, people).length > 0 && (
          <AvatarGroup people={faces(group, people)} max={5} label={`In ${group.name}`} />
        ),
    },
  ];

  return (
    <SettingsPage
      title="Groups"
      description={`Sets of members in ${workspace.name}. Share a page or a space with a group, and everyone in it gets access.`}
      action={newGroup}
    >
      <ListSection
        query={groups}
        what="the groups"
        caption={`Groups of ${workspace.name}`}
        columns={columns}
        rowKey={(group) => group.id}
        actions={(group) => (
          <span className="inline-flex items-center gap-1">
            <Button
              aria-label={`Members of ${group.name}`}
              onClick={() => setAsking({ kind: "members", group: group.id })}
            >
              Members
            </Button>
            {admin && isOurs(group) && (
              <RowMenu subject={group.name}>
                <MenuItem onClick={() => setAsking({ kind: "rename", group })}>Rename…</MenuItem>
                <MenuItem tone="danger" onClick={() => setAsking({ kind: "delete", group })}>
                  Delete…
                </MenuItem>
              </RowMenu>
            )}
          </span>
        )}
        empty={{
          icon: UsersRound,
          title: "No groups yet",
          description: admin
            ? "Make a group for people who should see the same pages, such as a team."
            : "An admin can make groups for people who should see the same pages.",
        }}
      />
      {asking.kind === "create" && <NameDialog group={null} onClose={close} />}
      {asking.kind === "rename" && <NameDialog group={asking.group} onClose={close} />}
      {asking.kind === "delete" && <DeleteDialog group={asking.group} onClose={close} />}
      {opened !== undefined && (
        <GroupMembersDialog group={opened} members={members} editable={admin} onClose={close} />
      )}
    </SettingsPage>
  );
}

/** The groups of a workspace. Members read them; admins and owners make and fill them. */
export function GroupsPage() {
  return (
    <Only page="groups" title="Groups" what="its groups" next="An admin can make you a member.">
      <Groups />
    </Only>
  );
}
