import { useQuery } from "@tanstack/react-query";
import { Layers } from "lucide-react";
import { useState } from "react";

import { meaningQuery } from "@/api/meaning";
import type { AiDestination, Space, SpaceAssistant, UserId } from "@/api/types";
import { useMe, useWorkspace } from "@/app/session";
import {
  Confirm,
  Failures,
  ListSection,
  RowTitle,
  Section,
  type Column,
} from "@/features/settings";
import { atLeastLevel } from "@/features/sharing";
import { Badge, Button } from "@/ui";

import { useOpenSpace, useSpaces } from "./use-assistant";
import { hostOf } from "./words";

function kindOf({ kind }: Space, me: UserId): string {
  if (kind.kind === "team") return "Team space";
  return kind.owner === me ? "Your private space" : "A private space";
}

/** Whether the reader decides about a space: with full access, and about a private one its owner. */
export function decides({ kind, level }: Space, me: UserId): boolean {
  return atLeastLevel(level, "full") && (kind.kind === "team" || kind.owner === me);
}

/** Where a model of somebody else reads the pages for search, a closed space stays out of that as well. */
function wordsOnly({ assistant }: Space, search: AiDestination | null): string {
  return assistant === "closed" && search !== null ? ". Search finds words only" : "";
}

const words: Record<SpaceAssistant, string> = { open: "Open", closed: "Closed" };

/**
 * What is asked before a space is opened. Opening is by space: the assistant then reads a page of it for
 * everybody who can open that page, also one of a private space that its owner has shared.
 */
function openQuestion(space: Space, workspace: string, search: AiDestination | null) {
  const isPrivate = space.kind.kind === "private";
  const question = questionOf(space, workspace, isPrivate);
  if (search === null) return question;
  return {
    ...question,
    description: `${question.description} The text of all its pages also goes to ${hostOf(search)} at once, with what people say about them, and is read there for search by meaning.`,
  };
}

function questionOf(space: Space, workspace: string, isPrivate: boolean) {
  return {
    title: isPrivate
      ? "Open your private space to the assistant?"
      : `Open “${space.name}” to the assistant?`,
    description: isPrivate
      ? "When you ask the assistant something, it may read the pages of your private space and send them to the provider. A page of this space that you have shared with somebody is read for them as well, when they ask. You can close it again at any time, but what was sent before stays with the provider."
      : `When somebody asks the assistant of ${workspace} something, it may read every page of this space that they can open, and send it to the provider. A page that only some people can open is read for those people. You can close it again at any time, but what was sent before stays with the provider.`,
    confirmLabel: "Open to the assistant",
  };
}

/** The spaces that the reader can open, and whether the assistant may read each. */
export function Spaces() {
  const me = useMe();
  const { id, name: workspace } = useWorkspace();
  const spaces = useSpaces();
  const change = useOpenSpace();
  const [asking, setAsking] = useState<Space | null>(null);
  const meaning = useQuery(meaningQuery(id)).data;
  const search = meaning?.read_by === "another_computer" ? meaning.destination : null;
  const columns: Column<Space>[] = [
    {
      id: "name",
      header: "Space",
      cell: (space) => (
        <RowTitle
          title={space.name}
          detail={kindOf(space, me.user_id) + wordsOnly(space, search)}
        />
      ),
    },
    {
      id: "assistant",
      header: "To the assistant",
      cell: ({ assistant }) => (
        <Badge tone={assistant === "open" ? "ok" : "neutral"}>{words[assistant]}</Badge>
      ),
    },
  ];
  return (
    <Section
      title="Spaces it may read"
      description="Team spaces are open to the assistant until somebody with full access closes them. A private space is closed until its owner opens it, and nobody else is told. In an open space the assistant reads a page for everybody who can open that page, and never for you what you cannot open yourself."
    >
      <Failures of={change.failures} />
      <ListSection
        query={spaces}
        what="the spaces"
        caption={`Spaces of ${workspace}, and whether the assistant may read them`}
        columns={columns}
        rowKey={(space) => space.id}
        actions={(space) =>
          decides(space, me.user_id) && (
            <Button
              size="sm"
              loading={change.pending(space.id)}
              aria-label={space.assistant === "open" ? `Close ${space.name}` : `Open ${space.name}`}
              onClick={() =>
                space.assistant === "open"
                  ? change.mutate({ space, to: "closed" })
                  : setAsking(space)
              }
            >
              {space.assistant === "open" ? "Close" : "Open…"}
            </Button>
          )
        }
        empty={{
          icon: Layers,
          title: "No spaces you can open",
          description: `When somebody shares a space of ${workspace} with you, it shows up here.`,
        }}
      />
      {asking !== null && (
        <Confirm
          tone="default"
          {...openQuestion(asking, workspace, search)}
          change={change}
          input={{ space: asking, to: "open" }}
          onClose={() => setAsking(null)}
        />
      )}
    </Section>
  );
}
