import { useState } from "react";

import type { DecideScimHeld, ProviderName, ScimAccess, ScimDecision, ScimHeld } from "@/api/types";
import { Confirm } from "@/features/settings";
import { Button, Callout } from "@/ui";

import { useDecideHeld } from "./use-scim";

/** "a", "a and b", "a, b and c". */
const listOf = (names: readonly string[]) =>
  names.length < 2
    ? names.join("")
    : `${names.slice(0, -1).join(", ")} and ${names.slice(-1).join("")}`;

/** What would happen to somebody, after their name. */
function said({ account, groups }: ScimHeld): string {
  const left =
    groups.length === 0
      ? null
      : `loses what rules gave for the ${groups.length === 1 ? "group" : "groups"} ${listOf(groups)}`;
  switch (account) {
    case "is_suspended":
      return left === null
        ? "has their account suspended"
        : `has their account suspended, and ${left}`;
    case "loses_sessions":
      return left === null
        ? "is the last admin of this server, and loses only the sessions that began at the provider"
        : `is the last admin of this server, and loses only the sessions that began at the provider. Also, this person ${left}`;
    case "stays":
      return left ?? "is the last admin of this server, and loses nothing";
  }
}

const people = (count: number) => (count === 1 ? "1 person" : `${count} people`);

interface Asked extends DecideScimHeld {
  count: number;
}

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

/** The people from whom the list would take something, and from too many at once: an admin decides. */
export function Held({ access, provider }: HeldProps) {
  // What was on the page when they pressed the button. It may be something else by now, which they have not seen.
  const [asked, setAsked] = useState<Asked | null>(null);
  const decide = useDecideHeld();
  const { held, held_count: count, held_seen: seen } = access;
  const ask = (decision: ScimDecision) => setAsked({ decision, seen, count: held.length });
  if (held.length === 0) return null;
  const more = count - held.length;
  return (
    <Callout tone="danger" title={`${people(count)} would lose something at once`}>
      <p className="mt-0.5">
        So many on one day look like a mistake at {provider}. They keep everything until you decide.
        Look there whether they have really gone.
        {held.length > 1 &&
          ` Your answer is for all of them: whoever is wrong here, put right at ${provider} first.`}
      </p>
      <ul
        aria-label="Who would lose what"
        className="mt-3 max-h-60 divide-y divide-line overflow-y-auto border-y border-line"
      >
        {held.map((person) => (
          <li key={person.user_id} className="py-2 text-sm wrap-anywhere">
            <strong className="font-semibold">{person.display_name}</strong> {said(person)}.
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
        <Button variant="danger" onClick={() => ask("apply")}>
          They have gone…
        </Button>
        <Button onClick={() => ask("keep")}>It is a mistake…</Button>
      </div>
      {asked !== null && (
        <Confirm
          change={decide}
          input={{ decision: asked.decision, seen: asked.seen }}
          {...question(asked.decision, asked.count, provider)}
          onClose={() => setAsked(null)}
        />
      )}
    </Callout>
  );
}
