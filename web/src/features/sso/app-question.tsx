import type { AppSignInPurpose, AppSignInQuestion } from "@/api/types";
import { AuthPage } from "@/lib/auth-page";
import { Button, Skeleton, VisuallyHidden } from "@/ui";

import { LoadFailure } from "./parts";
import { useAppQuestion, type AppAsked } from "./use-app-question";

/** What a yes does, and the button for it. */
const words = {
  sign_in: { ask: "Sign in to the Zettel app on this computer", yes: "Sign in" },
  again: { ask: "Confirm in the Zettel app on this computer that it is you", yes: "Confirm" },
  link: { ask: "Go on in the Zettel app on this computer", yes: "Go on" },
} as const satisfies Record<AppSignInPurpose, { ask: string; yes: string }>;

type Page = ReturnType<typeof useAppQuestion>;

/**
 * Whom the app gets in as, before it gets anything. The provider may have asked nobody, because it
 * knew this browser, and whatever runs on this computer can open this page: so a person says so.
 */
function Question({
  question,
  answering,
  answer,
}: Pick<Page, "answering" | "answer"> & { question: AppSignInQuestion }) {
  const { id, purpose, provider, who } = question;
  const { ask, yes } = words[purpose];
  return (
    <>
      <p>
        {ask} as{" "}
        <strong className="font-semibold text-ink">{who ?? `the person ${provider} knows`}</strong>?
      </p>
      <p className="text-sm text-ink-muted">
        {purpose === "link"
          ? "The app then shows both accounts, and asks before it connects them."
          : "The app can then do all that you can do in Zettel."}{" "}
        Say yes only if you pressed a button for this in the app a moment ago.
      </p>
      <div className="mt-1 flex flex-wrap gap-2">
        <Button
          variant="primary"
          size="lg"
          loading={answering === "yes"}
          disabled={answering !== null}
          onClick={() => answer({ id, answer: "yes" })}
        >
          {yes}
        </Button>
        <Button
          size="lg"
          loading={answering === "no"}
          disabled={answering !== null}
          onClick={() => answer({ id, answer: "no" })}
        >
          Cancel
        </Button>
      </div>
    </>
  );
}

const titles = {
  loading: "Sign in to the Zettel app",
  waiting: "Sign in to the Zettel app",
  unknown: "Sign in to the Zettel app",
  closed: "This question is no longer open",
  answered: "Go back to the Zettel app",
  lost: "The app was not told",
} as const satisfies Record<AppAsked["state"], string>;

function Body({ asked, answering, answer, asking, askAgain }: Page) {
  switch (asked.state) {
    case "loading":
      return (
        <div aria-busy="true" className="grid gap-3">
          <VisuallyHidden>Looking for the question that waits for your answer</VisuallyHidden>
          <Skeleton className="w-full" />
          <Skeleton className="w-2/3" />
        </div>
      );
    case "waiting":
      return <Question question={asked.question} answering={answering} answer={answer} />;
    case "closed":
      return (
        <p>
          It was answered already, it waited too long, or you were asked a newer one in another tab.
          Go back to the Zettel app, and press the button there again if you are not signed in.
        </p>
      );
    case "answered":
      return <p>You can close this tab.</p>;
    case "lost":
      return (
        <p>
          The server named something that is not an address of this computer, so nothing was opened
          and the app is not signed in. Tell an admin of this server.
        </p>
      );
    case "unknown":
      return (
        <LoadFailure
          what="the question that waits for your answer"
          error={asked.error}
          retrying={asking}
          onRetry={askAgain}
        />
      );
  }
}

/** Where a browser comes back to that signed in for the desktop app: whether to let the app in. */
export function AppQuestionPage() {
  const page = useAppQuestion();
  const { state } = page.asked;
  return (
    <AuthPage title={titles[state]} standIn={state === "loading"}>
      <div className="grid gap-4 text-base text-pretty wrap-anywhere">
        <Body {...page} />
      </div>
    </AuthPage>
  );
}
