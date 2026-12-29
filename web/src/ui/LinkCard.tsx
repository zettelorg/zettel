import { Globe } from "lucide-react";
import { useState } from "react";

import { Icon } from "./Icon";

import "./link-card.css";

/**
 * A host as a card says it: without the `www.` that most sites take or leave. Whoever wants the
 * whole name finds it when pointing at it.
 */
export const hostShown = (host: string): string => host.replace(/^www\./, "");

/** The host that a press on the address leads to, as the browser will ask for it. */
function hostOf(href: string): string | null {
  try {
    return new URL(href).hostname || null;
  } catch {
    return null;
  }
}

/**
 * The hosts that a card names: the one that its address leads to, and the one that answered when it
 * was fetched if that is another. Whoever holds the first address decides where it leads today, so
 * the words of the second site never stand under its name alone.
 */
export function hostsShown(href: string, answered: string | null): string[] {
  const own = hostOf(href);
  const hosts = [own, answered].flatMap((host) => (host === null ? [] : [hostShown(host)]));
  return [...new Set(hosts)];
}

/** The same in whole names, for whoever points at the line: a long name is cut off at its beginning. */
function hostsWhole(href: string, answered: string, isSentOn: boolean): string {
  return isSentOn ? `${hostOf(href) ?? ""} (sent on to ${answered})` : answered;
}

/**
 * The name of a host, in the room that the card has for it. Whose a name is stands at its end:
 * `accounts.example.com.sign-in.other.example` is a name of `other.example`. So where the room is
 * shorter than the name, the stylesheet cuts off the beginning, and the end is always there: as many
 * letters of it as there is room for, with nothing taken out between them. A card does not know
 * which of the last parts are one owner's, so it leaves none of them out to make room.
 */
function Name({ children }: { children: string | undefined }) {
  return (
    <span className="link-card-name">
      <bdi>{children}</bdi>
    </span>
  );
}

/** An address without what every one of them has: its scheme, and a `/` at its end. */
export const addressShown = (href: string): string =>
  href.replace(/^https?:\/\//i, "").replace(/\/$/, "");

export interface LinkCardProps {
  href: string;
  /** What the other site calls the page. Without it the card says the address. */
  title: string | null;
  description: string | null;
  /**
   * Whose server answered when the address was fetched, when that is known. The card names the host
   * of the address itself, to which a press leads, and this one beside it where it is another.
   */
  host: string | null;
  /** Where the picture is: on this server. A card never loads anything from the other site. */
  picture: string | null;
  /** What the browser is told about the link, beside that it opens in a tab of its own. */
  rel?: string;
}

/**
 * What a link leads to, as far as it is known: a link itself, which opens in a tab that knows
 * nothing of this one. The words are the other site's, and are drawn as text.
 */
export function LinkCard({ href, title, description, host, picture, rel }: LinkCardProps) {
  const [lost, setLost] = useState<string | null>(null);
  const [own, answered] = hostsShown(href, host);
  return (
    <a
      href={href}
      target="_blank"
      rel={rel ?? "noopener noreferrer"}
      className="link-card"
      data-link-card=""
    >
      <span className="link-card-words">
        <span dir="auto" className="link-card-title">
          {title ?? addressShown(href)}
        </span>
        {description !== null && (
          <span dir="auto" className="link-card-description">
            {description}
          </span>
        )}
        {host !== null && (
          <span className="link-card-host" title={hostsWhole(href, host, answered !== undefined)}>
            <span className="link-card-names">
              <Icon icon={Globe} size="xs" />
              <Name>{own}</Name>
            </span>
            {answered !== undefined && (
              <span className="link-card-names">
                {" "}
                (sent on to <Name>{answered}</Name>)
              </span>
            )}
          </span>
        )}
      </span>
      {picture !== null && picture !== lost && (
        <span className="link-card-picture">
          <img
            src={picture}
            alt=""
            loading="lazy"
            decoding="async"
            onError={() => setLost(picture)}
          />
        </span>
      )}
    </a>
  );
}
