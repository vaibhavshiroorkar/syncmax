# Design language for the Max apps

Syncmax, Readmax and NoteMax are meant to look like one family. This file
writes down the look they share, so each app (and any later sibling) can
build to it. It was taken from the two older apps on 2026-12-16; Syncmax
applies it in [app/lib/src/ui/theme.dart](../app/lib/src/ui/theme.dart).

Labels: V = verified, with the file the value was read from. A = assumed.
U = unknown. Sibling paths are relative to each sibling repo's root:
`readmax/` is the Readmax repo, `notemax/` the NoteMax repo.

## In one paragraph

A monochrome interface: black, white and gray. Color comes only from the
user's content (book covers, a note's own colors), never from the chrome.
The system font. Soft, rounded shapes sized for a thumb. Line icons, and
every toolbar icon carries a word. Surfaces get lighter as they rise in
dark mode. Empty states are one plain sentence. The app icon is a white
monoline letter on a #111111 rounded tile.

## Where the two siblings differ, and the pick

| Topic | Readmax | NoteMax | Pick | Why |
|---|---|---|---|---|
| Accent | None: the accent is the ink color (V, `readmax/src/library/ui/library.css` lines 15-17) | Blue `#2F6FDD` / `#6EA0FF`, user can pick 7 (V, `notemax/apps/app/src/ui/theme.css` line 16, `notemax/apps/app/src/ui/appearance.ts` ACCENTS) | Readmax | Its look is the newer one (0.4.7, 2026-12-12), the user approved it from a mockup (V, `readmax/docs/DECISIONS.md` "monochrome look with sheets"), and it matches the shared black-tile icons |
| Dark grays | Cool near-black, `#0F1012` page (V, library.css line 41) | Neutral `#1B1B1B` page (V, theme.css line 35) | Readmax | Same reason; one dark palette for the family |
| Corner radii | Large: 20 px buttons, 18 px cards, 28 px sheets (V, library.css line 78, mockup) | Small: mostly 6 px and 4 px (V, a count over `notemax/apps/app/src/**/*.css`: 58 rules at 6 px, 35 at 4 px) | Readmax | Syncmax is used on a phone as much as on a PC; NoteMax's small radii suit its dense three-pane editor |
| Icon grid | 24 units, stroke 1.8 (V, `readmax/src/ui/Icon.tsx`) | 16 units, stroke 1.5 (V, `notemax/apps/app/src/ui/Icon.tsx` line 88) | Readmax | Touch-sized; same round caps and joins in both |
| Pressed overlay | Ink at 10% (V, library.css line 14) | Ink at 8% (V, theme.css line 13) | Readmax | Same family, one value |
| Danger red | `#B3261E` / `#F2B8B5` (V, library.css lines 18, 53) | `#C62828` / `#EF6B6B` (V, theme.css lines 15, 42) | Readmax | Same palette as the rest of the pick |

What they already share: a white page, a near-white side surface
(`#F6F6F5` and `#F6F6F4`), the system font, weight 600 for emphasis,
hover at ink 5%, line icons with round caps, a left sidebar on the PC,
plain-sentence empty states, and system bars that take the page color (V,
the files above, `notemax/docs/decisions.md` line 55).

## Color

All values V, from `readmax/src/library/ui/library.css` lines 5-58 (light
is `.lib`, dark is `:root[data-look="dark"] .lib`), unless the row says
otherwise.

| Token | Light | Dark | Use |
|---|---|---|---|
| page | `#FFFFFF` | `#0F1012` | Screen background, app bar, system bars |
| side | `#F6F6F5` | `#16171A` | Sidebar or drawer, the bottom action bar |
| raised | `#FFFFFF` | `#1C1D21` | Dialogs, sheets, menus, outlined buttons, fields |
| fill | `#F1F1EF` | `#202226` | Cards, search field, chips, progress track |
| sheet fill | `#F1F1EF` | `#2E3035` | The track of a segmented control inside a sheet |
| ink | `#121212` | `#ECECEA` | Text, icons, the main button's fill, the current item |
| ink soft | `#5F6166` | `#9B9EA4` | Secondary text, counts, captions, idle icons |
| line | `#E3E3E0` | `#2B2D32` | Borders of buttons and fields, dividers |
| hover | ink at 5% | ink at 6% | Hover overlay (pointer devices only) |
| press | ink at 10% | ink at 12% | Pressed overlay |
| accent soft | ink at 8% | ink at 10% | The current item in a list or sidebar |
| on accent | `#FFFFFF` | `#121212` | Text on an ink-filled button |
| danger | `#B3261E` | `#F2B8B5` | Errors, destructive actions |
| scrim | black at 38% | black at 38% | Behind a drawer or sheet (V, `readmax/design/phone-ui-mockup.html` line 23) |

Rules (V, `readmax/docs/DECISIONS.md` "monochrome look with sheets" and
"library look (0.4.2)"):

- The chrome has no hue. Status is said in words and icons, not color.
  The one exception is danger red, for errors.
- The main action of a screen is filled with ink. Other buttons are
  outlined in line color on raised.
- Light or dark follows the system unless the app's settings pick one
  (V, `readmax/src/App.css` line 7 comment; NoteMax the same, theme.css
  line 1 comment).

## Type

The system font: Roboto on Android, Segoe UI Variable on Windows (V,
library.css line 22: `Roboto, "Segoe UI Variable Text", "Segoe UI",
system-ui, sans-serif`). NoteMax uses `system-ui`, which resolves to the
same fonts (A: Chromium's `system-ui` maps to Segoe UI on Windows and
Roboto on Android; not checked in NoteMax's own build). Serif only inside
content (Readmax's book pages), never in the chrome (V, DECISIONS.md
0.4.7: "Serif headings in the interface read as dated").

Sizes in logical pixels, from the Readmax mockup (V,
`readmax/design/phone-ui-mockup.html`, the line numbers given):

| Role | Size / weight | Source line |
|---|---|---|
| Screen title (app bar) | 22 / 600, letter spacing -0.2 | 96-101 |
| Brand name in the app bar | 18 / 700, letter spacing -0.2 | 381-385 |
| Section title | 16 / 600 | 173-176 |
| Body, field text, search | 15 / 400 | 134 |
| List item, nav item | 15 / 500; current item 600 | 393-394, 405 |
| Main button (FAB) | 15 / 600 | 316-317 |
| Item title in a card | 14 / 600 | 209-210 |
| Chip, small label | 13 / 500 | 155-156 |
| Group label in a list | 13 / 600, ink soft | 407-411 |
| Caption, meta line | 12 / 400, ink soft | 214-215 |

Weights in use are 400, 500, 600 and (brand only) 700 (V, a count over
library.css: 14 rules at 600, 2 at 500, 1 at 700).

## Shape and size

From library.css (V, lines given) and the mockup (V, lines given):

| Thing | Value | Source |
|---|---|---|
| Button | min height 40, padding 7 x 18, radius 20 (a pill), 1 px line border | library.css 73-78 |
| Main button | ink fill, on-accent text, weight 600 | library.css 130-135 |
| Pressed button | shrinks to 97% | library.css 96 |
| Disabled control | 45% opacity | library.css 99-102 |
| Text field | padding 9 x 13, radius 12, 1 px line border, raised fill | library.css 104-110 |
| Search field | height 48, radius 24, fill, no border | library.css 399-407; mockup 124-135 |
| Card | radius 18, fill, no shadow, padding 10 | mockup 188-196 |
| Chip | height 32, radius 16, 1 px line border; on = ink fill | mockup 150-165 |
| Icon button | 48 x 48, round | mockup 102-111 |
| App bar | height 56, no shadow, page color | mockup 89-95 |
| Floating main action | height 56, radius 18 | mockup 304-319 |
| Nav item (sidebar, drawer) | height 52, radius 26, current = accent soft | mockup 386-406 |
| Drawer | width 300, radius 24 on the open edge | mockup 346-357 |
| Bottom sheet | radius 28 at the top, grabber 36 x 4 | mockup 547-560; `readmax/src/ui/sheet.css` 27 |
| Brand mark | 36 x 36 tile, radius 9, `#111111`, white letter. Syncmax shows it only as the app icon, never inside the app (user, 2026-12-17) | mockup 364-380 |
| Progress bar | height 4, radius 2, track fill, bar ink | mockup 221-232 |

Spacing is on a 4 px grid: 4, 8, 12, 16, 24 (V, mockup: page side
padding 16, gaps 8 and 12, section gaps 18-24). On a wide window the
content column stops at 720 px and centers (V, NoteMax's normal page
width, `notemax/apps/app/src/ui/appearance.ts` PAGE_WIDTH).

Shadows only on things that float: dialogs and sheets (V, library.css
line 20, `0 12px 40px` black at 16%; dark at 50%). Cards are flat.

## Icons

Line icons on a 24-unit grid, stroke 1.8, round caps and joins, no fill,
in the current text color (V, `readmax/src/ui/Icon.tsx`). Shown at 20 or
24 px. Readmax's path data is the shared set; a new icon is drawn in the
same style. Syncmax keeps its copies in
[app/lib/src/ui/line_icon.dart](../app/lib/src/ui/line_icon.dart).

Every toolbar, sidebar and bottom-bar icon carries a text label; a bare
icon button needs a tooltip and a screen-reader label (V,
`readmax/docs/DECISIONS.md`: "Every sidebar and toolbar icon carries a
text label", from a Libby usability test where people misread bare
icons).

## Navigation pattern

- **PC:** a left sidebar with labeled items, the content beside it (V,
  Readmax library.css line 30, `16rem` column; NoteMax `app.css`, 260 px).
- **Phone:** the same sections in a drawer behind a menu button in the app
  bar. No edge swipe to open it: Android's gesture Back owns the left edge
  (V, `readmax/docs/DECISIONS.md`, "No edge swipe").
- **Tools live in bottom sheets**, one per job, one open at a time; on a
  wide screen the sheet floats as a card (V, DECISIONS.md 0.4.7).
- **Android Back closes the newest layer** (sheet, drawer, page) before
  it leaves the app (V, DECISIONS.md 0.4.7).
- **Hover styles only on devices that hover** (V, DECISIONS.md 0.4.7).

Syncmax today has one screen (the folders) and pages pushed from it: two
pairing pages, and each folder's History and Conflicts (D23). Those are
pages of one folder, not sections, so there is still no sidebar or
drawer. It takes the pattern when it grows a second section (PENDING, UI
follow-ups).

The Files page on a PC has a folder tree in that place (D55): 260 px wide,
side color, a line on its right. Its rows are 36 high, not 52, since a tree
is long. The current one is a pill in accent soft, weight 600. Rows ease in
and out as a folder opens and closes.

The History page's filter is the family's search field (48 high, pill
radius `Radii.search`, fill, no border). Its icons `info`, `search`,
`file` and `close` are Readmax's (V, `readmax/src/ui/Icon.tsx` lines
18-30); `history` and `copies` are drawn here in the same style.

## Empty states and messages

- An empty list shows one short sentence in ink soft, saying what to do.
  No illustration (V, `readmax/src/library/ui/BookViews.tsx` lines 77-85,
  "No books yet." in `.hint`; `notemax/apps/app/src/ui/ui.css` `.empty`,
  muted 13 px).
- Errors are a sentence in danger red (V, NoteMax ui.css `.error`).
  Syncmax shows them in a fill card with a danger icon and text.
- Short confirmations are a floating snack bar, ink fill with page text
  (A: neither sibling has a Flutter snack bar; this is the ink-on-page
  pairing of the main button applied to Material's snack bar).

## Motion

Short and eased: enter 0.28 s `cubic-bezier(0.32, 0.72, 0, 1)`, exit
0.18 s (V, `readmax/src/App.css` lines 31 and 36); sidebars 0.22-0.24 s
`cubic-bezier(0.2, 0, 0, 1)` (V, `notemax/apps/app/src/app/app.css`
lines 61-66). All motion stops under the OS reduce-motion setting (V,
both files). Syncmax keeps Flutter's default page transitions (A: close
enough in length; not measured).

The lengths live in [motion.dart](../app/lib/src/ui/motion.dart) (D45). In a
list an item eases its height, in the grid the others glide. The ring of a
file on its way turns once in 1.6 s and fills over the second until the next
reading.

## How Syncmax maps this to Flutter

One file, [app/lib/src/ui/theme.dart](../app/lib/src/ui/theme.dart),
builds `ThemeData` for light and dark from the tokens above. Screens read
colors from `Theme.of(context)` and the `MaxColors` extension, sizes from
`Space` and `Radii`, and draw icons with `LineIcon`. No screen holds a
color or radius literal, except the white behind the QR code, which a
scanner needs in both themes.

| Token | ColorScheme slot |
|---|---|
| ink | `primary`, `onSurface`, `inverseSurface` |
| on accent (page) | `onPrimary`, `onInverseSurface` |
| page | `surface`, `surfaceContainerLowest` |
| side | `surfaceContainerLow` |
| fill | `surfaceContainer`, `surfaceContainerHigh` |
| sheet fill | `surfaceContainerHighest` |
| ink soft | `onSurfaceVariant` |
| line | `outline`, `outlineVariant` |
| danger | `error` |

Further Flutter choices (A: judged from the screenshots, not from a
sibling file):

- The app bar's title lines up with the content column on a wide window
  (`ColumnAppBar` in `app/lib/src/ui/parts.dart`).
- Text fields keep Material's floating label inside the outline; the
  label is 15 px so it floats at about 11.
- Folder names use 15 / 600 (`titleSmall`), the list-item size, since a
  folder is the main item of Syncmax's one list.
- No ripple: pressed and hovered states are flat overlays, as on the web
  siblings (`NoSplash`).
- The files list (D24) is plain rows with a line between them, not a
  card per file, since a folder can hold thousands: a line icon, the
  name in `titleSmall`, a `bodySmall` line for size, time and device,
  and a chevron (folder) or the three-dot `more` icon (file) at the
  right. Opening something outside the app uses the `external` icon (a
  box with an arrow leaving it).
- A photo or video in that list shows its thumbnail, 40 px with radius 8,
  in place of the icon (D39). As tiles: squares of at most 150 px with
  radius 12 and fill, 12 px apart, with the name and one line of
  `labelSmall` below. A tile without a thumbnail shows the icon of its
  kind at 32 px over the extension. New icons for this, drawn in
  Readmax's style: `video`, `music`, `document`, `archive`, `sort`,
  `grid`, `rows`.
- Picked files (D51): the title bar shows a cross, the count, the size and
  Select all. The actions stand along the bottom, an icon over a
  `labelSmall` name, Delete everywhere in the danger color. A 24 px ring
  takes the place of a row's menu button and fills with a check. A picked
  row or picture gets the `accentSoft` tint, and a tile's picture shrinks
  to 88%.
- A name is asked for in a dialog with one field (D52). A rename selects
  the name without its extension. A refusal shows under the field in the
  danger color, and the dialog stays open.
- Move opens a page with folders only: `folder` icon, name, chevron. One
  button along the bottom names the folder it moves to, and is off where
  the items already are.
- The path above the list is `labelLarge`, soft but for the last part, with
  16 px chevrons between. It is there at the folder's top too, so nothing
  moves from folder to folder (D56).
- A file shown in the app (D40) keeps the page color and the app bar with
  its name and details; Share (`share` icon) and Open in another app
  (`external`) are at the right. A photo fills the rest of the window, and all of
  it once a tap hides the bar.
  On a PC, round previous and next buttons sit at its sides, since a
  mouse does not swipe. Text keeps to the 720 px column. In Markdown,
  headings are 22, 18, 16 and 15 px at weight 600, and code sits on fill
  with radius 12.
- Add files on a phone (D41) is a bottom sheet with one row per source:
  icon, name, and where it leads as the second line.
- A folder's settings (D25) are a bottom sheet from the card's
  Settings button (`sliders` icon), Syncmax's first tool in a sheet.
  The sheet is a list of sections, a `titleSmall` heading each; Auto
  sync comes first, then Network and power, Direction, Ignored files. Material's modal sheet
  stops at 640 px wide on a PC. It stands in for the family's floating
  card (A, no side-by-side comparison).
- The app's Settings (D32) is a page, not a sheet: a `gear` icon in
  the home app bar opens it, next to the folder card's `sliders`. Each
  group is a `SectionTitle` over a card. Destructive actions are text
  buttons in the danger color and ask first; Erase asks twice.
- News that needs no answer, such as a new version (D36), is a `Note`
  above the folders with the `info` icon and its actions below the text.
- A system notification (D37) has the folder's name and what happened as
  its title and one or two plain sentences below. It never asks for
  something the app cannot do. On Android its small icon is the S alone,
  in white.
- A choice of two or three is a segmented control (`ChoiceTrack` in
  `parts.dart`): the options on a sheet-fill pill track, the chosen one
  raised with a line border and 600 weight. Auto sync includes icons.
- V, D27 widget tests. The Direction control uses text labels for
  Two-way, Send only and Receive only. Receive only adds a switch for
  Keep files deleted elsewhere. A one-way card shows the mode and
  counts skipped or unsent paths. The files list marks unsent edits.
  Undo and Make the others match explain which files move to history
  before asking for confirmation.
- V, D28 widget test. Ignored files is a switch, "Skip system files",
  with the junk it covers as its subtitle, then the device's patterns
  one per row with a remove button (`close` icon), then a field to add
  one (`plus` icon) with `node_modules/ or *.tmp` as its hint. A
  `bodySmall` line explains the syntax with examples, and another
  counts what the last scan left out. Patterns use the theme's body
  text, not a monospace face: none ships with the app.
- V, D31 widget tests. History sits above Folder: a `bodySmall` line,
  what this device keeps ("42 versions, 180 MB kept on this device."),
  then two dropdowns, Keep versions for (7, 30, 90 days, 1 year,
  Forever) and Size limit (No limit, 1, 5, 10, 50 GB), then Empty
  history in the danger color. A change that may remove versions, and
  Empty history, ask first. A value set from the CLI joins its list.
- V, D30 widget tests. Folder ends the sheet. Shared with lists names,
  short device IDs and connection status. Offline devices show the last
  contact when known. Rename explains the scope of the label. Remove
  from this device asks for confirmation and says where files stay.
- V, D29 widget tests. Network and power is a `bodySmall` line, then
  one switch per rule with what it waits for as its subtitle: three on
  a phone, two on a PC ("Not on mobile data" only if set). A folder
  waiting for a rule shows the `clock` icon and "Waiting for Wi-Fi"
  (or "an unmetered network", "charging", joined with "and") on its
  card, as other waits do, and the sheet's Auto sync section offers
  Sync now, as for a paused folder. Before the OS answers, the card
  says "Checking network and power".
- A paused folder shows the `pause` icon and "Paused" on its card, and
  Resume (`play` icon) as its first button. "Paused" is kept for the
  user's pause alone. Pause all sits in the app bar: a labeled button
  on a PC, an icon with a tooltip on a phone, where "Sync now" already
  fills the bar.
- Adding a folder on a PC (D26) is a sheet too: the name field, then
  the path the folder will have in `bodySmall` under it, a note card
  (`info` icon) when Documents is in OneDrive or Dropbox, and "Add
  folder" (filled) beside "Choose another folder" (outlined). A phone
  has no sheet: its system picker opens at `Documents/Syncmax`.

Screenshots of every screen, light and dark, at phone and PC size:
`flutter test --update-goldens --dart-define=SHOTS=true
test/screens_test.dart` in `app/` writes them to `app/build/screens/`
(Windows only: it loads fonts from `C:\Windows\Fonts` and the Flutter
SDK).

Material 3's surface tint is turned off (`surfaceTint` transparent), so
raised surfaces keep the exact token colors.
