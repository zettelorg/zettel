import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Boxes } from "lucide-react";
import { useState } from "react";

import { keys } from "@/api/keys";
import { itemsOf } from "@/api/list";
import { request } from "@/api/request";
import type { AdminWorkspace } from "@/api/types";
import {
  DeleteWorkspaceDialog,
  ListSection,
  RowMenu,
  RowTitle,
  settle,
  SettingsPage,
  useChange,
  When,
  type Column,
} from "@/features/settings";
import { MenuItem } from "@/ui";

import { AdminFrame } from "./frame";

const inGib = new Intl.NumberFormat(undefined, { maximumFractionDigits: 1 });

/** As the limits for files are written: 512 MiB, 1.5 GiB. */
export const room = (mib: number) =>
  mib < 1024 ? `${mib} MiB` : `${inGib.format(mib / 1024)} GiB`;

const people = (count: number) => (count === 1 ? "1 member" : `${count} members`);

const columns: Column<AdminWorkspace>[] = [
  {
    id: "workspace",
    header: "Name",
    cell: ({ name, slug }) => <RowTitle title={name} detail={`/w/${slug}`} />,
  },
  {
    id: "made_by",
    header: "Made by",
    cell: ({ made_by: maker }) => maker?.display_name ?? "Nobody knows",
  },
  {
    id: "created",
    header: "Since",
    show: "wide",
    cell: ({ created_at: at }) => <When at={at} form="date" />,
  },
  { id: "members", header: "Members", show: "wide", cell: ({ members }) => people(members) },
  { id: "files", header: "Files", show: "wide", cell: ({ files_mib: mib }) => room(mib) },
];

function Deleting({ workspace, onClose }: { workspace: AdminWorkspace; onClose: () => void }) {
  const { id, name, slug } = workspace;
  const client = useQueryClient();
  const remove = useChange({
    send: () =>
      request("DELETE /api/admin/workspaces/{workspace_id}", {
        path: { workspace_id: id },
        query: { confirm: slug },
      }),
    notDone: () => `${name} was not deleted.`,
    done: onClose,
    // The admin may have been in it.
    settled: (_nothing, error) => settle(client, error, keys.adminWorkspaces, keys.session),
  });
  return (
    <DeleteWorkspaceDialog
      workspace={workspace}
      remove={{ ...remove, mutate: () => remove.mutate(undefined) }}
      onClose={onClose}
    />
  );
}

function AllWorkspaces() {
  const workspaces = useQuery({
    queryKey: keys.adminWorkspaces,
    queryFn: ({ signal }) => itemsOf(request("GET /api/admin/workspaces", {}, signal)),
  });
  const [deleting, setDeleting] = useState<AdminWorkspace | null>(null);
  return (
    <SettingsPage
      title="Workspaces"
      description="Every workspace on this server, whether you are in it or not. What is in them is for their members alone."
    >
      <ListSection
        query={workspaces}
        what="the workspaces"
        caption="Workspaces on this server"
        columns={columns}
        rowKey={({ id }) => id}
        actions={(workspace) => (
          <RowMenu subject={workspace.name}>
            <MenuItem tone="danger" onClick={() => setDeleting(workspace)}>
              Delete workspace…
            </MenuItem>
          </RowMenu>
        )}
        empty={{ icon: Boxes, title: "No workspaces yet" }}
      />
      {deleting !== null && <Deleting workspace={deleting} onClose={() => setDeleting(null)} />}
    </SettingsPage>
  );
}

/** Every workspace on the server, for its admins: who made it, how large it is, and its end. */
export function AdminWorkspacesPage() {
  return (
    <AdminFrame>
      <AllWorkspaces />
    </AdminFrame>
  );
}
