import { useState } from "react";

import type {
  ProviderName,
  ScimAccess,
  ScimDecision,
  ScimGone,
  ScimHeld,
  ScimHeldAccount,
} from "@/api/types";
import { Confirm } from "@/features/settings";
import { Button, Callout } from "@/ui";

import { useDecideHeld } from "./use-scim";

/** "a", "a and b", "a, b and c". */
const listOf = (names: readonly string[]) =>
  names.length < 2
    ? names.join("")
    : `${names.slice(0, -1).join(", ")} and ${names.slice(-1).join("")}`;

const groupsOf = (names: readonly string[]) =>
  `the ${names.length === 1 ? "group" : "groups"} ${listOf(names)}`;

/** What the list says about somebody, or does not say any more. */
function why({ gone, groups, unsaid_groups: unsaid }: ScimHeld, provider: ProviderName): string {
  const words: Record<ScimGone, string | null> = {
    no: null,
    said: `is gone at ${provider}`,
    not_sent: `was not sent with all others the last time`,
  };
  const parts = [
    words[gone],
    groups.length === 0 ? null : `has left ${groupsOf(groups)}`,
    unsaid.length === 0
      ? null
      : `is not in ${groupsOf(unsaid)} there, and ${provider} has never said that they left`,
  ];
  return listOf(parts.filter((part) => part !== null));
}

/** What a yes takes from them. */
const consequences: Record<ScimHeldAccount, (loses: boolean) => string> = {
  is_suspended: (loses) =>
    loses
      ? "Their account would be suspended, and what rules gave for that would go."
      : "Their account would be suspended.",
  loses_sessions: (loses) =>
    `Nobody else is an admin of this server, so only the sessions that began at the provider would end${loses ? ", and what rules gave for that would go" : ""}.`,
  stays: (loses) =>
    loses
      ? "They would lose what rules gave for that."
      : "Nobody else is an admin of this server, so nothing would happen.",
};

const people = (count: number) => (count === 1 ? "1 person" : `${count} people`);

interface HeldProps {
  access: ScimAccess;
  provider: ProviderName;
}

function question(decision: ScimDecision, count: number, provider: ProviderName) {
  return decision === "apply"
    ? {
        title: `Take it from ${people(count)}?`,
        description: `It happens as it is listed. Accounts are suspended and not deleted: whoever ${provider} has as active again is back with all they had.`,
        confirmLabel: "Take it from them",
        tone: "danger" as const,
      }
    : {
        title: `Let ${people(count)} keep it?`,
        description: `They keep what they have, until ${provider} says something new about them. Put it right there first, or it takes the same from the next ones.`,
        confirmLabel: "Let them keep it",
        tone: "default" as const,
      };
}

/**
 * The people about whom an admin has to decide: the list would take something from too many at once, or it says nothing
 * about them any more while it says something about everybody else.
 */
export function Held({ access, provider }: HeldProps) {
  const [asked, setAsked] = useState<ScimDecision | null>(null);
  const decide = useDecideHeld();
  const { held, held_count: count, held_seen: seen } = access;
  if (held.length === 0) return null;
  const more = count - held.length;
  return (
    <Callout
      tone="danger"
      title={`${people(count)} ${count === 1 ? "waits" : "wait"} for your decision`}
    >
      <p className="mt-0.5">
        They keep everything until you decide. When many go at once it can be a mistake at{" "}
        {provider}, and when somebody is not sent any more the message may be lost. Look there
        whether they have really gone.
        {held.length > 1 &&
          ` Your answer is for all of them: whoever is wrong here, put right at ${provider} first.`}
      </p>
      <ul
        aria-label="Who would lose what"
        className="mt-3 max-h-60 divide-y divide-line overflow-y-auto border-y border-line"
      >
        {held.map((person) => (
          <li key={person.user_id} className="py-2 text-sm wrap-anywhere">
            <strong className="font-semibold">{person.display_name}</strong> {why(person, provider)}
            .{" "}
            <span className="text-ink-muted">
              {consequences[person.account](person.groups.length + person.unsaid_groups.length > 0)}
            </span>
          </li>
        ))}
      </ul>
      {more > 0 && (
        <p className="mt-2 text-sm">
          You decide about these {held.length} first. {people(more)} more{" "}
          {more === 1 ? "is" : "are"} shown after that.
        </p>
      )}
      <div className="mt-3 flex flex-wrap gap-2">
        <Button variant="danger" onClick={() => setAsked("apply")}>
          They have gone…
        </Button>
        <Button onClick={() => setAsked("keep")}>It is a mistake…</Button>
      </div>
      {asked !== null && (
        <Confirm
          change={decide}
          input={{ decision: asked, seen }}
          {...question(asked, held.length, provider)}
          onClose={() => setAsked(null)}
        />
      )}
    </Callout>
  );
}
