import { bindings, defineConfig } from "cf/config";
import * as entrypoint from "./src/index.ts" with { type: "cf-worker" };

export default defineConfig({
  worker: {
    name: "cometa-app",
    compatibilityDate: "2026-11-04",
    entrypoint,
    domains: ["app.cometapp.org"],
    assets: {
      runWorkerFirst: ["/api/*", "/auth/*"],
      notFoundHandling: "none",
    },
    env: {
      DB: bindings.d1({ id: "8e44d025-71df-436e-bfe0-aa65f969b6c0", name: "cometa-cloud" }),
      BUCKET: bindings.r2({ name: "cometa-media" }),
      AUTH_SECRET: bindings.secret(),
      GITHUB_CLIENT_ID: bindings.secret(),
      GITHUB_CLIENT_SECRET: bindings.secret(),
      GOOGLE_CLIENT_ID: bindings.secret(),
      GOOGLE_CLIENT_SECRET: bindings.secret(),
      DEV_LOGIN_EMAIL: bindings.secret(),
    },
  },
});
