# syntax=docker/dockerfile:1
#
# The app of the desktop with a screen that nobody sees: `node scripts/run.ts` builds this and runs the
# app in it, so that no window, no shortcut and no icon in a tray ever reaches the desktop of whoever
# runs the tests. The context is the root of the repository, cut down to what is copied here by
# Dockerfile.dockerignore.
#
#   --target app        the app as it is built, and the tests of desktop/e2e that drive it
#   --target packaged   the packages for Linux, and the `.deb` installed

#
# The packages of a release for Linux are built in here. So both images are named by their digest, which is
# the image itself: a tag is a name that its owner can give to another image tomorrow. Docker goes by the
# digest and does not look at the tag beside it, so when a version moves, its digest moves with it, by hand
# (`docker buildx imagetools inspect <image>:<tag>` prints it, the one of the list for all processors).
# `cargo xtask ratchet pins` fails for an image without one.

# renovate: datasource=docker depName=node
ARG NODE_VERSION=24.21.0

FROM node:${NODE_VERSION}-trixie-slim@sha256:173f125896c3b47ddf056734c7ea789d04595a6a08769a8f78e0df642781fb66 AS node
ARG NODE_VERSION
# The digest is of the version that is named: a new version with the old digest ends here.
RUN test "$(node --version)" = "v${NODE_VERSION}"

# The image has what Chromium needs on Linux, and a display server in memory. Playwright itself drives
# Electron, and brings no browser for that: the tag and `@playwright/test` in desktop/package.json move
# together (`cargo xtask ratchet pins`).
FROM mcr.microsoft.com/playwright:v1.66.1-noble@sha256:6e51ecafc37cbc4a35e851b5610767561f89e7f0de7d2e91032b74a24f854199 AS app
# The Node that mise pins, in the place of the one that the image has.
COPY --from=node /usr/local/bin/node /usr/local/bin/node
# `ar` and `xz` pack a `.deb`, and `xwininfo` tells the titles of the windows on the screen. The lists of
# apt stay, for the packages that the `.deb` asks for when it is installed.
# hadolint ignore=DL3008,DL3009
RUN apt-get update && \
    apt-get install --yes --no-install-recommends binutils x11-utils xz-utils
WORKDIR /repo/desktop
COPY desktop/package.json desktop/pnpm-lock.yaml desktop/pnpm-workspace.yaml ./
# The pnpm that package.json names, so that there is no copy of its version here, and only as the archive
# that this line knows: npm takes whatever its registry gives it under a version. `npm pack` fetches the
# archive and says what it is, and a new version of pnpm needs its own line here
# (`npm view pnpm@<version> dist.integrity`).
ARG PNPM_INTEGRITY=sha512-wYum2HmT09Fky16JSPMrLAbuhUSH4GzY2GeBNC+z5btGNDZwNHEehoArqpw3vqkGzhkprQjXCITJfYAd8TOJpg==
# npm does nothing in this folder, as package.json wants it, so it fetches the archive in another.
RUN manager="$(node --print 'require("./package.json").packageManager')" && \
    fetched="$(cd /tmp && npm pack --json "${manager}" | \
      node --print 'const [archive] = JSON.parse(require("node:fs").readFileSync(0, "utf8")); `${archive.integrity} /tmp/${archive.filename}`')" && \
    test "${fetched%% *}" = "${PNPM_INTEGRITY}" && \
    npm install --global --ignore-scripts --no-fund --no-audit "${fetched#* }" && \
    rm "${fetched#* }" && \
    pnpm install --frozen-lockfile
# The digest is of the tag that is named. The image has the browsers of one version of Playwright, each in a
# folder of its own, and the package that was just installed says which folder it looks for: with the
# digest of another version there is none, and nothing is printed for a Playwright that does not answer.
RUN test -d "$(pnpm exec playwright install --dry-run chromium | \
      sed --quiet 's/^ *Install location: *//p' | head --lines 1)"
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
