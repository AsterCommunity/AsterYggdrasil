import { cp, mkdir } from "node:fs/promises";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const docsRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const developerOutput = resolve(docsRoot, "dist-developer");
const mergedDeveloperOutput = resolve(docsRoot, "dist", "developer");

await mkdir(mergedDeveloperOutput, { recursive: true });
await cp(developerOutput, mergedDeveloperOutput, { recursive: true });
