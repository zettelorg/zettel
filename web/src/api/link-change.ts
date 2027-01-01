import type { ChangePublicLink, PublicLinkSettings } from "./types";

const nameOf = ({ name }: PublicLinkSettings) => name ?? "";
const endOf = ({ ends_at }: PublicLinkSettings) => ends_at ?? "never";

/**
 * What somebody has changed about a public link, beside what they saw there. What they left as it was is not said: it can
 * be another one by now, and stays then. `null` if they changed nothing.
 */
export function sayLinkChange(
  was: PublicLinkSettings,
  now: PublicLinkSettings,
): ChangePublicLink | null {
  const change: ChangePublicLink = {
    ...(nameOf(was) !== nameOf(now) && { name: nameOf(now), expected_name: nameOf(was) }),
    ...(was.shows !== now.shows && { shows: now.shows, expected_shows: was.shows }),
    ...(endOf(was) !== endOf(now) && { ends_at: endOf(now), expected_ends_at: endOf(was) }),
  };
  return Object.keys(change).length === 0 ? null : change;
}
