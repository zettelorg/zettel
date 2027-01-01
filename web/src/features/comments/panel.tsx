import { useInfiniteQuery } from "@tanstack/react-query";
import { X } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import type { Thread, ThreadId, ThreadState } from "@/api/types";
import { EmptyState, IconButton, Tab, TabList, TabPanel, Tabs } from "@/ui";

import { focusStill } from "@/lib/focus";
import { useDesk } from "./desk";
import { LoadFailure } from "./entry";
import { ThreadList } from "./list";
import { More } from "./more";
import type { OnWords } from "./desk";
import { WordsField } from "./on-words";
import { One } from "./one";
import { threadsQuery } from "./queries";
import { useReader, type Who } from "./reader";
import type { Talk } from "./talk";
import type { OpenPanel, PanelView } from "./use-comments";
import { Waiting } from "./waiting";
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

/** All threads of the page in one state. Those that lost their words in the text come first. */
function Listed({ state, who, frozen }: ListedProps) {
  const { where } = useDesk();
  const asked = useInfiniteQuery(threadsQuery(where, state));
  const named = useMemo(() => asked.data?.pages.map((part) => part.named), [asked.data]);
  const reader = useReader(who, named);
  const { detached, others } = useMemo(
    () => apart((asked.data?.pages ?? []).flatMap((part) => part.items)),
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
      <More asked={asked}>Load more</More>
      {!who.writes && !frozen && detached.length + others.length > 0 && (
        <p className="cm-note">You can read comments here.</p>
      )}
    </>
  );
}

const stateOf = (tab: unknown): ThreadState => (tab === "resolved" ? "resolved" : "open");

interface AllProps {
  who: Who;
  frozen: boolean;
  /** It is on the screen: called once. */
  onShown: () => void;
}

/** All comments of the page: the threads that are open, and under their own tab those that are resolved. */
function All({ who, frozen, onShown }: AllProps) {
  const [tab, setTab] = useState<ThreadState>("open");
  const shown = useRef(onShown);
  useEffect(() => shown.current(), []);
  return (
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
  );
}

export interface PanelProps {
  view: OpenPanel;
  who: Who;
  /** The page is in the trash: its comments are shown, and nothing is written. */
  frozen: boolean;
  talk: Talk;
  /** Where a comment on marked words is written now. */
  begun: OnWords;
  /** Shows something else in the panel, or closes it. */
  onShow: (view: PanelView) => void;
  /** The comment that was begun in this turn has its thread. */
  onMade: (turn: number, thread: ThreadId) => void;
}

/** What is in the panel under its name. */
function Shown({
  view,
  who,
  frozen,
  talk,
  begun,
  onShow,
  onMade,
  onAllShown,
}: PanelProps & { onAllShown: () => void }) {
  const all = () => onShow({ is: "all" });
  switch (view.is) {
    case "all":
      return <All who={who} frozen={frozen} onShown={onAllShown} />;
    case "one":
      return <One key={view.thread} view={view} who={who} frozen={frozen} onAll={all} />;
    case "words":
      return (
        <WordsField
          key={view.turn}
          view={view}
          place={begun}
          who={who}
          talk={talk}
          onAll={all}
          onMade={(thread) => onMade(view.turn, thread)}
          onClose={() => onShow({ is: "closed" })}
        />
      );
  }
}

/**
 * The comments of a page in the panel of the shell: all of them, one thread, or the field for a
 * comment on marked words. With all of them the focus comes to its heading, and the other two say
 * themselves who gets it. The shell gives it back to where it was when the panel closes.
 */
export function Panel(props: PanelProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  const close = () => props.onShow({ is: "closed" });
  return (
    <div className="cm-panel">
      <header className="cm-panel-head">
        <h2 ref={heading} tabIndex={-1} className="cm-panel-name">
          Comments
        </h2>
        <IconButton size="sm" icon={X} label="Close the comments" onClick={close} />
      </header>
      <Shown {...props} onAllShown={() => focusStill(heading.current)} />
    </div>
  );
}
