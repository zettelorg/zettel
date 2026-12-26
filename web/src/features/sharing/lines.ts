import type { AccessEntry, AccessLevel, Grantee, UserId } from "@/api/types";

import { everyoneIn, granteeKey, memberCount, type Directory, type Who } from "./grantees";
import { atLeastLevel, levelNames, levelsFor, levelsFrom } from "./levels";
import { reasonOf } from "./sources";

/** One line of a list of who has access, to a page or to a space. */
export interface Line {
  grantee: Grantee;
  name: string;
  /** What the server says applies to them through this line. */
  level: AccessLevel;
  /** What this list itself gives them, or `null` when all of it comes from above. */
  direct: AccessLevel | null;
  /** Where `level` comes from, in words; `null` where nothing is above the list. */
  reason: string | null;
  /** Whether `level` comes from above this list, and so stays when the line is taken off it. */
  inherited: boolean;
}

export function pageLine({ grantee, name, level, direct, source }: AccessEntry): Line {
  const inherited = source.from !== "here";
  return {
    grantee,
    name,
    level,
    direct: direct?.level ?? null,
    reason: reasonOf(source),
    inherited,
  };
}

/** Nothing is above a space, so everything on its list is given there. */
export function spaceLine({ grantee, name, level, direct }: AccessEntry): Line {
  return { grantee, name, level, direct: direct?.level ?? null, reason: null, inherited: false };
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

const higher = (one: AccessLevel, other: AccessLevel) => (atLeastLevel(one, other) ? one : other);
const capped = (level: AccessLevel): AccessLevel => (atLeastLevel(level, "full") ? "edit" : level);

/** The members of the group a line is about, or `undefined` while they are not known. */
function membersOf({ grantee }: Line, { groups }: Directory): readonly UserId[] | undefined {
  if (grantee.kind !== "group") return undefined;
  return groups?.find(({ id }) => id === grantee.group_id)?.member_ids;
}

/**
 * Whether a group has members and all of them are guests, who never get more than edit. `false`
 * while either list is not known: nothing is claimed about people nobody could look up.
 */
function guestsOnly(line: Line, directory: Directory): boolean {
  const ids = membersOf(line, directory);
  const { members } = directory;
  if (ids === undefined || members === undefined || ids.length === 0) return false;
  return ids.every((id) => members.find(({ user_id }) => user_id === id)?.role === "guest");
}

/**
 * Whether the line of a group or of everyone also gives access to this person. `false` when that
 * cannot be told, as for a group whose members did not load.
 */
function reaches(line: Line, user: UserId, directory: Directory): boolean {
  switch (line.grantee.kind) {
    case "user":
      return false;
    case "group":
      return membersOf(line, directory)?.includes(user) ?? false;
    case "everyone": {
      const role = directory.members?.find(({ user_id }) => user_id === user)?.role;
      return role !== undefined && role !== "guest";
    }
  }
}

/** A line that gives somebody more than their own does, with what it gives. */
export interface Through {
  name: string;
  level: AccessLevel;
}

/** What somebody can really do, and where the part comes from that their own line does not say. */
export interface Standing {
  /** What applies, everything counted that this screen can see. */
  real: AccessLevel;
  /** The line that gives them more than their own, when one does. */
  through: Through | null;
  /** A group whose members are all guests: it is cut off at edit. */
  guestsOnly: boolean;
}

/** The lines of groups and of everyone that give this person access, highest first. */
export function linesReaching(
  user: UserId,
  lines: readonly Line[],
  directory: Directory,
): Through[] {
  return lines
    .filter((line) => reaches(line, user, directory))
    .map((line) => ({
      name: line.grantee.kind === "group" ? `the group ${line.name}` : shownName(line),
      level: guestsOnly(line, directory) ? capped(line.level) : line.level,
    }))
    .sort((one, other) => (atLeastLevel(one.level, other.level) ? -1 : 1));
}

/**
 * What a line really means. A person may get more through a group or through everyone than
 * their own line says, a guest never gets more than edit, and neither does a group of guests.
 */
export function standingOf(line: Line, lines: readonly Line[], directory: Directory): Standing {
  const who = whoIs(line.grantee, directory);
  if (line.grantee.kind !== "user") {
    const only = guestsOnly(line, directory);
    return { real: only ? capped(line.level) : line.level, through: null, guestsOnly: only };
  }
  const [best] = linesReaching(line.grantee.user_id, lines, directory);
  const more = best !== undefined && !atLeastLevel(line.level, best.level) ? best : null;
  const all = more === null ? line.level : higher(line.level, more.level);
  return { real: who === "guest" ? capped(all) : all, through: more, guestsOnly: false };
}

/** How many are in a group, or `null` while that is not known: never "0 members" for unknown. */
function sizeOf(line: Line, directory: Directory): string | null {
  const ids = membersOf(line, directory);
  return ids === undefined ? null : memberCount(ids.length);
}

/**
 * The quiet line under a name: where the access comes from, what this list itself gives when
 * that is something else, and for a group who is in it.
 */
export function detailOf(line: Line, standing: Standing, directory: Directory): string {
  const { grantee, direct, reason } = line;
  const more =
    standing.through === null
      ? null
      : `Gets “${levelNames[standing.through.level]}” through ${standing.through.name}`;
  const own =
    direct !== null && direct !== standing.real ? `Added here with “${levelNames[direct]}”` : null;
  const guests = standing.guestsOnly
    ? "All its members are guests, who never get more than “Can edit”"
    : null;
  const parts = [reason, more, own, sizeOf(line, directory), guests].filter(
    (part) => part !== null,
  );
  const facts = parts.join(" · ");
  if (grantee.kind !== "group") return facts;
  return facts === "" ? groupTrust : `${facts}. ${groupTrust}`;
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
 * own line: a slip there locks them out, and somebody else with full access can do it for them.
 * A guest is offered nothing above edit. Somebody who only inherits is offered as much or more,
 * because a page cannot give less than the place it is in.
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

export const lineKey = (line: Line) => granteeKey(line.grantee);
