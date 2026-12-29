# syntax=docker/dockerfile:1
#
# The app of the desktop with a screen that nobody sees: `node scripts/run.ts` builds this and runs the
# app in it, so that no window, no shortcut and no icon in a tray ever reaches the desktop of whoever
# runs the tests. The context is the root of the repository, cut down to what is copied here by
# Dockerfile.dockerignore.
#
#   --target app        the app as it is built, and the tests of desktop/e2e that drive it
#   --target packaged   the packages for Linux, and the `.deb` installed

# renovate: datasource=docker depName=node
ARG NODE_VERSION=24.21.0

FROM node:${NODE_VERSION}-trixie-slim AS node

# The image has what Chromium needs on Linux, and a display server in memory. Playwright itself drives
# Electron, and brings no browser for that: the tag and `@playwright/test` in desktop/package.json move
# together (`cargo xtask ratchet pins`).
FROM mcr.microsoft.com/playwright:v1.66.1-noble AS app
# The Node that mise pins, in the place of the one that the image has.
COPY --from=node /usr/local/bin/node /usr/local/bin/node
# `ar` and `xz` pack a `.deb`, and `xwininfo` tells the titles of the windows on the screen. The lists of
# apt stay, for the packages that the `.deb` asks for when it is installed.
# hadolint ignore=DL3008,DL3009
RUN apt-get update && \
    apt-get install --yes --no-install-recommends binutils x11-utils xz-utils
WORKDIR /repo/desktop
COPY desktop/package.json desktop/pnpm-lock.yaml desktop/pnpm-workspace.yaml ./
# The pnpm that package.json names, so that there is no copy of its version here.
RUN npm install --global --ignore-scripts --no-fund --no-audit \
      "$(node --print 'require("./package.json").packageManager')" && \
    pnpm install --frozen-lockfile
# The program of Electron. Where the system lets nobody but root make the namespaces of Chromium's
# sandbox, the helper that belongs to root makes them: the app never runs without its sandbox.
COPY desktop/scripts/electron.ts scripts/electron.ts
RUN --mount=type=cache,target=/root/.cache/electron \
    node scripts/electron.ts && \
    chown root:root node_modules/electron/dist/chrome-sandbox && \
    chmod 4755 node_modules/electron/dist/chrome-sandbox
# What the package shares with web/: the settings of the compiler and the colours. The licence goes into
# every package.
COPY LICENSE /repo/LICENSE
COPY web/tsconfig.base.json /repo/web/tsconfig.base.json
COPY web/src/ui/styles/tokens.css /repo/web/src/ui/styles/tokens.css
COPY desktop ./
# The tests run as the user that is not root, and leave what they find in this folder.
RUN node scripts/build.ts && \
    chown pwuser .

FROM app AS packaged
# The version of the packages, which the test of the installed one reads as well.
ARG ZETTEL_VERSION=0.0.0-dev
ENV ZETTEL_VERSION=${ZETTEL_VERSION}
RUN --mount=type=cache,target=/root/.cache/electron \
    --mount=type=cache,target=/root/.cache/electron-builder \
    node scripts/package.ts
# As a person installs it. The helper of the sandbox belongs to root here too: the script of the package
# decides that by what the system of the moment allows, which is not the system that runs the app later.
# The lists of packages anew: those of a layer above may be weeks old where layers are kept, and name
# versions that the archive has replaced since.
RUN apt-get update && \
    apt-get install --yes --no-install-recommends "./release/"*"-$(dpkg --print-architecture).deb" && \
    chmod 4755 /opt/Zettel/chrome-sandbox
