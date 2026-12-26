import type { AccessEntry, AccessLevel, Grantee, UserId } from "@/api/types";

import { everyoneIn, granteeKey, memberCount, type Directory, type Who } from "./grantees";
import { levelNames, levelsFor, levelsFrom } from "./levels";
import { reasonOf, type Here } from "./sources";

/**
 * One line of a list of who has access, to a page or to a space, as the server sends it. What
 * somebody can really do, why, and what is left without the line is the server's to say: nothing
 * here works it out.
 */
export type Line = AccessEntry;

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
export function shownName({ grantee, name }: Pick<Line, "grantee" | "name">): string {
  return grantee.kind === "everyone" ? everyoneIn(name) : name;
}

export const groupTrust = "Workspace admins decide who is in this group.";

/** How many are in a group, or `null` while that is not known: never "0 members" for unknown. */
function sizeOf({ grantee }: Line, { groups }: Directory): string | null {
  if (grantee.kind !== "group") return null;
  const group = groups?.find(({ id }) => id === grantee.group_id);
  return group === undefined ? null : memberCount(group.member_ids.length);
}

/** Why somebody does not have all they were given. */
function cut({ grantee, is_capped }: Line): string | null {
  if (!is_capped) return null;
  return grantee.kind === "group"
    ? "All its members are guests, who never get more than “Can edit”"
    : "Given more, but a guest never gets more than “Can edit”";
}

/**
 * For a group whose level is what everyone has: the server says the most that somebody in it can
 * do, and "everyone" does not count guests. Nothing is worked out here about who has what.
 */
function guestsMayHaveLess({ grantee, source }: Line): string | null {
  return grantee.kind === "group" && source.from === "everyone"
    ? "Guests in this group may have less"
    : null;
}

/**
 * The quiet line under a name: where the access comes from, what this list itself gives when
 * that is something else, and for a group who is in it.
 */
export function detailOf(line: Line, directory: Directory, here: Here): string {
  const { grantee, level, direct, source } = line;
  const own =
    direct !== null && direct.level !== level
      ? `Added here with “${levelNames[direct.level]}”`
      : null;
  // "Added here with …" says where it comes from already.
  const reason = own !== null && source.from === "here" ? null : reasonOf(source, here);
  const parts = [reason, own, cut(line), guestsMayHaveLess(line), sizeOf(line, directory)].filter(
    (part) => part !== null,
  );
  const facts = parts.join(" · ");
  return grantee.kind === "group" ? `${facts}. ${groupTrust}` : facts;
}

/** What the control of a line chooses from: a level, or taking the line off the list. */
export type Choice = AccessLevel | "remove";

export type Control =
  | { kind: "text" }
  | { kind: "select"; value: AccessLevel; choices: readonly Choice[] };

export function isMe(grantee: Grantee, me: UserId): boolean {
  return grantee.kind === "user" && grantee.user_id === me;
}

/**
 * What a line offers to somebody who may change the list. The choice is about what this list
 * gives: `value` is that, which is not always what the person really has. Nobody changes their
 * own line here: a slip locks them out, and somebody else with full access can do it for them.
 * What is offered is what the server takes: nothing above edit for a guest, and for somebody
 * who is on a list above only as much or more.
 */
export function controlOf(line: Line, who: Who, me: UserId): Control {
  if (isMe(line.grantee, me)) return { kind: "text" };
  const levels = levelsFor(who === "guest" ? "guest" : "member");
  if (line.direct !== null) {
    return { kind: "select", value: line.direct.level, choices: [...levels, "remove"] };
  }
  const more = levelsFrom(levels, line.level);
  return more.length > 1 ? { kind: "select", value: line.level, choices: more } : { kind: "text" };
}

export const lineKey = (line: Line) => granteeKey(line.grantee);
