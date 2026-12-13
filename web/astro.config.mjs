import { defineConfig } from "astro/config";

export default defineConfig({
  site: process.env.SITE_URL || "https://tonka.udyat.dev",
  devToolbar: { enabled: false },
  vite: {
    server: {
      fs: {
        allow: [
          ".", "../brand", "../docs/commands.md", "../docs/comparison.md",
          "../docs/examples.md", "../docs/install.md", "../docs/migration.md", "../docs/quickstart.md",
        ],
      },
    },
  },
});
