import { KeptComments } from "@/features/comments";
import { pageIdOf } from "@/features/tree";

import { UnsavedTitle } from "./unsaved-title";

/**
 * What was typed for a page which cannot be opened any more, on the screen that stands in its place:
 * a title that was not saved, and comments that were not sent, when the page was deleted for good or
 * taken away from the reader. It is their own text and in this browser alone, so it says nothing
 * about the page. Nothing where nothing is kept, or where `address`, the part that stands for the
 * page, names none.
 */
export function KeptWords({ address }: { address: string }) {
  const page = pageIdOf(address);
  if (page === null) return null;
  return (
    <div key={page} className="contents">
      <UnsavedTitle page={page} title={null} className="justify-center" />
      <KeptComments page={page} />
    </div>
  );
}
