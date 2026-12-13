import { expect, test } from "@playwright/test";

test("copy the command shown in the guide, or select it if clipboard access fails", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await page.goto("/");
  const copy = page.getByRole("button", { name: "Copy install command" });
  await copy.click();
  await expect(page.getByRole("status")).toHaveText("Copied");
  const command = await page.evaluate(() => navigator.clipboard.readText());
  expect(command).toBe("cargo install --locked --git https://github.com/nilparra-dev/tonka --tag v0.1.0-rc.1");
  await page.evaluate(() => Object.defineProperty(navigator, "clipboard", { value: undefined }));
  await copy.click();
  await expect(page.getByRole("status")).toHaveText("Select and copy the command");
  expect(await page.evaluate(() => window.getSelection()?.toString())).toBe(command);
  await page.getByRole("link", { name: "Docs" }).click();
  await expect(page.locator("pre").first()).toHaveText(command);
});

test("the download link offers matching archives and checksums for six targets", async ({ page }) => {
  await page.goto("/");
  await page.getByRole("navigation", { name: "Main" }).getByRole("link", { name: "Download" }).click();
  await expect(page.locator("#prebuilt-candidates")).toBeInViewport();
  const urls = await page.locator('article a[href*="/releases/download/"]').evaluateAll(
    links => links.map(link => link.getAttribute("href"))
  );
  const base = "https://github.com/nilparra-dev/tonka/releases/download/v0.1.0-rc.1/tonka-0.1.0-rc.1";
  for (const os of ["pc-windows-msvc", "unknown-linux-gnu", "apple-darwin"]) {
    for (const arch of ["x86_64", "aarch64"]) {
      const archive = `${base}-${arch}-${os}.tar.gz`;
      expect(urls).toContain(archive);
      expect(urls).toContain(`${archive}.sha256`);
    }
  }
});

test("playback, sound and trace keep their state across a tab change", async ({ page }) => {
  await page.goto("/");
  const sound = page.getByRole("button", { name: "Sound effects" });
  await expect(sound).toHaveAttribute("aria-pressed", "false");
  await sound.click();
  await expect(sound).toHaveAttribute("aria-pressed", "true");
  await sound.click();
  await expect(sound).toHaveAttribute("aria-pressed", "false");
  const background = (hidden: boolean) => page.evaluate((value) => {
    Object.defineProperty(document, "hidden", { configurable: true, value });
    document.dispatchEvent(new Event("visibilitychange"));
  }, hidden);
  await background(true);
  await expect(page.locator("html")).toHaveAttribute("data-paused", "");
  await background(false);
  await expect(page.locator("html")).not.toHaveAttribute("data-paused");
  await page.getByRole("button", { name: "Pause animation" }).click();
  await page.locator("#why").click();
  await expect(page.locator("#question")).toBeFocused();
  await expect(page.getByRole("link", { name: "View adopt.rs line 494 on GitHub" }))
    .toHaveAttribute("href", /\/blob\/a9f8871\w+\/crates\/tonka-core\/src\/adopt\.rs#L494$/);
  await background(true);
  await background(false);
  await expect(page.locator("#trace")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator("#why")).toBeFocused();
  await page.getByRole("button", { name: "Resume animation" }).click();
  await expect(page.locator("html")).not.toHaveAttribute("data-paused");
});

test("reduced motion starts still and allows inspection before opting into playback", async ({ page }) => {
  await page.emulateMedia({ reducedMotion: "reduce" });
  await page.goto("/");
  const play = page.getByRole("button", { name: "Resume animation" });
  await expect(play).toBeVisible();
  await expect(page.locator("html")).not.toHaveAttribute("data-step");
  await page.keyboard.down("Space");
  await expect(page.locator("#trace")).toBeVisible();
  await page.keyboard.up("Space");
  await expect(page.locator("#trace")).toBeHidden();
  await play.focus();
  await page.keyboard.press("Space");
  await expect(page.locator("html")).toHaveAttribute("data-step", "plain");
  await expect(page.locator("#trace")).toBeHidden();
});

test("highlighted examples read left to right without overlapping or clipping", async ({ page }) => {
  for (const path of ["/docs/", "/docs/install/", "/docs/examples/", "/docs/commands/", "/docs/migration/"]) {
    await page.goto(path);
    await page.evaluate(() => document.fonts.ready);
    const blocks = page.locator("article pre");
    await expect(blocks.first()).toBeVisible();
    const broken = await blocks.evaluateAll(examples => examples.filter(block => {
      if (block.scrollWidth > block.clientWidth) return true;
      // A highlighted token can wrap onto multiple rows on a phone.
      const text = document.createTreeWalker(block, NodeFilter.SHOW_TEXT);
      const range = document.createRange();
      let previous: DOMRect | undefined;
      while (text.nextNode()) {
        range.selectNodeContents(text.currentNode);
        for (const rect of range.getClientRects()) {
          if (!rect.width) continue;
          if (previous && rect.top === previous.top && rect.left < previous.right - 1) return true;
          previous = rect;
        }
      }
      return false;
    }).map(block => block.textContent.slice(0, 32)));
    expect(broken, path).toEqual([]);
  }
});

test("navigation, metadata, local links and the missing page work in the static build", async ({ page, request }) => {
  for (const path of ["/", "/docs/", "/docs/commands/", "/docs/install/", "/docs/migration/", "/docs/examples/", "/docs/comparison/"]) {
    const response = await page.goto(path);
    expect(response?.status()).toBe(200);
    const canonical = await page.locator('link[rel="canonical"]').getAttribute("href");
    expect(canonical).toMatch(/^https?:\/\//);
    expect(new URL(String(canonical)).pathname).toBe(path);
    const image = new URL(String(await page.locator('meta[property="og:image"]').getAttribute("content")));
    expect(image.origin).toBe(new URL(String(canonical)).origin);
    expect((await request.get(image.pathname)).ok()).toBe(true);
    const badLinks = await page.evaluate(() => Array.from(document.links).filter(link =>
      link.origin === location.origin && (link.pathname.endsWith(".md") ||
      (link.pathname === location.pathname && link.hash && !document.getElementById(link.hash.slice(1))))
    ).map(link => link.href));
    expect(badLinks).toEqual([]);
    expect(await page.evaluate(() => document.body.scrollWidth <= innerWidth)).toBe(true);
  }
  expect((await page.goto("/not-a-page/"))?.status()).toBe(404);
  await page.getByRole("link", { name: "Open the docs" }).click();
  await page.getByRole("link", { name: "Commands" }).click();
  await page.getByRole("link", { name: "why", exact: true }).click();
  await expect(page.locator("#why")).toBeInViewport();
  await page.getByRole("link", { name: "Tonka home" }).click();
  await expect(page.locator("#intro")).toBeVisible();
});

test("the footer leaves the install command and playback controls reachable", async ({ page }) => {
  await page.goto("/");
  await page.evaluate(() => document.fonts.ready);
  for (const [width, height] of [[320, 568], [640, 360], [768, 1024], [1024, 680], [1280, 720]]) {
    await page.setViewportSize({ width, height });
    const covered = await page.locator("#command, footer a, footer button").evaluateAll(elements =>
      elements.filter(element => {
        const r = element.getBoundingClientRect();
        return r.left < 0 || r.right > innerWidth || r.bottom > innerHeight ||
          element.scrollWidth > element.clientWidth + 1 ||
          !element.contains(document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2));
      }).map(element => element.id || element.textContent)
    );
    expect(covered, `${width}x${height}`).toEqual([]);
  }
});
