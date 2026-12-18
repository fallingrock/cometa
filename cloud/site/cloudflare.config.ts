import { defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "cometa-site",
    compatibilityDate: "2026-11-04",
    domains: ["cometapp.org", "www.cometapp.org"],
    assets: {
      notFoundHandling: "none",
    },
  },
});
