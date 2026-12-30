import { Link } from "@tanstack/react-router";
import type { ConnectionKind, PendingConnection, ProviderName } from "@/api/types";
import { useSession } from "@/app/session";
import { Button, Skeleton, VisuallyHidden } from "@/ui";
import { AuthPage, textLink } from "@/lib/auth-page";

import { LoadFailure } from "./parts";
import { useConnection, type Connection, type Refusal } from "./use-connection";

/** An address in the question. It may be long, and must stay whole enough to be compared. */
function Address({ children }: { children: string }) {
  return <strong className="font-semibold text-ink">{children}</strong>;
}

const confirmLabels = {
  link: "Connect",
  sign_in: "Connect and sign in",
} as const satisfies Record<ConnectionKind, string>;

interface QuestionProps {
  pending: PendingConnection;
  answering: boolean;
  confirming: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}

/**
 * Whose account at the provider this is and which account here, before anything is connected. The
 * provider asked for a password a moment ago, but only the person can say whether that account is
 * theirs: a provider can be made to say any address.
 */
function Question({ pending, answering, confirming, onConfirm, onCancel }: QuestionProps) {
  const { kind, provider, provider_email: theirs, account_email: here } = pending;
  const { replaces_unused: replaces } = pending;
  return (
    <>
      {theirs === null ? (
        <>
          <p>
            Connect {provider} to your Zettel account <Address>{here}</Address>?
          </p>
          <p className="text-sm text-ink-muted">
            This time {provider} did not say which address it knows you by, so check that you signed
            in there as yourself. From then on, that {provider} account gets into this Zettel
            account.
          </p>
        </>
      ) : (
        <>
          <p>
            Connect <Address>{theirs}</Address> from {provider} to your Zettel account{" "}
            <Address>{here}</Address>?
          </p>
          <p className="text-sm text-ink-muted">
            From then on, whoever signs in to {provider} as {theirs} gets into this Zettel account.
            Connect only if both are yours.
          </p>
        </>
      )}
      {replaces && (
        <p className="text-sm text-ink-muted">
          {provider} had told this server about you before, so there is a second account for you,
          which nobody has used. It is disabled with this. What somebody has shared with it by hand
          has to be shared with you once more.
        </p>
      )}
      <div className="mt-1 flex flex-wrap gap-2">
        <Button
          variant="primary"
          size="lg"
          loading={confirming}
          disabled={answering}
          onClick={onConfirm}
        >
          {confirmLabels[kind]}
        </Button>
        <Button size="lg" disabled={answering} onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </>
  );
}

/** Why a yes connected nothing, and what to do next. */
const refusals = {
  taken: (provider) =>
    `Nothing was connected: this ${provider} account, or your account here, is connected already. Your sign-in methods show how it stands. Ask an admin of this server if it is not what you expect.`,
  signed_out: () =>
    "You are no longer signed in as the person who asked for this connection. Sign in, then start again from your sign-in methods.",
} as const satisfies Record<Refusal, (provider: ProviderName) => string>;

/** The way back to where a connection starts: the security page, or the sign-in page. */
function StartAgain() {
  const signedIn = useSession().state === "authenticated";
  return signedIn ? (
    <Link to="/account/security" className={textLink}>
      Back to your sign-in methods
    </Link>
  ) : (
    <Link to="/login" search={{ password: true }} className={textLink}>
      Back to the sign-in page
    </Link>
  );
}

/** The name of the page in each of its states. An ending has a name of its own. */
const titles = {
  loading: "Connect your account",
  waiting: "Connect your account",
  unknown: "Connect your account",
  late: "This took too long",
  closed: "This question is no longer open",
  refused: "Nothing was connected",
} as const satisfies Record<Connection["state"], string>;

type BodyProps = ReturnType<typeof useConnection>;

function Body({ connection, answering, confirming, confirm, cancel, asking, askAgain }: BodyProps) {
  switch (connection.state) {
    case "loading":
      return (
        <div aria-busy="true" className="grid gap-3">
          <VisuallyHidden>Looking for the connection that waits for your answer</VisuallyHidden>
          <Skeleton className="w-full" />
          <Skeleton className="w-2/3" />
        </div>
      );
    case "waiting": {
      const { pending } = connection;
      return (
        <Question
          pending={pending}
          answering={answering}
          confirming={confirming}
          onConfirm={() => confirm(pending)}
          onCancel={() => cancel(pending.kind)}
        />
      );
    }
    case "late":
      return (
        <p>
          The question about connecting your account is kept for ten minutes, and that time is over.
          Nothing was connected.
        </p>
      );
    case "closed":
      return (
        <p>
          Either you were asked a newer one in another tab, or this one waited longer than ten
          minutes. Nothing was connected from this page: a yes counts only for the question that is
          open.
        </p>
      );
    case "refused":
      return <p>{refusals[connection.why](connection.provider)}</p>;
    case "unknown":
      return (
        <LoadFailure
          what="the connection that waits for your answer"
          error={connection.error}
          retrying={asking}
          onRetry={askAgain}
        />
      );
  }
}

/** Whether the page has nothing more to ask, and so offers the way back to where it began. */
const over = {
  loading: false,
  waiting: false,
  unknown: true,
  late: true,
  closed: true,
  refused: true,
} as const satisfies Record<Connection["state"], boolean>;

/**
 * Where the provider sends somebody who is connecting an account: the question, and nothing else.
 * Outside the shell, because whoever comes with a password is not signed in yet.
 */
export function ConnectPage() {
  const connection = useConnection();
  const { state } = connection.connection;
  return (
    <AuthPage title={titles[state]} standIn={state === "loading"}>
      <div className="grid gap-4 text-base text-pretty wrap-anywhere">
        <Body {...connection} />
        {over[state] && (
          <p className="text-sm">
            <StartAgain />
          </p>
        )}
      </div>
    </AuthPage>
  );
}
