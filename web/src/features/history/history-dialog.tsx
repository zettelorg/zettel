import { useInfiniteQuery } from "@tanstack/react-query";
import { History } from "lucide-react";
import { useEffect, useMemo, useRef, useState } from "react";

import { timestamp } from "@/api/boundary";
import type { CompareWith, KeptVersion, PageNode } from "@/api/types";
import { useWorkspace } from "@/app/session";
import { Button, Dialog, Icon } from "@/ui";

import { focusShown } from "@/lib/focus";
import { type Chosen, VersionList } from "./list";
import { NowPreview, VersionPreview } from "./preview";
import { versionsQuery, type Where } from "./queries";
import { RestoreConfirm, useRestore } from "./restore";
import { useBlockSources } from "./sources";

export interface HistoryDialogProps {
  node: PageNode;
  onClose: () => void;
}

/** Which of the two sides is shown where there is room for one: on a phone they are two steps. */
type Step = "list" | "text";

/** Hidden below the width of the shell unless it is the step that is shown. */
const sideOf = (step: Step, shown: Step) => (step === shown ? "flex" : "hidden shell:flex");

/**
 * What is chosen, and the version it stands for. A version that the list no longer has, because it
 * was thinned out while it was shown, stays as it was last seen: its side says that it is gone.
 */
function useChosen(versions: readonly KeptVersion[] | undefined) {
  const [chosen, setChosen] = useState<Chosen>("now");
  const [seen, setSeen] = useState<KeptVersion | null>(null);
  const found = chosen === "now" ? null : (versions?.find(({ id }) => id === chosen) ?? null);
  if (found !== null && seen !== found) setSeen(found);
  const version = chosen === "now" ? null : (found ?? (seen?.id === chosen ? seen : null));
  return { chosen, setChosen, version };
}

/**
 * The history of a page: on one side the versions that are kept, newest first, with the page as it
 * is now at the top, and on the other side the page as it was in the chosen one, with what changed
 * marked. A version can be named, and restored.
 */
export function HistoryDialog({ node, onClose }: HistoryDialogProps) {
  const workspace = useWorkspace();
  const where = useMemo<Where>(
    () => ({ workspace_id: workspace.id, page_id: node.id }),
    [workspace.id, node.id],
  );
  const list = useInfiniteQuery(versionsQuery(where));
  const [now] = useState(() => timestamp(new Date()));
  const [compared, setCompared] = useState<CompareWith>("before");
  const [step, setStep] = useState<Step>("list");
  const [asking, setAsking] = useState(false);
  const { chosen, setChosen, version } = useChosen(list.data);
  const restore = useRestore(where, onClose);
  const known = useMemo(() => (list.data ?? []).flatMap((one) => one.contributors), [list.data]);
  const sources = useBlockSources(where, workspace.slug, known);
  const frame = useRef<HTMLDivElement>(null);

  // Where the sides are two steps, the focus goes with the step: to the head of the text, and
  // back to the line that was chosen.
  const stepped = useRef(step);
  useEffect(() => {
    if (stepped.current === step) return;
    stepped.current = step;
    const target = step === "text" ? "#history-shown" : "input[type=radio]:checked";
    focusShown(frame.current?.querySelector<HTMLElement>(target));
  }, [step]);

  const back = () => setStep("list");
  return (
    <Dialog
      open
      onOpenChange={(open) => {
        if (!open) onClose();
      }}
      size="xl"
      bare
      title="Version history"
      description="The older versions of this page. Choose one to see the page as it was."
    >
      <div ref={frame} className="flex min-h-0 flex-1 flex-col shell:flex-row">
        <aside
          className={`${sideOf("list", step)} min-h-0 flex-1 flex-col shell:order-last shell:w-72 shell:flex-none shell:border-l shell:border-line`}
        >
          <p
            aria-hidden="true"
            className="flex items-center gap-2 border-b border-line py-3 pr-13 pl-4 text-base font-semibold"
          >
            <Icon icon={History} className="text-ink-muted" />
            Version history
          </p>
          <div className="min-h-0 flex-1 overflow-y-auto">
            {node.kind === "database" && (
              <p className="px-4 pt-3 text-xs text-pretty text-ink-muted">
                These are versions of the text below the rows. Each row has a history of its own,
                and what you change in the table can be undone there.
              </p>
            )}
            <VersionList
              where={where}
              node={node}
              list={list}
              now={now}
              chosen={chosen}
              onChoose={setChosen}
              onOpen={() => setStep("text")}
            />
          </div>
        </aside>
        <div className={`${sideOf("text", step)} min-h-0 min-w-0 flex-1 flex-col`}>
          {version === null ? (
            <NowPreview
              where={where}
              newest={list.data === undefined ? undefined : (list.data[0] ?? null)}
              sources={sources}
              onBack={back}
            />
          ) : (
            <VersionPreview
              // Another version starts anew: nothing that was asked of the last one is about it.
              key={version.id}
              where={where}
              version={version}
              compared={compared}
              onCompared={setCompared}
              sources={sources}
              onBack={back}
              footer={
                <Button variant="primary" onClick={() => setAsking(true)}>
                  Restore this version
                </Button>
              }
            />
          )}
        </div>
      </div>
      {asking && version !== null && (
        <RestoreConfirm
          where={where}
          version={version}
          restore={restore}
          onClose={() => setAsking(false)}
        />
      )}
    </Dialog>
  );
}
