import { useQuery } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { Unread, WorkspaceId } from "@/api/types";
import { Badge, VisuallyHidden } from "@/ui";

const shown = ({ count, unread }: Unread): string =>
  count === "more_than" ? `${unread}+` : String(unread);

/**
 * How much of the inbox of a workspace is unread, beside its name in the sidebar: "Inbox 3 unread"
 * for a screen reader, and nothing while there is nothing. Whatever is below `keys.inbox` is asked
 * for again when the server says that the inbox changed, and when a page did that it is about.
 */
export function UnreadCount({ workspace }: { workspace: WorkspaceId }) {
  const { data } = useQuery({
    queryKey: [...keys.inbox(workspace), "count"],
    queryFn: ({ signal }) =>
      request(
        "GET /api/workspaces/{workspace_id}/notifications/count",
        { path: { workspace_id: workspace } },
        signal,
      ),
    // Without an answer there is no number, which is all that is to be said of it.
    meta: { handles: "all" },
  });
  if (data === undefined || data.unread === 0) return null;
  return (
    <Badge tone="accent">
      {shown(data)} <VisuallyHidden>unread</VisuallyHidden>
    </Badge>
  );
}
