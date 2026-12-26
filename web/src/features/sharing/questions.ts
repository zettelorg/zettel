import type { AccessLevel, AccessStanding } from "@/api/types";
import type { Question } from "@/features/settings";

import { granteeKey } from "./grantees";
import { atLeastLevel, levelNames } from "./levels";
import { lineKey, type Line } from "./lines";
import { reasonOf, type Here } from "./sources";
import type { Granting } from "./use-grants";

/** What the list is the list of, for the sentences about it. */
export interface Place extends Here {
  /** As it reads in a sentence: "this page", "this space". */
  name: string;
  /** What the people on the list can open besides: " and the pages under it". */
  reach: string;
}

export interface Asking {
  question: Question;
  granting: Granting;
  /** What to say once it is done, when the list will not say it by itself. */
  afterwards: string | null;
}

/** What the server said that a question is asked from. Nothing here is worked out about access. */
export interface Situation {
  lines: readonly Line[];
  /** What the reader can do, and why. */
  mine: AccessStanding;
  place: Place;
}

/** What somebody with a level can do, as it reads after "can" or "to". */
const verbs: Record<AccessLevel, string> = {
  view: "view",
  comment: "view and comment on",
  edit: "edit",
  full: "share, restrict and delete",
};

const isFull = (level: AccessLevel | null) => level !== null && atLeastLevel(level, "full");

/** The level a change leaves on its line, or `null` when it takes the line off the list. */
function levelAfter({ grant }: Granting): AccessLevel | null {
  return grant.change.change === "set" ? grant.change.level : null;
}

/** The higher of two levels, where `null` is no access at all. */
function higher(one: AccessLevel | null, other: AccessLevel | null): AccessLevel | null {
  if (one === null || other === null) return one ?? other;
  return atLeastLevel(one, other) ? one : other;
}

function lineOf(granting: Granting, { lines }: Situation): Line | undefined {
  return lines.find((line) => lineKey(line) === granteeKey(granting.grant.grantee));
}

/**
 * Asks before the reader takes their own full access away. The server says what they keep
 * without the line (`mine_without`); with a lower level on it they keep the higher of the two.
 */
function ownLoss(granting: Granting, situation: Situation): Asking | null {
  const { mine, place } = situation;
  const direct = lineOf(granting, situation)?.direct ?? null;
  if (direct === null || !isFull(mine.level)) return null;
  const left = higher(direct.mine_without, levelAfter(granting));
  if (isFull(left)) return null;
  const kept =
    left === null
      ? `You will no longer be able to open ${place.name}.`
      : `You will still be able to ${verbs[left]} ${place.name}.`;
  return {
    question: {
      tone: "danger",
      title: "Give up your own full access?",
      description: `Your full access to ${place.name} comes from this line. After this you can no longer share it, restrict it or delete it for good, and you cannot take the change back yourself. ${kept}`,
      confirmLabel: "Change it and lose full access",
    },
    granting,
    afterwards: null,
  };
}

/** What somebody keeps without their line, as the server says it: how much, and why. */
function stillWords(granting: Granting, without: AccessStanding, place: Place): string {
  const reason = reasonOf(without.source, place);
  // The reason starts a line elsewhere. Here it ends a sentence, and the names in it stay as they are.
  const why = reason.charAt(0).toLocaleLowerCase() + reason.slice(1);
  return `${granting.name} can still open ${place.name} with “${levelNames[without.level]}”, ${why}`;
}

/** "everyone in Family": the name as it reads inside a sentence, with the workspace's capital. */
function inSentence(name: string): string {
  return name.charAt(0).toLocaleLowerCase() + name.slice(1);
}

/** Asks before everybody in the workspace loses what the list gives them. */
function everyoneRemoved(granting: Granting, line: Line | undefined, place: Place): Asking {
  const without = line?.direct?.without ?? null;
  const then =
    without === null
      ? `Members can then open ${place.name} only if they are on the list by name or through a group.`
      : `${stillWords(granting, without, place)}.`;
  return {
    question: {
      tone: "danger",
      title: `Remove ${inSentence(granting.name)} from ${place.name}?`,
      description: then,
      confirmLabel: "Remove everyone",
    },
    granting,
    afterwards: null,
  };
}

/**
 * Asks before everybody in the workspace gets access, gets more, or loses it, with one click.
 * Lowering what everybody has is what it looks like, and is not asked about.
 */
function everyone(granting: Granting, situation: Situation): Asking | null {
  const { place } = situation;
  if (granting.grant.grantee.kind !== "everyone") return null;
  const line = lineOf(granting, situation);
  const level = levelAfter(granting);
  if (level === null) return everyoneRemoved(granting, line, place);
  const now = line?.direct?.level ?? line?.level ?? null;
  if (now !== null && (level === now || !atLeastLevel(level, now))) return null;
  const adds = granting.as === "add";
  return {
    question: {
      tone: "default",
      title: adds
        ? `Share ${place.name} with ${inSentence(granting.name)}?`
        : `Give ${inSentence(granting.name)} “${levelNames[level]}”?`,
      description: `Every member, now and later, will be able to ${verbs[level]} ${place.name}${place.reach}. Guests are not included.`,
      confirmLabel: adds ? "Share with everyone" : "Give it to everyone",
    },
    granting,
    afterwards: null,
  };
}

/** Whether what somebody keeps comes through a group or everyone, so that no line of their own says it. */
function comesFromAnotherLine({ source }: AccessStanding): boolean {
  return source.from === "group" || source.from === "everyone";
}

/** Asks before a removal that removes less than it seems to: they can still get in. */
function stillIn(granting: Granting, situation: Situation): Asking | null {
  if (levelAfter(granting) !== null) return null;
  const without = lineOf(granting, situation)?.direct?.without ?? null;
  if (without === null) return null;
  const { place } = situation;
  const still = stillWords(granting, without, place);
  return {
    question: {
      tone: "default",
      title: `Remove ${granting.name} from ${place.name}?`,
      description: `This takes away only what was given here by name. ${still}.`,
      confirmLabel: "Remove what was given here",
    },
    granting,
    // Somebody who stays on a list above keeps their line, which says so itself.
    afterwards: comesFromAnotherLine(without)
      ? `${granting.name} is no longer on the list by name. ${still}.`
      : null,
  };
}

/**
 * The question to put before a change to the list, or `null` for a change that is what it looks
 * like and can be made at once.
 */
export function questionFor(granting: Granting, situation: Situation): Asking | null {
  return (
    ownLoss(granting, situation) ?? everyone(granting, situation) ?? stillIn(granting, situation)
  );
}
