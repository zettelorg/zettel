import { PageHeading } from "@/lib/page-heading";

/** Outside the shell, so it brings its own landmark. */
export function ConnectPage() {
  return (
    <main className="flex min-h-full flex-col items-center justify-center p-6 text-center">
      <PageHeading title="Connect your account" />
      <p className="mt-2 text-sm text-ink-muted">This page is not built yet.</p>
    </main>
  );
}

export function SsoAdminPage() {
  return <PageHeading title="Single sign-on" />;
}
