import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const app = mkdtempSync(join(tmpdir(), "vurst-aot-"));
try {
  const pkg = join(app, "node_modules/@jongleberry/vurst-markdown");
  mkdirSync(pkg, { recursive: true });
  const { filename } = JSON.parse(execFileSync("pnpm", [
    "--dir", "packages/markdown", "pack", "--json", "--pack-destination", app,
  ]));
  execFileSync("tar", ["-xzf", filename, "-C", pkg, "--strip-components=1"]);

  // Compare the two module formats after erasing types and normalizing exports.
  const js = await Bun.file(join(pkg, "streaming-buffer.js")).text();
  const ts = await Bun.file(join(pkg, "streaming-buffer.aot.ts")).text();
  const transpiler = new Bun.Transpiler({ loader: "ts" });
  assert.equal(
    transpiler.transformSync(ts.replace("export function", "function")
      .replace("export default { createMarkdownStreamBuffer }", "")),
    transpiler.transformSync(js.replace("'use strict'", "")
      .replace("exports.createMarkdownStreamBuffer = createMarkdownStreamBuffer", "")),
    "Streaming buffer implementations differ",
  );

  // A fallback to the untyped entry must fail this build.
  rmSync(join(pkg, "streaming-buffer.js"));
  await Bun.write(join(app, "main.mjs"), `
    import assert from "node:assert/strict";
    import api, { createMarkdownStreamBuffer } from "@jongleberry/vurst-markdown/streaming-buffer";
    assert.equal(api.createMarkdownStreamBuffer, createMarkdownStreamBuffer);
    const buffer = createMarkdownStreamBuffer({ now: () => 0 });
    assert.deepEqual(buffer.push("see [link"), ["see "]);
    assert.deepEqual(buffer.push("](url)"), ["[link](url)"]);
    assert.equal(buffer.flush(), "");
  `);
  const options = { cwd: app, stdio: "inherit" };
  execFileSync(process.execPath, ["check", "--aot", "--all", "main.mjs"], options);
  execFileSync(process.execPath, ["build", "--compile", "--aot", "main.mjs", "--outfile", "smoke"], options);
  execFileSync(join(app, "smoke"), [], options);
} finally {
  rmSync(app, { recursive: true, force: true });
}
