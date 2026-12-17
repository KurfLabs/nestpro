# Desktop checks

A programmer should be able to find the same part after resizing the drawing,
return to the selected ERP operation after visiting Settings, and cancel a
change to the last sheet in stock. The desktop checks exercise those tasks
against a disposable Library. They also show what changed on screen.

For layout and component choices, see the [desktop interface guide](interface.md).
For the jobs that run these checks, see the [desktop workflow](../.github/workflows/desktop.yml).

## What runs

| When | Coverage |
|---|---|
| Local `tools/check.sh` | Inventory, new UI coverage, style advice, harness tests and the ordinary Rust tests. Includes the Windows compile check. No display needed. |
| Rust tests on Linux and Windows | The actual shared controls in light and dark themes. Checks names, roles, layout, selected and expanded states, the active marker, focus, hover, press, disabled explanations, errors, long references and cancellation. |
| Pull request | Check the inventory and the diff. For desktop changes, run the 24 [representative views](../tools/ui/cases.py), three more views needed for interactions, the shared controls page and affected areas. Compare each applicable Linux view with the target commit. Exercise ten views on Windows. |
| Nightly, manual run of **Desktop checks**, or release tag | All 289 named views in 850 applicable layouts, three shared control pages, the full keyboard sweep and the Windows checks. A tag waits for these jobs before publishing the installer. Release dry runs do not publish. |

The three Linux jobs use a 1440 × 880 light desktop, a 900 × 680 dark desktop
and a 900 × 600 light desktop at 130%. A folded group may only exist at a
particular size. The registry records those differences. Windows runs the
native app at 1920 × 1200 with 200% scaling. Its smoke test checks the window,
page, selection, controls, scrolling and decoded image. Pixel comparisons
stay on Linux so differences between platforms do not obscure a change.

### What fails

- **Controls.** Normal enabled text needs a contrast ratio of at least 4.5 to 1
  on the tested surfaces. Essential outlines and focus cues need 3 to 1.
  Decorative separators and the colors used to depict cuts are outside this rule.
- **Layout.** The app reports text bounds, clip rectangles, hit areas and
  accessibility nodes. Checks flag unnamed inputs, clipped labels, overlapping
  actions, off-screen windows and small targets. Compact actions need 18 points,
  inline links 15, with less than one point allowed for rounding. Splitter edges
  and small buttons nested inside a larger row have separate hit behavior.
  A hidden action in a scrollable list has to come into view when it receives focus.
- **Input.** The sweep opens live menu and picker triggers with Space, tabs
  into the choices, presses Escape and checks focus on return and after Tab.
  It distinguishes the same label in different parent layers by ID and role.
  It also exercises optional commands, the last action on Settings pages and
  the bottoms of the registered confirmations. The full sweep starts at a
  minimum of 722 ribbon and 559 form sequences across the three Linux layouts.
- **Job state.** A wrong part, material, order, bar, quantity or booking fails
  the interaction even when the image looks reasonable. See the table below.
- **Coverage and capture.** Each native capture must show the expected page,
  selection, popup, labels and text before its pixels are compared. A missing
  scene, lost layout, skipped comparison, stale file, crash, timeout, blank or
  corrupt PNG, wrong viewport or unstable repeat fails the check. The final job
  checks both revisions and matches the completed views and interactions to
  the plan for each display.

| Task | What the check preserves |
|---|---|
| Sheet material | Escape closes the picker, then its folded group. Focus returns to each trigger and the sheet and material stay unchanged. |
| Waiting work | Search for equipment from Settings, tab between reporting units and return. Inches stays selected. The queue keeps its search, order and picked operation. |
| Sheet stock | Cancel removal of the last sheet. Retry after a second writer changes the quantity. The saved record must survive both attempts. |
| Tube part | Edit the slot, resize, inspect the unrolled view, find the second bar and close program review. The edit and correct piece survive and no program is written. |
| Mixed job | Save, reopen and switch workspaces. Keep eight sheet pieces and twelve tube pieces. The bars hold nine and three pieces and the second has a reusable 3980 mm remnant. |
| Conflicting save | Block workspace input while a nested question is open. Escape cancels just that question and preserves changes and bookings. |
| Find and read | Keep the drawing, properties and opening message on the chosen part after a resize. Reach both ends of the wide program text and the last program block. |

### What needs review

Download the relevant `review-desktop`, `review-compact`, `review-xl` or
`review-windows` artifact. Extract the directory and open `index.html` locally.
Start with **Failures** or **Needs review**. Search by scene, page or control.
Select a frame for the full-size image. Pink marks every changed pixel, including
a single changed focus mark. The report includes the bounding rectangle, action
sequence, focused control where available, replay images for tasks and failures,
and a command to reproduce the scene.

A visual change can be an improvement. Explain the reason and the affected
scenes in the pull request. Also review any loss of drawing space or increase
in actions to find a part, reach equipment mapping or find a bar. These
measurements use the target revision's own tasks and drawing bounds. A local
run without a target, a full run or an initial target that lacks measurements
uses the [design reference values](../tools/ui/verify.py).
The current paths take three, four and three actions respectively. A shortcut,
typing a search term and confirming the result each count as one action.

For a visual or task change, check the artifacts before approving. Normally
**Desktop review** needs a GitHub approval on the current head commit from a
repository owner, member or collaborator other than the author. After approval,
re-run the failed **Desktop review** job.

### Solo-maintainer sign-off

If the PR author is the repository's only human collaborator and has admin
access, they can sign off on a branch in the same repository. An outstanding
request for changes blocks this option. The job checks current access on
GitHub. A second human collaborator makes independent review necessary again.

1. Review the reports for the current PR head. The **Desktop review** job
   summary shows the exact command when the solo option is available.
2. Post `/desktop-signoff <full-head-sha>` as the entire text of a new comment
   in the PR conversation. Use the 40-character commit ID from the PR branch.
   A quoted example, a bot comment or the command on another PR cannot count.
3. If **Desktop review** has already failed, re-run just that job. Its summary
   records the commit and the accepted comment ID. To withdraw the sign-off,
   post `/desktop-revoke <full-head-sha>` and re-run the job. Comments alone
   do not trigger a new check.

Both paths require fresh approval after a new commit. Neither can override a
broken task, missing scene, stale report or unstable image.
Repository administrators can make **Desktop review** a required status
check in the branch rules. This workflow does not change those rules.

## Run locally

Use the repository root, Python 3.10 or newer, Bash and the
[normal build dependencies](../README.md#build). The runner uses Python's
standard library. The optional Cargo feature adds the fixture host and image
reader. Normal builds and installers omit them.

```bash
python3 -B -m unittest discover -s tools/ui
python3 -B tools/ui/policy.py --base origin/main
cargo build --locked --profile test --features ui-checks --manifest-path app/Cargo.toml
python3 -B tools/ui/check_binary.py app/target/debug/nestpro
python3 -B tools/ui/desktop.py --profile compact --only erp-waiting \
  --binary app/target/debug/nestpro --headless --out app/shots/queue-check
```

Give each run a **new output directory** under `app/shots/`. Without
`--headless`, use a display large enough for the window and for the resize
steps. On Ubuntu the native run needs `xvfb`, `xauth`, `libxkbcommon-x11-0`,
`libvulkan1` and `mesa-vulkan-drivers` in addition to the build dependencies.
Use `-noreset` so the next process can connect even when the last window
has just closed. This command runs the full large-text profile.

```bash
icds=(/usr/share/vulkan/icd.d/lvp_icd*.json)
export VK_DRIVER_FILES="${icds[0]}" WGPU_BACKEND=vulkan LP_NUM_THREADS=2
xvfb-run -a -s '-screen 0 2200x1400x24 -nolisten tcp -noreset' \
  python3 -B tools/ui/desktop.py --profile xl --full \
  --binary app/target/debug/nestpro --out app/shots/large-text
```

Use `--profile desktop` or `--profile compact` for the other layouts.
Omit `--full` for the sample. Use `--only tube-part` to reproduce one result.
On Windows use Git for Windows and run the following in PowerShell after
the same Cargo build.

```powershell
python -B tools/ui/desktop.py --profile windows --binary app/target/debug/nestpro.exe --jobs 1 --out app/shots/windows-smoke
```

For a local pull request comparison, put a clean copy of the target commit
in a separate directory and build its desktop binary there. Use the same
Cargo command for both revisions. The initial target from before the
`ui-checks` feature builds without `--features ui-checks`. With the target
in `../reference`, run the following on the same Linux display as above.

```bash
base=$(git -C ../reference rev-parse HEAD)
python3 -B tools/ui/policy.py --base "$base" --out app/shots/plan.json
xvfb-run -a -s '-screen 0 2200x1400x24 -nolisten tcp -noreset' \
  python3 -B tools/ui/desktop.py --profile desktop --plan app/shots/plan.json \
  --revision "$base" --reference ../reference --before ../reference/app/target/debug/nestpro \
  --binary app/target/debug/nestpro --out app/shots/desktop-comparison
```

## Add or change a screen

1. Add a synthetic case to [ux-shots.sh](../tools/ux-shots.sh). Run
   `tools/ux-shots.sh --cases --only YOUR-SCENE` to inspect the arguments.
   Both the gallery and the input tests use this list. Keep existing names
   and applicable layouts so a review can compare the same state.
2. Add the matching tab-separated row to [scenes.tsv](../tools/ui/scenes.tsv).
   Use `d`, `c`, `x` for desktop, compact and large text in that order. Give the
   expected view, popup flag, space-separated selection tags or `-`, and
   landmarks separated by `|`. Prefix visible control names with `=`, selected
   controls with `+`, expanded controls with `@`, exact drawn text with `~`
   and a distinctive text fragment with `*`. Check a specific label or state
   that would be absent on the wrong screen.
3. Put a comment such as `// ui-check tube-part` immediately above or inside
   a new screen, dialog or custom control. For a new editing path include the
   interaction test, for example `// ui-check tube-part edit_slot`. Add or
   extend that Rust test in the same change. It must drive input and check its
   effect. A registered [desktop flow](../app/src/ui_checks/flows.rs) can also
   supply the test. Register new flows in [verify.py](../tools/ui/verify.py).
   Update the command map for any new controls.
4. Review [policy.py](../tools/ui/policy.py) when adding a UI module, command
   family or constructor. It looks for common Rust construction and editing
   patterns in changed functions. Reviewers still check whether the example
   and assertion cover the new behavior. A new control built through an
   unfamiliar wrapper can need a new detection pattern.
5. Prefer [theme roles](../app/src/theme.rs) and [shared components](../app/src/design.rs).
   The policy reports new one-off colors, text sizes, menus and dialogs.
   Drawing, material, quality and simulation colors have a different purpose.
   For a justified exception, explain it on the line or immediately above it,
   for example `// ui-style Match the material swatch in the drawing`. This
   only addresses the local style warning. It cannot skip a scenario or test.

## Repeatability and troubleshooting

Each process gets a fresh home, settings, temporary directory and Library.
Repeat captures deliberately use different folders. Backup and setup examples
show a stable demo path after the file operations finish. A temporary folder
name in the reported controls, text or task results fails the run.
Demo orders, database entries and release responses are local. The child
process environment excludes tokens and configured shop locations. The app
uses bundled fonts, a fixed demo clock, stable display names, fixed simulation
time and scripted input. The demo sheets and temporary copies of example
drawings use the review date. Recent jobs shows one Library job saved today
and one file saved yesterday. These dates stay the same when a later run
compares against cached images. Do not use real shop data or commit the artifacts.

The Linux jobs build the candidate and target separately and use the same
software renderer for both. New and changed images get a second capture.
Full runs repeat every Linux image. A successful full run on the trusted
default branch can cache verified target images with their scene states and
file hashes, keyed by commit, display and renderer. Pull requests only read
this cache. A miss renders the target from its own checkout. The first target
predates the fixed demo clock and state report. Its adapter accepts only the
known gallery script and the report flags this limitation.

| Result | Next step |
|---|---|
| Regression | Repeat the smallest listed action sequence. Inspect the selection, focus and replay. Fix the interaction or the expected state if the intended behavior changed. |
| Unstable | Compare the two captures and the repeat difference. Look for time, focus, path, data ordering or animation changes before updating an expectation. |
| Runner | Check the build, process error, display size, renderer and PNG validation. A crashed run can leave its temporary directory. Reproduce with a fresh temporary root. |
| Coverage | Restore missing cases or layouts. Add a named example and an interaction assertion for new edits. |
| Visual or task change | Confirm the effect at full size on each affected display, explain the trade-off and follow the approval process above. |

Keep an owner, affected scenes, a reproduction command and a removal condition
with any temporary exception. The owner of the desktop workflow maintains the
initial target adapter. Reproduce it with the comparison command above against
the target preceding this suite. Remove the adapter when all supported target
branches provide `--cases` and native state reporting.
