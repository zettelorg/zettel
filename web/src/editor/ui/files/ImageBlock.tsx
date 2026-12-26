import { Image as ImageIcon, ImageOff } from "lucide-react";
import { type ReactNode, useRef, useState } from "react";

import type { FileId } from "@/api/types";
import { Icon } from "@/ui";

import { fileIdOf, type Upload } from "./context";
import {
  backToText,
  Empty,
  Failed,
  type FilePartProps,
  leaveOnEscape,
  Missing,
  Uploading,
  useUpload,
} from "./pieces";
import { useWidth, WIDTH } from "./width";

const altOf = (part: FilePartProps): string => {
  const alt: unknown = part.node.attrs["alt"];
  return typeof alt === "string" ? alt : "";
};

/** What a screen reader says for a picture that nobody has described yet. */
const UNDESCRIBED = "Image without a description";

/** The words for a picture, for those who cannot see it. Written when the field is left. */
function Description({ part }: { part: FilePartProps }) {
  const alt = altOf(part);
  const [draft, setDraft] = useState<string | null>(null);
  // Enter and Escape decide, and then leave the field: its blur has nothing left to do.
  const isDecided = useRef(false);
  const keep = () => {
    if (draft !== null && draft !== alt) part.setAttribute("alt", draft === "" ? null : draft);
    setDraft(null);
  };
  const decide = (kept: boolean) => {
    isDecided.current = true;
    if (kept) keep();
    else setDraft(null);
    backToText(part);
  };
  return (
    <input
      className="blk-describe"
      aria-label="Description"
      placeholder="Describe the picture for those who cannot see it"
      value={draft ?? alt}
      onChange={(event) => setDraft(event.target.value)}
      onFocus={() => {
        isDecided.current = false;
      }}
      onBlur={() => {
        if (!isDecided.current) keep();
      }}
      onKeyDown={(event) => {
        // Enter that ends a word of an input method is not the end of the description.
        if (event.nativeEvent.isComposing) return;
        if (event.key !== "Enter" && event.key !== "Escape") return;
        event.preventDefault();
        decide(event.key === "Enter");
      }}
    />
  );
}

interface PictureProps {
  part: FilePartProps;
  src: string;
  /** Called when the picture cannot be loaded. A picture that is on its way has no such call. */
  onBroken?: () => void;
  children?: ReactNode;
}

/** The picture at its width, with the handle that changes it. */
function Picture({ part, src, onBroken, children }: PictureProps) {
  const room = useRef<HTMLDivElement>(null);
  const { width, isSized, handle } = useWidth(part, room);
  return (
    <div ref={room} className="blk-figure-room">
      <figure
        className="blk-figure"
        data-sized={isSized || undefined}
        style={isSized ? { inlineSize: `${width}%` } : undefined}
      >
        <img
          className="blk-picture"
          src={src}
          alt={altOf(part) || UNDESCRIBED}
          loading="lazy"
          decoding="async"
          draggable={false}
          onError={onBroken}
        />
        <div
          role="slider"
          tabIndex={0}
          aria-label="Width"
          aria-orientation="horizontal"
          aria-valuemin={WIDTH.min}
          aria-valuemax={WIDTH.max}
          aria-valuenow={width}
          aria-valuetext={`${width} percent`}
          className="blk-resize"
          {...handle}
          onKeyDown={(event) => {
            leaveOnEscape(part)(event);
            handle.onKeyDown(event);
          }}
        />
        {children}
      </figure>
    </div>
  );
}

const glyph = <Icon icon={ImageIcon} size="lg" />;
const gone = <Icon icon={ImageOff} />;

function Sending({ part, upload }: { part: FilePartProps; upload: Upload }) {
  const status =
    upload.is === "uploading" ? (
      <Uploading upload={upload} />
    ) : (
      <Failed part={part} upload={upload} />
    );
  if (upload.preview === null) return status;
  return (
    <Picture part={part} src={upload.preview}>
      <figcaption className="blk-figure-status">{status}</figcaption>
    </Picture>
  );
}

/** A picture: on its way, failed, shown, missing, or still to be chosen. */
export function ImageBlock(part: FilePartProps) {
  const upload = useUpload(part);
  const { files } = part.context;
  const [broken, setBroken] = useState<FileId | null>(null);
  const file = fileIdOf(part.node.attrs["fileId"]);
  if (upload) return <Sending part={part} upload={upload} />;
  if (files && file !== null && broken !== file) {
    return (
      <Picture part={part} src={files.url(file, "inline")} onBroken={() => setBroken(file)}>
        <Description part={part} />
      </Picture>
    );
  }
  const alt = altOf(part);
  if (files && file === null && alt === "") {
    return (
      <Empty part={part} kind="image" icon={glyph}>
        Add an image
      </Empty>
    );
  }
  return <Missing icon={gone} text={alt === "" ? "Image" : alt} />;
}
