import { devices, test } from "@playwright/test";

import { caretStays } from "./blocks-caret.ts";

test.use(devices["Desktop Firefox"]);

caretStays();
