import { useRouter } from "@tanstack/react-router";
import { useLayoutEffect, useSyncExternalStore, type KeyboardEvent, type ReactNode } from "react";

import { useWorkspace } from "@/app/session";
import { copyPageLink, pagePath, pageRef } from "@/features/tree";
import { modKey } from "@/lib/platform";
import { Kbd, Palette } from "@/ui";

import { readText } from "./actions";
import type { Note, SwitcherModel, Target } from "./model";
import { takeTypedEarly } from "./open-store";
import { RowView } from "./row-view";
import { described, groupsOf, type PageRow, type Row } from "./rows";

const notes = {
  nothing: (words) => `Nothing found for “${words}”.`,
  reading: () => "Reading the titles of this workspace…",
  unavailable: () =>
    "Titles cannot be searched in this browser. Recent pages and favourites still work.",
  incomplete: () => "This workspace has more pages than can be searched here: some are missing.",
  empty: () => "Pages you open and your favourites are listed here. Type to find any page.",
} as const satisfies Record<Note, (words: string) => string>;

function Hint({ keys, children }: { keys: readonly string[]; children: ReactNode }) {
  return (
    <span className="flex items-center gap-1">
      {keys.map((key) => (
        <Kbd key={key}>{key}</Kbd>
      ))}
      {children}
    </span>
  );
}

/** The keys, for whoever has a keyboard, and how much is listed. */
function Footer({ rows }: { rows: readonly Row[] }) {
  return (
    <>
      <span className="hidden items-center gap-3.5 shell:flex">
        <Hint keys={["↑", "↓"]}>move</Hint>
        <Hint keys={["Enter"]}>open</Hint>
        <Hint keys={[`${modKey()} Enter`]}>new tab</Hint>
        <Hint keys={[`${modKey()} L`]}>copy link</Hint>
      </span>
      <span className="ms-auto tabular-nums">{described(rows)}</span>
    </>
  );
}

export interface SwitcherDialogProps {
  model: SwitcherModel;
  open: boolean;
  /** When it was opened: the times in its rows are counted from then. */
  since: string;
  onClose: () => void;
}

/** The switcher itself: the box, the rows of the model, and what choosing one does. */
export function SwitcherDialog({ model, open, since, onClose }: SwitcherDialogProps) {
  const view = useSyncExternalStore(model.subscribe, model.view);
  const { slug } = useWorkspace();
  const router = useRouter();
  const hrefOf = ({ page }: PageRow) => pagePath(slug, page);

  const close = () => {
    onClose();
    model.close();
  };

  const choose = (row: Row, target: Target) => {
    close();
    if (row.kind === "action") row.action.run();
    else if (target === "new_tab") window.open(hrefOf(row), "_blank", "noopener");
    else {
      void router.navigate({
        to: "/w/$slug/p/$pageRef",
        params: { slug, pageRef: pageRef(row.page) },
      });
    }
  };
  // The model says which row Enter opens, and when: an Enter may wait for its answer.
  useLayoutEffect(() => {
    model.onChosen(choose);
  });
  // What was typed before the box was there, as on a first visit, while this code was loading:
  // it is in the box from the start, and an Enter after it waits for its answer like any other.
  useLayoutEffect(() => {
    if (!open) return;
    const { text, enter } = takeTypedEarly();
    if (text !== "") model.type(text);
    if (enter) model.enter("here");
  }, [open, model]);

  const key = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key.toLowerCase() !== "l" || !(event.metaKey || event.ctrlKey)) return;
    // Also without a row, so that the browser does not take the key for its address bar.
    event.preventDefault();
    const row = view.rows.find((one) => one.key === view.selected);
    if (row?.kind === "page") void copyPageLink(slug, row.page);
  };

  return (
    <Palette
      open={open}
      onOpenChange={(next) => {
        if (!next) close();
      }}
      label="Find a page"
      placeholder="Find a page, or type > for actions"
      text={view.text}
      onTextChange={(text) => model.type(text)}
      groups={groupsOf(view.rows)}
      rowKey={(row) => row.key}
      rowHref={(row) => (row.kind === "page" ? hrefOf(row) : undefined)}
      renderRow={(row) => <RowView row={row} now={since} />}
      dimmed={view.dimmed}
      selected={view.selected}
      onSelect={(row) => model.select(row.key)}
      onMove={(by) => model.move(by)}
      onEnter={(target) => model.enter(target)}
      onChoose={(row) => choose(row, "here")}
      onKey={key}
      note={view.note === null ? null : notes[view.note](readText(view.text).words)}
      announcement={view.announcement}
      footer={<Footer rows={view.dimmed ? [] : view.rows} />}
    />
  );
}
