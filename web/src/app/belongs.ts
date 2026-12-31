import { onErase } from "@/lib/erasers";

import { diskOwner } from "./erase";

/** Whether this tab has erased its person. It is about to be replaced then, and shows them until it is. */
let erased = false;

/** Follows whether the tab erases its person, until the result is called. */
export function watchErasing(): () => void {
  erased = false;
  return onErase(() => {
    erased = true;
  });
}

/**
 * Whether this browser is still `person`'s as far as anybody can tell, by what every tab reads:
 * the note of who signed in last. A page learns that it was replaced a moment after that note is
 * written, and in that moment it must send nothing of its person's any more: the cookie is
 * somebody else's.
 *
 * Only a note that names somebody else says so. A note that is missing or cannot be read says
 * nothing: storage can be blocked, full, or cleared under an open tab, and the person is signed
 * in all the same.
 *
 * A tab that has erased its person is nobody's, whatever the note says. It is drawn for a moment
 * longer, while the disk may still hold what they typed: what is drawn then must not find that
 * there and send it.
 */
export function browserBelongsTo(person: string): boolean {
  if (erased) return false;
  const owner = diskOwner();
  return owner === null || owner === person;
}
