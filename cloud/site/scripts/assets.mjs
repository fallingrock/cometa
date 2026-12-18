// Assemble the public site exactly like .github/workflows/pages.yml into ./public.
import { cpSync, mkdirSync, rmSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const project = resolve(here, "..");
const repo = resolve(project, "..", "..");
const out = join(project, "public");
const copy = (from, to) => cpSync(from, join(out, to), { recursive: true });

rmSync(out, { recursive: true, force: true });
mkdirSync(join(out, "fonts"), { recursive: true });
mkdirSync(join(out, "examples"), { recursive: true });
// cloudflare.config.ts and package files live in the project, not in the source tree.
copy(join(repo, "site"), ".");
copy(join(repo, "docs", "img"), "img");
copy(join(repo, "docs", "examples", "oaks.csv"), "examples/oaks.csv");
copy(join(repo, "crates", "cometa", "assets", "icon.png"), "icon.png");
copy(join(repo, "crates", "cometa", "assets", "grafito", "Cometa.svg"), "cometa.svg");
for (const file of [
  "Inter-Regular.ttf",
  "Inter-Bold.ttf",
  "OFL-Inter.txt",
  "Geist-Regular.ttf",
  "Geist-Bold.ttf",
  "GeistMono-Regular.ttf",
  "OFL.txt",
]) {
  copy(join(repo, "crates", "cometa", "assets", "fonts", file), join("fonts", file));
}
copy(join(repo, "docs", "img"), "img");
console.log(`public site ready in ${out}`);
