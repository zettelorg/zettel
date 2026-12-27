#!/usr/bin/env bash
# Writes docs/images/social.png, the picture that stands for the repository where a link to it is shared,
# from docs/images/social.html. The owner of the repository uploads it in its settings ("Social preview").
#
#   bash scripts/dev/social.sh
#
# The page is drawn by the browser of the browser tests, in its container, so that the picture is the same
# from every machine. Nothing is mounted: the files that the page needs are copied in, to the places that
# they have in the repository, and the picture is copied out. Needs Docker, and `web/` as it is committed.
set -euo pipefail
cd "$(dirname "$0")/../.."
# shellcheck source=scripts/ci/lib.sh
source scripts/ci/lib.sh

page=docs/images/social.html
needed=("$page" web/src/ui/styles/tokens.css web/public/icon.svg)

echo "building the image with the browser"
browser_image=$(build_browser_image)
name="zettel-social-$$"
shot=$(mktemp)
cleanup() {
  docker rm --force "$name" >/dev/null 2>&1 || true
  rm -f "$shot"
}
trap cleanup EXIT

# The font is in the image already, with the packages of web/: the page finds it at the same address.
cat >"$shot" <<'JS'
const { chromium } = require("@playwright/test");

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1280, height: 640 }, deviceScaleFactor: 1 });
  const missing = [];
  page.on("requestfailed", (request) => missing.push(request.url()));
  await page.goto("file:///docs/images/social.html");
  await page.evaluate(() => document.fonts.ready);
  if (missing.length > 0) throw new Error(`the page did not get ${missing.join(", ")}`);
  await page.screenshot({ path: "/docs/images/social.png" });
  await browser.close();
})();
JS

docker create --name "$name" --entrypoint node "$browser_image" /web/social.cjs >/dev/null
docker cp "$shot" "${name}:/web/social.cjs"
for file in "${needed[@]}"; do
  # `docker cp` makes no folders, so they come with the file.
  tar --create "$file" | docker cp - "${name}:/"
done
docker start --attach "$name"
docker cp "${name}:/docs/images/social.png" docs/images/social.png
echo "wrote docs/images/social.png"
