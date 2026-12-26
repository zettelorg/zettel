import { useQuery } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import { AuditLog, SettingsPage, useAuditLog } from "@/features/settings";

import { AdminFrame } from "./frame";
import { usersQuery } from "./use-users";

function ServerAudit() {
  const log = useAuditLog(keys.adminAudit, (before, signal) =>
    request("GET /api/admin/audit", { query: { before } }, signal),
  );
  // Asked for at the same time, and only for the names: the log is told without them as well.
  const users = useQuery({ ...usersQuery, meta: { handles: "all" } });
  return (
    <SettingsPage
      title="Server audit log"
      description="What was done to accounts and to whole workspaces on this server. What happens inside a workspace is in that workspace's own audit log."
    >
      <AuditLog
        log={log}
        caption="Audit log of this server"
        logs="New and deleted workspaces, disabled accounts, admin roles and password resets will be listed here."
        names={{
          nameOf: (subject) => users.data?.find(({ id }) => id === subject)?.display_name ?? null,
          unknownPerson: "an account that was deleted",
          nobody: "Someone at the command line, or a deleted account,",
        }}
      />
    </SettingsPage>
  );
}

/** What was done to accounts and workspaces, for the server's admins. */
export function AdminAuditPage() {
  return (
    <AdminFrame>
      <ServerAudit />
    </AdminFrame>
  );
}
