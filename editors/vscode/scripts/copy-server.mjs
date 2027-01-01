import { copyFileSync, mkdirSync, chmodSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const exe = process.platform === "win32" ? "astra-ls.exe" : "astra-ls";
const from = join(here, "..", "..", "..", "target", "release", exe);
const to = join(here, "..", "server", exe);
mkdirSync(dirname(to), { recursive: true });
copyFileSync(from, to);
chmodSync(to, 0o755);
console.log(`copied ${from} -> ${to}`);
