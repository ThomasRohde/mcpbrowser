import { route } from "./examples/ferry.js";
import { aftercare } from "./examples/repair.js";
import { experiment } from "./examples/signal.js";
import { lesson } from "./examples/waves.js";
import { journal } from "./examples/tide.js";
import { edit } from "./examples/air.js";
import { APPS } from "./examples/apps.js";

// Each entry is an importable document plus the gallery metadata.
export const GALLERY = [route, aftercare, experiment, lesson, journal, edit];
export const EXAMPLES = [...GALLERY,...APPS];
