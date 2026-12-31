import "./assistant.css";

import { useCallback, useEffect, useState } from "react";

import type { AiConversationId, AiTurnId, WorkspaceId } from "@/api/types";
import { PanelSlot } from "@/app/panel-slot";

import { Panel, type View } from "./panel";
import { useFollowed, useTalks } from "./queries";
import { useAnswering, type Running } from "./running";

export interface AssistantProps {
  /** The workspace that is on the screen, if it can have an assistant. */
  here: WorkspaceId | null;
  /** Whether the panel is shown. */
  open: boolean;
  onClose: () => void;
}

/** Reads along with a question until it has ended, whatever is on the screen: the server stops one that nobody reads. */
function Followed({ running, onEnd }: { running: Running; onEnd: (turn: AiTurnId) => void }) {
  useFollowed(running, onEnd);
  return null;
}

/**
 * The assistant, in the panel of the shell. It is there from the first time that somebody opens it,
 * and stays when the panel is closed or another page or workspace is opened. The questions that are
 * being answered are here and not in what the panel shows, so none is lost with that. Nothing goes to
 * a language model but a question that is asked here.
 */
export function Assistant({ here, open, onClose }: AssistantProps) {
  const { now, begin, end, endWith } = useAnswering();
  return (
    <>
      {now.map((running) => (
        <Followed key={running.turn_id} running={running} onEnd={end} />
      ))}
      {here !== null && (
        <Here
          key={here}
          open={open}
          onClose={onClose}
          running={now.find(({ workspace_id }) => workspace_id === here) ?? null}
          onRunning={begin}
          onDeleted={endWith}
        />
      )}
    </>
  );
}

interface HereProps extends Omit<AssistantProps, "here"> {
  running: Running | null;
  onRunning: (running: Running) => void;
  onDeleted: (talk: AiConversationId) => void;
}

/** The one of the open workspace: which conversation is shown stays when the panel is closed. */
function Here({ open, onClose, running, onRunning, onDeleted }: HereProps) {
  // After the page was loaded anew it goes on where a question is being answered.
  const [talk, setTalk] = useState<AiConversationId | null>(running?.conversation_id ?? null);
  const [view, setView] = useState<View>("talk");
  const deleted = useCallback(
    (gone: AiConversationId) => {
      onDeleted(gone);
      setTalk((now) => (now === gone ? null : now));
    },
    [onDeleted],
  );
  if (!open) return null;
  return (
    <PanelSlot label="Assistant" onCovered={onClose}>
      <TakenUp onRunning={onRunning} />
      <Panel
        talk={talk}
        onTalk={setTalk}
        view={view}
        onView={setView}
        running={running}
        onRunning={onRunning}
        onDeleted={deleted}
        onClose={onClose}
      />
    </PanelSlot>
  );
}

/** Takes up what the server is answering, as in another tab, or in this browser before it was closed. */
function TakenUp({ onRunning }: { onRunning: (running: Running) => void }) {
  const { data } = useTalks();
  const { workspace, running } = data ?? {};
  useEffect(() => {
    if (workspace !== undefined && running != null)
      onRunning({ workspace_id: workspace, ...running });
  }, [workspace, running, onRunning]);
  return null;
}
