import { Button } from "@/ui";

import { bytes, estimate, timeLeft, type Estimate } from "./numbers";
import { Bar, FileTitle, Prose, StepHeading } from "./parts";
import { importUpload, type UploadState } from "./upload-store";

/** What can be said about the rest of the upload, in a sentence. */
function restWords(rest: Estimate): string {
  switch (rest.is) {
    case "measuring":
      return "Working out how long this takes.";
    case "moving":
      return `${bytes(rest.perSecond)} a second, ${timeLeft(rest.seconds)} left.`;
    case "stalled":
      return "Nothing has gone through for ten seconds. If the connection does not come back, stop the upload and start it again.";
    case "sent":
      return "All of it has gone. Waiting for the server to say that it has the file.";
  }
}

export interface UploadingProps {
  upload: Extract<UploadState, { is: "sending" }>;
}

/** The upload as it runs: how much has gone, how long the rest takes, and the way to stop it. */
export function Uploading({ upload }: UploadingProps) {
  const { name, sent, size, samples } = upload;
  const far = `${bytes(sent)} of ${bytes(size)}`;
  const rest = estimate(samples, size);
  return (
    <div className="flex flex-col gap-4">
      <StepHeading>
        Uploading <FileTitle name={name} />
      </StepHeading>
      <Bar label="Upload" value={sent} max={size} text={far} />
      <p className="max-w-[36rem] text-base tabular-nums">
        {far}. <span className="text-ink-muted">{restWords(rest)}</span>
      </p>
      <Prose muted>
        Keep this tab open until the upload is done. You can go on using Zettel in it meanwhile. If
        the tab is closed or the connection breaks, the upload starts again from the beginning. An
        upload alone imports nothing.
      </Prose>
      <div>
        <Button onClick={() => importUpload.stop()}>Stop upload</Button>
      </div>
    </div>
  );
}
