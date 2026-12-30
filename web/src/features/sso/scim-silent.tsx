import { Link } from "@tanstack/react-router";

import type { ProviderName, ScimAccess } from "@/api/types";
import { When } from "@/features/settings";
import { textLink } from "@/lib/auth-page";

/** People whom the provider has not sent for long. This server cannot know why, and does nothing about it. */
export function Silent({ access, provider }: { access: ScimAccess; provider: ProviderName }) {
  const { silent, silent_count: count, people } = access;
  if (silent.length === 0) return null;
  return (
    <details className="text-sm">
      <summary className="cursor-pointer text-base">
        {count === 1 ? "1 person was" : `${count} people were`} not sent for more than a day
      </summary>
      <p className="mt-2">
        {provider} has sent others since. They may be gone there and the message was lost, or{" "}
        {provider} sends only what changes. Nothing happens to them because of it. Whoever has gone,{" "}
        <Link to="/admin/users" className={textLink}>
          disable under Users
        </Link>
        .
      </p>
      <ul
        aria-label="Who was not sent for long"
        className="mt-2 max-h-60 divide-y divide-line overflow-y-auto border-y border-line"
      >
        {silent.map((person) => (
          <li key={person.user_id} className="py-2 wrap-anywhere">
            <strong className="font-semibold">{person.display_name}</strong>, last sent on{" "}
            <When at={person.last_sent_at} form="date" />. {person.sent_since} of {people} came
            since.
          </li>
        ))}
      </ul>
      {count > silent.length && (
        <p className="mt-2">These are the {silent.length} who were not sent for longest.</p>
      )}
    </details>
  );
}
