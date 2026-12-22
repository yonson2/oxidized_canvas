# Backoffice review

Review of the Backoffice before the revamp on branch `feat/backoffice-revamp`, and the record of what the revamp changed.

## Method

1. Research: current practice for small admin and moderation tools, from primary sources. Each rule below has its source.
2. Walk-through: the old Backoffice ran locally on a copy of the development data (64 arts, 5 mixes). Each page was captured at 1280 px and at 390 px.
3. Persona review: four independent reviewers. Each one read the templates, the handlers and the screenshots, and sent only GET requests to the local server.
4. The findings were merged and ranked. The revamp then fixed them in rank order.

Severity: **P0** blocks a task or costs money. **P1** is serious friction or fails a WCAG 2.2 AA criterion. **P2** is an annoyance. **P3** is polish.

## Personas

| Persona | Needs |
| --- | --- |
| Owner on a phone | Curates each day on a 390 px phone, with one thumb, on mobile data. Checks new arts, fixes a title, renders a new image, deletes. |
| Power user | Cleans up several hundred arts in one session, on a desktop, with a keyboard. Must not lose the place in the list. |
| Accessibility reviewer | WCAG 2.2 AA. Keyboard only, screen reader, 320 px reflow, reduced motion. |
| Visual designer | Hierarchy, type, consistency, copy, and the relation to the Night Gallery identity (ADR 0003). |

## Ranked findings

| # | Sev | Finding | Found by | Status |
| --- | --- | --- | --- | --- |
| 1 | P0 | The list query loaded each art with its image: 72 MB for one page. The page then made the browser download 24 full images: 54 MB. The dashboard downloaded 11.5 MB. | Phone, Power | Fixed. Lists read a partial model without the image. New thumbnail routes send a 480 px JPEG (about 50 KB). Thumbnails have dimensions and lazy loading. |
| 2 | P0 | Regeneration state was lost. The page subscribed to progress one time, so a reconnect got no events. The server kept no job state. A reload showed "started" and enabled buttons: a second paid job could start. | Phone, Power, A11y | Fixed. The server tracks running jobs and refuses a second one (409). The page subscribes on each connect, and asks a status route every 10 seconds and when the page becomes visible. |
| 3 | P0 | No bulk operations. One delete cost 3 clicks, a scroll and 2 page loads. | Power | Fixed for delete: checkbox on each card, shift-click range, select all on page, sticky bar, confirmation with the count. Bulk regeneration is not done (cost: see open questions). |
| 4 | P1 | The page said "Regeneration started" when the session had ended or the model was not in the pool, because both answers had status 200. | Phone, A11y, Power | Fixed. The script gets JSON with 202, 401, 409 or 422. A plain form post gets the page with the same status. |
| 5 | P1 | Progress and failure were not announced (WCAG 4.1.3). The status was 1,700 px above the button on a phone. | A11y, Phone | Fixed. A `role="status"` region and a `role="alert"` region are in the page from the start, inside the Regenerate section. |
| 6 | P1 | "Start Full Regeneration" replaced title, prompt and image with no confirmation (WCAG 3.3.4). It looked like Delete and was near it. Save and "image only" looked the same. | Phone, A11y, Designer | Fixed. Both regenerations and all deletes ask in a `<dialog>` that names the item and the consequence. Save is the one filled button. Delete is the one red button, in its own section. |
| 7 | P1 | The place in the list was lost. The art page had no link back. Delete went to page 1. Previous and Next used the id, in the opposite direction to the list, and ignored the search. | Phone, Power | Fixed. Detail links carry `q` and `page`. Previous and Next follow the list order inside the search. Back returns to the same page and card. Delete opens the next art. |
| 8 | P1 | An unsaved edit was lost when a regeneration reloaded the page. Save gave no confirmation. A validation error showed the stored values again. | Phone, Power | Fixed. A regeneration does not start while the form has unsaved edits. Save shows "Changes saved." A validation error keeps the edit and marks the field. The browser warns before it leaves unsaved edits. |
| 9 | P1 | Field borders had 1.44:1 contrast (WCAG 1.4.11 needs 3:1). The search field had only a placeholder as its label. | A11y | Fixed. Measured in Chrome: field and button borders 4.45:1, text 6.6:1 or more, placeholder 5.0:1. The search field has a label. |
| 10 | P1 | A missing art returned raw JSON. `?page=abc` returned plain text. | A11y, Power, Phone | Fixed. A missing art or mix shows a "Page not found" page with the navigation. A bad page number shows page 1. Not fixed: a non-numeric id (`/arts/abc`) still returns the framework's plain 400. |
| 11 | P1 | Phone layout: one column, 24 cards were about 13,000 px. The heading row did not wrap. Select labels were cut. | Phone, Designer, A11y | Fixed. Two columns at 390 px, cards with one title line and one meta line. Controls are 44 px high. |
| 12 | P1 | Empty pills for a missing model and a blank row in "Model usage". Wrong copy: "latest four" with two shown, "delete-only management", "responsability", "join rows in `mixarts`", "Page 1 of 0". | Designer | Fixed. |
| 13 | P1 | No keyboard flow. | Power | Fixed. `/` search, `j` `k` or arrows for next and previous, `e` title, Ctrl+Enter save, `r` new image, `d` delete, `?` help. A switch turns the single-key shortcuts off (WCAG 2.1.4). |
| 14 | P1 | The pager had only Previous and Next, at the bottom. | Power | Fixed. Numbered pager with first, last and neighbours, above and below the grid. A page-size option is not done. |
| 15 | P2 | Structure: no `h1` on the dashboard, no `main` on the login page, no skip link, no current-page state in the navigation, no focus style. | A11y, Designer | Fixed. |
| 16 | P2 | Each card was one link around the image, a heading, 140 characters of prompt and pills. The `alt` text repeated the title. | A11y, Designer | Fixed. The thumbnail has `alt=""`. The card shows id, title, date and model. |
| 17 | P2 | The look had no relation to the Night Gallery: navy glass panels, orange and teal, pill buttons, Google Fonts, blur, three borders around the artwork, 27 inline styles. | Designer | Fixed. The Backoffice loads `night-gallery.css` for tokens and fonts, then `backoffice.css`. Sharp frames, one accent, sections divided by rules. |
| 18 | P2 | No empty states. | Designer, A11y | Fixed for no search results, no arts and no mixes. |
| 19 | P2 | The login error was not announced and the field was not marked. | A11y | Fixed. The answer also has status 401. |
| 20 | P2 | The dashboard showed 2 arts below 610 px of counters. | Phone | Fixed in part. 10 latest arts follow one compact row of counters. A "new since yesterday" filter is not done. |
| 21 | P2 | No filters and no sort. | Power | Fixed in part. Each model on the dashboard links to its search. Sort options and an exact id match are not done. |
| 22 | P2 | The session cookie has no `Max-Age`. The login redirect drops the page that was asked for. | Phone | Not done: it changes the security behaviour. See open questions. |
| 23 | P2 | No page shows which arts are in regeneration. | Power | Not done. The detail page shows it. |
| 24 | P3 | Links that open a new tab gave no warning. `color-scheme` was not set. | A11y | Fixed. |

## What must stay (all personas)

- Search is a GET form. Pager links keep the search.
- Image URLs carry the `updated_at` version and a one-year cache.
- Jobs run on the server and continue when the page closes.
- The text under each action says what it replaces. The default model choice is a random draw from the pool.
- Inputs use 16 px text (no zoom on iOS).

## Limits of the revamp

- The set of running jobs is in the memory of one process. With more than one server instance, a second job can start on another instance. A restart forgets running jobs (the jobs stop too).
- When a job fails while the page is closed, the reason is lost. The page says that nothing changed and that the job probably failed.
- Without JavaScript, each form posts with no confirmation step, and the detail page does not refresh by itself.
- Thumbnails are made on each request. The browser keeps them for a year, because the URL has the image version.
- Not checked with a real screen reader. Not checked on a real phone: the phone checks used an emulated 390 px viewport in Chrome.

## Open questions for the owner

1. Session length: add a 30-day `Max-Age` to the session cookie, so the phone stays logged in?
2. Bulk "render new image": wanted? Each selected art starts a paid job.
3. Is one server instance the rule in production? The running-job check needs it.
4. Page size: keep 24, or add 48 and 96?
5. Sort and filters: is the search enough, or add sort by change date and a model filter?
6. Mixes: add bulk delete and Previous / Next there too?

## Research sources

List, detail and context
- Back returns to the previous page "in the state they last saw it". GOV.UK Back link: https://design-system.service.gov.uk/components/back-link/
- Close the socket on `pagehide` and do not use `unload`, to keep the back/forward cache. web.dev: https://web.dev/articles/bfcache

Bulk actions
- Select on the current page; show "N selected" with the actions; confirm destructive bulk actions. Shopify: https://shopify.dev/docs/api/app-home/latest/patterns/compositions/index-table

Keyboard and focus
- Single-key shortcuts need a way to turn them off. WCAG 2.1.4: https://www.w3.org/WAI/WCAG22/Understanding/character-key-shortcuts.html
- Skip link as the first element. GOV.UK: https://design-system.service.gov.uk/components/skip-link/
- Visible focus; a sticky bar must not hide the focused element. WCAG 2.4.7, 2.4.11: https://www.w3.org/WAI/WCAG22/Understanding/focus-visible.html, https://www.w3.org/WAI/WCAG22/Understanding/focus-not-obscured-minimum.html

Long jobs
- Over 10 seconds, show progress text and what happens. NN/g: https://www.nngroup.com/articles/response-times-3-important-limits/, https://www.nngroup.com/articles/progress-indicators/
- Put the empty live region in the first markup; `role="status"` for progress, `role="alert"` for failure; do not move focus. WCAG 4.1.3 and MDN: https://www.w3.org/WAI/WCAG22/Understanding/status-messages.html, https://developer.mozilla.org/en-US/docs/Web/Accessibility/ARIA/Guides/Live_regions
- `aria-disabled` keeps a button in the focus order; the script must block the action. MDN: https://developer.mozilla.org/en-US/docs/Web/Accessibility/ARIA/Reference/Attributes/aria-disabled

Destructive actions
- Confirm only serious actions, state the consequence, label the button with the action. NN/g: https://www.nngroup.com/articles/confirmation-dialog/
- `<dialog>` with `showModal()`; first focus on the least destructive action; label with the visible title. MDN and APG: https://developer.mozilla.org/en-US/docs/Web/HTML/Reference/Elements/dialog, https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/

Forms
- Identify the field in error, in text. WCAG 3.3.1, 3.3.3: https://www.w3.org/WAI/WCAG22/Understanding/error-identification.html
- "Error: " prefix in the title, message at the top and at the field. GOV.UK: https://design-system.service.gov.uk/components/error-summary/
- `autocomplete="current-password"`; do not block password managers. WCAG 3.3.8: https://www.w3.org/WAI/WCAG22/Understanding/accessible-authentication-minimum.html
- `beforeunload` only while there are unsaved edits. MDN: https://developer.mozilla.org/en-US/docs/Web/API/Window/beforeunload_event

Empty and error states
- Say what will show and how. NN/g: https://www.nngroup.com/articles/empty-state-interface-design/
- No results: say so, keep the query, suggest other words. NN/g: https://www.nngroup.com/articles/search-no-results-serp/
- "Page not found" with no jargon. GOV.UK: https://design-system.service.gov.uk/patterns/page-not-found-pages/

Accessibility
- Text 4.5:1, control borders and focus rings 3:1. WCAG 1.4.3, 1.4.11: https://www.w3.org/WAI/WCAG22/Understanding/contrast-minimum.html, https://www.w3.org/WAI/WCAG22/Understanding/non-text-contrast.html
- Targets 24 px minimum; 44 pt on touch. WCAG 2.5.8 and Apple HIG: https://www.w3.org/WAI/WCAG22/Understanding/target-size-minimum.html, https://developer.apple.com/design/human-interface-guidelines/accessibility
- Reflow at 320 px. WCAG 1.4.10: https://www.w3.org/WAI/WCAG22/Understanding/reflow.html
- Reduced motion. MDN: https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/At-rules/@media/prefers-reduced-motion
- Landmarks, headings, `aria-current`. WAI and MDN: https://www.w3.org/WAI/tutorials/page-structure/regions/, https://developer.mozilla.org/en-US/docs/Web/Accessibility/ARIA/Reference/Attributes/aria-current
- New-tab links say so in the link text. WCAG G201: https://www.w3.org/WAI/WCAG22/Techniques/general/G201

Phone
- Keep 4 to 5 destinations visible. NN/g: https://www.nngroup.com/articles/mobile-navigation-patterns/
- Sticky bars use `env(safe-area-inset-bottom)` with `viewport-fit=cover`. MDN: https://developer.mozilla.org/en-US/docs/Web/CSS/Reference/Values/env

Image grids
- `loading="lazy"` below the first viewport; `width` and `height` on each image. web.dev: https://web.dev/articles/browser-level-image-lazy-loading, https://web.dev/articles/optimize-cls
- A thumbnail in a link that also has the title: `alt=""`. WAI: https://www.w3.org/WAI/tutorials/images/functional/

Pagination
- `nav` with a label, `aria-current="page"`, first, last and neighbours, no Previous on page 1, page number in the title. GOV.UK: https://design-system.service.gov.uk/components/pagination/
