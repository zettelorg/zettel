import { useMe, useWorkspace } from "@/app/session";
import { atLeast, LoadFailure, Section, SettingsPage } from "@/features/settings";
import { Callout, Skeleton } from "@/ui";

import { Agreement } from "./agreement";
import { Spaces } from "./spaces";
import { SwitchSection } from "./switch";
import { useStanding } from "./use-assistant";

/** Whether the assistant is on, and whether the reader has agreed to where their text goes. */
function Own({ isAdmin }: { isAdmin: boolean }) {
  const { name } = useWorkspace();
  const standing = useStanding();
  if (standing.data === undefined) {
    if (standing.error === null) return <Skeleton className="mb-8 w-72" />;
    return (
      <Section title="Your agreement">
        <LoadFailure
          what="the assistant"
          error={standing.error}
          onRetry={() => void standing.refetch()}
          retrying={standing.isRefetching}
        />
      </Section>
    );
  }
  switch (standing.data.state) {
    case "on":
      return <Agreement standing={standing.data} />;
    case "off":
      // The section above says it to an admin already.
      return isAdmin ? null : (
        <Section title="In this workspace">
          <p className="max-w-[64ch] text-base text-pretty">
            The assistant is off, and nothing of {name} goes to a language model for it. An admin or
            an owner of {name} can switch it on. Whether a model reads the pages for search, and
            where, is said under General.
          </p>
        </Section>
      );
  }
}

function Page() {
  const { role } = useWorkspace();
  const { ai } = useMe();
  const isAdmin = atLeast(role, "admin");
  if (ai === "off") {
    return (
      <Callout className="max-w-[64ch]">
        The admin of this server has turned every AI feature off.
      </Callout>
    );
  }
  return (
    <>
      {isAdmin && <SwitchSection />}
      <Own isAdmin={isAdmin} />
      <Spaces />
    </>
  );
}

/** The assistant of a workspace: whether it is on, what the reader agrees to, what it may read. */
export function AssistantPage() {
  const { name, role } = useWorkspace();
  return (
    <SettingsPage
      title="Assistant"
      description={`A language model that answers questions from the pages of ${name}. This page is about whether it is on, what it may read, and where that goes. You ask it from the sidebar.`}
    >
      {atLeast(role, "member") ? (
        <Page />
      ) : (
        <Callout className="max-w-[64ch]">Guests of {name} cannot use the assistant.</Callout>
      )}
    </SettingsPage>
  );
}
