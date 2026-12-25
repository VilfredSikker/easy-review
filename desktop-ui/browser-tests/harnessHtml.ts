import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Plugin } from "vite";

export function harnessHtml(root: string): Plugin {
  return {
    name: "er-harness-html",
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const path = (req.url ?? "").split("?")[0];
        const file = join(root, path);
        if (!path.startsWith("/browser-tests/") || !path.endsWith(".html") || !existsSync(file)) {
          next();
          return;
        }
        server.transformIndexHtml(path, readFileSync(file, "utf8")).then(
          (html) => {
            res.setHeader("content-type", "text/html");
            res.end(html);
          },
          next,
        );
      });
    },
  };
}
