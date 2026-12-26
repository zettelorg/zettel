import type { FullConfig, FullResult, Reporter, Suite } from "@playwright/test/reporter";

/**
 * Fails a run that Playwright calls a success although it proved less than it seems to: a test was
 * skipped, or none passed.
 */
export default class AllPassed implements Reporter {
  private suite: Suite | undefined;

  onBegin(_config: FullConfig, suite: Suite): void {
    this.suite = suite;
  }

  onEnd({ status }: FullResult): Promise<{ status: FullResult["status"] }> {
    // After a failure the tests that were not reached count as skipped too, and it is red already.
    if (status !== "passed") return Promise.resolve({ status });

    const tests = this.suite?.allTests() ?? [];
    const skipped = tests.filter((test) => test.outcome() === "skipped");
    for (const test of skipped) {
      console.error(`skipped: ${test.titlePath().filter(Boolean).join(" › ")}`);
    }
    const passed = tests.some((test) => test.results.at(-1)?.status === "passed");
    if (!passed) console.error("no test passed");
    return Promise.resolve({ status: passed && skipped.length === 0 ? "passed" : "failed" });
  }
}
