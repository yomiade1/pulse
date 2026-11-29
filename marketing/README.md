# Pulse website

A single static page: open `index.html` in a browser. HTML, CSS and a little JavaScript; no build step, external fonts, analytics or trackers. Keep the `assets` folder next to the page.

## Content rules

- Describe only what the current release does. Every number on the page (13 MCP tools, history retention, memory use) must match the app and `docs/TESTING.md`.
- No comparisons with other products, and no invented reviews, user counts or prices.
- Screenshots use the frontend's recorded example data, never a real machine, and say so in their captions.
- The availability card (**Get Pulse**) shows a notice until downloads and pricing are decided; see `docs/LAUNCH.md`.

## Screenshots

`assets/pulse-*.png` are rendered from the desktop frontend with its mock bridge at 2× scale:

```
cd crates/pulse-app/ui && npm ci && cd ../../..
node marketing/capture.mjs
```

Re-run it after interface changes and commit the images.

## Typography

Headings and UI use Inter, served from `assets/InterVariable.woff2` under the SIL Open Font License (`assets/Inter-LICENSE.txt`). Reading text uses the platform serif stack (Iowan Old Style, Charter, Sitka Text, Cambria, Georgia). Code uses Cascadia Mono or Consolas.

## Checks

`node marketing/verify.cjs` (also run in CI, job `app-frontend`) serves the page locally and checks in headless Chromium: the theme switch, the lightbox and Escape, the availability notice, copy-button feedback, alt text, a single `h1`, anchor targets, that every screenshot exists, that nothing is requested from another host, page errors, and horizontal overflow at 360, 390, 768, 1024 and 1440 px. It writes `preview-desktop.png`, `preview-mobile.png` and `VALIDATION.txt`, which Git ignores.
