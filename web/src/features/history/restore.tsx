import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";

import { keys } from "@/api/keys";
import { request } from "@/api/request";
import type { KeptVersion, RestoredVersion, VersionId } from "@/api/types";
import { refusals, said, useChange } from "@/features/changes";
import { Confirm } from "@/features/settings";
import { showToast } from "@/ui";

import { countsOf, totalOf, type Counts } from "./changes";
import { changesQuery, type Where } from "./queries";
import { called, lossWords } from "./words";

const RESTORE = "POST /api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/restore";

const known = refusals(
  [
    "page_busy",
    "People are typing on the page without a pause. Nothing was changed: try again in a moment.",
  ],
  ["page_damaged", "The text of this page is damaged, and has to be recovered before a restore."],
  ["not_found", "This version is gone, or the page is in the trash. Nothing was changed."],
  ["forbidden", "You can no longer edit this page. Nothing was changed."],
  ["payload_too_large", "This version is too large to be put back on the page."],
  ["rate_limited", "That was one restore too many in a short time. Wait a moment, then try again."],
);

const again = (client: QueryClient, where: Where) =>
  client.invalidateQueries({ queryKey: keys.versions(where.workspace_id, where.page_id) });

/** Puts back what a restore replaced, from the toast that told of it: the dialog is closed by then. */
async function undo(client: QueryClient, where: Where, kept: VersionId): Promise<void> {
  try {
    await request(RESTORE, { path: { ...where, version_id: kept } });
    showToast({
      title: "The restore was undone",
      description: "The page has the text from before it again.",
      tone: "success",
    });
  } catch (error) {
    showToast({
      title: "The restore was not undone",
      description: said(error, known),
      tone: "danger",
      timeout: 0,
    });
  } finally {
    void again(client, where);
  }
}

const KEPT = "What was on the page before is kept as a version.";

/** Says what a restore did, with the way to take it back. */
function tell(answer: RestoredVersion, version: KeptVersion, takeBack: (kept: VersionId) => void) {
  const { kept } = answer;
  if (kept === null) {
    showToast({ title: "The page had this text already", description: "Nothing was changed." });
    return;
  }
  showToast({
    title: `Restored ${called(version)}`,
    description: [KEPT, lossWords(answer.lost)].filter(Boolean).join(" "),
    tone: "success",
    timeout: 12_000,
    action: { label: "Undo the restore", onClick: () => takeBack(kept) },
  });
}

/**
 * Restores a version. The server stores what was on the page first, as a version of its own, and
 * everybody who has the page open gets the restored text as an edit, this browser too. So nothing
 * is done to the page here: the list is read again, and a toast says what happened.
 */
export function useRestore(where: Where, onRestored: () => void) {
  const client = useQueryClient();
  return useChange({
    send: (version: KeptVersion) =>
      request(RESTORE, { path: { ...where, version_id: version.id } }),
    notDone: () => "The version was not restored.",
    known: () => known,
    done: (answer, version) => {
      tell(answer, version, (kept) => void undo(client, where, kept));
      onRestored();
    },
    settled: () => again(client, where),
  });
}

export type Restore = ReturnType<typeof useRestore>;

const whole = new Intl.NumberFormat();

const blocks = (count: number) => `${whole.format(count)} ${count === 1 ? "block" : "blocks"}`;

/** "1 comes back", "3 come back": a count with what that many blocks do. */
const doing = (count: number, one: string, many: string): string | false =>
  count > 0 && `${whole.format(count)} ${count === 1 ? one : many}`;

/** What a restore does to the page as it is, counted from what the server found different. */
function changeWords(counts: Counts): string {
  const total = totalOf(counts);
  if (total === 0)
    return "The page has the same blocks as this version now, so nothing on it changes.";
  const parts = [
    doing(counts.removed, "comes back", "come back"),
    doing(counts.added, "goes", "go"),
    doing(counts.changed, "gets its older words", "get their older words"),
    doing(counts.moved, "moves back", "move back"),
  ];
  const changing = `${blocks(total)} on the page ${total === 1 ? "changes" : "change"}`;
  return `${changing}: ${parts.filter(Boolean).join(", ")}.`;
}

export interface RestoreConfirmProps {
  where: Where;
  version: KeptVersion;
  restore: Restore;
  onClose: () => void;
}

/**
 * Asks before a restore, and says in plain words what it does: to the page, to what is on it now,
 * and to the people who have it open. How many blocks change is said once the server has compared.
 */
export function RestoreConfirm({ where, version, restore, onClose }: RestoreConfirmProps) {
  const since = useQuery(changesQuery(where, version.id, "now"));
  const counted = since.data === undefined ? null : changeWords(countsOf(since.data.blocks));
  return (
    <Confirm
      tone="default"
      title={`Restore ${called(version)}?`}
      description={
        <>
          The page gets the text of this version. What is on it now is kept as a version of its own,
          so you can undo this. Everybody who has the page open sees the restored text at once. The
          title, the icon and the tags stay as they are.
          {counted !== null && <span className="mt-2 block">{counted}</span>}
        </>
      }
      confirmLabel="Restore this version"
      change={restore}
      input={version}
      onClose={onClose}
    />
  );
}
