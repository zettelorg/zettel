import { useRouter } from "@tanstack/react-router";
import { useLayoutEffect, useSyncExternalStore, type KeyboardEvent, type ReactNode } from "react";

import type { PageId } from "@/api/types";
import { useWorkspace } from "@/app/session";
import type { Named } from "@/features/search";
import { copyPageLink, pagePath, pageRef } from "@/features/tree";
import { modKey } from "@/lib/platform";
import { openTab } from "@/lib/windows";
import { Kbd, Palette } from "@/ui";

import { readText } from "./actions";
import { FilterBar } from "./FilterBar";
import type { SwitcherModel, Target } from "./model";
import { notesFirst, notesFor } from "./notes";
import { takeTypedEarly } from "./open-store";
import { RowView } from "./row-view";
import { described, groupsOf, type Row } from "./rows";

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
  /** The page that is open, when it has pages below it. */
  here: Named<PageId> | null;
  open: boolean;
  /** When it was opened: the times in its rows are counted from then. */
  since: string;
  onClose: () => void;
}

/** The switcher itself: the box, the rows of the model, and what choosing one does. */
export function SwitcherDialog({ model, here, open, since, onClose }: SwitcherDialogProps) {
  const view = useSyncExternalStore(model.subscribe, model.view);
  const { slug } = useWorkspace();
  const router = useRouter();
  /** The page of a row that is one, however it was found. */
  const pageOf = (row: Row) =>
    row.kind === "page" ? row.page : row.kind === "text" || row.kind === "near" ? row.hit : null;
  const hrefOf = (row: Row) => {
    const page = pageOf(row);
    return page === null ? undefined : pagePath(slug, page);
  };

  const close = () => {
    onClose();
    model.close();
  };

  const choose = (row: Row, target: Target) => {
    // A filter, and a row that asks for more, change the list and leave it open.
    if (row.kind === "choice") model.addChip(row.chip);
    else if (row.kind === "more") model.more(row.key);
    else leave(row, target);
  };
  const leave = (row: Row, target: Target) => {
    const page = pageOf(row);
    close();
    if (row.kind === "action") row.action.run();
    else if (page === null) return;
    else {
      const here = () =>
        void router.navigate({
          to: "/w/$slug/p/$pageRef",
          params: { slug, pageRef: pageRef(page) },
        });
      if (target === "new_tab") openTab(pagePath(slug, page), here);
      else here();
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
    const { selectionStart, selectionEnd } = event.currentTarget;
    // Backspace before the first letter takes the last filter back, as it would a letter.
    if (event.key === "Backspace" && selectionStart === 0 && selectionEnd === 0) {
      model.removeLastChip();
      return;
    }
    if (event.key.toLowerCase() !== "l" || !(event.metaKey || event.ctrlKey)) return;
    // Also without a row, so that the browser does not take the key for its address bar.
    event.preventDefault();
    const row = view.rows.find((one) => one.key === view.selected);
    const page = row === undefined ? null : pageOf(row);
    if (page !== null) void copyPageLink(slug, page);
  };
  const actions = readText(view.text).only === "actions";

  return (
    <Palette
      open={open}
      onOpenChange={(next) => {
        if (!next) close();
      }}
      label="Find a page"
      placeholder="Search, or type > for actions"
      text={view.text}
      caret={view.caret}
      onTextChange={(text, caret) => model.type(text, caret ?? text.length)}
      groups={groupsOf(view.rows)}
      rowKey={(row) => row.key}
      rowHref={hrefOf}
      renderRow={(row) => <RowView row={row} now={since} />}
      dimmed={view.dimmed}
      rowDimmed={(row) => row.kind === "text" && row.stale}
      onComposing={(now) => model.composing(now)}
      // Escape takes back one thing at a time: the filter that is being typed, then the text,
      // which the palette empties itself, then the filters, and only then does it close.
      onEscape={() => {
        if (model.cancelFilter()) return true;
        if (view.text !== "" || view.chips.length === 0) return false;
        model.removeChip(null);
        return true;
      }}
      below={
        actions ? null : (
          <FilterBar
            chips={view.chips}
            here={here}
            onAdd={(chip) => model.addChip(chip)}
            onRemove={(chipKey) => model.removeChip(chipKey)}
            onStart={(kind) => model.startFilter(kind)}
          />
        )
      }
      selected={view.selected}
      onSelect={(row) => model.select(row.key)}
      onMove={(by) => model.move(by)}
      onEnter={(target) => model.enter(target)}
      onChoose={(row) => choose(row, "here")}
      onKey={key}
      note={notesFor({ view, onDropFilter: (chip) => model.removeChip(chip) })}
      noteFirst={notesFirst(view)}
      announcement={view.announcement}
      footer={<Footer rows={view.dimmed ? [] : view.rows} />}
    />
  );
}
