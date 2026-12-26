import type { AccessEntry, AccessLevel, Grantee, SpaceAccessEntry, UserId } from "@/api/types";

import { everyoneIn, memberCount, type Directory, type Who } from "./grantees";
import { levelNames, levelsFor, levelsFrom } from "./levels";
import { reasonOf } from "./sources";

/** One line of a list of who has access, to a page or to a space. */
export interface Line {
  grantee: Grantee;
  name: string;
  /** What applies to them. */
  level: AccessLevel;
  /** What this list itself gives them, or `null` when all of it comes from above. */
  direct: AccessLevel | null;
  /** Where `level` comes from, in words; `null` where nothing is above the list. */
  reason: string | null;
}

export function pageLine({ grantee, name, level, direct, source }: AccessEntry): Line {
  return { grantee, name, level, direct, reason: reasonOf(source) };
}

/** Nothing is above a space, so everything on its list is given there. */
export function spaceLine({ grantee, name, level }: SpaceAccessEntry): Line {
  return { grantee, name, level, direct: level, reason: null };
}

/** What kind of grantee a line is about, as far as the directory knows. */
export function whoIs(grantee: Grantee, { members }: Directory): Who {
  switch (grantee.kind) {
    case "everyone":
      return "everyone";
    case "group":
      return "group";
    case "user":
      return members?.find(({ user_id }) => user_id === grantee.user_id)?.role ?? "person";
  }
}

/** The name to print. For everyone the server sends the name of the workspace. */
export function shownName({ grantee, name }: Line): string {
  return grantee.kind === "everyone" ? everyoneIn(name) : name;
}

export const groupTrust = "Workspace admins decide who is in this group.";

/** How many are in a group, or `null` while that is not known: never "0 members" for unknown. */
function sizeOf(grantee: Grantee, { groups }: Directory): string | null {
  if (grantee.kind !== "group") return null;
  const group = groups?.find(({ id }) => id === grantee.group_id);
  return group === undefined ? null : memberCount(group.member_ids.length);
}

/** The quiet line under a name: where the access comes from, and for a group who is in it. */
export function detailOf(line: Line, directory: Directory): string {
  const { grantee, level, direct, reason } = line;
  const own =
    direct !== null && direct !== level ? `This page itself gives “${levelNames[direct]}”` : null;
  const parts = [reason, own, sizeOf(grantee, directory)].filter((part) => part !== null);
  const facts = parts.join(" · ");
  if (grantee.kind !== "group") return facts;
  return facts === "" ? groupTrust : `${facts}. ${groupTrust}`;
}

/** What the control of a line chooses from: a level, or taking the line off the list. */
export type Choice = AccessLevel | "remove";

export type Control =
  | { kind: "text" }
  | { kind: "select"; value: AccessLevel; choices: readonly Choice[] };

function isMe(grantee: Grantee, me: UserId): boolean {
  return grantee.kind === "user" && grantee.user_id === me;
}

/**
 * What a line offers to somebody who may change the list. Nobody changes their own line: a slip
 * there locks them out, and somebody else with full access can do it for them. A guest is offered
 * nothing above edit. Somebody who only inherits is offered as much or more, because a page
 * cannot give less than the place it is in.
 */
export function controlOf(line: Line, who: Who, me: UserId): Control {
  if (isMe(line.grantee, me)) return { kind: "text" };
  const levels = levelsFor(who === "guest" ? "guest" : "member");
  if (line.direct !== null) {
    return { kind: "select", value: line.direct, choices: [...levels, "remove"] };
  }
  const more = levelsFrom(levels, line.level);
  return more.length > 1 ? { kind: "select", value: line.level, choices: more } : { kind: "text" };
}
