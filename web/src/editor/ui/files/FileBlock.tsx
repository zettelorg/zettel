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

import type { FileId, FileKind, StoredFile } from "@/api/types";
import { Icon } from "@/ui";
import { Player, playedAs } from "@/ui/shown/media/Player";

import { useCanEdit } from "../useCanEdit";
import type { PageFiles } from "./context";
import { leaveOnEscape } from "./controls";
import { fileIdOf } from "./kinds";
import { plainName } from "./names";
import {
  Empty,
  Failed,
  type FilePartProps,
  Missing,
  Name,
  pageOf,
  Unsure,
  Uploading,
  useUpload,
  Waiting,
} from "./pieces";
import { COPYING, UNCHECKED, UNCOPIED, useStanding } from "./standing";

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
const plain = <Icon icon={FileIcon} className="blk-file-icon" />;

interface RowProps {
  part: FilePartProps;
  name: string;
  href: string;
  stored: StoredFile | undefined;
}

/** A file that is there: its name, its size once the server has said it, and the way to get it. */
function Row({ part, name, href, stored }: RowProps) {
  const said = plainName(name);
  return (
    <div className="blk-file">
      <Icon icon={stored ? ICONS[stored.kind] : FileIcon} className="blk-file-icon" />
      <Name className="blk-file-name">{name}</Name>
      {stored && <span className="blk-file-note">{sizeInWords(stored.size_bytes)}</span>}
      <a
        className="blk-file-get"
        href={href}
        download={said}
        aria-label={`Download ${said}`}
        onKeyDown={leaveOnEscape(part)}
      >
        <Icon icon={Download} />
      </a>
    </div>
  );
}

interface NamedProps {
  part: FilePartProps;
  page: PageFiles;
  file: FileId;
}

/** A block that names a file: there, being copied here, not to be asked about, or missing. */
function Named({ part, page, file }: NamedProps) {
  const { shown, stored, again, isAsking } = useStanding(page, file, true);
  const mayEdit = useCanEdit(part.editor);
  const own = nameOf(part);
  const name = own === "" ? (stored?.name ?? "File") : own;
  if (shown === "copying") return <Waiting icon={plain} text={name} note={COPYING} />;
  if (shown === "uncopied") {
    const copy = mayEdit ? again : null;
    return <Unsure part={part} icon={gone} text={name} note={UNCOPIED} again={copy} />;
  }
  if (shown === "unchecked") {
    const asking = { again, isAsking };
    return <Unsure part={part} icon={gone} text={name} note={UNCHECKED} {...asking} />;
  }
  if (shown === "missing") return <Missing icon={gone} text={name} />;
  const href = page.store.url(file, "attachment");
  const row = <Row part={part} name={name} href={href} stored={stored} />;
  const played = playedAs(stored?.kind);
  if (played === null) return row;
  return (
    <div className="blk-played">
      <Player
        kind={played}
        src={page.store.url(file, "inline")}
        name={plainName(name)}
        onKeyDown={leaveOnEscape(part)}
      />
      {row}
    </div>
  );
}

/** A file of any kind: on its way, failed, named, or still to be chosen. */
export function FileBlock(part: FilePartProps) {
  const upload = useUpload(part);
  const page = pageOf(part);
  const file = fileIdOf(part.node.attrs["fileId"]);
  if (upload?.is === "uploading") return <Uploading part={part} upload={upload} />;
  if (upload) return <Failed part={part} upload={upload} />;
  if (page && file !== null) return <Named part={part} page={page} file={file} />;
  const name = nameOf(part);
  if (page && name === "") {
    return (
      <Empty part={part} kind="file" icon={<Icon icon={Paperclip} />}>
        Add a file
      </Empty>
    );
  }
  return <Missing icon={gone} text={name === "" ? "File" : name} />;
}
