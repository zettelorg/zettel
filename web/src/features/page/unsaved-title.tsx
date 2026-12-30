import { useState } from "react";

import type { PageNode } from "@/api/types";
import { copyTitle, dropTitle, keptTitle } from "@/features/tree";
import { Button } from "@/ui";

/**
 * A title that was typed for this page and never saved, where the page takes none any more: it is
 * in the trash, or may only be read by now. There is no field that it could be in, so it is shown,
 * to copy it or to put it away. Nothing where there is none, or where the page has it.
 */
export function UnsavedTitle({ node }: { node: Pick<PageNode, "id" | "title"> }) {
  const [kept, setKept] = useState(() => keptTitle(node.id)?.title.trim() ?? "");
  if (kept === "" || kept === node.title) return null;
  return (
    <div className="mt-3 flex flex-wrap items-center gap-2 text-sm text-ink-muted">
      <p className="min-w-0 wrap-anywhere">
        You gave this page the title “<bdi>{kept}</bdi>”, which was not saved.
      </p>
      <Button size="sm" onClick={() => void copyTitle(kept)}>
        Copy title
      </Button>
      <Button
        size="sm"
        variant="ghost"
        onClick={() => {
          dropTitle(node.id);
          setKept("");
        }}
      >
        Put it away
      </Button>
    </div>
  );
}
