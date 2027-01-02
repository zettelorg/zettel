import { File as FileIcon, ImageOff } from "lucide-react";

import { Icon } from "@/ui";
import { Player } from "@/ui/media/Player";

import type { Of } from "./leaves";
import type { BlockSources } from "./sources";

/**
 * What only a text with files has: the sign beside the name of one, or in the place of a picture that is not here, and what
 * plays a film or a sound. `leaves.tsx` asks for it, and shows the name and the link meanwhile.
 */

const SIGNS = { file: FileIcon, picture: ImageOff };

export const Sign = ({ of }: { of: keyof typeof SIGNS }) => <Icon icon={SIGNS[of]} />;

/** Plays the file, if it is a film or a sound that this reader can have. */
export function Played({ content, sources }: { content: Of<"file">; sources: BlockSources }) {
  const { file_id, name } = content;
  const kind = file_id && sources.kind(file_id);
  const src = file_id && sources.file(file_id, "inline");
  return src !== null && (kind === "audio" || kind === "video") ? (
    <Player kind={kind} src={src} name={name} />
  ) : null;
}
