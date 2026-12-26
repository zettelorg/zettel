# syntax=docker/dockerfile:1
#
# The browser tests of web/e2e with the browser they drive. `scripts/ci/e2e.sh` builds this and runs
# it next to the server. The context is the root of the repository, cut down to what is copied here
# by Dockerfile.dockerignore.

# The browsers in the image belong to one version of Playwright, so the tag and `@playwright/test` in
# web/package.json move together (`cargo xtask ratchet pins`).
FROM mcr.microsoft.com/playwright:v1.66.1-noble
WORKDIR /web
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
# The pnpm that package.json names, so that there is no copy of its version here.
RUN npm install --global --ignore-scripts --no-fund --no-audit \
      "$(node --print 'require("./package.json").packageManager')" && \
    pnpm install --frozen-lockfile
COPY web/e2e ./e2e
ENTRYPOINT ["node_modules/.bin/playwright", "test", "--config", "e2e/playwright.config.ts"]
