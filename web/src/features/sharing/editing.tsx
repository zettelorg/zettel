import type { ReactNode } from "react";

import type { AccessLevel } from "@/api/types";

import type { LineEditing } from "./access-lines";
import { granteeKey, type Candidate } from "./grantees";
import { shownName, type Line } from "./lines";
import type { Grants } from "./use-grants";

export interface GrantWords {
  /** What taking a line off the list is called: "Remove from this page". */
  removeLabel: string;
  /** Why the server refused a change, with the way out. */
  why: (error: unknown) => ReactNode;
}

/**
 * What a list of who has access and the field that adds to it need, for somebody who may change
 * the list: who is on it already, how a line is changed, and how somebody is added.
 */
export function grantEditing(
  lines: readonly Line[],
  grants: Grants,
  { removeLabel, why }: GrantWords,
) {
  const taken = new Set(
    lines.filter(({ direct }) => direct !== null).map(({ grantee }) => granteeKey(grantee)),
  );
  const editing: LineEditing = {
    attempts: grants.attempts,
    removeLabel,
    onChange: ({ grantee }, change) => grants.change({ grantee, change }),
    explain: (error, line) => (
      <>
        Access for {shownName(line)} was not changed. {why(error)}
      </>
    ),
  };
  const add = ({ grantee }: Candidate, level: AccessLevel) =>
    grants.change({ grantee, change: { change: "set", level } });
  return { taken, editing, add };
}
