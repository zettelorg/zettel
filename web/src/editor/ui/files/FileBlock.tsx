import {
  Download,
  File as FileIcon,
  FileAudio,
  FileText,
  FileVideo,
  FileWarning,
  Image as ImageIcon,
  type LucideIcon,
  Paperclip,
} from "lucide-react";
import { useEffect } from "react";

import type { FileKind, StoredFile } from "@/api/types";
import { Icon } from "@/ui";

import { useStore } from "../store";
import { fileIdOf, isMissing, seek } from "./context";
import {
  Empty,
  Failed,
  type FilePartProps,
  leaveOnEscape,
  Missing,
  Uploading,
  useUpload,
} from "./pieces";

const ICONS: Record<FileKind, LucideIcon> = {
  image: ImageIcon,
  audio: FileAudio,
  video: FileVideo,
  document: FileText,
};

const UNITS = ["bytes", "kB", "MB", "GB"] as const;

/** A size as people say it: "3 bytes", "1.2 MB". */
export function sizeInWords(bytes: number): string {
  let size = bytes;
  let unit = 0;
  while (size >= 1000 && unit < UNITS.length - 1) {
    size /= 1000;
    unit += 1;
  }
  const digits = unit === 0 || size >= 100 ? 0 : 1;
  return `${size.toFixed(digits)} ${UNITS[unit] ?? "bytes"}`;
}

const nameOf = (part: FilePartProps): string => {
  const name: unknown = part.node.attrs["name"];
  return typeof name === "string" ? name : "";
};

const gone = <Icon icon={FileWarning} />;

interface StoredProps {
  part: FilePartProps;
  name: string;
  href: string;
  stored: StoredFile | undefined;
}

/** A file that is there: its name, its size once the server has said it, and the way to get it. */
function Row({ part, name, href, stored }: StoredProps) {
  const shown = name === "" ? (stored?.name ?? "File") : name;
  return (
    <div className="blk-file">
      <Icon icon={stored ? ICONS[stored.kind] : FileIcon} className="blk-file-icon" />
      <span className="blk-file-name">{shown}</span>
      {stored && <span className="blk-file-note">{sizeInWords(stored.size_bytes)}</span>}
      <a
        className="blk-file-get"
        href={href}
        download={shown}
        aria-label={`Download ${shown}`}
        onKeyDown={leaveOnEscape(part)}
      >
        <Icon icon={Download} />
      </a>
    </div>
  );
}

/** A file of any kind: on its way, failed, there, missing, or still to be chosen. */
export function FileBlock(part: FilePartProps) {
  const upload = useUpload(part);
  const { context } = part;
  const { files } = context;
  const known = useStore(context.known);
  const file = fileIdOf(part.node.attrs["fileId"]);
  useEffect(() => {
    if (file !== null) seek(context, file);
  }, [context, file, known]);
  if (upload?.is === "uploading") return <Uploading upload={upload} />;
  if (upload) return <Failed part={part} upload={upload} />;
  const name = nameOf(part);
  if (files && file !== null && !isMissing(context, known, file)) {
    const href = files.url(file, "attachment");
    return <Row part={part} name={name} href={href} stored={known?.get(file)} />;
  }
  if (files && file === null && name === "") {
    return (
      <Empty part={part} kind="file" icon={<Icon icon={Paperclip} />}>
        Add a file
      </Empty>
    );
  }
  return <Missing icon={gone} text={name === "" ? "File" : name} />;
}
