import { useQuery } from "@tanstack/react-query";

import { hostOf, whose } from "@/api/destination";
import { meaningQuery } from "@/api/meaning";
import type { WorkspaceSummary } from "@/api/types";

import { Section } from "../shared/frame";

/**
 * Where the text of the pages goes so that search finds what says the same in other words. An admin of the
 * server decides that alone, so everybody can read it here, guests included. Nothing is said where there is none.
 */
export function MeaningSection({ workspace }: { workspace: WorkspaceSummary }) {
  const { data: meaning } = useQuery(meaningQuery(workspace.id));
  if (meaning?.is_on !== true) return null;
  const { destination, model } = meaning;
  return (
    <Section
      title="Search by meaning"
      description="A model reads the pages, so that search also finds those that say the same in other words."
    >
      {destination === null ? (
        <p className="max-w-[64ch] text-sm text-pretty">
          It runs on this server, and nothing leaves it for that.
        </p>
      ) : (
        <div className="grid max-w-[64ch] gap-2 text-sm text-pretty">
          <p>
            The text of every page in a space that is open to the assistant goes to{" "}
            <strong className="font-semibold wrap-anywhere">{hostOf(destination)}</strong>, to the
            model {model}, and so does whatever anybody searches for. {whose(destination)}
          </p>
          <p>
            An admin of this server has chosen that. In a space that is closed to the assistant,
            search finds words only, and nothing of it is sent: the page Spaces says which those
            are.
          </p>
        </div>
      )}
    </Section>
  );
}
