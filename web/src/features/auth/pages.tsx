import { PageHeading } from "@/lib/page-heading";

/** These stand outside the shell, so each brings its own landmark and heading. */
function Placeholder({ title }: { title: string }) {
  return (
    <main className="flex min-h-full flex-col items-center justify-center p-6 text-center">
      <PageHeading title={title} />
      <p className="mt-2 text-sm text-ink-muted">This page is not built yet.</p>
    </main>
  );
}

export function SetupPage() {
  return <Placeholder title="Set up Zettel" />;
}

export function LoginPage() {
  return <Placeholder title="Sign in" />;
}

export function ResetPage() {
  return <Placeholder title="Choose a new password" />;
}

export function InvitePage() {
  return <Placeholder title="Join a workspace" />;
}

export function NoWorkspacePage() {
  return <Placeholder title="You are in no workspace yet" />;
}
