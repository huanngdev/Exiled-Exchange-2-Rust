// Vitest config used ONLY by tools/golden-gen. Runs the ORIGINAL renderer TS code
// (renderer/src/parser etc.) with the renderer's own path aliases and test mocks.
// Plain object on purpose: this directory has no node_modules of its own, the
// renderer's toolchain (`cd renderer && npm ci`) is reused.
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const renderer = path.resolve(here, "../../renderer");

export default {
  root: renderer,
  server: { fs: { strict: false } },
  resolve: {
    alias: [
      { find: /^@\//, replacement: `${renderer}/src/` },
      { find: /^@specs\//, replacement: `${renderer}/specs/` },
      { find: /^@ipc\//, replacement: `${path.resolve(renderer, "../ipc")}/` },
    ],
  },
  test: {
    globals: true,
    include: [path.resolve(here, "*.gen.ts")],
    setupFiles: [path.resolve(renderer, "specs/vitest.setup.ts")],
    testTimeout: 600_000,
    hookTimeout: 600_000,
  },
  define: { "import.meta.vitest": "undefined" },
};
