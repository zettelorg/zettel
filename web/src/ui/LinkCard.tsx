import { Globe } from "lucide-react";
import { useState } from "react";

import { Icon } from "./Icon";

import "./link-card.css";

/**
 * A host as a card says it: without the `www.` that most sites take or leave. Whoever wants the
 * whole name finds it when pointing at it.
 */
export const hostShown = (host: string): string => host.replace(/^www\./, "");

/** An address without what every one of them has: its scheme, and a `/` at its end. */
export const addressShown = (href: string): string =>
  href.replace(/^https?:\/\//i, "").replace(/\/$/, "");

export interface LinkCardProps {
  href: string;
  /** What the other site calls the page. Without it the card says the address. */
  title: string | null;
  description: string | null;
  /** Whose server answered for the address, when that is known. */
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
          <span className="link-card-host" title={host}>
            <Icon icon={Globe} size="xs" />
            <bdi>{hostShown(host)}</bdi>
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
