import type { UnlinkedAccount } from "@/api/types";

/** Accounts by name and address, for an admin who has to talk to these people. */
export function Accounts({ accounts }: { accounts: readonly UnlinkedAccount[] }) {
  return (
    <table className="w-full border-collapse text-sm">
      <thead>
        <tr className="border-b border-line text-left text-xs text-ink-muted">
          <th scope="col" className="h-row pr-4 font-medium">
            Name
          </th>
          <th scope="col" className="h-row font-medium">
            Email address
          </th>
        </tr>
      </thead>
      <tbody>
        {accounts.map(({ user_id: id, display_name: name, email }) => (
          <tr key={id} className="border-b border-line">
            <th scope="row" className="py-2.5 pr-4 text-left font-medium wrap-anywhere">
              {name}
            </th>
            <td className="py-2.5 wrap-anywhere text-ink-muted">{email}</td>
          </tr>
        ))}
      </tbody>
    </table>
  );
}
