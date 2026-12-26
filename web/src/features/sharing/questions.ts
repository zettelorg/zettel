import type { AccessLevel, UserId } from "@/api/types";
import type { Question } from "@/features/settings";

import { granteeKey, type Directory } from "./grantees";
import { atLeastLevel, levelNames } from "./levels";
import { isMe, lineKey, linesReaching, type Line } from "./lines";
import type { Granting } from "./use-grants";

/** What the list is the list of, for the sentences about it. */
export interface Place {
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

export interface Situation {
  lines: readonly Line[];
  directory: Directory;
  me: UserId;
  place: Place;
}

/** What somebody with a level can do, as it reads after "can" or "to". */
const verbs: Record<AccessLevel, string> = {
  view: "view",
  comment: "view and comment on",
  edit: "edit",
  full: "share, restrict and delete",
};

/** The level a change leaves on its line, or `null` when it takes the line off the list. */
function levelAfter({ grant }: Granting): AccessLevel | null {
  return grant.change.change === "set" ? grant.change.level : null;
}

const isFull = (level: AccessLevel | null) => level !== null && atLeastLevel(level, "full");

/** Whether the reader's own line gives them full access, whatever happens to other lines. */
function fullByName({ lines, me }: Situation): boolean {
  const mine = lines.find(({ grantee }) => isMe(grantee, me));
  if (mine === undefined) return false;
  return isFull(mine.direct) || (mine.inherited && isFull(mine.level));
}

/** Why the reader's full access goes with a change, and what they keep. */
function lossWords(mine: boolean, left: AccessLevel | null, name: string, place: Place) {
  const kept =
    left === null
      ? `You may no longer be able to open ${place.name} at all.`
      : `You will still be able to ${verbs[left]} ${place.name}.`;
  const why = mine
    ? `You have full access to ${place.name} through ${name}.`
    : `Who is in ${name} could not be loaded, so your own full access to ${place.name} may come from it.`;
  return { why, kept };
}

/**
 * Asks before the reader takes their own full access away: by lowering or removing the group, or
 * "everyone", that gives it to them. Nothing is asked when something else still gives it. When
 * the members of the group could not be loaded, it may be theirs, and that is asked too.
 */
function ownLoss(granting: Granting, situation: Situation): Asking | null {
  const { lines, directory, me, place } = situation;
  const target = lines.find((line) => lineKey(line) === granteeKey(granting.grant.grantee));
  if (target === undefined || !isFull(target.level)) return null;
  if (isFull(levelAfter(granting)) || fullByName(situation)) return null;
  const others = linesReaching(
    me,
    lines.filter((line) => line !== target),
    directory,
  );
  if (isFull(others[0]?.level ?? null)) return null;
  const mine = linesReaching(me, [target], directory).length > 0;
  const unknown = target.grantee.kind === "group" && directory.groups === undefined;
  if (!mine && !unknown) return null;
  const left = levelAfter(granting) ?? others[0]?.level ?? null;
  const { why, kept } = lossWords(mine, left, granting.name, place);
  return {
    question: {
      tone: "danger",
      title: "Give up your own full access?",
      description: `${why} After this you can no longer share it, restrict it or delete it for good, and you cannot take the change back yourself. ${kept}`,
      confirmLabel: "Change it and lose full access",
    },
    granting,
    afterwards: null,
  };
}

/** Asks before everybody in the workspace gets access, or loses it, with one click. */
function everyone(granting: Granting, { place }: Situation): Asking | null {
  if (granting.grant.grantee.kind !== "everyone") return null;
  const level = levelAfter(granting);
  if (level === null) {
    return {
      question: {
        tone: "danger",
        title: `Remove ${granting.name} from ${place.name}?`,
        description: `Members can then open ${place.name} only if they are on the list by name or through a group.`,
        confirmLabel: "Remove everyone",
      },
      granting,
      afterwards: null,
    };
  }
  if (granting.as !== "add") return null;
  return {
    question: {
      tone: "default",
      title: `Share ${place.name} with ${granting.name.toLocaleLowerCase()}?`,
      description: `Every member, now and later, will be able to ${verbs[level]} ${place.name}${place.reach}. Guests are not included.`,
      confirmLabel: "Share with everyone",
    },
    granting,
    afterwards: null,
  };
}

/** Asks before a removal that removes less than it seems to: the person can still get in. */
function stillIn(granting: Granting, { lines, directory, place }: Situation): Asking | null {
  const { grantee } = granting.grant;
  if (grantee.kind !== "user" || levelAfter(granting) !== null) return null;
  const line = lines.find((one) => lineKey(one) === granteeKey(grantee));
  const [through] = linesReaching(grantee.user_id, lines, directory);
  const above = line?.inherited === true && line.reason !== null ? line : undefined;
  if (above === undefined && through === undefined) return null;
  const how =
    above === undefined
      ? `through ${through?.name ?? "a group"}, with “${levelNames[through?.level ?? "view"]}”`
      : `with “${levelNames[above.level]}” (${(above.reason ?? "").toLocaleLowerCase()})`;
  const still = `${granting.name} can still open ${place.name} ${how}`;
  return {
    question: {
      tone: "default",
      title: `Remove ${granting.name} from ${place.name}?`,
      description: `This takes away only what was given here by name. ${still}.`,
      confirmLabel: "Remove what was given here",
    },
    granting,
    afterwards: `${granting.name} is no longer on the list by name. ${still}.`,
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
