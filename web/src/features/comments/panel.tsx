import { useInfiniteQuery } from "@tanstack/react-query";
import { X } from "lucide-react";
import { useMemo, useState } from "react";

import type { Thread, ThreadState } from "@/api/types";
import { Button, EmptyState, IconButton, Skeleton, Tab, TabList, TabPanel, Tabs } from "@/ui";

import { useDesk } from "./desk";
import { LoadFailure } from "./entry";
import { ThreadList } from "./list";
import { threadsQuery } from "./queries";
import { useReader, type Who } from "./reader";
import { emptyWords } from "./words";

interface ListedProps {
  state: ThreadState;
  who: Who;
  frozen: boolean;
}

const listName: Record<ThreadState, string> = {
  open: "Open threads",
  resolved: "Resolved threads",
};

/** The threads whose words are no longer in the text, apart from the others. */
function apart(threads: readonly Thread[]): { detached: Thread[]; others: Thread[] } {
  return {
    detached: threads.filter(({ anchor }) => anchor.kind === "detached"),
    others: threads.filter(({ anchor }) => anchor.kind !== "detached"),
  };
}

/** While the first answer is on its way. */
function Waiting() {
  return (
    <div role="status" aria-label="Loading the comments" aria-busy="true" className="cm-waiting">
      <Skeleton shape="block" className="cm-skel" />
      <Skeleton shape="block" className="cm-skel" />
    </div>
  );
}

/** All threads of the page in one state. Those that lost their words in the text come first. */
function Listed({ state, who, frozen }: ListedProps) {
  const { where } = useDesk();
  const asked = useInfiniteQuery(threadsQuery(where, state));
  const named = useMemo(() => asked.data?.pages.map((part) => part.named), [asked.data]);
  const reader = useReader(who, named);
  const { detached, others } = useMemo(
    () => apart((asked.data?.pages ?? []).flatMap((part) => part.threads)),
    [asked.data],
  );
  if (asked.data === undefined) {
    return asked.isError ? (
      <LoadFailure onAgain={() => void asked.refetch()} isAsking={asked.isFetching} />
    ) : (
      <Waiting />
    );
  }
  const lists = { list: state, reader, frozen };
  const { title, canWrite, canRead } = emptyWords[state];
  return (
    <>
      <ThreadList
        heading="No longer in the text"
        label="Threads that are no longer in the text"
        threads={detached}
        {...lists}
      />
      <ThreadList label={listName[state]} threads={others} {...lists} />
      {detached.length + others.length === 0 && (
        <EmptyState title={title} description={who.writes ? canWrite : canRead} />
      )}
      {asked.hasNextPage && (
        <Button
          variant="ghost"
          size="sm"
          loading={asked.isFetchingNextPage}
          onClick={() => void asked.fetchNextPage()}
        >
          Load more
        </Button>
      )}
      {!who.writes && !frozen && detached.length + others.length > 0 && (
        <p className="cm-note">You can read comments here.</p>
      )}
    </>
  );
}

const stateOf = (tab: unknown): ThreadState => (tab === "resolved" ? "resolved" : "open");

/** Takes the focus once, when it is first there. */
const focused = (heading: HTMLElement | null): void => heading?.focus();

export interface PanelProps {
  who: Who;
  /** The page is in the trash: its comments are shown, and nothing is written. */
  frozen: boolean;
  onClose: () => void;
}

/**
 * All comments of a page, in the panel of the shell: the threads that are open, and under their
 * own tab those that are resolved. The focus comes to its heading when it opens, and the shell
 * gives it back to where it was when it closes.
 */
export function Panel({ who, frozen, onClose }: PanelProps) {
  const [tab, setTab] = useState<ThreadState>("open");
  return (
    <div className="cm-panel">
      <header className="cm-panel-head">
        <h2 ref={focused} tabIndex={-1} className="cm-panel-name">
          Comments
        </h2>
        <IconButton size="sm" icon={X} label="Close the comments" onClick={onClose} />
      </header>
      <Tabs value={tab} onValueChange={(value) => setTab(stateOf(value))} className="cm-panel-tabs">
        <TabList aria-label="Comments by state" className="cm-panel-tablist">
          <Tab value="open">Open</Tab>
          <Tab value="resolved">Resolved</Tab>
        </TabList>
        <TabPanel value="open" className="cm-panel-body">
          <Listed state="open" who={who} frozen={frozen} />
        </TabPanel>
        <TabPanel value="resolved" className="cm-panel-body">
          <Listed state="resolved" who={who} frozen={frozen} />
        </TabPanel>
      </Tabs>
    </div>
  );
}
