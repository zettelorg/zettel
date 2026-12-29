import { devices, test } from "@playwright/test";

import { toasts } from "./toasts.ts";

test.use(devices["Desktop Firefox"]);

toasts();
