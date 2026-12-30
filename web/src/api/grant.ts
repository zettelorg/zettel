import type { GivenLevel, Grantee, SetAccess } from "./types";

/** One change to who can open a page or a space, as the app thinks of it. `none` takes away what is given there. */
export interface Grant {
  grantee: Grantee;
  level: GivenLevel;
}

/** The same in the words of a request: the one way from the app's own idea of it to a body. */
export function sayGrant({ grantee, level }: Grant): SetAccess {
  switch (grantee.kind) {
    case "everyone":
      return { everyone: true, level };
    case "user":
      return { user_id: grantee.user_id, level };
    case "group":
      return { group_id: grantee.group_id, level };
  }
}
