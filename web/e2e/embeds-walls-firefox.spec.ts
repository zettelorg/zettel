import { devices, test } from "@playwright/test";

import { anew } from "./embeds-anew.ts";
import { keysAndHistory } from "./embeds-keys.ts";
import { names } from "./embeds-names.ts";
import { walls } from "./embeds-walls.ts";

test.use(devices["Desktop Firefox"]);

walls();
keysAndHistory();
names();
anew();
