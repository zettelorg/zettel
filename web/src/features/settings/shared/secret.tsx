import { useBlocker } from "@tanstack/react-router";
import { useState, type ReactNode } from "react";

import type { Timestamp } from "@/api/types";
import { Button, Callout, CopyField, Dialog } from "@/ui";

import { onSingleClick } from "./once";
import { formatMoment } from "./time";

export type SecretKind = "invite_link" | "reset_link" | "api_token" | "public_link";

/**
 * A link or a token that the server hands out once. It lives in the state of the screen that asked
 * for it, until its dialog closes: never in the query cache, which may be saved, and never in
 * storage. A mutation that receives one passes it to the screen and returns the rest.
 */
export interface Secret {
  kind: SecretKind;
  value: string;
  /** `null` for what works until somebody ends it. */
  expiresAt: Timestamp | null;
}

interface SecretTexts {
  title: string;
  label: string;
  /** What to do with it now. */
  once: string;
  /** What to do when it is lost after all. */
  lost: string;
  closing: string;
}

const texts: Record<SecretKind, SecretTexts> = {
  invite_link: {
    title: "Copy the invite link",
    label: "Invite link",
    once: "This link is shown only this once. Copy it now and send it to the person you are inviting.",
    lost: "If it gets lost, make a new link for this invite.",
    closing: "Close without the link? It cannot be shown again.",
  },
  reset_link: {
    title: "Copy the reset link",
    label: "Reset link",
    once: "This link is shown only this once. Copy it now and give it to the person the account belongs to.",
    lost: "If it gets lost, make another one, which replaces this link.",
    closing: "Close without the link? It cannot be shown again.",
  },
  public_link: {
    title: "Copy the public link",
    label: "Public link",
    once: "This address is shown only this once. Copy it now and give it to whoever should read the page. Anybody who has it can read the page, without an account.",
    lost: "If it gets lost, make a new address for the link. The old one then stops working.",
    closing: "Close without the address? It cannot be shown again.",
  },
  api_token: {
    title: "Copy your new token",
    label: "Token",
    once: "This token is shown only this once. Copy it now into the program that will use it.",
    lost: "If it gets lost, revoke the token and make a new one.",
    closing: "Close without the token? It cannot be shown again.",
  },
};

interface RevealProps {
  secret: Secret;
  onClose: () => void;
  children: ReactNode;
}

function Reveal({ secret, onClose, children }: RevealProps) {
  // Escape, a click outside and the close button only ask. One of them by accident would lose
  // what cannot be shown again.
  const [asking, setAsking] = useState(false);
  // Back, a link and closing the tab would take the screen away with the secret on it. The router
  // holds them back and this dialog asks, and the browser asks before the tab goes. An address
  // that the app rewrites by itself for the screen that stays is none of them: whatever does that
  // navigates with `ignoreBlocker`, or this would ask a person who did nothing.
  useBlocker({
    shouldBlockFn: () => {
      setAsking(true);
      return true;
    },
    enableBeforeUnload: true,
  });
  const { title, label, once, lost, closing } = texts[secret.kind];
  return (
    <Dialog
      open
      onOpenChange={(open) => setAsking(!open)}
      size={children == null ? "md" : "lg"}
      title={title}
      footer={
        asking ? (
          <>
            <p
              role="alert"
              className="mr-auto min-w-0 flex-1 basis-48 text-sm font-medium text-ink"
            >
              {closing}
            </p>
            <Button onClick={() => setAsking(false)}>Keep it open</Button>
            <Button variant="danger" onClick={onClose}>
              Close anyway
            </Button>
          </>
        ) : (
          // It may open under a finger that has just tapped the button that asked for it.
          <Button variant="primary" onClick={onSingleClick(onClose)}>
            I have copied it
          </Button>
        )
      }
    >
      <div className="flex flex-col gap-4">
        <Callout tone="warn">
          {once} {lost}
        </Callout>
        <CopyField
          label={label}
          value={secret.value}
          description={
            secret.expiresAt === null
              ? "Works until somebody ends it."
              : `Works until ${formatMoment(secret.expiresAt)}.`
          }
        />
        {children}
      </div>
    </Dialog>
  );
}

export interface SecretDialogProps {
  /** What to show, or `null` while there is nothing. */
  secret: Secret | null;
  /** Forget the secret: the dialog has been closed on purpose. */
  onClose: () => void;
  /** What to do with the secret next, below it: it goes when the dialog does. */
  children?: ReactNode;
}

/**
 * Shows a new link or token, once. It closes with "I have copied it"; every other way out asks
 * first, because nothing can bring the secret back.
 */
export function SecretDialog({ secret, onClose, children }: SecretDialogProps) {
  if (secret === null) return null;
  return (
    <Reveal secret={secret} onClose={onClose}>
      {children}
    </Reveal>
  );
}
