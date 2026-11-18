# Pulse marketing page

Open `index.html` in a browser. Static HTML/CSS/JavaScript; no build step, external fonts, analytics, trackers or runtime dependencies. Nothing is deployed. Keep the `assets` folder next to the page.

## Design

The look follows the supplied Campfire reference: a single saturated colour field (Pulse teal) with white text, a narrow editorial column with bold sans headings and serif reading text, screenshot-led sections, bold lead-in lists, translucent-row tables, dark code wells and a sticky "What's included" card at the top right. The section depth follows the supplied Vitals reference: comparison with the built-in tool, process inspector, notification-area view, coding-agent workflows, privacy, "also included", tools replaced, release notes, requirements, installation and grouped FAQs.

All copy is original and limited to what Pulse 0.2 actually does. No reference brand assets, copy or testimonials are used, and no reviews, user counts or prices are invented.

## Content rules

- **Pricing** is not final: the card shows "Price TBC" and **Get Pulse** reveals a notice that purchasing isn't open. Replace both before launch.
- **Task Manager comparison:** keep it fair. Rows where Task Manager is as good or better (live metrics, app grouping, one-click end task, price) are deliberate.
- **Process inspector:** the panel is an HTML illustration with example values, labelled as such. A real inspector screenshot would expose the test machine's user path.
- **Measurements:** the CPU figure in the FAQ comes from the 0.2.0 `tests/Verify-Release.ps1` spot check. Update it when it is re-measured.
- **Roadmap items** are described as ideas, not promises.

## Interactions

- Light/Dark buttons switch between real app screenshots.
- Screenshots enlarge in a native dialog; Escape, Close or a backdrop click dismisses it.
- Copy buttons copy the CLI, MCP and install snippets.

## Assets

`pulse-overview.png`, `pulse-dark.png` and `pulse-flyout.png` are unmodified renders from `../artifacts/release-check-20261118140740/` (Pulse 0.2.0 smoke run). They contain test-machine readings. `pulse.svg` is the app mark; the desktop icon is generated from the same design by `../tools/New-PulseIcon.ps1`.

## Typography

Headings and UI use Inter, served locally from `assets/InterVariable.woff2` under the SIL Open Font License (`assets/Inter-LICENSE.txt`). Reading text uses the platform serif stack (Iowan Old Style, Charter, Sitka Text, Cambria, Georgia), so no font is downloaded. Code uses Cascadia Mono or Consolas.

## Local verification

`node verify.cjs` uses the workspace Playwright installation and Microsoft Edge; neither is a dependency of the page. It checks:

- the screenshot theme switch, the lightbox and Escape;
- the pricing notice and copy-button feedback;
- image alt attributes, a single `h1` and anchor targets;
- page errors, and horizontal overflow at 360, 390, 768, 1024 and 1440 px.

It saves `preview-desktop.png` and `preview-mobile.png`. Those previews and `VALIDATION.txt` are ignored by Git.
