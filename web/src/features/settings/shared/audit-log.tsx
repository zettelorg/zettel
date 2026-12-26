import { useInfiniteQuery, type QueryKey } from "@tanstack/react-query";
import { ScrollText } from "lucide-react";

import type { AuditEntry, AuditEntryId, AuditPage } from "@/api/types";
import { Button } from "@/ui";

import { sentence, type AuditNames } from "./audit-sentences";
import type { Column } from "./data-table";
import { ListSection } from "./list";
import { When } from "./time";

const newest: AuditEntryId | null = null;

/**
 * An audit log, newest first, a page at a time. `load` asks for the entries before the one given,
 * or for the newest. The pages come back joined, as one list.
 */
export function useAuditLog(
  key: QueryKey,
  load: (before: AuditEntryId | null, signal: AbortSignal) => Promise<AuditPage>,
) {
  return useInfiniteQuery({
    queryKey: key,
    queryFn: ({ pageParam, signal }) => load(pageParam, signal),
    initialPageParam: newest,
    getNextPageParam: (last) => last.next ?? undefined,
    select: ({ pages }) => pages.flatMap((page) => page.entries),
  });
}

export interface AuditLogProps {
  log: ReturnType<typeof useAuditLog>;
  /** Names the table: "Audit log of Family". */
  caption: string;
  names: AuditNames;
  /** What is logged here, for the log that is still empty. */
  logs: string;
}

/**
 * The entries of a log as sentences with their time, and "Load more" while there are older ones.
 * The workspace's log and the server's are this, with their own request and their own names.
 */
export function AuditLog({ log, caption, names, logs }: AuditLogProps) {
  const columns: Column<AuditEntry>[] = [
    { id: "what", header: "What happened", cell: (entry) => sentence(entry, names) },
    { id: "when", header: "When", cell: (entry) => <When at={entry.at} form="moment" /> },
  ];
  const complete = log.data !== undefined && log.data.length > 0 && !log.hasNextPage;
  return (
    <>
      <ListSection
        query={log}
        what="the audit log"
        caption={caption}
        columns={columns}
        rowKey={(entry) => entry.id}
        empty={{ icon: ScrollText, title: "Nothing has been logged yet", description: logs }}
      />
      <div className="mt-5 flex justify-center">
        {log.hasNextPage && (
          <Button onClick={() => void log.fetchNextPage()} loading={log.isFetchingNextPage}>
            Load more
          </Button>
        )}
        {complete && <p className="text-sm text-ink-muted">That is everything.</p>}
      </div>
    </>
  );
}
