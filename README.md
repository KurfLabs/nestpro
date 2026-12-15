# nestpro — Sheet Nesting

A source-available sheet-nesting CAM program for cutting machines (laser, plasma, oxyfuel,
waterjet), written in Rust + egui. It covers a shop's daily cutting workflow: jobs, parts,
sheet stock and remnants, nesting, cutting technology, machining and CNC programs.

It is Windows-first and also builds and runs on Linux.

It reads files from Lantek Expert (`.nxp` nestings, `.mec` parts, machine files) so a shop
can move its work over, and aims to match that program's features and behaviour.
`app/ROADMAP.md` lists what's done and what's missing.

> nestpro is an independent project. It is not affiliated with, endorsed by or
> connected to Lantek. Lantek and Lantek Expert are trademarks of their owner and are
> used here only to describe file compatibility.

| Folder | What's in it |
|---|---|
| `app/` | The app. `ROADMAP.md` = done and missing features, `MECHANICS.md` / `mechanics.json` = the behaviour rules the app follows |
| `tools/` | `check.sh` runs the public and coverage checks, Linux tests and Windows type-check. `--boat` runs the builds and tests on a boat.dev cloud machine. Also includes `shot.sh` for screenshots, `public-check.sh` and `install-hooks.sh`. |
| `FEATURES.md` | The list of what isn't built yet (IDs, status, priority) |
| `examples/drawings/` | Made-up part drawings (DXF) to try Import drawings and nesting; `DEMO-OPEN-SKETCH` can't make a part, to show what the import window says then; `DEMO-BEND-PLATE` has a bend line, a stray open line and four equal holes, to try the cut technology panel |
| `research/` | Not in this repo: a private checkout of the research notes (see `AGENTS.md`) |

## Build

```bash
cd app && cargo run --release          # Windows or Linux
tools/check.sh                         # public and desktop checks + Linux tests + Windows compile check
tools/check.sh --boat                  # the same, with the tests on a boat.dev cloud machine
```

Linux needs GTK 3 for file dialogs (`libgtk-3-dev` on Debian/Ubuntu). To read an existing
Lantek install, set `LANTEK_DIR` to its folder (default `C:\Lantek\Expert`).
The local checks use Python 3.10 or newer. The [desktop checks guide](docs/desktop-checks.md)
explains how to test one screen or compare a pull request with its target.

## Finding tools

Choose **2D cutting** or **Tube cutting** in the top bar. The next row selects
the work area and its tools. On smaller screens, open a group by name or use
the arrows at the ends of the ribbon. **Ctrl+F1** hides or shows the ribbon.

Press **Ctrl+,** to open Settings. Search for a task such as `quality`, `DXF`
or `equipment` and press **Enter**. Use **On this page** to jump to a section.
**Ctrl+F** finds a drawing, a tube or a position on a bar. In a stock list it
finds sheet references. Press Enter to select a match. **Shortcuts** lists
keys and mouse gestures. The [desktop interface guide](docs/interface.md)
covers the layout, interaction rules and visual checks.

## Programming jobs

In **Jobs → Job Explorer**, start a job in **WIP**. Use **To Saved** or drag
the row onto **Saved** to save the work to the Library. **To WIP** puts a
Library job back into programming in its existing folder. Other PCs see the
change when they refresh. Opening a job to check it leaves it in place.

For an order with several materials, right-click its folder and choose
**Move jobs to Saved** or **Move jobs to WIP**. Check the list before confirming.
This includes subfolders in the selected section. Local jobs save one at a time.
If a save needs attention, earlier saves stand. For Library folders, save any
outstanding changes first. The whole group changes stage together.

To save unfinished work to the Library, right-click it and choose **Save in WIP**.
**Save to library** files a new job in Saved. For an existing Library job it
saves progress in the current stage. **Save job**
(Ctrl+S) writes a separate job file. Local work should be saved before you
close the app. Moving a job never sends a nest to the order system.

## Tube cutting

In **Jobs**, choose **Tube parts**. Open **Part 3D** to draw or check a design.
**Create part program** reviews one copy. To lay out the full order, open **Bars**,
check the stock lengths, trim, tail and gap, then choose **Nest bars**. Select a
piece to see its position. Create a program for the selected bar or all bars.

The saved JSON contains nominal 3D cut paths for offline review only. Stock lengths
are assumed available and reusable lengths are marked without booking inventory.
**LT8 from BPF** regenerates a main program for inspection from an existing part
file with machine settings. Neither route creates a loadable machine package.

```sh
nestpro tube-program DEMO-001.snjob --part=1 --out=part-review.json
nestpro tube-nest DEMO-001.snjob --length=6000 --lengths=3000,4500 --trim=10 --tail=200 --gap=5 --common=true
nestpro tube-bars DEMO-001.snjob
nestpro tube-program DEMO-001.snjob --bar=all --out=bar-review.json
```

## For agents and scripts: command line and MCP

The same program runs without its window. `nestpro.exe` with no arguments (or a
job file) opens the app as before; a known operation name runs it headless:

```bash
nestpro new  jobs/frames.snjob --w=3000 --h=1500 --material=steel --thickness=5
nestpro import-dxf jobs/frames.snjob --path="C:\Drawings\BR-100.dxf" --qty=20
nestpro stock --mode=create --w=3000 --h=1500 --thickness=5 --material=steel --qty=10
nestpro contour-tech jobs/frames.snjob --part=1 --contours=5 --state=mark   # numbers from part-info
nestpro contour-tech jobs/frames.snjob --part=1 --contours=2 --quality=1 --same=true   # every equal hole cut at quality 1
nestpro part-cut-order jobs/frames.snjob --part=1 --mode=add --contours=3,1,2   # these holes first, in this order; the outline last
nestpro nest jobs/frames.snjob                      # takes sheets from stock (remnants first)
nestpro cut-order jobs/frames.snjob --sheet=1 --mode=parts --items=4,2,1   # these parts first, each cut whole in its own order
nestpro leads jobs/frames.snjob --mode=machine
nestpro machine-tech jobs/frames.snjob               # which material/thickness table of the machine file applies
nestpro compensation jobs/frames.snjob --system=on   # kerf: offset path instead of G41/G42 (on/off/machine)
nestpro remnant jobs/frames.snjob --mode=auto --sheet=1
nestpro verify jobs/frames.snjob
nestpro render jobs/frames.snjob --sheet=1          # PNG next to the job
nestpro ready jobs/frames.snjob                     # is this PC and the job ready? each line says who fixes it: the agent or a person
nestpro export jobs/frames.snjob                    # programs + parts.csv; says when ordered parts aren't on a sheet
nestpro export jobs/frames.snjob --machine=2        # for machine 2 in Settings (number or name), this call only
nestpro stock-book jobs/frames.snjob --mode=book    # sheets out of stock, remnants in
nestpro work-orders                                 # the planner's work orders waiting for a nest (ERP link)
nestpro work-order-open --work_order=DEMO-WO-7      # its job files, prints, drawings and order notes; they wait for a programmer's review
nestpro work-order jobs/DEMO-WO-7.snjob             # where the job is and what comes next; --mode=ask leaves a question for the programmer
nestpro work-orders --practice=true                 # twelve made-up work orders to try an agent on; check-answers scores each job
nestpro mark-check jobs/frames.snjob                # read each sheet's written program back: no mark or bend line may be cut in it
nestpro check-part jobs/frames.snjob --part=DEMO-001 --drawing=drawings/DEMO-001.dxf --roles=aci:1=cut,aci:7=etch   # the part against the customer's own drawing: etch cut, cut etched, missing
nestpro work-order-open --work_order=DEMO-WO-3 --past  # a work order the shop cut already, to try an agent on; never sent back
nestpro check-answers jobs/DEMO-WO-3.snjob --answers=shop-cut.snjob   # score it against the job the shop cut
nestpro ops            # every operation;  nestpro help <operation>  for its options
nestpro help sheet-job # step by step; the topics: rules, sheet-job, work-order, marks, tube, set-up
nestpro ops --gui      # which GUI ribbon command each operation stands for
```

- Answers are JSON on stdout (`--text` for plain lines). Exit code 0 = done,
  1 = refused/failed (the JSON says why), 2 = bad command. An answer that
  changed a sheet job carries `next`: what is left before it is ready.
- **The job file is the truth.** Every change is saved straight into the
  `.snjob`; the previous version is kept as `<job>.snjob~` and `undo` goes back.
  The app opens the same file (Open job), so a person can check or finish what
  an agent programmed. While a job is open in the window, the window looks at
  its file every second: an agent's change is reloaded, and when both sides
  changed it asks whether to take the file's version or keep its own.
- Work from other systems: `import-xml` turns a Lantek import XML into one job
  file per material and thickness; `import-program` turns a BLM LC5 program set
  (`.zip` / `.XML` / `.nxp`) back into an editable job.
- Numbers are from 1, as on screen: part 1, sheet 1, placed part #1, element 1.
- **Sheet stock** is the window's (Library folder, `Sheets\stock.json`; Jobs →
  Sheet stock). `nest` takes sheets from it by the window's Do All options, in
  the same code as the window. An agent's job leaves the stock alone until
  `stock-book --mode=book` (saving the job in the window books it too); a booked
  job keeps the stock in step with every later change, and `--mode=release`
  gives it all back.
- **One Library for several PCs.** Every change to the Library's records, its
  list and the sheet stock is made under one write lock in the Library folder,
  so PCs and agents saving at the same moment never lose each other's work.
  Before sharing a folder, start `nestpro library-check <test folder>
  --minutes 10 --text` on two PCs at once: it saves made-up jobs, parts and
  stock changes there and reports PASS or FAIL in plain words. It refuses a
  real Library.
- **A shop.** `nestpro setup --start \\srv\Nesting --name Acme` makes that
  Library's folder a shop's folder where it is (nothing moves), and `shop`
  shows the shop, its admin PC and every PC with its version and when it was
  last seen. Changing the admin PC is left to a person, in Settings → Shop.
  `nestpro setup --join \\srv\Nesting --text` joins this PC to it: it
  prints each check (reached, a Library and a shop there, the write lock, a
  file written and removed, the shop version) and exits non-zero on a
  refusal; a PC already in another shop adds `--leave`. `docs/shop-setup.md` is the guide to setting a shop up.
  `nestpro app-folders --text` lists every folder the program keeps for this
  PC (in the shop folder, on this PC, and each machine's programs folder),
  what each holds and whether it is there yet, and where each machine's post
  files are.
- **Job folders** are the Library's, the same on every PC: `job-folders
  --mode=list` shows the tree, and `new`, `rename`, `delete` (empty folders
  only) and `move` (a saved job or a folder) change it, as the Job Explorer's
  Library section does. Both `job-folders --mode=list` and `library --mode=list`
  report each Library job's stage. Use
  `job-folders --mode=stage --saved_job=JOB000012 --stage=wip` to resume
  programming. After saving edits with `library --mode=save-job`, use
  `--stage=saved` to file it. Give `--folder=Acme/DEMO-1` in place of
  `--saved_job` for the jobs in a folder and its subfolders. **Part folders** are a tree of their own:
  `part-folders` does the same for library parts (`move --library_part=…`),
  as the Library window's Products tab does.
- **Feedback.** `nestpro feedback --mode=send --kind=problem --text "…"` saves
  a note in the Library's `Feedback` folder, as the window's Feedback button
  does (`--attach_job=` adds a job file), and gives a `github_link` a person
  can open to post the text publicly. `--mode=list` shows the notes, newest
  first.
- Agents may create and change jobs, use the Library, and write programs to the
  export folder. They never send anything to a machine and don't change
  settings (machines, posts, materials are set in the app).

**MCP server** (`nestpro mcp`, stdio): every operation is a tool, `render`
also returns the picture, and the server tells the agent the rules for every
call and the order a job is worked through. Tool descriptions are a sentence
or two so the list stays small; the `help` tool gives an operation's whole
text and the step-by-step topics, and `ready` says what is left on this PC and
in the job before its programs are written. **Settings → Agents** in the app does the set-up: it adds
nestpro to Claude Desktop in one click, gives the command or settings block for
Claude Code, Codex and other agents with this PC's path filled in, and tests the
connection. By hand, register it with the agent, for example:

```bash
claude mcp add nestpro -- "C:\Program Files\Sheet Nesting\nestpro.exe" mcp     # Claude Code, Windows
claude mcp add nestpro -- /path/to/app/target/release/nestpro mcp             # Claude Code, Linux
```

Claude Desktop (`claude_desktop_config.json`):
`{"mcpServers": {"nestpro": {"command": "C:\\...\\nestpro.exe", "args": ["mcp"]}}}`

How it is built: `app/src/engine/` holds the job rules (shared with the window),
`engine/ops.rs` the list of operations the CLI and the MCP tools are made from,
`engine/render.rs` the pictures, `engine/session.rs` opening/saving/undo.

## Contributing

Bug reports, test files and code are all welcome. See [CONTRIBUTING.md](CONTRIBUTING.md):
it explains how to keep customer data out of public issues, the checks to run, and the
one-time [contributor agreement](CLA.md).

## License

[PolyForm Small Business License 1.0.0](https://polyformproject.org/licenses/small-business/1.0.0)
— see `LICENSE`.

- **Free** for any business, sole traders included, with fewer than 100 people
  (employees plus contractors) **and** under about US$1 million revenue last year
  (the 2019 figure, adjusted for inflation). That covers use, changes, and sharing.
- **Bigger companies** need a commercial license from Kurf Labs: write to
  hello@kurflabs.com ([kurflabs.com](https://kurflabs.com)). Shops that contribute
  code may get one free or cheap.

[LICENSING.md](LICENSING.md) answers the common questions in plain words: how to count
people and revenue, groups of companies, evaluation, and home use.

Releases before this change were published under MIT and stay MIT for anyone
who already has them.
