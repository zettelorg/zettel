/**
 * How long the server may say nothing. A request that is silent for longer is given up
 * (`api/client.ts`), and whatever else waits for an answer waits no longer than this.
 */
export const PATIENCE = 20_000;
