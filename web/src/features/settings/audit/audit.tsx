import { keys } from "@/api/keys";
import { request } from "@/api/request";
import { useWorkspace } from "@/app/session";

import { Only } from "../only";
import { AuditLog, useAuditLog } from "../shared/audit-log";
import { SettingsPage } from "../shared/frame";

function Audit() {
  const { id, name } = useWorkspace();
  const log = useAuditLog(keys.audit(id), (before, signal) =>
    request(
      "GET /api/workspaces/{workspace_id}/audit",
      { path: { workspace_id: id }, query: { before } },
      signal,
    ),
  );
  return (
    <SettingsPage
      title="Audit log"
      description={`Who changed what in ${name}: members, groups, invites, tokens and spaces. Changes to single pages are not logged.`}
    >
      <AuditLog
        log={log}
        caption={`Audit log of ${name}`}
        logs="Changes to members, groups, invites, tokens and spaces will be listed here."
        names={{ unknownPerson: "an account that was deleted", nobody: "A deleted account" }}
      />
    </SettingsPage>
  );
}

/** What was changed in the workspace and by whom, for its admins and owners. */
export function AuditPageView() {
  return (
    <Only
      page="audit"
      title="Audit log"
      what="its audit log"
      next="Ask one of them what you need to know."
    >
      <Audit />
    </Only>
  );
}
