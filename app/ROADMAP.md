# What the original has that the rebuild doesn't (yet)

Full survey of the original's features: its three ribbons (jobs manager, nesting &
machining, part drawing), the helper programs it ships (DNC links, program importers,
technology tables…) and the behaviour recorded in MECHANICS.md.

**Have** = working in the rebuild · **Part** = a simpler version exists · **Missing**.
Priority: ★★★ needed for real daily laser work · ★★ valuable · ★ niche / other machine types.

The item-by-item to-do list (with IDs, estimates to check, and what agents can't reach yet)
is **`FEATURES.md`** at the top of the repo; keep both in step.

## Repeat sheet parts

**Have** · Part Library in the parts tray and Products. Import drafts, publish a setup, compare drawings and transfer matching picks. Fulcrum imports check the mapped machine, order instructions and actual drawing. The job keeps the version it used. Recent saved jobs can supply quantities. See RP1–RP5 and JOB-116–JOB-118.

## Controls across the workspaces

**Have** — The Hekate logo adapts to the background in setup and the toolbar.
The window, Windows program and installer use the orange monogram on white. A local
`nestpro.ico` or `nestpro.png` can still override the window icon (IC1–IC5).

**Have** — Light defaults to orange and Dark to copper. Settings remembers a separate
accent for each mode on this PC. Choose a swatch or enter a hex color.
Agent logos open the corresponding setup instructions, including the VS Code
workspace example (MECHANICS UX13, AG5).

**Have** — Painted direction and view controls, part settings and placement counts,
live box selection, distinct lead and micro-joint commands, and a labelled lead
position diagram (MECHANICS UX1–UX6). Compact windows keep the screen tabs clear. Settings navigation scrolls separately,
selection spans product and stock rows, and sheet playback sits below the drawing.

**Have** — A common header and ribbon, illustrated command help, searchable
Settings with section links, connector status and order filters, and shared
controls for lists, editing, review and confirmation (MECHANICS UX7–UX11).
The part, sheet, Part 3D and Bars views adapt to the drawing space. Find a
reference from the drawing, stock or bar layout. Compare sheet usage and
pending tube orders in Jobs. Check the scope and validity of machining results
and read size range warnings in the app or through `cut-tech`. Review
prompts identify the affected records, unsaved edits and sheet bookings.
A part missing after a restore keeps its drawing reference for review.
Shared stock counts are checked
against the latest Library record before changes go through.

**Have** — Shared controls and the desktop review suite protect keyboard
access, contrast, active selections and the space available for the drawing
in both workspaces (MECHANICS UX12). The [interface guide](../docs/interface.md)
covers the audit and component choices. The [desktop checks guide](../docs/desktop-checks.md)
explains how to add scenes, reproduce a failure and review a visual change.

## Jobs manager (Home / Manage / Utilities / View)

| Original | Rebuild | Pri |
|---|---|---|
| Job Explorer, Product List, Product view, Sheet list, Sheet View | Have. WIP and Saved share job actions including folder moves, Close and Delete from Library (JX22–JX26). Select sheet parts by mouse or keyboard, remove selected designs or a tube part, and undo in one step (PL1–PL5). | |
| Save jobs to disk / database (New, Connect, Information) | Have — `.snjob` files and the Library (jobs and products on disk, a folder several PCs can share: every change under one write lock, MECHANICS LB1–LB3; `library-check` tests a shared folder from several PCs at once, LB4; a save over someone else's newer save asks first and takes nothing from stock, LB7–LB10; one job folder tree for every PC, with sub-folders, Cut and Paste, JX10–JX15, and one for library parts, each new part filed like its job, JX18–JX20; a Library that can't be reached is said so everywhere, naming its folder, and is never made by itself: a new one is made in Settings after asking, LB11–LB13; with auto-refresh on, the lists and open jobs show other PCs' saves within seconds, LB14–LB16; a job open on another PC is **in use**: held, shown, warned about, Take over, and not deleted, renamed or moved from under it, CU5–CU12; a **shop** is started in the Library's folder, with its admin PC and every PC with its version on Settings → Shop, SH1–SH8; a PC joins it from the first-run screen, Settings → Shop or `setup --join`, after checking it can reach, write and lock the folder, SH9–SH16; an older program never saves over a Library file a newer one wrote: it opens it read-only and says to update this PC, UP5–UP10; the first PC to open the program each day backs the Library up into one zip, kept for the shop's Keep days and copied to a second place, with Back up now, BK1–BK7; the admin PC tries a release on a copy of the shop and rolls it out from the shop folder, and every other PC installs it from there when its program closes, UP15–UP22; it rolls the shop back to the release kept when that release can read the shop's files, and what the release left wrote saves on the shop version again, UP23–UP26; the admin PC restores a backup, keeping the Library as it was first, and other PCs are told, BK8–BK13); Lantek SQL database is read-only (Windows) | |
| First start: setting a PC up for the shop | Have (rebuild's own) — a full-window set-up before the program shows: start a shop, join one or this PC only, the shop folder on the server, machines and where their post files live, each machine's programs folder, backups, and every folder the program keeps (`setupui.rs`, MECHANICS SH17–SH21; agents: `setup`, `app-folders`). Machines are still each PC's own (FEATURES APP-5, APP-6a) | |
| Parts from database, Import parts (DXF/DWG/MEC/IGES/GEO…) | Have — DXF, DWG, Lantek MEC (encrypted too), IGES, PDF, ESSI, DSTV, GEO (`formats/`), picked in an import window with a preview of the drawing (IM10); still missing HPGL, ISO programs, ME10, EPS and others (JOB-26) | |
| Rectangles (quick rectangular parts) | Part — built-in shapes | |
| Sheets stock manager (sizes, quantities, remnants) | Have — Sheet stock window: list/criteria, quantities, priority, locking, create, what the open job uses; nesting takes sheets from stock (best sheet format / combination searches, time limit) | |
| **Materials** and **Consumables** (gas, nozzles) | Part — the shop's own material list, kept in the Library (MECHANICS MA14–MA22; agents: `material` list/add/edit/delete; renaming rewrites no file, and a material in use, or one of the first three, is never deleted), edited on Settings → Materials (add from the 34 standards of the catalogue or blank, edit every value with the standard's shown greyed, delete; Save materials keeps a page's changes together), picked from one Material ▾ everywhere, grouped by kind and filtered as you type, with the stock at the job's thickness beside each (MECHANICS MA23; agents: `material mode=list find=`), each material on a standard, cutting with its standard's machine-file sections until it has a key of its own, and writing LC5 programs and weighing from its own name and code in programs and weight per volume, else its standard's (MECHANICS MA24–MA27); a PC's own list joins the Library's the first time it points at one, a new install starts with the original's starter materials, and a job whose material isn't in the list says so and offers to add it (MECHANICS MA28–MA31); any thickness typed, in mm or inches (MECHANICS TH1); the machine file's material × thickness sections pick leads, joints, joint gap and offer gap/margins (MECHANICS MTL1–MTL12); each job is cut with its own gas (1 Nitrogen … 5 Water), picked on the Sheet tab and shown in the job list, the job summary and the message after programs are written, and the machine's gas in Settings → Machines is a pick from the list; a new job starts with its machine's gas, and a job opened from LC5 programs with the gas they name (MECHANICS GS10–GS18); no nozzle keys | ★★ |
| Machine setup (several machines) | Part — several machines in Settings, each with what it does (laser, plasma, punch…) and its post (library, BLM, CT1); the Sheet tab picks the job's machine from them (MECHANICS MK1); each machine's post is one of the program's posts that are on (Settings → Posts, MECHANICS PO1–PO5) | ★★ |
| Kits From Database, Kit Explorer | Missing | ★★ |
| Quotation (save quote, Quotation Jobs) | Missing | ★★ |
| Element Search (search jobs by type, name, date, status) | Part — simple search | ★ |
| Export / Import nestings, database backup | Part — program + CSV export | ★★ |
| Punches, turrets, multitools, dies, drills | Missing (punch machines) | ★ |
| Flex3D unfolding / bending, 3D importer (SolidWorks, Inventor…) | Missing | ★ |
| Duct parts module, Processes, Parametric editor | Missing (Part — 8 shapes with width/height) | ★ |
| Masterlink / Oseon ERP connectors | Different systems — the rebuild has its own ERP / MES link with a **Fulcrum** connector: Settings → ERP / MES + Jobs → ERP / MES (see below) | |

## Nesting screen — Home tab

| Original | Rebuild | Pri |
|---|---|---|
| Sheets: New, Delete (current / subjob / job), Previous/Next/Go to, Change quantity, Change data, Unblock | Part — a stock sheet or remnant on the current sheet (Sheet stock window), previous/next, clear sheets; Change quantity is **Sheet cycles** (a sheet cut several times, SR1–SR10; Nest all groups equal sheets by itself, SR13); agents also have New / Change / Delete sheet and cycles (`sheet-add`, `sheet-change`, `sheet-delete`, `sheet-cycles`). The sheets a job has (sizes, stock sheets, remnants, drops, each with how many: right-click the job in the Nesting Explorer → Add sheets…, or + Sheet) go on its sheet list, one line each; Nest all nests on them first in the order that wastes least and the *Nest all will use* bar says how many of each it uses. Ticked *Empty in the job*, they are real empty sheets in the job instead (right-click a sheet → Take the parts off / Remove this sheet); Nest all fills the empty ones first and keeps those with parts as they are; *Make the added sheets a sheet count* turns them into the list's count. Identical sheets come out as one cut several times (MECHANICS JS1–JS15, SR23; agents: `sheet-add qty= as_needed=`, `sheet-empty`, `sheet-list` incl. `mode=from_added`, `nest list_order=`) | ★★ |
| Sheet set-up: material, thickness, machine, sheet size, margin and gap | **Have** — the Sheet tab, one grid of named fields; its *Nest on* line says before nesting whether Nest all takes the stock first (with its sheets and remnants for the job) or this size, and why; the size and thickness lists show what's in stock, with counts (agents: `info` → `nest_on`). A size picked in that list, typed, or taken from the Sheet stock window is the one Nest all nests on from then on, the stock's sheets of it first (ST18); *Any size in stock* goes back. Stock from an ERP's inventory missing (STK-20) | ★★ |
| Nesting: Do All (on selected sheets / filling sheets), Active subjob, One Sheet (redo), Delete | Part — Nest all with 5 levels; **Nest sheet** re-nests the current sheet with only its own parts (RN1, also right-click the sheet in the Nesting Explorer); Do All on selected sheets missing | |
| **One Window** (nest only inside a window you draw) | Missing | ★★ |
| **Place** / **Semi-Automatic** (one part at a time) | **Have** — Parts View ghost drop, Enter = auto-place one | |
| Unitary / Grid (part onto a sheet of matching size) | Missing | ★ |
| Collisions, Copy, Move | Have — several parts selected (click, Shift/Ctrl + click, a window dragged right for the parts wholly inside or left for every part it touches, SW1), moved, turned, mirrored and copied together; Alt + arrows move by a step, Ctrl + arrows slide to the next part at the part gap; drags snap and slide (Ctrl + drag copies); Ctrl+C keeps a pattern on the pointer that drops a copy per click from the pieces still to place, asking before extras (HM18–HM21); the quick ring (right-click) has its own tools on a part and on empty sheet (our own addition, MECHANICS QR1–QR6); overlapping parts outlined and warned about at export; turned to any angle by the turn bar, its handle or Ctrl+Q / Ctrl+W by the step (MECHANICS HM14–HM17) | ★★ |
| **Advanced Copy** (arrays of a part), **Place Near**, **Expand**, **Fit** to borders | Part — Compact to left, snap while dropping or dragging, slide to the next part; a selection spreads apart evenly or toward a side and pulls back in (Shift + arrows, Spread group, MECHANICS HM22–HM25) | ★★ |
| **Nesting for common cut** (shared edges) | Missing | ★★ |
| Margins toggle | Have (sheet margin) | |
| Remnants: create (auto / semi-auto), draw edge, exact edge, rotate, reference | Have — nine automatic line shapes, semi-automatic (3 types), saved into stock on save, rotate/flip; reference points and marks missing. Beyond the original: **standard drops** — the leftover cut into the shop's standard sizes, biggest first, with *Drop layouts* to pick another split (MECHANICS SD1–SD8) | ★ |
| Time and cost, Export data | Have | |
| Snap points (end, mid, centre, intersection, tangent…), Distance & Angle, Orthogonal | Missing (the part-gap snap while dragging is in) | ★★ |
| Macros (record) | Missing | ★ |
| **True-shape nesting** (parts interlock by outline) | Have — strip (band) profiles like the original's: parts hook into notches and drop into holes at every level, best method per sheet, on stock sheets and inside a remnant's real outline too (`bands.rs`, `nest::nest_plan`, MECHANICS "True-shape strip nesting"). Quarter turns only; free angles (A014/B058 steps) still missing | ★★ |

## Technology tab (nesting and part drawing)

| Original | Rebuild | Pri |
|---|---|---|
| Lead-in/outs: Automatic, Semi-automatic, Delete, 16 lead types, dynamic, custom, move point, lead-out like lead-in, bisector | Part — automatic leads from the machine's CT1 tables by contour class and quality (types 1–13, laser arc leads on circles aimed at the centre, leads by quality on or off, zones, corner rules, round-hole clipping, collision test; `leads.rs`, MECHANICS AL1–AL13); one lead's free end dragged by hand in the Part view, on one hole or every hole of the same shape, one lead's shape changed by clicking it, its start slid along the edge, a lead added where right-clicked or removed, and Auto / Delete on the holes or the outline alone (MECHANICS LE1–LE12). Optional Smooth joins pairs tangent arcs by cutting process, separately for holes and outlines (LE13–LE14). Full copying of all settings, types 14–16, force placement, dynamic/custom leads missing | ★★ |
| Micro-joints: Automatic, Semi-auto, 6 types, corner lead-in, nano-joints, move point, to geometry | Part — Lantek's automatic count (ceil P/F150, size-class min/max, even), holes too, centred on elements, corner joints straddle corners, joint leads (`joints.rs`, MECHANICS AM1–AM6); lead and joint tables per material × thickness section of the machine file (MTL7); per-class V records, zone modes, nano-joints missing | ★ |
| Loops (2 types), Round angles | Part — loops | ★ |
| Micro-joints on individual features | Have — Joint settings → Features sets a count or spacing per hole or outline and shows the fitted count (TEC-48, AM7–AM8) | |
| **Bridges** (join parts so they cut as one) | Missing | ★★ |
| Standard bevel, 3D bevel | Part — one edge or all round at an angle, wider on the top or the bottom, on an OMAX waterjet's tilting head (agents: `bevel`; MECHANICS BEV1–BEV16); lands (Y, K, X) and other bevel heads missing | ★★ |
| Lead clearance in slots and other holes | Have — generated leads try to leave one kerf of room at the far wall when the machine allows shortening. Applies to the part and every nested copy. | AL20, TEC-47 |
| Cut technology: Marking, No cut, Clean cut, Cutting, Micro-joint, Dynamic, Hatch, Bending lines | Part — the machine's numbered cut qualities per part and by size, shown by the machine's names and colours, each contour's own quality to the LC5, marking texts; each contour Cut / Mark / No cut / Bend line / Leave out, open lines kept at import (agents: `contour-tech`, CS1–CS5); an open line inside the part cut through as a slit, kept when a program is opened (CS9, CO32, BL85); a cut quality per contour set by hand, winning over the size ranges and bands (agents: `contour-tech quality=`, CQ6); the cut technology panel on the part's drawing screen paints contours by click, box or sweep, each shown in its quality's or state's colour on the part and the sheet (CS6, CS7); the same panel in the import preview sets the drawing's layers and contours before the part is made (agents: `import-drawing contours=`, IM11, IM12) | ★★ |
| Texts: Marked, Written, **QR codes**, Templates, Vectorize | Part — marked/note/special texts, curved | ★★ |

## Machining tab

| Original | Rebuild | Pri |
|---|---|---|
| Machine All / Automatic / Regenerate | Have (automatic cut order + program) | |
| Manual contours, two points, between micro-joints, continuous contours | Part — manual contour picking | ★★ |
| **Common-cut / continuous cut**, flying cut in holes | Missing | ★★ |
| Hole destruction (manual, automatic; semi-automatic) | Have — Technology → Shred cutouts: Grid or Cross lines through any cutout's scrap, letters included, by size or picked, cut before the cutout (HD1–HD14; agents: `shred`). Semi-automatic missing (TEC-51) | ★ |
| **Order machining**, change cutting direction, contour ordering | Part — manual order, reverse; a part's own cut order set by hand, kept with the part and its library product (agents: `part-cut-order`, CO3–CO7; every sheet and machine program follows it, CO8–CO10; set and shown on the part screen, Machining → Contours: click, sweep or box, numbers and rapids, CO11–CO13; on the sheet, Manual cutting takes whole parts by click, selection, sweep or box and shows the path. Pick parts sweeps from anywhere on the sheet with live numbering (MM8–MM11); MAC-5); the holes nobody ordered by hand follow the machine's hole order (None, By proximity, By direction, Cut small holes first) where each copy sits on the sheet (CO14, CO15); the sheet order (start corner, columns or rows, zig-zag, zones) and the hole order are seen and changed per machine in Settings → Machines (CO16, CO17, MAC-62) | ★★ |
| Delete instructions (current, by selection, from-to) | Part — undo pick / clear | ★ |
| **Component extraction** (stop, trap, lift; assign boxes) | Missing | ★ |
| Avoid holes already cut (head rapids) | Missing | ★★ |
| Speed rates, CN/system compensation, postprocessor words | Part — the post library (.CFF/.CF1) shapes the G-code, BLM LC5 output (checked against the shop's real program sets: every compared machining feature alike, and 252 of 258 subprograms written back character for character when a set is opened, and micro-joints opened with their contours and written back as they were; the cut-offs and the texts marked on a sheet in one subprogram as the original writes them; MECHANICS BL1–BL96), **OMAX waterjet `.omx` path files** (flat cutting; MECHANICS OX1–OX21, OM1–OM5; 3D bevel files FEATURES MAC-94); **kerf compensation built** (side from the cutting direction, G41/G42 + corrector, system offset path, job toggles; MECHANICS KC1–KC18); **speeds and times from the machine's technology table and time file** (speed and pierce time per material, thickness, gas and quality; accelerations, corners, head times; MECHANICS TT1–TT10, CTM1–CTM16); postprocessor words and the Feed rates dialog missing (FEATURES MAC-1, MAC-13–MAC-27) | ★★ |
| Cycles, pockets, nibbling, punch macros | Missing (punch / milling) | ★ |
| Clamps and work zone, sheet reposition, multihead | Missing | ★ |
| Verify machining, verify unstable contours | Part — Verify Machining with safe distance; unstable contours not yet | ★ |
| Export to another machine when one is busy | Have (the rebuild's own) — each machine its own programs folder; the Export review's *Also write for* writes the same sheets for other machines of the job's process, each checked with its own technology (MECHANICS EXP3–EXP6); a laser job to the waterjet not yet (FEATURES MAC-109) | ★★★ |

## Simulation, View and helpers

| Original | Rebuild | Pri |
|---|---|---|
| **Simulation** (run / step / next tool / reposition / extraction) | Part — the Simulation tab plays the program in the machine's own times (accelerations, corners, pierces, head); 3D view of the sheet's run on a solid plate, with the head leaning on bevels (SM5–SM9); next tool / reposition / extraction not yet | ★ |
| Panels: explorer, viewers, lists, machining window, restore panels | Have (dockable panes) | |
| Zoom all / window / previous / scale, full screen | Part — zoom (only V2's limit, as the original), fit; zoom window and previous on the part screen | ★ |
| Part drawing (Drafting): lines, arcs, circles, slots, polygons, fillets, offset, trim, union/subtract, dimension notes | Part — the Drawing module's tabs, look, Verify Part, measuring, machining check, simulation and resizing holes and contours are in; drafting commands are shown greyed out | ★★ |
| Fitting → Smooth (radii and holes drawn as short lines become arcs), and smoothing on import | Have — Smooth on the Part screen and the import setting; Fitting's other modes missing (FEATURES DRW-25) | ★ |
| Arcs drawn as arcs (the original keeps arcs as arcs) | Have — curves the machine cuts as arcs are drawn round on the part screen, sheet and import preview (DR12); machining previews and agents' pictures still show the stored pieces (FEATURES DRW-37) | |
| **Reports / labels** (`Reports\*.rpt`: sheet lists, part labels, cost lists) | Part — nest report PDF (OUT-15) and CSV report | ★★ |
| **DNC — sending programs to the machine** (one link per control maker) | Missing | ★★ |
| Importing other CAM programs (Amada, Trumpf, Messer…) and other makers' tech tables | Missing | ★ |
| Pallet / suction-cup unloading | Missing | ★ |
| Help files and support | Part — a Feedback button on every screen saves problems, ideas and questions in the Library's Feedback folder, or posts the text as a public GitHub issue; the next start after a crash offers a note (MECHANICS FB1–FB10); agents' `feedback`. No help files | ★★ |

## Agents and scripts (command line + MCP)

| Feature | Rebuild | Pri |
|---|---|---|
| Headless engine shared by the window, CLI and MCP (`src/engine/`) | Have | |
| Connecting an agent from the window (Settings → Agents: copy-paste set-up for Claude Code, Codex and others, one-click Claude Desktop, connection test) | Have (`agentsui.rs`, MECHANICS AG5–AG8) | |
| Operations: job, parts (shapes, DXF + layer roles, library), sheet, nest, place/move/rotate/copy, technology (leads, element leads, leads moved by hand, joints, loops, cut quality, texts), cut order, remnants/cut lines, verify, program, export, sheet stock | Have — 65 operations (`nestpro ops`; `machine-tech` reports the machine-file section for the job; `library-check` is the two-PC test of a shared Library folder; `job-folders` and `part-folders` file Library jobs and parts in folders) | |
| Pictures for the agent (sheet/part PNG or SVG, numbered elements) | Have | |
| Every ribbon command mapped to an operation, test-enforced (`nestpro ops --gui`) | Have | |
| Window notices when an agent changed the open job file: reloads it, or asks when both changed | Have (`filewatch.rs`, once a second) | |
| Each open job keeps its own file (Save no longer writes into the previous job's file) | Have | |
| Lantek import XML (`import-xml`, one job file per material and thickness) and BLM program set back into a job (`import-program`) | Have — same rules as the window (`engine/imports.rs`) | |
| ByStar Fiber laser job (`.bvc`) opened as an editable job, every nest as a sheet cut as often as the nest is run (`import-program`; Open CNC program in the window) | Have — `bvc.rs`, MECHANICS BV1–BV20; what it doesn't carry over is FEATURES JOB-74 | |
| ByStar Fiber laser output (`.bvc` per nest or per job, the original's post and its switches) | Part — a post of its own (Settings → Posts, off until turned on), `bystar.rs`, MECHANICS BV21–BV73, every file read back before it is written; micro-joints, cut-off lines, engraving and point marks written (#127); this app's own switches for the machine maker's CAM form, off by default, and a local comparison with its nests (#128, what still differs: FEATURES MAC-83, MAC-84, MAC-101 onward); slits, the automatic end micro-joint and sheet marks refused (MAC-130), a few post switches left out (FEATURES MAC-74, MAC-88–MAC-93, MAC-99) and the machine proof (#129) to come | ★★ |
| **Work orders for agents**: list the planner's work orders, open one as job files with each part's print, model, drawing, purchase order and notes, and what each drawing layer came in as; the job waits for a programmer's review (no programs, booking or Library save until **Mark as reviewed** in the window); questions for the programmer; `work-order` says what comes next; a left-out layer read back in the part's place; a marking text says what it touches and is made as tall as is clear of holes, never under the shop's smallest (Settings → General → Marking text) | Part — `work-orders`, `work-order-open`, `work-order`, `import-drawing replace=`, `text` (MECHANICS F38, F39, AG9–AG13, IM13, TX1–TX3); `mark-check` reads each sheet's written program back and says whether any mark, bend line or uncut line is under the beam (AG15); a marking text turns with its part (TX4); `work-order-open past=true` and `check-answers answers=` try an agent on work the shop has cut, against the shop's own program (AG16). Missing: a basis per inner contour, the print as pictures, reading the model, one part per purchase order, marking rules, release in one operation (FEATURES AGT-23–AGT-38, JOB-107–JOB-109, TEC-44–TEC-46) | ★★★ |
| **Practice shop and answer sheet**: eight made-up work orders with known right answers to try an agent on, and `check-answers` scoring a job contour by contour (the count that must be zero: a mark or bend line that would be cut) against them or against a job known to be right | Have (MECHANICS AG14); cases from the shop's own past work missing (FEATURES AGT-28) | ★★★ |
| **Part check against the customer's drawing**: a part as the job has it laid over the customer's DXF, line by line: an etch line cut, a cut only etched, an etch or cut missing, something machined the drawing doesn't have, a part turned over; the drawing's roles given by colour, true colour or layer, and anything it can't account for makes it unproven | Part — `check-part` for agents (MECHANICS AG17); no window, no written-program check, no stop on export (FEATURES AGT-40–AGT-49) | ★★ |
| **Ready list**: one answer for this PC (Library, machine and its files, programs folder, order system) and the job (every ordered piece on a sheet, machining, programs read back, review), each line with who fixes it; answers say what is left (`next`); `export` says when its programs aren't the whole order | Part — `ready` for agents (MECHANICS AG18–AG20); no list in the window and no tube work (FEATURES AGT-62) | ★★ |
| A small MCP connection: short tool descriptions, the whole text and step-by-step topics behind `help`, guidance with the rules first, sizes held by tests | Part — MECHANICS AG21; the options' descriptions are still long (FEATURES AGT-58) | ★ |
| Lantek database browser for agents | Missing (`todo:` in GUI_MAP; needs a Lantek SQL Server connection, Windows) | ★ |
| Sheet stock / remnant stock operations | Have — `stock`, `stock-book` (with `refs=` for new remnants' names; changed remnant lines remake unused remnants), `sheet-add`, `sheet-change`, `sheet-delete`, `sheet-empty`, `sheet-list` (the job's own sheets to nest on, JS6–JS8); `nest` takes from stock through the window's code, with the best sheet format / combination searches when the window's options are on (`engine/stockflow.rs`, MECHANICS SA1–SA6, BN6–BN8) | |
| Semi-automatic remnant and rotate/flip remnant sheet for agents | Missing (`todo:` in GUI_MAP) | ★ |
| True-shape nesting, automatic leads and micro-joints for agents | Have — `nest`, `leads` (default type: the machine's tables), `joints` (`every=`, or `contours=` with `count=`, `every=`, delete or reset) run the window's code (`nest::nest_plan`, `engine::TechEdit`, `cnc::plan`); the joint size classes are the machine's (FEATURES TEC-9) | |

## Tube cutting (ADR 0009; FEATURES TUB, MECHANICS TU)

**TUB-286 blocks new LT8 studies and editable BPF copies.** These conversions
can mirror asymmetric parts. The entries below describe their engineering
coverage. Use STEP for editing, native programs for offline drawing review and
saved CAM for LT8 comparisons. TU6 checks the inside of sharp box sections.
MA20 protects materials used by tube parts in open and saved jobs.

| Feature | Rebuild | Pri |
|---|---|---|
| Jobs opens first and shows sheet and tube work together with separate quantities. Tube parts have feature checks, a preview and Open in Part 3D. Sheet commands stay in 2D cutting. Agents see both sets of counts in `info.work` | Have (TU23–TU25, TUB-28). Program history and older list entries remain open (TUB-35, TUB-36) | ★★★ |
| Workspace switcher: 2D cutting · Tube cutting in front of the screen tabs | Have (Tube: Jobs, Bars, Part 3D) | |
| Tube parts in a job on round, square, rectangular and flat oval tube, L angle, U and C channel with wall, bend, root and toe radii, length, quantity and material | Part — typed per part, no section library yet (TUB-2, TUB-3) | ★★★ |
| Signed end tilt, wall correction and both sides of a bevel on a bar | Offline checks in Part 3D, Part ends, Package and Bar. Use `tube-info --end_walls=true` and `tube-lt8 --end_check=true --package_check=require`. Inspect the first missing exit in Path. Independent output and stock qualification remain open (TL476–480, TU829–845, TUB-262–264) | ★★★ |
| Cut flat oval stock across a return and check the bore, supports and draft package | Offline estimate. Part 3D, `tube-add --section=flat-oval`, `tube-step`, `tube-target`, `tube-lt8`. Check against a paired part remains open (TL472–475, TU820–828, TUB-260–261) | ★★★ |
| Check both surfaces of a projected opening and set the two arc joins on a hole | Estimated. Outside and bore checks on untabbed openings. Set angles and up to two extra finish stops in Part 3D, `tube-feature` or `tube-feature-change`. Recover unambiguous dimensions when copying measured finishes (TL300–302, TU292–299). | TUB-152–153 |
| Inspect the full stock outline and detect a conflicting toe or inside radius | Part 3D → Stock properties → Outline edges, `tube-section`, `tube-bpf`, editable copies, strict stock check and new CAM read-back. TL303–306, TU300–304. Other formats still need verification (TUB-154) | ★★★ |
| Check uncut area, gross weight, balance, resting contacts and both radii for tube, angle and channel | Stock properties, `tube-section` and `tube-info`. Compare saved records with `tube-bench --stock_check=true`. Estimates for other section sizes and gross blanks (TL294–299, TU282–291, TUB-150) | ★★★ |
| Check the CAM gauge at each product contact | Path, Compare cuts and `tube-bench --preparation=span-depths`. Compare with stock independently. Half CAM gauge on wrapped marks. TL468–471, TU811–819, TUB-258. | ★★★ |
| Inspect the signed cutting-front angle on saved and new paths | Done for Path, Compare cuts, `tube-bench --front_check=true` and the optional `front-angles` comparison. TL311–315, TU312–319. Further qualifications in TUB-158. | ★★★ |
| Check the order, moves and measurements in both directions | Done for saved lists and the estimated return on new work. Reverse travel and `tube-bench --travel_check=true`. TL307–310, TU305–311. Selection of reverse transfers and machine output remain in TUB-156. | ★★★ |
| Check the current order against saved programs | Jobs → Program status and `program-status` compare selected sheet files, path reviews and LT8 studies. Count each matching bar once. Offline records only. See TUB-35, TUB-256 and TU802–810. | ★★★ |
| Check saved bar counts and new program links | Check bar nest, `tube-bpx --counters=true` and `tube-lt8 --bar=1 --package_check=require`. All 259 original counters and 75 new three-piece layouts agree. External references and physical acceptance remain open (TUB-43, TUB-210). | ★★★ |
| Reopen a complete internal study for each part and start on a bar | Check package, `tube-lt8 --package_check=report` or `require`. New stock, ends, shifts, three indexes, selected settings and four or five outputs. Internal check only (TU590–603, TUB-208). | ★★★ |
| Read the forward CAM for a newly drawn LT8 part or bar a second time | Done for the in-memory check. Check CAM read-back and `tube-lt8 --cam_check=report` or `require`. Additional saved path checks include both travel lists and signed angle limits. TL288–293, TU272–281. Full documents and independent validation remain in TUB-148. | ★★★ |
| Rebuild and check the stored records in a complete paired LT8 part | Done for offline comparison on one configuration. Stored records, `tube-bpf`, `tube-bench --rebuild=true`. TL281–287, TU267–271. New machine packages and other variants remain open in TUB-33 and TUB-146. |
| Inspect an ArTube design and match it to the LT8 target, drawing and stock in a BPF | Partial. Check design, Compare design, `tube-design`, `tube-bpf`, `tube-import-bpf` and `tube-bench` (TL277–280, TU262–266). Single-part 24.1 previews. Exact features and assembly checks remain (TUB-144) | ★★★ |
| Reuse sizes for parts and bar receipts | **Saved sizes** holds the section, material choices, optional weld requirement and usual full bar length. Agents use `tube-sizes`, `tube-size-save`, `tube-size-from-part`, `tube-size-remove` and `size` on add, change or receipt. TUB-2, TUB-11, TUB-284–285. |
| Reuse an LT8 machine, material code and process choices | Settings → Machines and program review have **LT8 presets**. Reopen the checked target for study, cut order and status. The Library holds a link and reviewed choices. The file must remain readable. TUB-1, TUB-280. |
| Recheck the selected tools on an independent stock redraw | Check package shows both the default and selected-tool results. The selected codes must match the recovered options and outputs. Other machine versions and physical assemblies remain open. TUB-175, TUB-282. |
| Automatic flat slot and hole finishes | The last quarter-circle of an axial slot and a hole use the same estimate. Compare the two stations, override them or restore automatic sizing. The broader size band leaves the uncertain transition nominal. See TUB-278. |
| Compare lifts between cuts | Estimate lifts in LT8 review and Program status or `--down_before=estimate`. Review prior openings and compare requests separately for each direction and the new drawing. Retain lifts on angles and channels. Estimated travel matches 43 of 75 fresh output sets with identity aside. See TUB-156 and TUB-276. |
| Inspect signed angles on diagonal marks and shaped round ends | Check the tangent turn of a wrapped line and the whole path through a measured arc. Use `tube-bench --preparation=span-front-angles` to separate remaining differences from program text. TL492–495, TU884–887. |
| See a cut hidden by a leg or flange | View face in Part 3D or `render --tube=1 --feature=3`. Orient the view to the chosen wall, reset the fit and leave the cut and bar order intact. TU881–883. |
| Place a 2D pattern on a leg, web, flange or tube surface | Part 3D → Face DXF, `tube-dxf` and `tube-import-dxf`. Review layer actions, source units, position, rotation, mirror, joins and new features. Check the entire drawing before adding it in one step. More drawing types in TUB-271. TU869–880. |
| Review one STEP solid, choose a stock orientation and add the editable part with its ends and through cuts | Partial. Import STEP, `tube-step` and `tube-import-step` including flat oval, independent box bore bends, rational conics and angles with leg copes or end rounds (TU247–254, TU827–828, TU937–940). Assemblies, broader recognition and shop qualification remain (TUB-15, TUB-135–137) | ★★★ |
| Holes, slots, rectangles and entered contours, with web and overlap checks on the developed surface | Partial. Arbitrary 2D drawings and cutting through two walls in one pass remain (TUB-6) | ★★★ |
| Locate features from the right end on open, box or round sections | Part 3D and `tube-info --points=true` share the outside reference and head line. The bearing can differ from the fixed head angle. |
| Part 3D workbench: the cut list, the inspector, turn, zoom, pan, named views, face names, cut paths, Full view, the faces unrolled under the solid | Part — faces not picked on the solid, nothing drawn on the unrolled faces yet (TUB-4, TUB-5) | ★★★ |
| Manual sequence and feature edits, including equally spaced standard or optional tabs on cut-outs | Partial. Estimated leads, no paired tab examples (TUB-9, TUB-51). Dragging on the views remains open (TUB-27) | ★★★ |
| Revise or copy a part with features located from either end, including a new reference, section, material or quantity | Part 3D and `tube-change` (TL255, TU222–224). One reference end per change | ★★★ |
| The cutting run on Part 3D: play, step by cut, the head on the paths, cut-outs opening, the tube turning under the head and fed in and out by the chuck through a front chuck, the head staying put and tilting (TU21, TU22) | Part — one speed for every part; machine sizes drawn to the head's scale; no collisions (TUB-16, TUB-30, TUB-34) | ★★ |
| Agents: `tube-add`, `tube-label`, `tube-feature`, `tube-feature-change`, `tube-order`, `tube-end`, `tube-end-step`, `tube-info` (with the run), `render tube=… view=front/back/end/unrolled run=…` | Part — saddles, more end shapes and machine delivery to come (TUB-19) | ★★★ |
| Mark individual strokes or centred text in Part 3D. Edit lines and span joins, show lengths separately and inspect each recovered path | Marking spans, `tube-feature` and `tube-feature-change` with `joins` (TU84–89, TU259–261, TL203, TL276). Paired marks on round only (TUB-71, TUB-142) | ★★★ |
| Fixed-head round cuts with lateral offset and bore checks. Verify saved 3D contacts against turned positions | Partial (TU78–TU83, TL201–TL202, TUB-69). No physical qualification | ★★★ |
| End cuts with square, compound, radial and bevel options. Add box or round tongues, notches or measured profiles and follow the shoulders in the solid, developed drawing and cut paths | Partial (TU19, TU20, TU71–TU77, TU90–TU93, TU97–TU104, TL199, TL200, TL204–TL205). Saddles and verified angle limits remain open (TUB-7, TUB-31, TUB-67) | ★★★ |
| LT8 02.01 repost from a selected BPF target. Check five output types, drawing and CAM units, selected part and machine fields, the complete saved option list, cut offsets, scrap reduction and a second stock drawing from dimensions with `tube-bpf` and `tube-bench`. Use `require` to check named cases | Partial (TUB-13, TUB-14, TUB-32, TUB-33, TUB-40, TUB-52, TUB-60). See [coverage and limitations](../docs/lt8-coverage.md) | ★★★ |
| Check original machine and part records, common-cut flag, volume, part centre and pierces before overrides. Count unchecked fields and flag unfamiliar ones on a compact package | Available in Checks, `tube-bpf` and `tube-bench --package=true` (TL234–237, TU190–192). Derived targets and alternate counts need pairs (TUB-108) | ★★★ |
| Angle and channel parts with open toe-to-toe end paths, usable face limits and orientation-aware bar groups | Partial (TUB-22, TUB-39). Paired angle evidence, channel and reflected profiles need more examples | ★★★ |
| Stock outlines, support heights and next high and low points, including tied readings | Isolated profile and support checks (TL124, TL183, TL196, TL208). Channel programs and missing turns still need paired examples (TUB-39, TUB-79) | ★★★ |
| Native LT8 study from a part or bar with `tube-lt8`, separate target and grade, placements and part programs. Trace prepared positions and link each cut to the main program (TU55) | Estimated (TU42–TU44, TU46). Process, path and physical acceptance remain open (TUB-41, TUB-42) | ★★★ |
| Turn an angle or channel with its cuts to another orientation and check LT8 limits | Edit part, Copy part, `tube-change --roll=true` and `tube-info` (TU257–258). Closed stock, seam and machine-side checks remain in TUB-140 | ★★★ |
| Review the stock trim point by point and see how each cutting row was selected | Trim path, Path, `tube-bpf` and `tube-lt8`. Open-stock geometry and row checks, paired face-angle settings still needed (TL272–275, TU255–256, TUB-138) | ★★★ |
| Review rapid-cut grouping, axial lean and actual mode separately from travel into a cut | Offline estimate in the LT8 window, `tube-lt8 --rapid_cut` and `tube-bench --require=rapid-cut`. Paired target still missing (TL152, TL256–259, TU225–227, TUB-123) | ★★★ |
| Review opening leads, speed levels and marking gas. Check reference angles and maxima against the section with `--require=reference-angles` | Defaults are estimates (TL209–TL212, TU116–TU120, TUB-81). No measured axial tilt | ★★★ |
| Request controller kerf on continuous openings, check the posted side and review straight moves | Offline estimate (TU126–TU128, TL213–214). No cut width prediction or paired tabs (TUB-85) | ★★★ |
| Prepare regular openings as edges and arcs with separate finishing spans | Native estimates (TU129–TU132, TL215–TL217). Exact angular subdivisions and stop positions still under review (TUB-87) | ★★★ |
| Check the position, tool and normal on each product contact and compare every cut of one shape | Available in LT8 Checks and `tube-bench --preparation=contacts` or `--cut_check`. Requires equal counts, includes repeats and compares face divisions separately (TL265–266, TU235–238). | ★★★ |
| Review a corrected CAM path and detect double compensation | LT8 Checks and `tube-bpf` identify reported CAM offsets separately from controller sides. Synthetic tests for active offsets. See TL270–271 and TU242–244. | ★★★ |
| Open the first changed contact on the original path | LT8 Compare cuts and `tube-bpf --paths=true` include both full trace point numbers when counts agree. Saved program agreement is separate from fresh cuts (TU245–246). | ★★ |
| Check a separation before the end of an existing part program | Available for selected single end cuts in LT8 Checks and `tube-bpf`. Compare the header, target index, release turn and reduction decision. Generated tests only (TL175, TL267–269, TU239–241). | ★★★ |
| Follow the sloped end around sharp and round box corners with the tool square to the bar | Available in Part 3D and `tube-end --radial`. Fourteen paired cuts have matching point counts with the available process inputs. Spacing is estimated and program differences remain (TL260–264, TU231–234). | ★★★ |
| Keep a short straight run beside each rounded box corner and see the programmed range separately from the drawing length | Available in Part 3D, LT8 study, `tube-end --corner_run`, `tube-info`, `tube-import-bpf`, `tube-lt8` and `tube-bench` (TL241–244, TU199–204). Partial turns still need more comparisons. | ★★★ |
| Preserve the shoulders, tip contact and measured slopes on sharp box profiles | Keep measured run breaks at tips and straight returns. All 57 measured profiles match with the available inputs. Further checks in TUB-118 and TUB-223 (TL250–253, TL427–428, TU214–217, TU677–683). | ★★★ |
| Start or finish a stepped end inside a rounded corner | Part 3D, `tube-end --start_at`, `tube-info`, `tube-import-bpf --end_readings=true` and the LT8 review. Check independently saved positions and other radii (TUB-225). | ★★★ |
| Follow the same pivot at the entry, on the flat and on the bend | Part 3D and LT8 review for square and stepped box ends. Tight radii checked against geometry, original product examples needed (TUB-227). | ★★★ |
| Keep a longitudinal weld away from cuts | Part 3D, `tube-clearance`, `tube-info` and bar planning. Set or find a position, check gaps, separate conflicting bars and print the setup. BPX shows alignment separately. Actual weld detection and alignment still need checks (TL322–323, TU337–346, TUB-165). | ★★★ |
| Audit the correction on each LT8 cut | Cut shifts, `tube-bpf`, `tube-bench --require=cut-roles`. Check saved roles, applied corrections and the source nest. Independent shifted output pairs are still needed (TL324–329, TU347–352, TUB-167). | ★★★ |
| Rebuild the initial LT8 cut shifts | Cut shifts and `tube-bench --require=rebuilt-offsets`. All 77 complete straight metric bodies match. Other table forms remain inputs (TU581–589, TUB-206). | ★★ |
| Check the web on both walls | Part 3D, tube-clearance and tube-info check the closest openings on both surfaces, including the heels of angle and channel. TUB-26, TUB-164. |
| Keep measured breaks at curved shoulders and short initial intervals on a flat | Copy end positions on measured box profiles. Review divisions and contact order with `tube-bench`. More examples needed (TUB-231). | ★★ |
| Add one or two extra finishing positions to flat holes and slots | Part 3D, `tube-feature`, `tube-feature-change --finish_stops`, `tube-info` and `tube-import-bpf --finishes=true`. Separate slot caps only. TUB-229. | ★★ |
| Locate the entry and finish on a drawn window, including across both channel heels | Part 3D, `tube-feature`, `tube-feature-change`, `tube-info --points=true` and `tube-import-bpf --finishes=true`. All 12 paired box windows reproduce the cut block with measured choices. Open sections and small turns still need original comparisons. TL439–444, TU713–727, TUB-233. | ★★★ |
| Keep short returns on a narrow rectangular opening | Part 3D, `tube-import-bpf --finishes=true`, `tube-info` and `tube-feature-change --clear_rectangle_reading=true`. All 80 flat rectangles matched with measured choices. Other widths and stock need checks (TUB-221). | ★★ |
| Measure spacing on a projected circle | Copy measured finishing spans and inspect the stations in Cuts and `tube-info`. Clear them separately in Part 3D or with `tube-feature-change --clear_arc_spacing=true`. All 296 measured blocks agree on complete drawings. Short runs and an extra first interval also reproduce 243 projected hole blocks on separate repair proposals. Check independent holes (TUB-214, TUB-236, TUB-246). TL416–417, TL448, TL460–462, TU631–639, TU737–739, TU762–766. |
| Set a finish on each wrapped rectangle | Part 3D, `tube-feature`, `tube-feature-change`, `tube-import-bpf --finishes=true`, `tube-info` and Compare cuts. Copy the grid directions and entry offset or clear them separately. Check automatic spacing on additional sizes (TUB-235). TL445–447, TU728–736. |
| Set closing distances on projected slots | Part 3D, tube-feature, tube-feature-change, tube-info and the LT8 study follow the outer wall and check the bore. Copy a supported wall guide with measured finishes. Clear guide or `tube-feature-change --clear_projection_reading=true` restores the nominal wall. Four measured blocks match at one size. Front angles and other sizes need work. TUB-162, TUB-163, TUB-204, TUB-205. |
| Trace interior restarts on the main and trim programs | Done for Path, Trim path, Compare cuts and `tube-bench --restart_check=true`. Exact source point, active row, anchor, selection, left limit and printed line. All 11,531 restart marks and all 9,811 paired intermediate directions agree with measured choices. TUB-120, TUB-160, TUB-161. |
| Compare restart marks and side directions in Checks and `tube-bench --preparation=restart-sides` | Available on complete studies (TL254, TU218–221). Check missing pairs and untested entries (TUB-120) | ★★★ |
| Check the local cutting angle beside a chamfered leg | Measured guide in Part 3D and the LT8 study. Confirmed on both cuts of one L. Channels and the underlying curve need independent checks (TUB-242) | ★★★ |
| Follow the inside and outside of a sharp heel and keep the extra turn by a coped leg | Estimated in the LT8 study and agent operations (TL245–248, TU205–208, TU399). All four paired angle end blocks agree. Additional sections, rolled toes and other root sizes need confirmation (TUB-114) | ★★★ |
| Edit the closing distances of a flat opening or a projected hole, choose a hole diameter join, copy measurements and compare the regenerated cuts | Available in Part 3D, Copy to job, Checks, `tube-feature`, `tube-feature-change`, `tube-info`, `tube-import-bpf --finishes=true` and `tube-bench` (TL230–233, TL238–240, TU177–189, TU193–198). Automatic settings and projection spacing remain estimates under TUB-106 and TUB-110 | ★★★ |
| Measure through the section along the tool direction, check for a further wall and compare with saved depths | Estimated on intact stock in Path, Checks, `tube-info --points=true`, `tube-lt8`, `tube-bpf` and `tube-bench` (TL229, TU170–176). See TUB-103 for limits | ★★★ |
| Propose separate round-end repairs after a strict refusal. Jump to each verified replacement in the main program and keep a history in the job | Available through Review repair, `tube-bpf`, `tube-import-bpf --repair=true`, `tube-info` and `tube-bench --study=with-repairs` (TL228, TL489–491, TU165–169, TU859–868). Local gauges belong to the end readings. Limits estimated, TUB-101 | ★★★ |
| Set each holding tab and add a tangent arc to an opening | Part 3D, `tube-feature`, `tube-feature-change`, `tube-info` and `tube-lt8`. Independent reader checks on open and closed stock. Restart and process qualification remain (TUB-51, TUB-97, TUB-250). | ★★★ |
| Inspect all reconstructed package records when the only blocker is a process notice | **Package** and `tube-lt8 --package_check=report`. A strict check still refuses these cases (TUB-251). | ★★ |
| Sharp box turning samples and straight opening leads by length and angle. Optional measurement and transfer from a BPF. Preview the pierce and approach on the selected opening | Available in Part 3D, Copy to job, `tube-info --points=true`, `tube-feature`, `tube-feature-change`, `tube-import-bpf`, `tube-bench` (TL226–227, TU155–164). See TUB-97 for limits | ★★★ |
| Choose incoming travel for specific programs and cuts and check the posted lift separately | Available in the LT8 study, `tube-lt8` and `tube-bench` (TL221–222, TU144–147). Check clearance separately (TUB-93) | ★★★ |
| Transfer a measured intermediate position on a turning straight lead | Available on projected round holes with two steps in Part 3D and `tube-feature-change`. Other step counts need independent checks (TUB-244) | ★★ |
| Turn from a normal pierce on a projected opening. Place finishing divisions on the shaped end | Available in fresh studies (TL223–225, TU148–154). Lead slopes and intermediate samples need more evidence (TUB-95) | ★★★ |
| Set an entry angle on a hole, slot or rectangle, including a fixed projection. Preserve starts and tab spacing in editable jobs | Available through Part 3D, `tube-feature` and `tube-feature-change` (TL220, TU139–TU143). Automatic selection needs more checks (TUB-91) | ★★★ |
| Choose a closed end start and a setback on an overlapping return. Retain these dimensions in a BPF copy | Available in Part 3D and `tube-end` (TL218–TL219, TU133–TU138). Automatic selection and release need further checks (TUB-89) | ★★★ |
| Set back a free angle leg or either or both channel flanges with a return and an optional chamfer. Edit in End cuts or use `tube-end` | Partial (TL194, TU63–TU66, TUB-7, TUB-63). Paired on one angle | ★★★ |
| Copy an eligible BPF as editable drawing geometry and compare the original points and new paths with `tube-import-bpf` and `tube-bpf` | Partial (TU57–TU59, TU66, TU73, TU77, TU103, TUB-14, TUB-58). Square ends, leg copes, selected radial mitres, box and round steps, measured ends, corner openings, scrap splits and marks | ★★★ |
| Inspect and copy measured heights on wrapped marks, draw a chord start and clear readings in Part 3D or with `tube-feature-change` | Built for closed radial marks (TL423–424, TU661–670, TUB-220). Other projection and marking cases remain in TUB-142 | ★★ |
| Draw a closed contour across a box corner or one or both heels of angle or channel. Add a separate axial waste cut with `tube-split` | Partial (TU105–TU115, TL206–TL207, TU353–TU361, TUB-8, TUB-77, TUB-169). Only sharp box openings paired. Check heel copies separately with `heel-opening` | ★★★ |
| Rebuild every eligible drawing through the native post and measure its prepared product paths with `tube-bench --study=eligible` or `--study=all` | Available for offline geometry review (TU94–TU96). No controller motion comparison (TUB-73) | ★★★ |
| Compare the two prepared programs by travel, entries, transitions, tool directions and exact cut text with `tube-bench --preparation` | Offline review (TU121–TU125). Differences in new CAM remain (TUB-83) | ★★★ |
| Check saved part nesting independently of program text with `tube-bpf` and `tube-bench --nesting=true` | Partial (TU56, TU62, TL189, TL193). 100 saved and 208 generated shaped ends checked. Need paired tilted parts and adjusted orientations (TUB-62, TUB-262) | ★★★ |
| Position the four joins on a flat slot | Part 3D → Set finish → Cap run or `tube-feature` and `tube-feature-change` with `cap_run`. Copy supported measured caps with `finishes` and return to nominal with `clear_cap_reading`. Recheck further profiles in TUB-202. |
| Screen a head against uncut stock during a cut and the approach | Head in saved and new reviews or `tube-bpf` and `tube-lt8` with `head_check`, `head_profile`, `head_margin` and optional `head_approach`. Modelled movement only. Machine clearance and sample qualification in TUB-200, TUB-218. TL385–388, TL421–422, TU513–545, TU652–660. |
| Separate a square part on round stock from a stock trim | Build both product ends and retain optional entry and closing measurements on import. Compare six complete separations and check both walls independently. Other sizes and starts in TUB-212. TL413–415, TU624–630. |
| Compare the signed direction on a wrapped mark across a cyclic join | Path in the two LT8 reviews and `tube-lt8` or `tube-bpf` with `paths=true`. Straight and narrow rectangular strokes only. Smooth lettering remains under TUB-158 and TUB-252. |
| Recover a verified straight chord on a shaped round end | Copy to job and `tube-import-bpf` retain measured span boundaries by default. Check each chord in the part review, Part 3D, `tube-bpf` and `tube-info`. TUB-101 and TUB-254 cover unproven returns. |
| Rebuild measured round tongues and display shoulder returns | Part 3D, `tube-end-step`, `tube-bpf`, `tube-import-bpf`, `tube-info` and `tube-end --clear_readings=true`. All 882 ordered product contact lists, face divisions and cut blocks on 75 complete drawings agree with measured choices. Independent checks in TUB-73, TUB-128, TUB-239. TL449–454, TU740–750. |
| Retain separate end positions at a sharp box join and around radial mitres | Copy to job and `tube-import-bpf` keep compatible readings on each measured end. Check the counts in `tube-info` and Cuts. Clear them in Part 3D or `tube-end`. Other profiles and qualification in TUB-198. TL378–384, TU492–512. |
| Explain a lift and the distance between two prepared cuts | Cut setup → Approach travel and detailed paths in `tube-bpf` and `tube-lt8`. Compare cuts and `tube-bench` flag opposite half turns. Controller movement remains in TUB-196. TL372–377, TU482–491. | ★★★ |
| Read back setup commands before cutting and compare them on a fresh drawing | Cut setup and `setup_check` on main and trim. Compare cuts by setting and supplied inputs in the window or with `tube-bench`. Extra examples and automatic setup in TUB-191 and TUB-194. TL361–366, TU458–475. | ★★★ |
| Keep stock dimensions when recovering sharp flats and retain exact projected entries near a half turn | Available on an editable copy and new LT8 study. Measured setup agrees on all 882 cuts. Automatic process choices remain in TUB-194. TL367–371, TU476–481. | ★★★ |
| Review a proposed sequence for one part with optional LT8 settings | Cut order → Auto order and `tube-order`. Keep marks and split pairs. Optimise travel or rotation. Enforce steady-rest limits on a selected target and review the new main and trim. Whole-bar proposals remain in TUB-189. TL357–360, TU438–457. | ★★★ |
| Estimate the closing spans of a flat circular hole and show its positions in the study and the drawing | Available on the central range of a closing quarter. Explicit spans override the estimate. Other joins and sizes need further comparison under TUB-187 (TL356, TU433–TU437) |
| Review a complete prepared main or trim path and follow the stock turn, command and restart at each event | Available with Play path and `playback` on saved and new LT8 studies. Review timing only. See TUB-99 and TUB-184 (TU423–TU432). |
| Follow a prepared point into its main or trim program. Check movement fields, cycles and conditions | Available in Path and Trim path and through `move_check` on saved and new LT8 studies. See TUB-184 for additional target options (TL351–TL355, TU414–TU422). |
| Repeat a picked feature along a section, around a tube or in pairs on opposing flanges. Choose measured stops and staggered rows | Available with Part 3D Pattern and `tube-pattern` (TU408–TU413). Copies are individually editable. See TUB-182. |
| Review reference folders by profile, target and operation with LT8 coverage or `tube-coverage`. Require distinct examples with `--require=angle:2` and check settings counts | Available for offline use (TU400–TU407). Other configurations and open profiles need independent examples (TUB-180) | ★★★ |
| Check saved program records against whole automatic and measured output sets. Preserve inch drawing labels and inspect differences with Fresh outputs or `--fresh_check` | Available for offline review (TL348, TU386–TU398). New programs still differ on multiple shapes. Source records count separately (TUB-177) | ★★★ |
| Choose nozzle and focal extension codes for part and bar studies, review the head configuration and read both selections back from CAM | Available with `tube-target` and `tube-lt8` (TL345–TL347, TU380–TU385). Other options and head configurations need independent examples (TUB-175) | ★★★ |
| Inspect LT8 settings and orientations with `tube-target`. Check tool rows, activated inputs and trim requirements with `--settings_check=true`. Pin a reviewed settings file with `--expect_settings` | Available for offline review (TL339–TL344, TU372–TU379). One versioned target paired. More machines and configurations needed (TUB-40, TUB-173) | ★★★ |
| Check both ends in a new study, on a BPF, before import or across the reference set with `--end_check=true`. Compare geometry and cutting limits, shared cuts, direction and every stored row. Open either end in Path | Available for supported metric cases, including a separate square start with a shaped separation. Rebuilt all 77 saved end records. Type 5, mixed type 3, fallback and matching common cuts need paired validation (TL330–338, TL481–483, TU362–371, TU846–848, TUB-171, TUB-265) | ★★★ |
| Check saved stock profiles and whole reference sets using `tube-bench --profile=true`, `--package=true` and `--expect` | Paired compact 3.1.6 exchanges only (TU67–TU70, TL195–TL198, TUB-65). Packaging new work remains open (TUB-33) | ★★★ |
| Check saved bar quantities, repeats, positions, gap, gain, rotations and leftovers with `tube-bpx` | Partial (TU47, TUB-43). Completed 4.5.13 layouts only | ★★★ |
| Reverse an eligible part or copy with the cuts and the weld, before any roll. Review the combined face mapping. | Part 3D and `tube-change --reverse=true`. Unequal angle legs trade sizes. Measured settings and repairs have restrictions (TU767–771, TUB-248) | ★★★ |
| Nest from available sizes or counted lots, with reserves, optional reversal, square sharing, nested mitres and a stock reference. `tube-nest --mitres=gap` keeps separate passes on matching slopes. `--mitres=fit` also tries unequal planar slopes. `--mitres=share` allows a common plane. Check gains and positions with `tube-bars` | Partial (TU26–TU28, TU32, TU209–213, TU640–651, TU772–777, TU849–858). `--reverse=true` tries both orientations on matching stock. Other shaped matches and machine qualification remain open (TUB-10, TUB-216, TUB-248) | ★★★ |
| Compare adjacent shaped ends in Bar layout and `tube-lt8 --package_check=report`. Check placed and estimated savings, occupied degrees, tilt and optional trial rotation separately | Partial (TL484–488, TU849–852, TU858). Verify on linked bar and part examples and confirm the treatment of empty sectors (TUB-266) | ★★★ |
| Receive full bars and measured drops, change counts and record use and returns. Agents use `tube-stock`, `tube-receive`, `tube-count`, `tube-issue` | Whole layouts only (TUB-11, TUB-116, TUB-117). Independent of job undo | ★★ |
| Print a selected bar or the whole order with the same program reference, revision, shared starts and forecast drop as the review | Bars → Bar plan PDF or `tube-print` (TUB-18, TU228–230). A4 and US Letter. Offline planning only. | ★★ |
| Nominal paths for one design, one bar or all bars with `tube-program` | Available for offline review (TU29–TU33). Controller package and transfer remain open (TUB-33, TUB-42) | ★★★ |
| Tube technology | Missing (TUB-12) | ★★★ |

## What this means for the next steps

For day-to-day laser work the most valuable gaps are, in order:

1. ~~Saving jobs~~ — done (`.snjob` + Library).
2. ~~Sheet stock and remnants~~ — done (see MECHANICS.md "Sheet stock and remnants").
3. ~~True-shape nesting~~ — done (strip profiles, on stock sheets and inside remnant outlines too); free rotation angles still to do.
4. ~~Speeds per material~~ — done (the machine's technology table and time file; check them against
   the shop's own BLM files, FEATURES MAC-25). Still to do for the post-processor: postprocessor words.
5. **Common cut and bridges**, then **Simulation** and **reports/labels**.

Punching, bevel, duct and 3D unfolding are other products' work and can wait.

## ERP / MES integrations (the rebuild's own; MECHANICS "ERP / MES integrations")

| Feature | Rebuild | Pri |
|---|---|---|
| Integration layer: one `Connector` per system, shared settings page, window and job links | Have (`src/integrations/`, `src/erpui.rs`) | |
| **Fulcrum**: token (DPAPI on Windows), Test connection | Have | |
| Fulcrum: list work waiting to be nested (material + operation groups, search, filters) | Have | |
| Fulcrum: **the planner's work orders** — list them, open a step as a job (one job per material, in the work order's own folder inside Fulcrum's), store the nest on it, every material together (the app makes none) | Have (MECHANICS F18, F22, F23, F35, F36) | |
| Fulcrum: **work stations** — operations and scheduled machines mapped to the app's machines; only their work listed | Have (MECHANICS F20, F21) | |
| Fulcrum: import job operations as a job (cut list, DXF download, units, material, thickness, quantities per order) | Have | |
| Fulcrum: send the nest back (work order, sheets × count, parts per sheet, quantity per job operation, unplaced parts, the nest report PDF) | Have — sent live 2026-12-29; what is left to prove is FEATURES JOB-12 | ★★★ |
| Fulcrum: send from the Programs written message after Export CNC; says when the nest changed since it was sent | Have (MECHANICS F44, F45) | |
| Fulcrum: export the programs and send the nest in one step | Have (MECHANICS F46) | |
| Fulcrum: a work order opens on its sheets, at a sheet size Fulcrum has of the material | Have (MECHANICS F47) — FEATURES JOB-125 is what is left | |
| Fulcrum: a work order, its job and its programs go by its number; Next work order after a send | Have (MECHANICS F48, F49) — FEATURES JOB-128 is what is left | |
| Find a Fulcrum job by number or full name and see its waiting lines and work-order steps | Have (MECHANICS F50) | |
| Fulcrum: jobs missing from the lists for want of a material on their cutting step are named | Have (MECHANICS F43) — FEATURES JOB-121 is left to prove | |
| Fulcrum: sheet stock item matched automatically (material shape + sheet size) | Have (MECHANICS F40) | |
| Fulcrum: report sheets cut / scrap back (completion tracking) | Missing | ★★ |
| Fulcrum: remnants as inventory | Missing (after the sheet stock manager) | ★ |
| Other systems (Masterlink, Oseon, others) | Missing — add a connector | ★ |
