# tonka

![tonka. Work lives in code.](artwork/readme.png)

**Glance v2 is the approved Tonka mark.** Glance is the character's name. Use the files below for new work. The [studies](studies/) preserve the earlier sketches and the [comparison that led to the final mark](studies/glance-v2-comparison.png).

[Visual identity guide (PDF)](guidelines.pdf) · [Design tokens](tokens.css) · [Landing page brief](#the-landing-page)

## Logo files

Use the horizontal logo by default. All four versions have transparent backgrounds. The SVGs contain outlines, so the lettering works without installing Inter.

| Version | On black | On white | Minimum width |
| --- | --- | --- | --- |
| Horizontal | [SVG](logo/tonka-light.svg) · [PNG](logo/tonka-light.png) | [SVG](logo/tonka.svg) · [PNG](logo/tonka.png) | 112 px |
| Stacked | [SVG](logo/tonka-stacked-light.svg) · [PNG](logo/tonka-stacked-light.png) | [SVG](logo/tonka-stacked.svg) · [PNG](logo/tonka-stacked.png) | 72 px |
| Symbol | [SVG](logo/glance-light.svg) · [PNG](logo/glance-light.png) | [SVG](logo/glance.svg) · [PNG](logo/glance.png) | 32 px |
| Wordmark | [SVG](logo/wordmark-light.svg) · [PNG](logo/wordmark-light.png) | [SVG](logo/wordmark.svg) · [PNG](logo/wordmark.png) | 66 px |

Keep at least one eye's width clear around the artwork. That's four units on the 32-unit symbol grid. Keep the stepped edges square and the gaze slightly up and to the right. At 16 px the favicon uses rectangular eyes so every edge falls on a whole pixel.

## Icons and artwork

- Browser: [adaptive SVG](icons/favicon.svg), [ICO](icons/favicon.ico) with 16, 32 and 48 px sizes, or PNG at [16 px](icons/favicon-16.png) and [32 px](icons/favicon-32.png).
- Profiles: [512 px avatar](icons/avatar.png) with room for a circular crop and [180 px Apple touch icon](icons/apple-touch-icon.png).
- Repository: [README banner](artwork/readme.png) and [GitHub social preview](artwork/github.png).
- Sharing: [Open Graph](artwork/open-graph.png) and [release notes example](artwork/release.png), both 1200 by 630 px.
- Print: [48 mm sticker proof](artwork/sticker.svg). The white areas represent the stock.

Use `alt="tonka"` when the logo names the project. Use empty alt text if the name is already beside it.

## The Observer

The parentheses in `TODO(<id>)` give us a place to put a pair of eyes. When the work comes into focus, the eyes make way for its ID. The same shape can sit quietly in a browser tab or act as a character in a demo.

The eyes look towards a line of code. That's enough to move attention without a pointer, a spotlight or a second character. Keep the face still while people read.

Use `tonka` in the wordmark and in commands, Tonka in prose and `TONKA/` for the directory. Write public copy in English. Show what a developer or a coding agent can find in the repo. A file path and a commit tell that story better than a claim about productivity.

Glance v2 combines Cell's stepped parentheses with the gaze from the first Glance sketch. [Compare the first three studies](studies/comparison.png).

### Repository preview

![Glance looks at the line in adopt.rs that inserts a work ID. The same ID appears in the commit below.](artwork/github.png)

The example comes from Tonka itself. [Lines 493 to 495 of `adopt.rs`](https://github.com/nilparra-dev/TONKA/blob/a9f8871f67866f6f6c28288dbe2c21d707960997/crates/tonka-core/src/adopt.rs#L493-L495) write the opening parenthesis, the ID and the closing parenthesis. The task that added this code was `cli-y49w`. Commit `a9f8871` implemented it and `97fb8d1` closed it. The task file is gone, but `tonka show cli-y49w` still finds both commits in that history.

## Type and colour

| Role | Face | Starting point |
| --- | --- | --- |
| Headline | [Inter Variable](https://rsms.me/inter/) | 540, up to 88 px, `-0.055em` spacing |
| Body | Inter Variable | 400, 18 px, normal spacing, 1.65 line height |
| Code, IDs, paths and hashes | [Commit Mono](https://commitmono.com/) | 400, 16 to 19 px, normal spacing |

The [Hex](https://anoma.ly/hex/) headline is the type reference. Use Inter's `cv02`, `cv03`, `cv04`, `cv11` and `ss01` variants. Reset those features for code. The comparison and repository images use Inter 4.001 at optical size 14 and Commit Mono 1.143. Both are under the SIL Open Font License. Keep the [Inter](https://github.com/rsms/inter/blob/master/LICENSE.txt) and [Commit Mono](https://github.com/eigilnikolajsen/commit-mono/blob/main/LICENSE-FONT) licences with any distributed font files.

| Role on black | Colour | Contrast against `#000000` |
| --- | --- | --- |
| Selected ID or line | `#FFFFFF` | 21:1 |
| Mark and headline | `#F3F3F0` | 18.89:1 |
| Supporting copy | `#999999` | 7.37:1 |
| Readable code | `#909090` | 6.58:1 |
| Decorative fragments only | `#292929` | 1.44:1 |

Use black on `#F3F3F0` for the inverse mark. Reserve plain white for the line the viewer is following. Keep the artwork flat and monochrome.

## How the mark moves

![Glance looks around, brings both eyes together into a cursor, types cli-y49w and smiles](motion/glance.svg)

Use the [standalone SVG](motion/glance.svg) for the web. It includes the Commit Mono outlines and respects reduced motion. The [GIF](studies/glance-v2.gif) is for previews where SVG animation is unavailable.

| Time | Action |
| --- | --- |
| 0 to 2.8 s | Look left, follow the line to the right and bring the eyes together. |
| 2.8 to 3.5 s | The eyes form one cursor. The parentheses open and settle. |
| 3.5 to 4.6 s | Type `cli-y49w` one character at a time. |
| 4.6 to 5.6 s | Hold the ID still and blink the cursor. |
| 5.6 to 8 s | Close the parentheses, smile briefly with both eyes and return to the original pose. |

In the product demo, tie each movement to a change in the code. Keep the favicon and repository avatar still. With reduced motion, start with the static mark. The play button starts the demo with softer bounce and impact effects. The line trace works without playback.

## The landing page

Keep the first visit to one screen. Put `tonka` at the top left and Docs and GitHub at the top right. Centre the headline, supporting line and a copyable install command. Check the [current install instructions](../README.md#install) before publishing. The docs can scroll on a separate page.

Let code enter from the edges, directly on black. Leave the centre still and keep only one line in focus. On narrow screens, show one fragment at a time. Let text reflow at high zoom rather than clipping the install command.

### The landing page loop

1. A developer has a plain TODO. Show `tonka adopt --write` inserting an ID. The default `tonka adopt` only previews the diff.
2. The developer uses that same ID in a second file. `tonka show` brings both lines together. Commit the task file before closing it.
3. Code replaces the comments. Once the last anchor is gone, `tonka done` removes the task file. The implementation commit carries the `Work:` trailer.
4. Pause on the finished line. `tonka why` follows its last commit back to the closed task. If the commit links several tasks, show them together.

The [loop](../web/src/story.ts) runs for about 74 seconds. Glance sends sparks to the two files in `adopt`. When the next spark falls short, the parentheses flush red. Glance catches its breath and wipes its brow. The colour fades before Glance starts walking.

Keep the face pixelated. Draw the arms, fingers and legs with thin, continuous curves. Let the body shift over the supporting foot and the wrists follow the shoulders. Glance carries a cursor to each TODO in `near` and places it by hand. In `review`, Glance also marks the Git trailer. The code changes position between scenes. On phones, Glance reaches up from below the active line.

Sound starts muted. The speaker and pause controls sit in the footer. Hold Space or select “Trace a line” to pause the loop and inspect the commits behind `adopt.rs:494`.

Keep “Work lives in code.” as the main line. Save “Every line has a why.” and “Your code is the tracker.” as alternative headlines. “The TODO is gone. The context isn't.” belongs at the moment the comment disappears.
