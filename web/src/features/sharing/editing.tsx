import type { ReactNode } from "react";

import type { AccessLevel } from "@/api/types";

import type { LineEditing } from "./access-lines";
import { granteeKey, type Candidate } from "./grantees";
import { shownName, type Line } from "./lines";
import type { Grants } from "./use-grants";

export interface GrantWords {
  /** What taking a line off the list is called: "Remove from this page". */
  removeLabel: string;
  /** A way out to offer under a refusal about this grantee, such as a button. */
  wayOut?: (row: string) => ReactNode;
}

/**
 * What a list of who has access and the field that adds to it need, for somebody who may change
 * the list: who is on it already, how a line is changed, and how somebody is added.
 */
export function grantEditing(lines: readonly Line[], grants: Grants, words: GrantWords) {
  const listed = new Set(lines.map(({ grantee }) => granteeKey(grantee)));
  const taken = new Set(
    lines.filter(({ direct }) => direct !== null).map(({ grantee }) => granteeKey(grantee)),
  );
  const editing: LineEditing = {
    pending: grants.pending,
    failures: grants.failures,
    removeLabel: words.removeLabel,
    wayOut: words.wayOut,
    onChange: (line, change) =>
      grants.change({
        grant: { grantee: line.grantee, change },
        name: shownName(line),
        as: "change",
      }),
  };
  const add = ({ grantee, name }: Candidate, level: AccessLevel) =>
    grants.change({ grant: { grantee, change: { change: "set", level } }, name, as: "add" });
  return { listed, taken, editing, add };
}
