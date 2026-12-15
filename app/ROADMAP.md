# What the original has that the rebuild doesn't (yet)

Full survey of the original's features: its three ribbons (jobs manager, nesting &
machining, part drawing), the helper programs it ships (DNC links, program importers,
technology tables…) and the behaviour recorded in MECHANICS.md.

**Have** = working in the rebuild · **Part** = a simpler version exists · **Missing**.
Priority: ★★★ needed for real daily laser work · ★★ valuable · ★ niche / other machine types.

The item-by-item to-do list (with IDs, estimates to check, and what agents can't reach yet)
is **`FEATURES.md`** at the top of the repo; keep both in step.

## Controls across the workspaces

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
| Job Explorer, Product List, Product view, Sheet list, Sheet View | Have (Jobs screen and WIP / Saved tabs with shared programming stage and folder moves, JX22–JX24). A product row's right-click menu (Open part, Delete product) and Ctrl/Shift+click to delete several at once (MECHANICS PL1–PL3); keyboard picking still missing (JOB-113) | |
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
| **Advanced Copy** (arrays of a part), **Place Near**, **Expand**, **Fit** to borders | Part — Compact to left, snap while dropping or dragging, slide to the next part | ★★ |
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
| Lead-in/outs: Automatic, Semi-automatic, Delete, 16 lead types, dynamic, custom, move point, lead-out like lead-in, bisector | Part — automatic leads from the machine's CT1 tables by contour class and quality (types 1–13, laser arc leads on circles aimed at the centre, leads by quality on or off, zones, corner rules, round-hole clipping, collision test; `leads.rs`, MECHANICS AL1–AL13); one lead's free end dragged by hand in the Part view, on one hole or every hole of the same shape, one lead's shape changed by clicking it, its start slid along the edge, a lead added where right-clicked or removed, and Auto / Delete on the holes or the outline alone (MECHANICS LE1–LE12); types 14–16, force placement, dynamic/custom leads missing | ★★ |
| Micro-joints: Automatic, Semi-auto, 6 types, corner lead-in, nano-joints, move point, to geometry | Part — Lantek's automatic count (ceil P/F150, size-class min/max, even), holes too, centred on elements, corner joints straddle corners, joint leads (`joints.rs`, MECHANICS AM1–AM6); lead and joint tables per material × thickness section of the machine file (MTL7); per-class V records, zone modes, nano-joints missing | ★ |
| Loops (2 types), Round angles | Part — loops | ★ |
| **Bridges** (join parts so they cut as one) | Missing | ★★ |
| Standard bevel, 3D bevel | Missing (bevel heads) | ★ |
| Cut technology: Marking, No cut, Clean cut, Cutting, Micro-joint, Dynamic, Hatch, Bending lines | Part — the machine's numbered cut qualities per part and by size, shown by the machine's names and colours, each contour's own quality to the LC5, marking texts; each contour Cut / Mark / No cut / Bend line / Leave out, open lines kept at import (agents: `contour-tech`, CS1–CS5); an open line inside the part cut through as a slit, kept when a program is opened (CS9, CO32, BL85); a cut quality per contour set by hand, winning over the size ranges and bands (agents: `contour-tech quality=`, CQ6); the cut technology panel on the part's drawing screen paints contours by click, box or sweep, each shown in its quality's or state's colour on the part and the sheet (CS6, CS7); the same panel in the import preview sets the drawing's layers and contours before the part is made (agents: `import-drawing contours=`, IM11, IM12) | ★★ |
| Texts: Marked, Written, **QR codes**, Templates, Vectorize | Part — marked/note/special texts, curved | ★★ |

## Machining tab

| Original | Rebuild | Pri |
|---|---|---|
| Machine All / Automatic / Regenerate | Have (automatic cut order + program) | |
| Manual contours, two points, between micro-joints, continuous contours | Part — manual contour picking | ★★ |
| **Common-cut / continuous cut**, flying cut in holes, hole destruction | Missing | ★★ |
| **Order machining**, change cutting direction, contour ordering | Part — manual order, reverse; a part's own cut order set by hand, kept with the part and its library product (agents: `part-cut-order`, CO3–CO7; every sheet and machine program follows it, CO8–CO10; set and shown on the part screen, Machining → Contours: click, sweep or box, numbers and rapids, CO11–CO13; on the sheet, Manual cutting sweeps or boxes whole parts, MM8, MM9; MAC-5); the holes nobody ordered by hand follow the machine's hole order (None, By proximity, By direction, Cut small holes first) where each copy sits on the sheet (CO14, CO15); the sheet order (start corner, columns or rows, zig-zag, zones) and the hole order are seen and changed per machine in Settings → Machines (CO16, CO17, MAC-62) | ★★ |
| Delete instructions (current, by selection, from-to) | Part — undo pick / clear | ★ |
| **Component extraction** (stop, trap, lift; assign boxes) | Missing | ★ |
| Avoid holes already cut (head rapids) | Missing | ★★ |
| Speed rates, CN/system compensation, postprocessor words | Part — the post library (.CFF/.CF1) shapes the G-code, BLM LC5 output (checked against the shop's real program sets: every compared machining feature alike, and 252 of 258 subprograms written back character for character when a set is opened; the cut-offs and the texts marked on a sheet in one subprogram as the original writes them; MECHANICS BL1–BL95), **OMAX waterjet `.omx` path files** (flat cutting; MECHANICS OX1–OX21, OM1–OM5; 3D bevel files FEATURES MAC-94); **kerf compensation built** (side from the cutting direction, G41/G42 + corrector, system offset path, job toggles; MECHANICS KC1–KC18); **speeds and times from the machine's technology table and time file** (speed and pierce time per material, thickness, gas and quality; accelerations, corners, head times; MECHANICS TT1–TT10, CTM1–CTM16); postprocessor words and the Feed rates dialog missing (FEATURES MAC-1, MAC-13–MAC-27) | ★★ |
| Cycles, pockets, nibbling, punch macros | Missing (punch / milling) | ★ |
| Clamps and work zone, sheet reposition, multihead | Missing | ★ |
| Verify machining, verify unstable contours | Part — Verify Machining with safe distance; unstable contours not yet | ★ |
| Export to another machine when one is busy | Have (the rebuild's own) — each machine its own programs folder; the Export review's *Also write for* writes the same sheets for other machines of the job's process, each checked with its own technology (MECHANICS EXP3–EXP6); a laser job to the waterjet not yet (FEATURES MAC-109) | ★★★ |

## Simulation, View and helpers

| Original | Rebuild | Pri |
|---|---|---|
| **Simulation** (run / step / next tool / reposition / extraction) | Part — the Simulation tab plays the program in the machine's own times (accelerations, corners, pierces, head); next tool / reposition / extraction not yet | ★ |
| Panels: explorer, viewers, lists, machining window, restore panels | Have (dockable panes) | |
| Zoom all / window / previous / scale, full screen | Part — zoom (only V2's limit, as the original), fit; zoom window and previous on the part screen | ★ |
| Part drawing (Drafting): lines, arcs, circles, slots, polygons, fillets, offset, trim, union/subtract, dimension notes | Part — the Drawing module's tabs, look, Verify Part, measuring, machining check and simulation are in; drafting commands are shown greyed out | ★★ |
| Fitting → Smooth (radii and holes drawn as short lines become arcs), and smoothing on import | Have — Smooth on the Part screen and the import setting; Fitting's other modes missing (FEATURES DRW-25) | ★ |
| Arcs drawn as arcs (the original keeps arcs as arcs) | Have — curves the machine cuts as arcs are drawn round on the part screen, sheet and import preview (DR12); machining previews and agents' pictures still show the stored pieces (FEATURES DRW-37) | |
| **Reports / labels** (`Reports\*.rpt`: sheet lists, part labels, cost lists) | Part — CSV report | ★★ |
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
| ByStar Fiber laser output (`.bvc` per nest or per job, the original's post and its switches) | Part — a post of its own (Settings → Posts, off until turned on), `bystar.rs`, MECHANICS BV21–BV73, every file read back before it is written; micro-joints, cut-off lines, engraving and point marks written (#127); this app's own switches for the machine maker's CAM form, off by default, and a local comparison with its nests (#128, what still differs: FEATURES MAC-83, MAC-84, MAC-101 onward); slits, the automatic end micro-joint and sheet marks refused (MAC-130), a few post switches left out (FEATURES MAC-74, MAC-88–MAC-93, MAC-99, MAC-100) and the machine proof (#129) to come | ★★ |
| **Work orders for agents**: list the planner's work orders, open one as job files with each part's print, model, drawing, purchase order and notes, and what each drawing layer came in as; the job waits for a programmer's review (no programs, booking or Library save until **Mark as reviewed** in the window); questions for the programmer; `work-order` says what comes next; a left-out layer read back in the part's place; a marking text says what it touches and is made as tall as is clear of holes, never under the shop's smallest (Settings → General → Marking text) | Part — `work-orders`, `work-order-open`, `work-order`, `import-drawing replace=`, `text` (MECHANICS F38, F39, AG9–AG13, IM13, TX1–TX3); `mark-check` reads each sheet's written program back and says whether any mark, bend line or uncut line is under the beam (AG15); a marking text turns with its part (TX4); `work-order-open past=true` and `check-answers answers=` try an agent on work the shop has cut, against the shop's own program (AG16). Missing: a basis per inner contour, the print as pictures, reading the model, one part per purchase order, marking rules, release in one operation (FEATURES AGT-23–AGT-38, JOB-107–JOB-109, TEC-44–TEC-46) | ★★★ |
| **Practice shop and answer sheet**: eight made-up work orders with known right answers to try an agent on, and `check-answers` scoring a job contour by contour (the count that must be zero: a mark or bend line that would be cut) against them or against a job known to be right | Have (MECHANICS AG14); cases from the shop's own past work missing (FEATURES AGT-28) | ★★★ |
| **Part check against the customer's drawing**: a part as the job has it laid over the customer's DXF, line by line: an etch line cut, a cut only etched, an etch or cut missing, something machined the drawing doesn't have, a part turned over; the drawing's roles given by colour, true colour or layer, and anything it can't account for makes it unproven | Part — `check-part` for agents (MECHANICS AG17); no window, no written-program check, no stop on export (FEATURES AGT-40–AGT-49) | ★★ |
| **Ready list**: one answer for this PC (Library, machine and its files, programs folder, order system) and the job (every ordered piece on a sheet, machining, programs read back, review), each line with who fixes it; answers say what is left (`next`); `export` says when its programs aren't the whole order | Part — `ready` for agents (MECHANICS AG18–AG20); no list in the window and no tube work (FEATURES AGT-62) | ★★ |
| A small MCP connection: short tool descriptions, the whole text and step-by-step topics behind `help`, guidance with the rules first, sizes held by tests | Part — MECHANICS AG21; the options' descriptions are still long (FEATURES AGT-58) | ★ |
| Lantek database browser for agents | Missing (`todo:` in GUI_MAP; needs a Lantek SQL Server connection, Windows) | ★ |
| Sheet stock / remnant stock operations | Have — `stock`, `stock-book` (with `refs=` for new remnants' names; changed remnant lines remake unused remnants), `sheet-add`, `sheet-change`, `sheet-delete`, `sheet-empty`, `sheet-list` (the job's own sheets to nest on, JS6–JS8); `nest` takes from stock through the window's code, with the best sheet format / combination searches when the window's options are on (`engine/stockflow.rs`, MECHANICS SA1–SA6, BN6–BN8) | |
| Semi-automatic remnant and rotate/flip remnant sheet for agents | Missing (`todo:` in GUI_MAP) | ★ |
| True-shape nesting, automatic leads and micro-joints for agents | Have — `nest`, `leads` (default type: the machine's tables), `joints` (`every=`) run the window's code (`nest::nest_plan`, `engine::TechEdit`, `cnc::plan`); the joint size classes are the machine's (FEATURES TEC-9) | |

## Tube cutting (ADR 0009; FEATURES TUB, MECHANICS TU)

| Feature | Rebuild | Pri |
|---|---|---|
| Jobs opens first and shows sheet and tube work together with separate quantities. Tube parts have feature checks, a preview and Open in Part 3D. Sheet commands stay in 2D cutting. Agents see both sets of counts in `info.work` | Have (TU23–TU25, TUB-28). Program status and older list entries remain open (TUB-35, TUB-36) | ★★★ |
| Workspace switcher: 2D cutting · Tube cutting in front of the screen tabs | Have (Tube: Jobs, Bars, Part 3D) | |
| Tube parts in a job: round, square and rectangular tube, wall, corner radius, length, quantity, material | Part — typed per part, no section library yet (TUB-2, TUB-3) | ★★★ |
| Holes, slots and rectangles on faces, checked on the flat, from the ends and for overlaps | Part — no drawn shapes, text or both-wall cuts yet (TUB-6) | ★★★ |
| Part 3D workbench: the cut list, the inspector, turn, zoom, pan, named views, face names, cut paths, Full view, the faces unrolled under the solid | Part — faces not picked on the solid, nothing drawn on the unrolled faces yet (TUB-4, TUB-5) | ★★★ |
| Cut order by hand; a feature's place and sizes changed in place | Part — no automatic order, leads or joints (TUB-9); a part's own sizes can't change yet (TUB-27) | ★★★ |
| The cutting run on Part 3D: play, step by cut, the head on the paths, cut-outs opening, the tube turning under the head and fed in and out by the chuck through a front chuck, the head staying put and tilting (TU21, TU22) | Part — one speed for every part; machine sizes drawn to the head's scale; no collisions (TUB-16, TUB-30, TUB-34) | ★★ |
| Agents: `tube-add`, `tube-feature`, `tube-feature-change`, `tube-order`, `tube-end`, `tube-info` (with the run), `render tube=… view=front/back/unrolled run=…` | Part — saddles, notches and machine delivery to come (TUB-19) | ★★★ |
| End cuts: square, mitres seen from the Top and the Side, bevels for a weld; the head tilted along them in the run, silver or graphite with the light or night view | Part — no saddles or notches yet; the angle limits are guesses (TUB-7, TUB-31) | ★★★ |
| The BLM LT8 main program for a part from the maker's CAD file, the same line for line as the maker's post (77 of 77 shop parts, `tube-bench`) | Part — software 02.01 only; no support table or part file for the machine yet; not yet for parts made here (TUB-13, TUB-14, TUB-32, TUB-33) | ★★★ |
| Bars with several stock lengths, allowances, square end sharing, reusable leftovers and saved layouts. Agents use `tube-nest` and `tube-bars` | Part (TU26–TU28, TU32). Stock counts and mitre pairing remain open (TUB-10, TUB-11) | ★★★ |
| Offline programs for one design, a selected bar or all bars. Review LT8 main programs from separate BPF files. Agents use `tube-program` and `tube-bpf` | Part (TU29–TU31, TU33–TU34). No loadable machine package (TUB-13, TUB-33) | ★★★ |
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
| Fulcrum: send the nest back (work order, sheets × count, parts per sheet, quantity per job operation, unplaced parts) | Have — **not yet tried against the live API** | ★★★ |
| Fulcrum: sheet stock item matched automatically (material shape + sheet size) | Part — item number typed per job | ★★ |
| Fulcrum: report sheets cut / scrap back (completion tracking) | Missing | ★★ |
| Fulcrum: remnants as inventory | Missing (after the sheet stock manager) | ★ |
| Other systems (Masterlink, Oseon, others) | Missing — add a connector | ★ |
