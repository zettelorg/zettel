import type { ProviderName, ScimWaiting, ScimWaitingFor } from "@/api/types";
import { Callout } from "@/ui";

const reasons: Record<ScimWaitingFor, (provider: ProviderName) => string> = {
  connection: (provider) =>
    `An account here has this address. Whoever it belongs to connects ${provider} to it: under Account, Security, or with their password at the sign-in page.`,
  disconnected: (provider) =>
    `Their account was disconnected from ${provider}, by them or a reset link, or it was deleted. They get no second one by the list. An account that is still there they connect again as they did before.`,
  address: (provider) => `${provider} sends no email address or no name that an account can have.`,
};

/** Active people on the list who have no account, and why. */
export function Waiting({
  waiting,
  count,
  provider,
}: {
  waiting: readonly ScimWaiting[];
  count: number;
  provider: ProviderName;
}) {
  if (waiting.length === 0) return null;
  return (
    <>
      <Callout
        tone="warn"
        title={
          count === 1
            ? "1 person on the list has no account here"
            : `${count} people on the list have no account here`
        }
      >
        Every other active person on it has one.
        {count > waiting.length && ` These are the first ${waiting.length}.`}
      </Callout>
      <table className="w-full border-collapse text-sm">
        <thead>
          <tr className="border-b border-line text-left text-xs text-ink-muted">
            <th scope="col" className="h-row pr-4 font-medium">
              Who
            </th>
            <th scope="col" className="h-row font-medium">
              Why
            </th>
          </tr>
        </thead>
        <tbody>
          {waiting.map(({ user_name: userName, name, email, why }) => (
            <tr key={`${userName} ${email ?? ""}`} className="border-b border-line align-top">
              <th scope="row" className="py-2.5 pr-4 text-left font-medium wrap-anywhere">
                {name ?? userName}
                {email !== null && (
                  <span className="block font-normal text-ink-muted">{email}</span>
                )}
              </th>
              <td className="py-2.5 text-ink-muted">{reasons[why](provider)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
}
