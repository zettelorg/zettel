import { lazy, Suspense } from "react";

import type { HistoryDialogProps } from "./history-dialog";

const dialog = () => import("./history-dialog");
const Dialog = lazy(async () => ({ default: (await dialog()).HistoryDialog }));

/**
 * Fetches the code of the history ahead of its dialog, when somebody points at a way into it. It
 * is in no file that a page needs to be drawn.
 */
export function preparePageHistory(): void {
  void dialog().catch(() => undefined);
}

/**
 * The history of a page, open: its older versions, what changed in each, and the way to restore
 * one. Show it only to somebody who may edit the page, and not for a page in the trash: the
 * server refuses everybody else. Its code is fetched when it is first shown.
 */
export function PageHistory(props: HistoryDialogProps) {
  return (
    <Suspense>
      <Dialog {...props} />
    </Suspense>
  );
}
