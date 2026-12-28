import { devices, test } from "@playwright/test";

import { walls } from "./blocks-html-walls.ts";

test.use(devices["Desktop Firefox"]);

walls();
