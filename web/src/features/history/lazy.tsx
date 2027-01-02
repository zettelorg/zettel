import { later } from "@/lib/later";
import { NoDialog } from "@/ui";

import type { HistoryDialogProps } from "./history-dialog";

const dialog = () => import("./history-dialog");
const useDialog = later(dialog);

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
  const code = useDialog();
  if (code.is === "here") return <code.parts.HistoryDialog {...props} />;
  return code.is === "lost" ? <NoDialog what="The history" onClose={props.onClose} /> : null;
}
