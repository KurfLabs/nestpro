# Desktop interface

The same job can contain sheet and tube parts. Keep the active job, workspace,
selection and next available action visible while the programmer moves between them.
Reserve the most space for the drawing, layout or list being worked on.

## Audit and order of work

| Priority | Where the problem occurs | Risk to the programmer | Design response |
|---|---|---|---|
| 1 | 2D and Tube navigation, quick access and ribbon | Three adjacent kinds of tabs compete. Small icons crowd their hit areas. Some disabled commands lose their explanation. | Separate workspace, screen and tool selection. Give commands consistent focus, pressed, selected, menu and unavailable states. |
| 1 | Settings, machine pages and ERP / MES | Lower pages disappear below the fold. Changing page can carry an unrelated scroll position. Long forms and a single row of filters push actions out of reach. | Keep navigation and feedback visible. Let people find a page by task and jump to deeper sections. Separate connection, work routing and output choices. |
| 1 | Jobs, part and sheet views, Part 3D and Bars | Similar controls and summaries have different emphasis. The list competes with details and empty panes provide little guidance. | Give lists, selected work, previews, inspectors and outcomes consistent visual roles. Keep both kinds of work accessible. |
| 2 | Library, stock, import, database, work orders and review | Flat tool rows, grids and unbounded details make the action or warning hard to locate. | Group commands by task. Bound long content and retain access to row actions at compact sizes. |
| 2 | Confirmation, setup, assistance and recovery | Equal-weight choices obscure the consequence of a click. Information, validation and busy states can look alike. | Use consistent titles, action rows, explicit consequences and text-backed status. Preserve each decision and save boundary. |
| 3 | Regression prevention | A change to a shared control can affect both routes, both themes and compact layouts. | Use shared components and verify actual desktop frames and interactions with demo data. |

## Surface inventory

| Area | Controls and alternate states to check together |
|---|---|
| Shell | Quick access, recent jobs and Library, workspace and screen selection, ribbon tabs, collapsed groups, Options, Feedback, theme, panels, pin, float, hide, docking targets, status and notices |
| Jobs | WIP, Saved, Recent, folder tree, search, refresh, database, right-click actions, drag and move review, sheet and tube summary, products, sheets, list and tile views, labor ticket |
| Sheet nests | Home, Sheet, Technology, Machining, View and Simulation. Include add part, machine, material, gauge, gas, grain, spacing, movement and turn controls, remnant and drop tools, manual cuts, verification, cycles, program, time and export |
| Part | Home, Technology, Machining, View, Simulation, Notes and optional Utilities. Include point capture, measurement, modify, text, lead type and position, cut panel, order and quality menus, compensation, micro-joints, smoothing, resizing, quick rings, playback and unavailable tools |
| Tube | Jobs, Part 3D and Bars. Include new part, profiles, end cuts, feature forms, ordering, unrolled view, full view, playback, stock lengths, allowances, layout, piece list, one part, selected bar, all bars and LT8 review |
| Files and inventory | Drawing import and preview, layers and technology, Library jobs and products, folders, database browsing and table detail, stock shelf and options, new sheet, job sheets and size picker, remnant naming |
| Configuration | Shop, General, Appearance, Shortcuts, Connections, Machines & output, Posts, Nesting, Materials, Folders, ERP / MES, Agents and About. Include backup and restore, PC ownership, updates and rollback, cut order, quality bands, machine files and post switches |
| ERP / MES | Connector enablement, address, token sources and test, operation and equipment mapping, work order ownership, reporting and drawing units, queue, filters, pending work, import selection, job link and send feedback |
| Assistance and recovery | First run, local or shared Library, joining and leaving, machines, programs, backups, finish, unsaved work, concurrent edits, file changes, in-use and takeover questions, release notes, feedback and crash recovery |

## Working with the desktop

Choose the kind of work in the dark bar, then a screen in the row below it.
The underlined tab holds the tools for that screen. The job stays in the top
bar while the selection and the units belong to the work area. Ctrl+F1 gives
the drawing the height of the ribbon. A narrow ribbon shows commands in
groups. The arrows at its ends reveal anything still out of view. A group
can contain another picker. Escape closes one level at a time. In a split
remnant command, click the arrow or right-click the tool to see the options.
Use Space on the arrow to open the same list from the keyboard.

Press **Ctrl+O** to browse for a job file, **Ctrl+S** to save or
**Ctrl+Shift+S** to save as a separate file. The app reads Ctrl and Shift
when you press the key. Releasing them before the next redraw keeps the
same action. Holding the keys sends the command once.

Press **Ctrl+F** to find a reference in the current view. The next search
selects the text of the previous one. A drawing or tube search can open
a matching design. A bar search shows every position of a piece, including
the bar and distance from its end. In Sheet stock, Enter selects a match on
the current shelf so you can check the fit. Applying the sheet takes a
separate action. Use **Inventory** to reach its quantity and priority on a
short display. **Back to list** returns focus to the reference search.

Press **Ctrl+,** to bring Settings to the front. Search by task. For example,
`equipment` goes to **Work stations** in ERP / MES and `quality by size` goes
to the size rules in **Machines & output**. Searching for a supported post
switch such as `B014` also filters the switches. Press Enter to open the
first result. **On this page** lists the sections available for the current
configuration. A marker identifies the destination even when it is too close
to the end to reach the top. Choosing **Post codes** opens the table.
Clearing a search leaves the page open. Escape closes the front picker or
question first. When a window fills the workspace, Tab and Shift+Tab
stay in that window and its child controls. Resize it to uncover the
workspace and its controls join the tab order again. Look for the outline
around the focused control. Moving focus below the visible rows brings
that control into view. You can scroll away to compare another row.

Open a focused list with Space. Use the arrow keys and press Enter or
Space to pick the highlighted row. Escape leaves the value alone. The next
Tab moves to the following field. A material search accepts spaces in the
name and Enter picks the first match.

## Findings and implemented changes

| At the bench | What could go wrong | What to look for now |
|---|---|---|
| Opening a job | Local, shared and recent jobs have different file and stage actions. A long folder name can crowd the controls. | WIP and Saved stay distinct. Right-click a folder, job or product to see actions for that record. Review a group move and its destination. Search and switch list or tile layouts next to the work. |
| Two people saving the same work | Reloading can discard unsaved work. A second job can draw from the same stock. A restore may have removed the original. | The review identifies the record, unsaved changes and the effect of each choice on stock. Cancel or press Escape on a job save question to keep editing. A part missing after a restore keeps its reference so you can leave it in the job, save it again or name a copy. |
| Finding work | A repeated drawing can be hard to locate on a bar. A compact list can hide which row owns a quantity. | Keep references, quantity, placement and pending counts aligned. Find a drawing, tube or position by name. A click on a tray quantity selects the part. A double-click opens it for inspection. |
| Comparing sheet layouts | A layout can run several times. Two material percentages can describe different areas of the sheet. | **Parts** counts the pieces on one sheet. **Sheets** counts repetitions. **Usage** uses the whole sheet or stock remnant. **Excl. remnant** leaves out the material beyond the remnant cut. Point to a heading for its definition. Open the layout from its row. |
| A new order | A blank canvas can look like an empty program ready to write. | Start with a sheet part, a drawing or tube work. A sheet with no layout explains the next action. Opening sheet setup leaves the decision to nest with the programmer. |
| Importing and editing | A preview, row and property inspector can point to different parts after a copy or an undo. A file-name example can look like a read-only preview. | The active part drives the list, drawing and properties. Check the selection after import, copy, removal and undo. Preview layers and technology with the drawing. Drawing options links directly to units and naming. **Use example** changes the pattern. |
| Nesting | Small layouts lose working space to tools and messages. A count without a destination leaves the next problem hard to find. | Fit uses the available drawing area. Collapse the parts tray or reveal a selection in it. Inspect spacing, overhang and verification messages and go to the affected sheet. Keep the sheet, dimensions, units and pointer readout in the status area. Short notices stay with the current job and fade together with their background. |
| Technology | The target can scroll out of view while editing a micro-joint. Bright diagram labels can disappear on a light panel. | Keep the part or whole-job scope above the settings. Use color samples beside size names. Inspect machine limits separately from changes to the selected part. Report overlapping or unreachable size ranges, preserving their current order. |
| Manual machining | Overlapping order numbers and controls in the pick area obscure the target. | Review lead shapes, point choices and cut settings near the drawing. A pick in progress identifies the next action. Finish a sequence explicitly. Order labels seek free space. The ring and inspectors stay inside the work area. |
| Playback and output | A simulation or program can cover the work. A purportedly clear check may only mean a check was skipped. | Sheet playback uses a temporary panel. The program view scrolls across all lines. Verify Machining tracks the checked job, sheets, clearance and plan. Review the reason for a new check after a change. Inspect the checks actually run, affected sheets, destinations and extra machines before export. Expand file names when needed. |
| Part 3D | A playing cut can look like the feature being changed. Changing the window can obscure an unfinished edit. | Blue identifies the selected feature and green follows playback. Switch the model, unrolled view, parts and details while preserving the selection. Camera controls stay with the model. Preserve room for play, pause, stop and the timeline. |
| Bars | The active stock bar and scope of program review can be ambiguous. | Review ordered and pending pieces before nesting. Check stock, trim, tail, gap and the results separately. Select a piece to find its position and a bar to check its contents. Review one part, the selected bar or all bars with the scope visible. |
| Stock and remnants | A filter can hide the item still selected. Decreasing stock to zero can remove an entire record. Another PC may have changed it. | Empty stock offers one first step. **Show everything** clears both search fields and filters while retaining the selected record. Identify a selection outside the filters. When there are no matches, **Show everything** takes priority and the hidden sheet stays available as a secondary action. Separate changing a job from adjusting inventory. Keep count controls still while editing. Sheet reference patterns show a preview. Automatic formatting is available for remnants. When removing the last sheet or an entire record, compare layout use with booked quantities. Recheck the displayed record under the Library write lock. |
| Sheet choice | A hidden stock row or a size too small for the layout can cause a costly selection mistake. | Add a visible stock item or enter a size. Show a material change and how many parts cross the edge before choosing to re-nest or keep the layout. Review remnant names and distinguish saving with and without remnants. |
| Job handoff | Dismissing a question can be confused with saving, taking over or replacing work. | Reviews identify the record, owner or destination and the consequence of each action. Check file changes, use on another PC, takeover, save, overwrite, deletion and recovery independently. |
| Less frequent tasks | Long lists and sparse forms put important actions out of sight. | Setup keeps its steps, choices and actions grouped. The database browser separates connection, job and table views. Feedback identifies attachments. Update, rollback, backup and restore show the current state and next available action. |

## Configuration map

| Page | Decisions that belong together |
|---|---|
| Shop | Library identity and access, administrator PC, joining, other PCs, backups and recovery. Keep the scope of shared changes explicit. |
| General | Part technology, jobs in use, naming and prefix or suffix, smoothing, marking text, sample jobs, database jobs and unavailable commands. |
| Appearance | Choose a theme, scroll speed and interface size. Each mode remembers its own accent. Pick a swatch or enter six hex digits and press Enter or **Apply color**. **Reset color** restores the current mode’s default. The sun and moon override the desktop preference. Choose **Follow system** to restore it. |
| Shortcuts | Search gestures, combinations and actions. Copy the reference for use away from this screen. |
| Connections | Pick the profile to edit and identify the one in use. Review credentials, test, open the database or confirm removal. |
| Machines & output | Identify the active machine separately from the machine being edited. Group process, post, gas, programs folder, post files, quality names, size rules and cut order. Look up switches by code, name or changes made here. |
| Posts | See which machines depend on a post and enable or hide available posts. |
| Nesting | Units, starting gap and margin, movement, snap distance and the clearance outline. A display unit change has a different scope from a post unit change. |
| Materials | Match names, aliases or standards. Inspect one grade, review the list and explicitly save or undo the draft. |
| Folders | Export, Library, auto-refresh and optional installation folders. The Library path is applied when typing is finished. Confirm creating a Library. |
| ERP / MES | Connection, token source and test are distinct from work ownership, work stations, operation and equipment mappings, reporting and drawing units. Changing connection details clears an old test result. |
| Agents | Test local access, select a client by logo and copy its command or configuration. VS Code uses the workspace file `.vscode/mcp.json`. Cursor and Windsurf share the **Other agents** example. |
| About | Identify the build, settings file, active machine, database and update options for the platform. |

For a work order, narrow the waiting list, review its operations and select
the work to import. Material jobs belong to a specific step. The material
switcher stays within that step. Check the job, quantity, due dates and
drawing status before working on a layout. Review what the order system
will receive separately from writing files for a machine.

## Reusable design system

The [theme](../app/src/theme.rs) defines color roles, type and interaction
states. [Desktop components](../app/src/design.rs) own layout, status,
selection and window behavior. [Drawn marks](../app/src/controls.rs)
provide small controls shared by lists, menus and view tools.

| Element | Guideline |
|---|---|
| Type | Use IBM Plex Sans regular for body and controls at 13.5 points, supporting text at 12, semibold for section and page names, and 17 for a principal heading. Reserve 13 point monospace for code, identifiers and program lines. Keep the bundled symbol fallback. |
| Geometry | Start with 12 points of panel padding, 8 between adjacent controls and 4 between related rows. Standard controls are 28 points high and principal actions are 32. Use an 8 point corner radius on panels. Tighter menus and drawing handles have their own hit targets. |
| Color | Use the current theme for the field, panel, card, hover, border, selection and text roles. By default, Light uses orange (`#FF780E`) for selections and actions. Dark uses copper against black and charcoal. Custom accents adjust for contrast. Green indicates a positive result, yellow or amber requires attention and red marks a problem or removal. Pair color with words, a mark or a distinct edge. Preserve geometry and cut-quality colors. |
| Composition | Use `toolbar` or `strip` for related commands, `section` for a named task, `inset` for a smaller group and `actions` for its decisions. Give each area one clear next step. Avoid a separate box around every label. |
| Lists | Start with `search`, `record`, `check_record`, `choice` or `tab`. Use `pick_list` for a single choice or `ChoiceList::show_choices` for a custom list. Make the whole intended row interactive. Keep a separate control for an independent action such as locking stock. Reveal a changed selection once so the operator can still scroll away. Elide a long name by measured width and expose the full text on hover. |
| Tables | Define each `column` with a minimum width, let descriptive columns grow and align numbers to the right. Use `table` for the header, row backgrounds and scrolling. Named columns expose the `ColumnHeader` role. Use `.hint()` to explain the basis of a quantity or percentage without adding an extra tab stop. Provide the selected index and use `reveal` for an external jump. Use `visible_rows` for a list with its own layout. |
| Forms | Use `widgets::value_row` for one editor, `grid_row` or `hrow` for a group. Connect visible labels with `labelled_by` or `label_inputs_by`. Give an editor without a label an `accessible_name`. Use `split_form` or `form_columns` to stack the preview below a narrow form. |
| Menus | Use `command_menu` for a command and `form_popup` if a series of edits should stay open. Use `reference_menu` to find a drawing or position. Use `action_link` for a short link that must stay together. Let a truncated label supply its own tooltip or replace it with a single, more specific explanation. |
| Feedback | Use `badge` for a short state and `message` for a result or recovery path. Put the meaning close to the action. Preserve the reason a disabled action cannot run. Distinguish no data, no matches, no access, a busy task and a failed request. |
| Windows | Use `window` and `window_body` for a task, `short_window` for a compact form like Feedback, and `inspector` for controls beside the work. Use `prompt` for a decision that blocks the workspace, and `removal` for destructive confirmation. Keep the record and the consequence visible. A simple dismiss must leave the data alone. |
| Input | Use the shared workspace, window and Escape checks. A text field, picker, decision or active tool owns its input. Supply keyboard focus, an accessible name and an explanation for custom-painted controls. Check disabled, hovered, pressed, focused, selected and active states. |
| Sizing | Reserve space for commands and the drawing first. Wrap controls, stack label and field, or keep a related record together. Confine horizontal scrolling to wide content. Use actual available space with the current scale. Keep the menu, title and exit reachable. |

### Adding a screen or command

1. Identify the selected record, allowed changes, empty state, success state and recovery path. Use an existing engine operation for a shop action or add one with an agent test. Keep display state local.
2. Choose the smallest suitable component. Name an action by the result. Keep live edits separate from draft and confirmation actions. On Settings pages use a titled card so navigation includes it automatically.
3. Record controls in [the command map](../app/src/engine/ops.rs). The map distinguishes operations, navigation, local human actions and tracked gaps. Multiple controls can use one operation. The map covers recognized keys. Dynamic entries and their keyboard behavior also need direct review.
4. Add a deterministic state to [the desktop review script](../tools/ux-shots.sh). Exercise the actual pointer and keyboard path as well. Check the neighboring workspace because shared components appear in both.

## Reproducing the review

For automated layout and keyboard checks, native image comparisons and the
Windows scaling run, see [Desktop checks](desktop-checks.md). Add the expected
page, selection and controls to [the scene registry](../tools/ui/scenes.tsv)
when adding a case to the capture script.

Run from the project root on Linux with the dependencies for `tools/shot.sh`.
The script uses temporary user and Library paths, demonstration work and
local release data. Captures stay in the ignored `app/shots/interface/` tree.

```sh
tools/ux-shots.sh --list
tools/ux-shots.sh --only erp-passed
tools/ux-shots.sh sheets part tube
tools/ux-shots.sh --dark --narrow settings erp stock
tools/ux-shots.sh --extra-large
tools/check.sh
```

Review the default 1440 × 880 light desktop, 900 × 680 compact dark desktop
and 900 × 600 light desktop at 130%. Compare readable labels and actions,
focus, scroll limits, retained selection, overlays and drawing space.
Inspect a representative full-size image after looking at a group together.
A captured menu proves a layout state. Test navigation, cancellation and
changes to the underlying record separately.

### Review coverage

The redesign review covers 289 named states in eleven groups, giving 850
layouts across three display configurations. Some states
apply only to a particular layout, such as the Tube detail view on a narrow
display. The list of cases in the script is the current inventory.

| Area | Desktop light | Compact dark | 130% light |
|---|---:|---:|---:|
| Jobs, navigation and feedback | 16 | 16 | 16 |
| Sheet nests and output | 43 | 44 | 47 |
| Part, drawing and machining | 43 | 43 | 43 |
| Tube parts and bars | 22 | 25 | 27 |
| Import, Library and database | 17 | 17 | 17 |
| Stock, job sheets and remnants | 21 | 21 | 21 |
| Settings | 56 | 56 | 56 |
| Connector and work orders | 16 | 16 | 16 |
| Setup | 11 | 11 | 11 |
| Conflicts, questions and recovery | 23 | 23 | 23 |
| Updates and rollout | 11 | 11 | 11 |
| **Total** | **279** | **283** | **288** |

The command audit identified 671 distinct keys in the control map. It
covered 162 ribbon commands, nine choices, 28 settings actions and 472
panel or menu controls. Several controls can call the same operation.
The map associates 314 keys with operations, 171 with view changes, 119
with local actions and 67 with open gaps in [the feature list](../FEATURES.md).
The counts describe mapping coverage. A key for a repeated action counts once.
Generated names, individual table cells and every possible job state do not
each have a key. A mapped gap identifies an operation or feature still needed.

The job report exposes ordered quantities in `info` under `work.sheet_pieces`
and `totals.ordered`. Both totals include every sheet part in the order. The
same count appears in the sheet workspace. `cut-tech mode=ranges` includes
`data.warnings` when the specified rows have conflicting limits. The first
matching row still determines quality. UI choices that only change the
current view do not add job fields or alter a saved program.

### Interaction checks

The Linux review inspected the accessibility tree for all 850 layouts.
The 13,783 input instances all had a label or linked name. They include
repeated fields across screens and sizes. The three horizontal text
warnings were for long lines in the scrollable sheet program. The program
walkthrough checks both ends of a line and the last program block.

The keyboard check gave a control focus, pressed Space to open its
choices, used Tab to enter them, dismissed them with Escape, then
pressed Tab again. It checked that the trigger and following control
were visible and that Escape returned focus to the trigger. The cases
cover enabled examples, including folded groups, optional drawing commands,
settings sections, work stations and equipment overrides.

| Keyboard sequences | Desktop light | Compact dark | 130% light | Passed |
|---|---:|---:|---:|---:|
| Ribbon, workspace and Library menus | 234 | 243 | 245 | 722 |
| Panels, nested choices and forms | 193 | 186 | 180 | 559 |
| **Total** | **427** | **429** | **425** | **1,281** |

These are repeated interactions across layouts. The review used a local
test harness for the sweep and native pointer and keyboard walkthroughs
for complete tasks. The capture script recreates the starting layouts.
The following checks describe how to exercise the interactions.

| Start with | Exercise | Verify |
|---|---|---|
| A narrow ribbon | Collapse and restore with Ctrl+F1. Scroll to Output. Open a folded group and its material picker, search and press Escape. | The picker closes first. The group remains usable. No selection or underlying drawing changes. |
| Jobs and Library | Right-click a folder and a product. Cancel moving several jobs and deleting one. | The original folder, job count and selected job remain available. |
| A short drawing view | Open Micro-joints. Scroll to the last size rule. Inspect limits for small parts, then close the popup. Switch tabs. | The target stays visible. The colored samples and names remain distinguishable. Each tab reopens at its own position. |
| A drawing with several holes | Pick a contour for manual order. Choose Finish and undo. | The pick indicator disappears. Undo restores the previous sequence and part properties. |
| Part 3D | Enter a slot distance, resize, inspect the unrolled view and return. Play, pause and stop. | The edit survives. The playing cut and selected feature remain distinguishable. Stop restores the start. |
| A long sheet program | Scroll across to the end of a wide line and down past line 15,000. Return to the beginning of the last line. | Both ends of the program are readable. Copy still includes the entire text. |
| A bar layout | Nest, choose a bar, review its program and press Escape. | Scope and piece positions agree with the layout. Dismissing review writes no program. |
| The connector queue | Open Settings, follow the work station link and dismiss Settings. Switch between two materials on one order. | The queue returns. Selection and sheet data stay with the correct material job. |
| Waiting work on a small display | Use Tab to reach the last operation. Press Space twice. Tab forward and back, then open Settings. | The row toggles. Focus wraps within the queue. Escape dismisses Settings and leaves the queue open. |
| A filtered import | Select two drawings. Edit their reference prefix, follow the naming and unit links, then dismiss Settings. | Both drawings and the preview survive. The resulting parts use the prefix and show as pending. |
| Machine settings | Search for a size rule, move it up and down and inspect both pickers. Open a machine removal review and cancel. | Priority matches row order. The machine remains available. |
| A mixed job file | Nest eight pieces on a sheet. Add twelve 600 mm tube pieces, each with a 30 × 10 mm slot. Nest on 6000 mm bars with 10 mm front trim, 200 mm dead zone, 5 mm gap and separate ends. Save, close and reopen. | Jobs shows one sheet and two bars. The slot remains at 100 mm. Bars shows nine and three pieces with a 3980 mm reusable remnant on the second bar. Switching views leaves the file unchanged. |
| First start on a local PC | Set up a local Library, choose Dark and restart. In both 2D and Tube, tap Ctrl+, then close Settings. Hold Ctrl+F1. | Setup is complete, Dark stays selected, Settings opens at the search field and the ribbon toggles once. |
| A job saved by another programmer | Open the save review. Check the stock impact and press Escape. | Local edits remain unsaved. The other job and its stock bookings stay intact. |
| A part removed by a restore | Inspect the drawing reference. Choose Keep in job only. Repeat with Save it again. | Keeping the part in the job leaves the Library unchanged. Saving it again restores the original reference. |
| One sheet in a disposable Library | Enter material and reference filters, clear them, reduce to zero and cancel. Change the quantity and retry. | Both searches reset. The first cancellation keeps the record. A change from another PC must stop a stale edit. |

The review uses isolated sample data and local simulations on Linux.
The Windows type-check covers compilation of platform-specific code.
Windows runtime behavior, operating system file pickers, live databases,
work-order delivery, real updates and machine operation require their own
environment. Inspecting the accessibility tree checks labels, roles and
focus. A separate screen reader test is needed to evaluate spoken feedback.
