/** How long the server may say nothing. A request that is silent for longer has failed. */
export const PATIENCE = 20_000;

/**
 * Runs a request that is given up when nothing was heard of it for `PATIENCE`, or when `stop`
 * says so. An answer that never comes would otherwise be waited for without end.
 *
 * The time is measured from the last sign of life, which the request gives by calling `alive`:
 * when the answer begins, and with every piece of it. A long answer on a slow line is still an
 * answer, and takes as long as it takes.
 */
export function patiently<Answer>(
  run: (signal: AbortSignal, alive: () => void) => Promise<Answer>,
  stop?: AbortSignal,
): Promise<Answer> {
  const request = new AbortController();
  const giveUp = () => {
    request.abort();
  };
  stop?.addEventListener("abort", giveUp);
  return new Promise<Answer>((resolve, reject) => {
    const tooLate = () => {
      giveUp();
      reject(new Error("the server did not answer in time"));
    };
    let timer = setTimeout(tooLate, PATIENCE);
    const alive = () => {
      clearTimeout(timer);
      timer = setTimeout(tooLate, PATIENCE);
    };
    const done = () => {
      clearTimeout(timer);
      stop?.removeEventListener("abort", giveUp);
    };
    run(request.signal, alive).then(
      (answer) => {
        done();
        resolve(answer);
      },
      (error: unknown) => {
        done();
        reject(error instanceof Error ? error : new Error("the request failed"));
      },
    );
  });
}
