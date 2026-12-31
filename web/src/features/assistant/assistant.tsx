import "./assistant.css";

import { useEffect, useState } from "react";

import type { AiConversationId } from "@/api/types";
import { PanelSlot } from "@/app/panel-slot";

import { Panel, type View } from "./panel";
import { isRunning, useLiveTurn, type Running } from "./queries";

export interface AssistantProps {
  /** Whether the panel is shown. A question goes on being answered when it is not. */
  open: boolean;
  onClose: () => void;
}

/** Keeps a question alive whose panel is closed: the server stops one that nobody asks about. */
function Meanwhile({ running, onEnd }: { running: Running; onEnd: () => void }) {
  const turn = useLiveTurn(running).data?.turn;
  const hasEnded = turn !== undefined && !isRunning(turn);
  useEffect(() => {
    if (hasEnded) onEnd();
  }, [hasEnded, onEnd]);
  return null;
}

/**
 * The assistant of the workspace, in the panel of the shell. It is there from the first time that
 * somebody opens it, and stays when the panel is closed or another page is opened, so that a
 * conversation is where it was. Nothing goes to a language model but a question that is asked here.
 */
export function Assistant({ open, onClose }: AssistantProps) {
  const [talk, setTalk] = useState<AiConversationId | null>(null);
  const [view, setView] = useState<View>("talk");
  const [running, setRunning] = useState<Running | null>(null);
  const [end] = useState(() => () => setRunning(null));
  if (!open) return running === null ? null : <Meanwhile running={running} onEnd={end} />;
  return (
    <PanelSlot label="Assistant" onCovered={onClose}>
      <Panel
        talk={talk}
        onTalk={setTalk}
        view={view}
        onView={setView}
        running={running}
        onRunning={setRunning}
        onClose={onClose}
      />
    </PanelSlot>
  );
}
