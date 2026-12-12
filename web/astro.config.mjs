import { defineConfig } from "astro/config";

export default defineConfig({
  site: process.env.SITE_URL,
  devToolbar: { enabled: false },
  vite: {
    server: { fs: { allow: [".", "../brand"] } },
  },
});
