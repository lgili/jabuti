// Fails when a t("...") text has no Portuguese entry in src/lib/pt.ts, or placeholders differ.
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const src = fileURLToPath(new URL("../src/", import.meta.url));
const files = (dir) =>
  readdirSync(dir, { withFileTypes: true }).flatMap((e) =>
    e.isDirectory() ? files(join(dir, e.name)) : /\.tsx?$/.test(e.name) ? [join(dir, e.name)] : [],
  );

const lit = String.raw`(["'])((?:\\.|(?!\1).)*)\1`;
const keys = new Set();
for (const f of files(src)) {
  const code = readFileSync(f, "utf8");
  // t("x"), tr("x"), and t(cond ? "a" : "b") (the condition may span lines).
  for (const m of code.matchAll(new RegExp(String.raw`\btr?\(\s*${lit}`, "g"))) keys.add(m[2]);
  for (const m of code.matchAll(/\btr?\(\s*[^"'()]*?\?\s*(["'])((?:(?!\1).)*)\1\s*:\s*(["'])((?:(?!\3).)*)\3/gs)) {
    keys.add(m[2]);
    keys.add(m[4]);
  }
}

const { PT } = await import(pathToFileURL(join(src, "lib/pt.ts")).href);
const holes = (s) => [...s.matchAll(/\{\w+\}/g)].map((m) => m[0]).sort().join();
const missing = [...keys].filter((k) => !(k in PT));
const mismatched = Object.entries(PT).filter(([en, pt]) => holes(en) !== holes(pt)).map(([en]) => en);
if (missing.length || mismatched.length) {
  if (missing.length) console.error("No Portuguese for:\n  " + missing.join("\n  "));
  if (mismatched.length) console.error("Placeholders differ:\n  " + mismatched.join("\n  "));
  process.exit(1);
}
console.log(`i18n: ${keys.size} texts, all translated`);
