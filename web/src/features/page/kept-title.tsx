import type { PageId } from "@/api/types";

import { UnsavedTitle } from "./unsaved-title";

/**
 * A title that was typed for a page which cannot be opened any more, on the screen that stands in its
 * place: deleted for good, or taken away from the reader, while the title was not saved. It is
 * their own text and in this browser alone, so it says nothing about the page.
 */
export function KeptTitle({ page }: { page: PageId }) {
  return <UnsavedTitle key={page} page={page} title={null} className="justify-center" />;
}
