# Mockups

Clickable mockups of the phase 1 screens. What they show and the questions they raise are in [spec 002](../specs/002-ui-mockups.md).

## Viewing

Open [index.html](index.html) in a browser (double-click it, or drag it into a browser window). It needs no build step and no server. Links in the sidebar switch between screens: Dashboard, Accounts, an account's detail (click any account), Update all, and the list of guesses.

## How it is built

One HTML file with its CSS and JavaScript inline, and no libraries. The charts are drawn as SVG by a small function in the file. It loads one web font from Google Fonts and falls back to the system font when offline.

All numbers are made up and generated from a fixed random seed, so they are the same every time. Amounts are held as whole cents, which is close enough for a mockup. The real app does all money math in `newt-core` with exact decimals, as AGENTS.md requires; none of this file's code carries over.

Nothing is stored. A check-in saved in "Update all" lasts until the page is reloaded.
