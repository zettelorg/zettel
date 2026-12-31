import { MessagesSquare, SquarePen, X } from "lucide-react";
import { useEffect, useRef, type RefObject } from "react";

import type { AiConversationId, AiStanding } from "@/api/types";
import { useStanding } from "@/features/ai-settings";
import { Button, IconButton, Skeleton } from "@/ui";

import { Agree, Off } from "./off";
import type { Running } from "./queries";
import { Talk } from "./talk";
import { Talks } from "./talks";
import { refusalWords } from "./words";

export type View = "talk" | "talks";

export interface PanelProps {
  talk: AiConversationId | null;
  onTalk: (talk: AiConversationId | null) => void;
  view: View;
  onView: (view: View) => void;
  running: Running | null;
  onRunning: (running: Running | null) => void;
  onClose: () => void;
}

/** What there is to do here: nothing yet, agree first, or ask. */
type Ready = "off" | "asks_first" | "ready";

function readyOf(standing: AiStanding | undefined): Ready | null {
  if (standing === undefined) return null;
  if (standing.state === "off") return "off";
  return standing.agreement.state === "given" ? "ready" : "asks_first";
}

export function Panel({ talk, onTalk, view, onView, running, onRunning, onClose }: PanelProps) {
  const standing = useStanding();
  const heading = useRef<HTMLHeadingElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const ready = readyOf(standing.data);
  // The focus comes to where a question is written, or to the heading where nothing can be asked.
  useEffect(() => {
    if (ready !== null) (field.current ?? heading.current)?.focus();
  }, [ready, view, talk]);
  const open = (next: AiConversationId | null) => {
    onTalk(next);
    onView("talk");
  };
  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <header className="flex items-center gap-1 border-b border-line py-1.5 pr-2 pl-4">
        <h2
          ref={heading}
          tabIndex={-1}
          className="min-w-0 flex-1 truncate text-sm font-semibold outline-none"
        >
          Assistant
        </h2>
        <IconButton
          size="sm"
          icon={MessagesSquare}
          label="Earlier conversations"
          pressed={view === "talks"}
          onClick={() => onView(view === "talks" ? "talk" : "talks")}
        />
        <IconButton
          size="sm"
          icon={SquarePen}
          label="New conversation"
          onClick={() => open(null)}
        />
        <IconButton size="sm" icon={X} label="Close the assistant" onClick={onClose} />
      </header>
      {view === "talks" ? (
        <div className="min-h-0 flex-1 overflow-y-auto">
          <Talks
            open={talk}
            onOpen={open}
            onDeleted={(gone) => {
              if (gone === talk) onTalk(null);
            }}
          />
        </div>
      ) : (
        <Body {...{ standing, talk, onTalk, field, running, onRunning }} />
      )}
    </div>
  );
}

interface BodyProps extends Pick<PanelProps, "talk" | "onTalk" | "running" | "onRunning"> {
  standing: ReturnType<typeof useStanding>;
  field: RefObject<HTMLTextAreaElement | null>;
}

function Body({ standing, ...talk }: BodyProps) {
  if (standing.data === undefined) {
    return standing.error === null ? (
      <div role="status" aria-label="Loading the assistant" className="as-says">
        <Skeleton className="w-40" />
        <Skeleton className="w-40" />
      </div>
    ) : (
      <div className="as-says">
        <p role="alert">{refusalWords(standing.error)}</p>
        <Button size="sm" loading={standing.isFetching} onClick={() => void standing.refetch()}>
          Try again
        </Button>
      </div>
    );
  }
  if (standing.data.state === "off") return <Off why={standing.data.why} />;
  if (standing.data.agreement.state === "missing") return <Agree standing={standing.data} />;
  return <Talk {...talk} />;
}
