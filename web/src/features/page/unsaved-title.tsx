import { useState } from "react";

import type { PageId, PageTitle } from "@/api/types";
import { copyTitle, dropTitle, keptTitle } from "@/features/tree";
import { Button, cx } from "@/ui";

export interface UnsavedTitleProps {
  page: PageId;
  /** What the page is called, or `null` for one that cannot be opened: nobody knows that then. */
  title: PageTitle | null;
  className?: string;
}

/**
 * A title that was typed for this page and never saved, where the page takes none any more: it is
 * in the trash, may only be read by now, or cannot be opened at all. There is no field that it could
 * be in, so it is shown, to copy it or to put it away. Nothing where there is none, or where the page
 * has it.
 */
export function UnsavedTitle({ page, title, className }: UnsavedTitleProps) {
  const [kept, setKept] = useState(() => keptTitle(page)?.title.trim() ?? "");
  if (kept === "" || kept === title) return null;
  return (
    <div className={cx("mt-3 flex flex-wrap items-center gap-2 text-sm text-ink-muted", className)}>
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
          dropTitle(page);
          setKept("");
        }}
      >
        Put it away
      </Button>
    </div>
  );
}
