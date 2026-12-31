import { useInfiniteQuery, type QueryKey } from "@tanstack/react-query";
import { ScrollText } from "lucide-react";

import { joined, nextPart } from "@/api/list";
import type { AuditEntry, AuditEntryId, AuditPage } from "@/api/types";

import { sentence, through, type AuditNames } from "./audit-sentences";
import type { Column } from "./data-table";
import { ListSection } from "./list";
import { LoadMore } from "./paged";
import { When } from "./time";

const newest: AuditEntryId | null = null;

/**
 * An audit log, newest first, a page at a time. `load` asks for the entries that follow `after`,
 * or for the newest. The pages come back joined, as one list.
 */
export function useAuditLog(
  key: QueryKey,
  load: (after: AuditEntryId | null, signal: AbortSignal) => Promise<AuditPage>,
) {
  return useInfiniteQuery({
    queryKey: key,
    queryFn: ({ pageParam, signal }) => load(pageParam, signal),
    initialPageParam: newest,
    getNextPageParam: nextPart,
    select: joined,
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

/** What happened and, when a program did it for somebody, through which of their API tokens. */
function What({ entry, names }: { entry: AuditEntry; names: AuditNames }) {
  const via = through(entry.via);
  return (
    <>
      {sentence(entry, names)}
      {via !== null && <span className="block text-xs text-ink-muted">{via}</span>}
    </>
  );
}

/**
 * The entries of a log as sentences with their time, and "Load more" while there are older ones.
 * The workspace's log and the server's are this, with their own request and their own names.
 */
export function AuditLog({ log, caption, names, logs }: AuditLogProps) {
  const columns: Column<AuditEntry>[] = [
    {
      id: "what",
      header: "What happened",
      cell: (entry) => <What entry={entry} names={names} />,
    },
    { id: "when", header: "When", cell: (entry) => <When at={entry.at} form="moment" /> },
  ];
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
      <LoadMore of={log} />
    </>
  );
}
