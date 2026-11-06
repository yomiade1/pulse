# Pulse marketing page

Open `index.html` in a browser. Static HTML/CSS/JavaScript; no build, external fonts, analytics, trackers or runtime dependencies. Nothing is deployed. Preserve the assets folder alongside the page.

The supplied Campfire reference informs the narrow editorial column, serif introduction, screenshot-led explanation and pricing card. This page uses original Pulse copy and a deep teal background with cream and amber accents. Copy focuses on user tasks and concrete, verified capabilities rather than speculative outcomes.

## Interactions

- Light/Dark buttons switch actual app screenshots; these are saved preview readings, not live measurements.
- Screenshots enlarge in a native dialog. Escape or Close dismisses it.
- FAQ disclosures use native keyboard-accessible controls.
- Get Pulse reveals an explicit pricing-preview message. No payment, downloads or email collection.

## Before launch

Replace `$XX` with approved pricing. Confirm licence terms, update coverage and publisher identity; supply actual purchase, licence, privacy and support destinations. Refresh screenshots and system requirements for the release. No subscription or lifetime-update promise is made. The app is described accurately as an unsigned 0.1.0 Windows 11 x64 preview. Proprietary software; no source-code offer or public repository link appears on the page.

## Assets

Unmodified overview, dark and flyout screenshots are copied from `../artifacts/release-check-20261106014059/`. Screenshots contain test-machine readings and coverage limitations. The page icon is a local SVG. No reference brand assets or copy are bundled.

## Local verification

`node verify.cjs` uses the existing workspace Playwright installation and Microsoft Edge; neither is a shipped site dependency. This workspace-only helper is not required to view or deploy the page. Generated previews and validation output are ignored by Git.

## Typography

Inter is served locally from `assets/InterVariable.woff2` under the SIL Open Font License; see `assets/Inter-LICENSE.txt`. All page text uses Inter with system sans-serif fallbacks. App screenshots retain their original typography. No external font requests are made.
