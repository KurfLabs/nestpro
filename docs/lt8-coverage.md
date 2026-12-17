# Tube cutting and LT8 verification

**Offline review only.** You can design tube, angle and channel parts, nest
them on bars, inspect the cuts and compare saved LT8 programs.
Only a part with its own CAM and reference outputs supports a paired program
comparison. None of these reviews creates a loadable part or bar package.
Keep the qualified programming workflow for production.

**TUB-286 holds two conversions.** The desktop, CLI and MCP block creation
of editable copies from BPF and new LT8 paths from job parts and bars. The
sections below on those conversions document work under validation. A part
can be mirrored even when the two conversions together reproduce a reference.
Use STEP for editable geometry. Review saved CAM directly. Treat any recovered
drawing in diagnostic reports as unsuitable for making a part.

## Choose the check

| Question | In the app | CLI and MCP | What the result covers |
|---|---|---|---|
| Which presentations and tools does the target list? | LT8 target → selected machine | `tube-target` | Listed stock, native trim availability, materials, lengths, limits and settings fingerprint |
| What tools will this part use? | Study on LT8 or LT8 from BPF → Target | `tube-lt8`, `tube-bpf`, `tube-import-bpf`, `tube-bench` | Optional `settings_check` and `expect_settings`. Check selected rows, lengths, tool substitutions and trim inputs |
| Does the tilted tool reach the inside wall? | Part 3D → End cuts and Study on LT8 → Package → Show missing exit | `tube-info --points=true`, `tube-lt8 --paths=true --package_check=report` | Original drawing points and prepared contacts are numbered separately. |
| Do the ends agree with the cuts? | Study on LT8 or LT8 from BPF → Part ends | `--end_check=true` | Estimated part type on a drawing and independent end record comparison on saved work |
| Is this the design that was programmed? | Check design or LT8 from BPF → Compare design | `tube-design`, `tube-bpf --design`, `tube-bench --designs` | Local preview, CAM link, selected LT8 target, stock and drawing length |
| Can I put a drawing of holes on a web or leg? | [Part 3D → Face DXF](#place-a-dxf-pattern-on-a-face) | `tube-dxf`, `tube-import-dxf` | Inspect layers and position one face drawing with editable openings and marks |
| Can I use a solid model? | Import STEP → Add STEP part | `tube-step`, `tube-import-step` | Single solid with checked stock dimensions, scale, orientation, ends and openings |
| How close is the head to a flange? | [Head → Check head](#check-head-clearance-within-a-cut) | `tube-lt8` or `tube-bpf` with `--head_check=report` | Estimated gap to uncut stock along cuts. Add `--head_approach=true` for incoming distance stations and height samples |
| Where is this feature on the wall? | Part 3D → Add feature or select a cut → Right end | `tube-info --points=true` | `features[].section_reference` gives the drawing point and head direction. On a Ø50 tube a fixed head at 90° with an 8 mm offset reaches the wall at 71.34°. Entry and pierce are separate. |
| Which faces can I cut? | Jobs → Tube parts → Part 3D → End | `tube-info`, `render` | Usable flats, end outline, features and tool directions |
| Can I make another size? | Part 3D → Edit part or Copy part | `tube-change` | Keep the same cuts, measured from the chosen end, and check the bar layout |
| What would this order consume? | Bars → Nest bars | `tube-nest`, `tube-bars` | Planned placements, reserves, square sharing, optional matching and unequal mitres and candidate remnants |
| How much of this order has been reviewed? | [Jobs → Program status](#what-is-saved-for-this-order) | `program-status` | Distinct bar placements, matching drawings and LT8 settings, and the selected sheet export |
| Which pieces go on this bar? | Bars → Bar plan PDF | `tube-print` | Numbered sheets with stock, front positions, a program reference and a forecast drop. |
| What is on the rack? | Bars → Bar stock | `tube-stock`, `tube-receive`, `tube-count`, `tube-issue` | Full bars, measured drops, counts and history |
| Which cuts run on each piece? | Create part program or create a bar program | `tube-program` | Ordered nominal 3D paths in drawing or bar coordinates |
| What does the selected LT8 target do with a new design? | Create a part or single bar program → Study on LT8 | `tube-lt8` | Estimated CAM and target checks. Separate part programs and stock outputs |
| Which row does the trim use on each face? | Trim path → Show in trim | `tube-bpf` or `tube-lt8` with `--paths=true` | Separate stock trace, declared surface angle, speed level and selection rule |
| Does the post reproduce an existing part? | LT8 from BPF → Checks | `tube-bpf` | Rebuilt text, status per output, selected index fields and a separate redraw of stock |
| Is the root, toe or bore correct? | Stock properties → Outline edges | `tube-section`, `tube-bpf`, `tube-lt8 --cam_check=require` | Dimensions of every flat and curve, plus separate checks of recorded edges |
| What does the blank weigh and where does it balance? | Part 3D → Stock properties | `tube-section`, `tube-info`, `tube-bench --stock_check=true` | Gross material at drawing length and independent geometry comparison |
| Did the second travel list retain the correct cuts and samples? | Checks or CAM read-back → Show reverse travel | `tube-bench --travel_check=true` | Linked records on saved parts. Estimated reverse lifts for new studies |
| Did any cuts move after drawing? | LT8 from BPF → Cut shifts | `tube-bpf`, `tube-bench --require=cut-roles` | Per-cut adjustments, checked end roles and changed X limits |
| Which side does a restart use? | Path or Trim path → Next restart → Restart line | `tube-bench --restart_check=true` and `--paths=true` on `tube-bpf` or `tube-lt8` | Inspect the anchor, angle decision, left limit and printed direction |
| Do the point gauges agree? | Path and Compare cuts | `tube-bench --preparation=span-depths` | Check the saved CAM gauge separately from uncut wall depth and from program text |
| Which direction does the cutting front face? | Path and Compare cuts | `--paths=true` on `tube-bpf` or `tube-lt8`, `tube-bench --preparation=front-angles` | Signed value at each source contact and comparison on aligned product faces |
| Can a new drawing reproduce the whole program? | LT8 from BPF → Fresh outputs | `tube-bpf`, `tube-import-bpf` or `tube-bench` with `--fresh_check` | Compare automatic and measured preparation with every saved output |
| Can the app reopen a new part package? | Study on LT8 → Check package | `tube-lt8 --package_check=report` or `require` | Internal assembly, record and program checks per start treatment. No machine file |
| Does a new study survive a second read? | Study on LT8 → Check CAM read-back | `tube-lt8 --cam_check=report` or `require` | Self-check of the forward drawing and each generated program |
| Do the stored records agree? | LT8 from BPF → Stored records | `tube-bpf`, `tube-bench --rebuild=true` | Rebuilt payloads, lengths, layout and a second read of every block |
| Can I edit this part? | LT8 from BPF → Copy to job | `tube-import-bpf` | Checked drawing geometry only. Choose a job material |
| Does a folder still agree? | Programming → LT8 coverage | `tube-coverage` or `tube-bench` | Distinct examples, per-part differences and optional requirements by target, stock and output |
| Does a saved bar nest balance? | Check bar nest | `tube-bpx --counters=true` for strict counts | Recomputed positions and quantities in a completed BPX 4.5.13 layout |

All distances are in millimetres and angles in degrees. In the drawing, X
starts at the left end. Viewed from the right end, Y points right and Z up.
The origin is the centre of the outside box. Part programs measure X from
separation, so the high-X end is the start. A saved nest has its own stock
coordinates. Keep each placement separate from its local part program.

## What is saved for this order?

Open **Jobs → Program status** in either workspace. Choose **Tube reviews**
and select the JSON files together. Select **LT8 settings**, the material
code and any process choices used for the study. For sheet work, use
**Sheet export** to choose the base folder above the job directory. Press
**Check programs**. The app reads the selected files without updating
the job, booking stock or calling Export. **Check again** rereads the
files. The selection lasts until you close the window.

A drawing file records one design. If you ordered 12 copies of a channel,
you still need bar reviews placing those 12 pieces. A bar with a shared cut
or a reversed piece counts each placement. Opening the same bar twice adds
nothing. A new hole, quantity, material, bar assignment or saved stock change
can make the layout record out of date. A different drawing on the same job
can still have a current single-design file.

```sh
nestpro tube-program DEMO-001.snjob --bar=all --out=paths.json
nestpro tube-lt8 DEMO-001.snjob --bar=1 --settings=target.ini --grade=FE --package_check=require --out=bar-1.json
nestpro program-status DEMO-001.snjob --reviews="paths.json;bar-1.json" --settings=target.ini --grade=FE
nestpro program-status DEMO-001.snjob --reviews=paths.json --require=paths
```

Give `reviews` as semicolon-separated names or a JSON list. Choose
up to 1,024 files, 512 MiB each and 2 GiB total. Only **Create program**
and **Study on LT8** files saved with a review record by this version
are eligible. The checksum covers all saved data including optional
playback. Reformatting the JSON also changes it. A checksum detects
accidental edits and gives no assurance about authorship.

| Result | Interpretation |
|---|---|
| Current | The saved drawing or layout still matches. For an LT8 file the selected settings and choices match too. Inspect the notices separately |
| Stale | Different job, drawing, layout, target or process. Review the changes before generating a new file |
| Unverified | Drawing or layout matches. A target and grade are still needed to credit an LT8 study |
| Unreadable | Missing, edited, unrelated, too large or from another version. Check the reason for this file |

Path reviews and LT8 studies have separate counts. Settings include
the selected target version, slot, tool codes, controller compensation,
marking gas, lead and speed choices, rapid mode and head-down requests.
Choose one set at a time. Different sets cannot jointly pass a whole-order
LT8 check. A setting can match the saved request and still produce a
notice. Read the diagnostic list before relying on the result.

| Optional requirement | What has to agree |
|---|---|
| `--require=paths` | Every physical bar has a current path review with the right quantity of each part |
| `--require=lt8` | Every bar has a matching LT8 study. No outstanding study notices or failed target, end, setup, motion or requested extra checks |
| `--require=packages` | LT8 as above, with successful CAM, part package and layout read-back on all bars |
| `--require=sheets --dir=output` | All active-machine sheet files and ordered quantities agree in the same base used by Export |
| `--require=mixed` | Both the sheet and LT8 requirements above. Supply `dir`, `reviews`, `settings` and `grade` |

For a strict bar check every selected review must be current. Omit
`require` to inspect stale or incomplete sets. The sheet check rebuilds
expected program content in memory and checks the job marker, parts
list, machine files and recognized older programs. It allows the original
ZIP time, a consistent ByStar job identifier and the stored OMAX date.
Missing sheets, leftover programs, an out-of-date nest, warnings or wrong
quantities need review. Matching files say nothing about what a machine
received or cut. Only the selected location and active sheet post are
checked. Tube results always refer to offline work.

## Check the LT8 target before choosing stock

Use **Programming → LT8 target** to open one settings file or select a
machine from a BPF. An INI contains no BPF software record, so the review
uses 02.01.00 and marks the assumption. Save the review to keep the
settings fingerprint, material codes, section list, lengths, head limits
and option lists. The fingerprint covers the selected settings bytes,
including whitespace. A BPF has a separate whole-file fingerprint.

```text
nestpro tube-target --settings=DEMO.ini --out=target.json
nestpro tube-target --settings=DEMO.bpf --machine=1 --settings_check=true
nestpro tube-lt8 DEMO.snjob --part=1 --grade=FE --settings=DEMO.ini --settings_check=true
nestpro tube-bpf --file=DEMO.bpf --settings_check=true
nestpro tube-bench --folder=references --settings_check=true --require=angle+checked-settings
```

* Read **Machine list** and **Trim study** together. No list means there
  is no extra section filter. A target can list a presentation the native
  trim cannot process. For mirrored C, turn both stock and drawing into
  a supported presentation. A listing does not establish jaw clearance,
  reach, material suitability or cutting conditions.
* After choosing a drawing, open **Target** in the saved review or LT8
  study. Check both requested and effective tool codes. Rows start at one.
  The post checks every declared length, even if the selected tool is the
  first one. A code search stops at the first match. For a missing code in
  a multirow table, a nozzle may revert to the first row. A missing focal
  extension stops the calculation. A single row can provide the length
  directly without testing the requested code.
* The settings count covers mandatory values on the selected path. Other
  settings may also affect the program. Missing drawing tolerances can
  require settings for the trim. The main comparison remains available if
  a trim-only value is missing. Use a point for decimals and keep comments
  on separate lines. Review refuses ambiguous numeric input.
* `settings_check` requires a versioned target with populated tool tables.
  On a part it also rejects incomplete trim settings and a substitute
  nozzle. It applies before `tube-import-bpf` copies a drawing and enables
  strict reference checks on `tube-bench`. Use `--expect_settings=` with
  the 64 characters from `settings_sha256` to require that exact settings
  file on any of these four operations. A different drawing, software slot
  or post can still use identical settings.
* Find `setting_check` under `programs[].calculated` on a new part or
  `verification.calculated` on a saved part. Folder totals are in
  `verification.settings_inputs`. Require specific examples using
  `checked-settings`, `multiple-nozzles`, `multiple-extensions`,
  `matched-nozzle`, `matched-extension`, `nozzle-fallback` or
  `trim-tolerances`. To study a substitution leave off `settings_check`.
  The reference set uses only one settings fingerprint. A successful
  replay on that configuration does not validate other targets.

### Choose the tools for a study

Open **Study on LT8** and select a nozzle and focal extension. With
**Automatic**, the selected target supplies the default. A code of zero
is an explicit choice. Use the code shown for a selectable row. The row
number and length have separate meanings. If the table has disabled,
duplicate or unreachable entries, **LT8 target** shows the reason.

```text
nestpro tube-lt8 DEMO.snjob --part=1 --settings=DEMO.ini --grade=FE --nozzle=9 --extension=2 --settings_check=true --cam_check=require
```

The example assumes both codes are selectable in the reviewed file.
Use `tube-target` to read `tools.nozzles` and `tools.extensions`. Omit
either option to leave it automatic. A bar study uses the same requests
throughout, including the stock trim. Review both rows and
`setting_check.head_configuration` on the result. A head number can
depend on the option generation. Current options take precedence over
older alternatives. These choices apply to that study. A saved CAM replay
keeps its original choices.

On the reviewed release, 02.01, ordinary marking paths can appear even
though the automatic parametric label feature is disabled. A matching
marking example cannot establish automatic label support.

### Keep a machine and material for the next job

In **Settings → Machines → LT8 presets**, choose the INI or BPF, select
a machine if asked and pick the LT8 material. Review the fingerprint,
tools and limits. Give the setup a name and choose **Save new preset**.
Use **LT8 presets** in the part or bar program, in cut order or in
program status. Automatic limits follow the wall on the current part.
Travel requests, CAM read-back and package checks apply to one study.

```text
nestpro tube-preset-save --preset=Rails --settings=DEMO.ini --grade=FE --nozzle=9 --extension=2 --settings_check=true
nestpro tube-presets
nestpro tube-target --preset=Rails --settings_check=true
nestpro tube-order DEMO.snjob --part=1 --auto=travel --preset=Rails --preview=true
nestpro tube-lt8 DEMO.snjob --part=1 --preset=Rails --cam_check=require --package_check=require
```

The Library stores a link and the selected settings fingerprint. The
source file must be readable at the same path on each PC. Listing
presets opens no linked files. A moved or changed target needs review.
For a changed file, use **Review current file**, choose the material and
tools again, then **Replace preset**. **Remove preset** leaves the file
and all jobs intact.

Choose either `--settings` or `--preset`. A preset already identifies
the machine. For repeatable checks use `--preset_revision=REV` with the
revision returned by `tube-presets`. A one-off grade or tool choice
applies to that review only. To change the saved defaults, repeat
`tube-preset-save` with the complete settings and `--replace=REV`. To
delete one use `tube-preset-remove --preset=Rails --revision=REV`.
An intervening edit requires a fresh list.

When a new study requests a tool, `package_check.stock_tools` reports
two independent stock comparisons. `default_tools` uses the section alone.
`selected_tools` looks up the requested codes again on the reopened target.
A different straight trim on the default tools can be expected. The selected
tools and all applicable outputs must match. Replays of original saved
files keep their separate drawing-only check.

## Open stock

| Section argument | Opening or position | Available outside faces | Native LT8 study |
|---|---|---|---|
| `angle` | Upright on the left | Side, Bottom | Estimated. Two equal-leg L files available for repost checks |
| `angle-mirrored` | Upright on the right | Bottom, Other side | Estimated |
| `channel` | U opens up | Side, Bottom, Other side | Estimated |
| `c-channel` | C opens right | Top, Side, Bottom | Estimated |
| `c-channel-mirrored` | C opens left | Bottom, Other side, Top | Drawing and nominal paths only. No confirmed LT8 stock trim |

Use the outside width and height, a uniform wall and the actual radii. The
`corner` value is the outside bend, `root` is the inside fillet and `toe`
rounds the inside of a free edge. For a through-cut the inside wall can limit
the flat before the outside bend does. Read `section.faces` in `tube-info`
for each face’s two across limits. Measure along from the drawing start and
across from the face centre line. Keep holes, slots and rectangles within
the usable flat. The cut between free edges follows the metal around the
heel. No return stroke crosses the opening.

At a sharp outside heel the head can already be turning on a flat. The
estimated LT8 path follows paired outside and inside guides when the root
radius is 0.99 to 1.5 times the wall and the tool has no axial tilt.
A short change of bearing can sit between the shoulder and the main turn.
The app keeps the drawing pivot if the guide cannot meet the angular,
spacing or inside depth checks. Straight spans may carry an interpolated
CAM depth. For the independent uncut material check read `stock.through_mm`
in a path trace. The guide calculation has two equal-angle examples.
Its use on channels, mirrored parts and other sizes is an estimate.

For LT8 studies choose a section whose width is at least its height. An
orientation change also changes which faces carry features. Verify the
actual material code and opening. The app does not silently rotate a
drawing, infer the grade or merge bars that differ in opening or radii.

## Flat oval tube

Choose **Flat oval tube** or `--section=flat-oval`. Measure the full width
across the bed, the smaller height and a single wall. A 3 mm wall on an
80 × 50 mm section gives two 30 mm flats, outside R25 and inside R22.
No corner field is needed. Equal outside sizes call for round tube. An
ellipse has no flats and needs a different section.

Place ordinary holes, slots and weld positions on Top or Bottom. An
entered contour can continue off a flat and around a return. Follow the
cut in the developed view. The two side bands each represent a full
semicircle. In this example both long sides of the opening pass the
tangent by 7 mm.

```text
nestpro new DEMO-OVAL.snjob
nestpro tube-add DEMO-OVAL.snjob --name=Rail --section=flat-oval --width=80 --height=50 --wall=3 --length=350 --qty=3
nestpro tube-feature DEMO-OVAL.snjob --part=Rail --kind=slot --face=bottom --along=85 --length=30 --width=8
nestpro tube-feature DEMO-OVAL.snjob --part=Rail --kind=contour --face=top --along=205 --path="-4,-22 4,-22 4,22 -4,22 -4,-22"
nestpro tube-nest DEMO-OVAL.snjob --common=true
nestpro tube-target --settings=DEMO.ini --settings_check=true
nestpro tube-lt8 DEMO-OVAL.snjob --bar=1 --settings=DEMO.ini --grade=FE --settings_check=true --paths=true --cam_check=require --package_check=require
```

Check section 4 on the actual target. The stock check looks for two
parallel resting flats, concentric paired returns and all 360 support
heights. The curved edges must follow the correct half of each circle,
even when both endpoints agree. The stored clearance on a new draft
is estimated. Review actual motion and head clearance separately.

**Evidence and limits.** All 48 generated drawings passed the independent
reader comparison on 464,856 present values, including 96 resting lines.
The same set passed the internal draft checks on 720 records and 240
outputs. An independent CAD kernel supplied 48 further STEP solids with
128 flat openings. Stock dimensions and remaining volume agreed on all,
and six incompatible solids were refused. The saved comparison set has
no flat oval. See [tilted end checks](#a-tilted-cut-on-angle-or-channel)
for oblique cuts.
These results cover software calculations only (TL472–475, TU820–828,
TUB-260).

## Inspecting the uncut section

In **Part 3D → Stock properties**, the cross marks the bar axis. The
orange dot marks the centre of mass of the uncut section. They can be far
apart on an angle or channel. The circle is the outside turning radius.
Choose a resting line to see the two contacts in blue. On a rolled angle
the diagonal can touch the rounded tips partway along their arcs. Across
an opening the line is a support, never a cut. Round stock has no preferred
flat. The drawing stays in its original orientation.

```sh
nestpro tube-section DEMO-001.snjob --part=1 --out=section.json
nestpro tube-info DEMO-001.snjob --part=1
nestpro tube-bench --folder=references --stock_check=true
nestpro tube-bench --folder=references --require=angle+stock-geometry+stock-edges+head-flags
```

* **Weight.** `blank.section` describes the metal before machining. Gross
  kg/m uses the active material's density. One blank uses the drawn length.
  The order multiplies by quantity. Openings, end cuts, bar allowances and
  weld material are excluded. Unknown density leaves `blank.mass` empty.
* **Radii.** The continuous outer radius includes the true ends of both
  legs. The recorded enclosing radius is the largest of 360 sampled heights.
  The CAM clearance field on the measured drawings follows the outside
  size box. The post calculates its lift independently. These checks do
  not determine machine clearance or capacity.
* **Directions.** Look at the right end, with positive Y to the right and
  positive Z up. A resting line at 0° faces down and 90° faces right.
  The two pairs of angles give negative and positive magnitudes from the
  selected direction. Local limits reach the ends of the line from the
  balance point. Outer limits use the farthest contacts towards adjacent
  resting lines. The saved order of equal positions can vary.
* **Samples.** Each index in `support_mm` and `across_mm` is a whole
  degree from 0 to 359. Here 0 faces down and 90 faces **left**. The second
  reading uses the larger of the two perpendicular reaches. A single
  quarter turn can give the wrong result on an open section.

**Outline edges** numbers the boundary of the metal as seen from the
right end. Select a number to see the straight length or the radius and
sweep, both ends and the centre of a curve. A positive sweep turns from
+Y toward +Z. The hollow dot marks the start. The outside loop comes
first. Tube has a second loop around the bore. An open section follows
both sides of the web and legs and returns across the toes. Even the
short flat beside a rounded toe has its own number when present.

In `tube-section`, see `outline.outside`, `outline.inside` and
`outline.perimeter_mm`. A straight edge has `arc: null`. These drawing
numbers need not agree with CAM numbering. The paired check matches
each saved edge to one edge of the correct loop using both ends and
the curve geometry. The same physical edge may run in either direction.
A different or malformed outline prevents copying the part or repairing
its ends. A missing outline leaves the strict stock check incomplete and
older drawings remain eligible for the other copy checks.

`tube-section` returns the full measurements. `tube-info` includes the
blank summary. In the paired report, `verification.stock_geometry`
compares the outline, area, centre, sampled radius, clearance field, both
series of 360 measurements and all resting lines with the drawing. This
is independent of agreement between the stored profile and CAM records.
A mismatched or incomplete record can appear alongside matching program
text. The metric comparison uses 0.00001 in the corresponding unit.

`--stock_check=true` requires strict program and index checks, matching
stock geometry and two verified head flags per cut throughout the set.
The flags describe the request at each end of a move. One outgoing flag
and the next incoming one describe the same transfer. The actual post
can require a lift. `--require` in the last example instead asks for
one verified angle containing all three checks. `stock-edges` alone
requires the two edge lists, with an empty second list on open stock.

## Checking a saved ArTube design

Use **Check design** in Part 3D to turn a saved preview, inspect its size
and see which CAM projects it contains. The check accepts one machinable
part in an ArTube 24.1 design with version 3 metadata and a matching
triangle preview. The preview is in the part's own frame. It does not
prove individual openings, exact end shapes or the material grade.

For a job already programmed, open **LT8 from BPF → Compare design**.
Choose the design separately. No stored paths are followed. Check the
document, CAM project, selected machine code, family and version, stock
dimensions, material hint when available and drawing length. The design
and the preview must agree to 0.005 mm. Keep these measurements separate.

* **Design** is the length requested in the design file.
* **Preview** is the span of the saved triangles.
* **BPF** is the drawing length recorded by CAM.
* **Programmed span** covers cuts. A separate stock trim can supply an end.

In a check of ten designs, all ten matched their preview dimensions. Nine
had a project that uniquely identified a BPF and target. All nine agreed
on stock, six agreed on length and one further design had no CAM project.
In three rectangular parts with shaped ends, CAM was shorter than the
design by 2.763, 6.350 and 6.350 mm. Splitting each difference equally
between the ends aligned the measured centres of all 53 side openings
within 0.01 mm per coordinate in a separate study. This does not establish
the intended end cuts. Two other parts had matching
design lengths and a separate trim. The programmed spans were 10 and
14.4 mm shorter than the drawings. The sample has no original open-section design files.

**A matching replay can still have a design conflict.** Check the revision
and end references before using the part. A failed or conflicting design
comparison blocks an editable copy. No cuts move automatically. Choose a
different design or use **Remove comparison** to return to BPF-only review.

```text
nestpro tube-design --file=DEMO.artube
nestpro tube-design --file=DEMO.artube --view=end --out=DEMO-end.png
nestpro tube-bpf --file=DEMO.bpf --design=DEMO.artube --out=DEMO-review.json
nestpro tube-import-bpf DEMO.snjob --file=DEMO.bpf --design=DEMO.artube --material=steel
nestpro tube-bench --folder=DEMO --designs=report
nestpro tube-bench --folder=DEMO --strict=true --designs=linked
```

For a repeatable copy, supply `--expect` with `verification.bpf_sha256`
and `--expect_design` with `design.source_sha256` from the paired review.
Use a new file for each saved review. A design PNG supports `front`,
`back` and `end` views. A JSON review contains measurements and
fingerprints and omits the triangles and internal identifiers.

In a folder, **report** lists each project, including unreadable,
missing or ambiguous records. **linked** requires at least one project,
one unambiguous BPF and target per project and no unreadable designs.
**match** also requires agreement on dimensions, available material hints
and preview sizes. Designs without a CAM project are counted separately.
BPF files without designs still count toward the program checks. Use
`--strict=true` for those checks. Combine the BPF set fingerprint with
`--expect_designs` from `designs.set_sha256` to catch changed, added or
missing designs. The fingerprint includes duplicates and ignores names.

## Turn an angle or channel with its cuts

In Part 3D choose **Edit part** or **Copy part** and select a new position
under **Turn with cuts**. For example, to turn a 50 × 80 C into an 80 × 50 U,
choose **Channel (U)**. A hole in the web moves from Side to Bottom. The
two flange faces change from Top and Bottom to Side and Other side.
Both end planes, leg copes and all markings turn with the steel. Check the
face mapping and outline before applying the change.

```text
nestpro tube-info DEMO.snjob --part=TallRail
nestpro tube-change DEMO.snjob --part=TallRail --section=channel --roll=true
nestpro tube-nest DEMO.snjob
```

Read `section.orientations` for choices, `turned_faces` for the mapping
after a turn and `lt8_orientation_problem` for a width or trim restriction.
A quarter turn swaps width and height. Turning from C to mirrored C keeps
both dimensions. Enter any new sizes in the final position. With **Keep
faces** selected, an ordinary section edit keeps the named faces. A change
that loses a feature, cope or valid end is refused. A mirrored C remains
available for drawings and nominal paths only.

### Reverse a part end for end

In **Edit part** or **Copy part**, tick **Reverse ends**. Use a copy if
you want to compare both arrangements. A hole at 80 mm on a 400 mm
part is now at 320 mm. On a U, Side and Other side exchange places and
the web stays at Bottom. On a C the flanges exchange places. Across
changes sign. A mark turns with the steel, preserving the lettering.
On angle, the legs trade sizes. Review the mapped faces before saving.

```sh
nestpro tube-change DEMO.snjob --part=1 --copy=true --name=Opposite --reverse=true
nestpro tube-info DEMO.snjob --part=Opposite --points=true
```

Reversal happens before any roll, resize or change in the reference end.
Explicit starts, lead directions and end profiles follow the part.
Automatic entry stays automatic unless a lead or tab needs its original
contact. A repaired drawing or an incompatible measured option prevents
the turn. A source tied to one orientation stays fixed in a bar plan.
See TU767–771.

## Place a DXF pattern on a face

Use **Part 3D → Face DXF** for a group of openings or marking strokes in
one plane. On a U channel pick **Bottom** for the web. On a C channel
pick **Side** for the web. Pick an available leg on angle stock. The
part view turns to the selected wall. The drawing view shows the group
before wrapping, with its common reference marked by a cross.

1. Export an ASCII or UTF-8 DXF with the pattern in model space. Use one
   XY plane. A declared drawing unit takes precedence. Choose mm or inch
   for an unlabelled drawing. The readout and placement fields use mm.
2. Check every layer. Assign **Cut** to closed openings, **Mark** to
   strokes and **Leave out** to borders, dimensions or construction lines.
   A border selected for cutting becomes another opening. Text on a
   selected layer needs outlines. Hidden and bend layers start left out.
3. Locate the centre of the selected work or **Drawing zero**. Changing
   a layer can move the centre. Mirror first if needed, then rotate.
   **Along** measures from the start of the part. Positive **Across**
   follows the arrow on the selected face. On a round tube use **Around**
   for the whole group. Use **Fixed head** only for shapes that support
   projection. Keep a general contour wrapped.
4. Compare the feature list, joined gaps and both views. **Add to part**
   appends marks first, then openings, retaining the original order within
   each group. Undo removes the batch in one step. Each item can then be
   changed separately. Check the cut order and the bar plan again.

After placement the part turns in the view to show the pattern. Pick any
cut later and use **View face** to see the wall carrying that cut. The
command `nestpro render DEMO-face.snjob --tube=Rail --feature=3 --out=DEMO-cut.svg`
draws the same wall with the chosen path in blue. Number from one as in
`tube-info`. Omit `--view` and `--run` for this picture. The stock in
the bar plan stays in place. A window across a corner has one anchor
face. Turn the model to inspect its continuation (TU881–883).

The equivalent agent workflow starts with an inventory. The example
assumes a drawing with layers named HOLES, ETCH and BORDER.

```sh
nestpro new DEMO-face.snjob
nestpro tube-add DEMO-face.snjob --name=Rail --section=channel --width=110 --height=68 --wall=3 --corner=2 --root=4 --toe=1 --length=420 --qty=3
nestpro tube-dxf DEMO-face.snjob --part=Rail --file=DEMO.dxf
nestpro tube-dxf DEMO-face.snjob --part=Rail --file=DEMO.dxf --layers=HOLES=cut,ETCH=mark,BORDER=ignore --face=bottom --along=210 --angle=12 --mirror=true
```

Read `source_sha256` for the file and `review_sha256` for the proposed
change. To accept the exact review, repeat the last call with
`tube-import-dxf` and append `--expect_review=` followed by its 64 digits.
Use `--expect=` with the file digest to pin the input alone. A changed
file, part or placement invalidates the full review. The drawing itself
is unnecessary once the editable features have been saved.

A cut cannot branch or remain open. The importer joins ends within
0.01 mm on the same layer and reports the largest join. A true circle
becomes a hole. Matching semicircles with tangent sides give a slot.
A rectangle aligned with the wall axes is editable by size. Other
openings, including a window spanning a channel heel, use a checked
contour. Curves on general contours are sampled. Check the fit where a
radius meets another edge. All selected work has to fit with the
existing cuts before any part of it is added.

Tests with ten generated drawings in five DXF revisions covered inches,
millimetres, mirrored inserts, an obround, a shaped window, a mark and
omitted objects. Two sets of 75 placements included rotations, leg and
flange choices, projected primitives and wrap across zero. They gave 396
offline part and bar checks after any necessary stock turns. This tests
drawing transfer and internal consistency. It supplies no paired channel
program or cutting qualification. See TU869–880 and TUB-271.

## Import one STEP solid

Choose **Import STEP** in Tube cutting. Use a single straight part with a
constant wall, units and a closed solid in a `.step` or `.stp` file.
The reader handles a subset of AP203, AP214 and AP242.
The drawing uses millimetres. Check the scale, section, long-point length
and both ends. Choose the presentation of an angle or channel. Changing
from U to C rolls the stock and transforms the cuts with it. Automatic
selection puts the longer outside size across the bed. When both sizes
are equal it picks U. Mirrored C supports drawing only. Check the LT8
notice before adding a part. In a script, `lt8_orientation_problem` gives
the same advice. A blank result clears only the orientation check.

Turn the part by dragging or choose an opening to
bring its face into view. Double-click the preview to reset it.

Choose a job material and quantity, then **Add STEP part**. The new drawing
opens in Part 3D. Check the cut order, lead choices, grade, available flats,
head direction and clearance before nesting. The job stores its own editable
dimensions. Closing the review without adding the part leaves the job alone.
**Save review** records the source fingerprint, unit scale, original 3D frame
and recognised drawing.

| Model detail | What is recovered |
|---|---|
| Round, square or rectangular tube | Outside size, bore or wall, outside bend and inside corner, including extra metal at the bore corners |
| Flat oval tube | Two parallel flats, two complete curved returns on each skin, split or whole arcs and openings through the flats |
| Angle, U or C | Both outside dimensions, common wall, outside bend, root and free toes |
| Complete plane ends | Square or compound mitre angles and the length between the two long points |
| Long angles with a sharp heel | A leg setback with a straight or 45° return, or a quarter round on a square-edged leg. The opposite toe may be rolled. |
| Through cuts | Holes, oblong slots, rectangular windows and supported straight-sided contours that match on both skins |
| A bore through two walls | One opening on each affected face, with separate cuts |
| A round wall | A fixed direction and chord offset for a checked projection, including supported polynomial intersection curves |

A single plane through a mitre can touch the long point between CAD vertices.
The importer uses the stock outline to find it. It checks both complete end
rims and every connecting cut face. Unsupported solids are refused as a
whole. Export individual parts from assemblies. General spline surfaces,
unsupported curves, blind cuts, stepped holes, cuts into the toes or ends,
variable walls and formed shapes need separate programming. The review
does not recover drawing annotations, a weld seam, an assembly quantity
or machine settings. The current limits are 32 MiB per part, 4096 faces
and 512 through openings. See TU247–254 and TU937–940 for the recognition limits.

For a shaped angle end, check the leg, setback, land and chamfer or the
radius on the square toe. Each stock wall must span more than half the
part. Check the finished leg sizes against the bar you intend to load.
In **End cuts**, edit **Leg end radius** on an imported square toe.
Use `tube-end` with `tip_radius` in millimetres for the same edit. Zero
clears the rounding. For box stock, **Root radius** (`root`) is the
inside radius. Leave it blank to derive it from the outside bend and wall.

For a script, review the file first and use the same orientation when
adding it. Replace `SOURCE_DIGEST` with the review's `source_sha256` to
refuse a changed file. The optional `--section` is also a check on the
expected profile. Omit it for automatic orientation.

```sh
nestpro tube-step --file=DEMO-U.step --section=channel --out=DEMO-review.json
nestpro tube-import-step DEMO.snjob --file=DEMO-U.step --section=channel --expect=SOURCE_DIGEST --name=Rail --material=steel --qty=2
nestpro tube-info DEMO.snjob --part=Rail --points=true
```

The source frame gives the centreline origin in millimetres and unit
directions along the bar, across and up. Multiply each of those directions
by the corresponding drawing coordinate and add them to the origin to
locate a point in the source model.

## Example job

Use a fresh directory. These invented dimensions demonstrate the interface.
They are not machine settings or recommended process values.

```sh
nestpro new DEMO.snjob --w=3000 --h=1500 --material=steel --thickness=5
nestpro tube-add DEMO.snjob --name=Bracket --section=angle --width=80 --height=50 --wall=4 --root=6 --toe=2 --length=425 --qty=2
nestpro tube-feature DEMO.snjob --part=Bracket --face=side --kind=hole --along=90 --diameter=12
nestpro tube-add DEMO.snjob --name=Rail --section=channel --width=100 --height=60 --wall=5 --root=7 --toe=2 --length=600 --qty=4
nestpro tube-feature DEMO.snjob --part=Rail --face=bottom --kind=slot --length=28 --width=9 --along=110
nestpro tube-end DEMO.snjob --part=Rail --end=right --top=15
nestpro tube-info DEMO.snjob --part=Rail
nestpro render DEMO.snjob --tube=Rail --view=end --out=end.png
nestpro tube-nest DEMO.snjob --length=6000 --trim=10 --tail=200 --gap=5
nestpro tube-bars DEMO.snjob
nestpro tube-program DEMO.snjob --bar=all --out=paths.json
```

The example places six pieces on two bars. Choose an existing LT8 target and
a grade listed for that target for the following commands. Replace the sample
filenames and material code with the inputs to inspect. Each output must be
a new JSON file.

```sh
nestpro tube-lt8 DEMO.snjob --part=Rail --settings=target.ini --grade=FE --paths=true --out=rail-study.json
nestpro tube-lt8 DEMO.snjob --bar=1 --settings=target.bpf --grade=FE --out=bar-study.json
nestpro tube-bpf --file=part.bpf --paths=true --out=part-check.json
nestpro tube-bpx --file=bars.bpx --out=bars-check.json
nestpro tube-bench --folder=paired-parts --diffs=3
nestpro tube-bench --folder=paired-parts --strict=true --redraw=true
nestpro tube-bench --folder=paired-parts --require=angle+both-open-ends,channel+both-open-ends,c-channel+both-open-ends
```

A plain INI selects 02.01.00. Both input types need a clear head mode and
positive head-to-rest distance. Duplicate keys are refused. A BPF used for **settings** supplies target
identity and settings only. If several targets exist, select a machine slot
with `--machine=2` or the appropriate slot. A BPF used for **reposting**
supplies its actual CAM and options. Effective settings and stored output
text remain comparison data. A native study does not use the example part’s
geometry, machining choices or programs.

Study one design or one saved bar at a time. The first square start on
closed stock can use the separate bar trim. Where the nest shares a square
end, the next piece starts at the previous separation. Open sections have
separate part approaches and exits. Leads, sampling between bends, speeds,
motion between cuts, bevel projection and process choices on new parts are
estimates. Review the assumptions and notices included in the study.

## Repeating openings and marking strokes

Pick a feature in **Part 3D**, choose **Feature → Pattern**, and inspect the
proposed part. Drag to turn the view. Each station is a position along the
bar. Each row is a position across that face or around the tube. Both
counts include the picked feature. One edit adds all copies and one Undo
removes them. Each resulting feature can be changed separately.

To put aligned slots in both flanges of a U section, start on Side or
Other side. On a C section pick Top or Bottom. The Across direction
reverses on the far flange so the slots line up. A pair produces two
separate openings. On an angle, use a pattern on one leg at a time.

```sh
nestpro new DEMO-rows.snjob --w=3000 --h=1500 --material=steel --thickness=5
nestpro tube-add DEMO-rows.snjob --name=Crossbar --section=channel --width=100 --height=70 --wall=4 --length=650
nestpro tube-feature DEMO-rows.snjob --part=Crossbar --kind=slot --length=24 --width=8 --angle=15 --face=side --along=70 --across=5
nestpro tube-pattern DEMO-rows.snjob --part=Crossbar --feature=1 --stations=4 --pitch=150 --opposite=true --preview=true
nestpro tube-pattern DEMO-rows.snjob --part=Crossbar --feature=1 --stations=4 --pitch=150 --opposite=true
```

To make staggered rings, give the spacing and advance in degrees. The
following pattern makes eight holes per ring. The start moves half a pitch
on the even rings. The last station is at a different distance along the
bar. The head offset of a projected hole stays fixed at each rotation.

```sh
nestpro tube-add DEMO-rows.snjob --name=Sleeve --section=round --width=90 --wall=3 --length=340
nestpro tube-feature DEMO-rows.snjob --part=Sleeve --kind=hole --projected=true --diameter=8 --along=45 --around=15
nestpro tube-pattern DEMO-rows.snjob --part=Sleeve --feature=1 --positions=45,110,175,235 --rows=8 --spacing=45 --advance=22.5 --alternate=true --snake=true
```

For a partial arc, `--alternate_rows` changes the number of holes at even
stations. `--snake=true` reverses their order. To control the first pick
explicitly, use `--starts=2,-3`. The selected opening anchors position 2 at
the first station. Start at position 3 going backwards at the second.
Each list wraps once. Later stations follow the usual order.

The proposal checks the whole drawing, including the requested web and
weld clearance. A split immediately before an opening travels with it.
Check the lead, finish and tab settings on each copy and review the
resulting cut order. Drawing checks and a CAM readback still leave the
target, travel and physical setup to verify before production.

## Reviewing the cut order

In Part 3D choose **Cut order → Auto order**. Try **Shorter travel** and
**Less rotation** before applying either one. The graph shows the distance
along the stock at each feature. The table gives the old feature number,
proposed number and incoming move. The totals include the last move to
separation. They use the drawing contacts and lifted travel. The turn is
the shorter change of tool bearing at each move. Neither quantity measures
machine time.

Hold features by their **original** numbers, for example `2,5-7`. Marks
and held features stay at their current positions. Other cuts cannot cross
them. A scrap split always stays immediately before its opening. Holding
either holds both. Full search covers up to twelve movable groups between
fixed neighbours. Larger runs use a limited search. Equal scores keep a
feasible original order. Applying the change renumbers the features and
takes one undo step. Recheck the bar plan and any references to old cut
numbers, especially requests for lowered travel.

Choose **LT8 settings…**, select the target if needed, then pick the
material code. Check **Tools and process choices**. An early cut can leave
an opening that prevents the steady rest reaching a later one. The planner
checks each such restriction, then rebuilds the proposed part, checks its
forward CAM, ends and printed movements and reviews the new rest demand.
The original order can exceed the limit. A feasible proposal can take
more travel. If a hold prevents the required sequence, the review names
the conflict. A cut outside the limit on its own needs a different setup
or design. The planner never adds tabs or raises travel limits.

The per-cut rest value is the demand including offset before rounding.
Hover over the value or the steady rest on **Path** for the head, jet,
waste and earlier edge, and whether a position was printed. A stock trim
can serve as the start on a closed tube. The rest lists in
`data.order.target.before` and `after` follow **main program cut numbers**,
including any separate start cut and the separation. The order table
always numbers **drawing features** from one.

```sh
nestpro tube-order DEMO-rows.snjob --part=Crossbar --auto=travel --fixed=2,5-7 --preview=true
nestpro tube-order DEMO-rows.snjob --part=Crossbar --auto=rotation --settings=target.ini --grade=FE --settings_check=true --preview=true
nestpro tube-order DEMO-rows.snjob --part=Crossbar --auto=rotation --settings=target.ini --grade=FE --settings_check=true
nestpro tube-order DEMO-rows.snjob --part=Sleeve --feature=4 --to=2 --preview=true
```

Without settings, automatic order compares drawing moves alone. A manual
move takes just the feature and destination. With settings, the same
machine, process and tool arguments as a part study apply. Use
`--expect_settings` to require the reviewed fingerprint. Check the
complete bar in a new study after applying the order. Heat, actual
timing, tool clearance, supports and chuck motion still need review.

In an earlier test on 73 editable reference drawings using measured inputs where
available, travel priority reduced total drawing travel by 9.5% and turn
by 25.0%. Rotation priority reduced turn by 62.4% and increased travel
by 16.6%. Both proposals passed single-part checks for each drawing.
Four designs were treated as repair candidates for that test. The
chord test below subsequently qualified two of them as editable. In 224 generated trials
across seven sections, 25 rotation-first drawing proposals exceeded the
demo rest limit. With the target selected, all 224 passed. Holding the
original over-limit sequence caused a refusal in all 56 such trials.
These comparisons test our own sequencing method. The LT8 post processes
the supplied order. The reference set has no paired U- or C-channel
program.

## Changing a part or making a second size

In Part 3D, **Edit part** changes the selected design. **Copy part** adds
a new one with the same ends, cuts, tabs and order. Give it a new reference
and set its quantity. Zero leaves a design out of the bar order. On the
example job above, try the following on a separate copy of the job.

```text
nestpro tube-change DEMO.snjob --part=Rail --copy=true --name=LongRail --length=725 --qty=2 --from_right=true
nestpro tube-change DEMO.snjob --part=Bracket --width=95 --material=steel --qty=3
nestpro tube-info DEMO.snjob --part=LongRail
nestpro tube-nest DEMO.snjob
```

The 600 mm rail's slot centre was 110 mm from the left, 490 mm from the
right. **Measure from the right end** keeps the 490 mm dimension by
moving the centre to 235 mm. Leave it off to keep 110 mm from the left.
This applies to every feature at once. Dimensions across a face stay
relative to its centre. Both end cuts remain at their own ends.

Leave radii blank for automatic values. In the same family of sections,
omitted agent arguments retain the previous settings. Use
`--default_radii=true` to reset omitted radii. Changing between open,
box and round stock also resets them. Choose the new section before
entering its radii. A change that removes a used face or leaves a cut
outside its allowed area is refused. Correct the cut or the stock first.

Check the layout again after changing the order. Re-nest if it no longer
fits. Editing a part leaves stock counts unchanged. Generate a new study
and check its grade, dimensions and cut positions. Earlier review files
still describe the old design.

## Operator bar plan

Nest the order, then choose **Bars → Bar plan PDF**. Use the selected bar
or save the whole order. Each bar starts on a new page. In a script use a
new filename each time.

```sh
nestpro tube-print DEMO.snjob --bar=all --paper=letter --out=order.pdf
nestpro tube-print DEMO.snjob --bar=1 --paper=a4 --out=bar-1.pdf
```

Match the program reference and the twelve-character plan code against
the bar review before using a printout. The same `program_name` and full
`plan_sha256` appear in the bar list, path review and LT8 bar study.
Changes to features or stock can leave placement dimensions unchanged
and still change that code. This code covers the layout and its drawings.
The machine target and process are checked separately.

**From** and **To** measure outside long points from the stock front.
A shared start uses the previous separation. The table counts nominal
cuts and marks. The drawing shows the reserved tail separately from the
drop. Enter measured returns only when recording bars actually used.
The PDF never deducts stock or sends a program to the machine.

A4 is the default. Use `letter` for US Letter. Save up to 512 pages at
once. If a reference cannot fit or uses a character outside the embedded
font, correct the label and save again. Review limits apply per bar.

## Reuse a stock size

In **Part 3D**, open **New tube part** or edit a part. Enter the section
and material, then choose **Save size**. Give the section a name. Leave
automatic radii blank. Set the usual full bar length if known and add any
alternate grades. A weld already on the drawing can go with a closed
section. Use **Omit weld from size** to keep that requirement on the
drawing alone.

Use **Saved sizes** on a new part, change, copy or receipt. The first
grade is the default. Select a different listed grade if needed. The
cut length and quantity stay on the job. On a copy, check the anchor end
and the face assignments. A size that puts a hole outside its face or
conflicts with a weld needs a design change first.

Try these commands with a separate demo Library. The material numbers
refer to the app’s material list. Select the LT8 code separately.

```sh
nestpro new DEMO-SIZES.snjob
nestpro tube-size-save --size=U100 --section=channel --width=100 --height=60 --wall=4 --corner=3 --root=6 --toe=1.5 --material=0 --also_materials=1 --bar_length=2000
nestpro tube-sizes
nestpro tube-receive DEMO-SIZES.snjob --size=U100 --material=1 --ref=DEMO-U --qty=2
nestpro tube-add DEMO-SIZES.snjob --size=U100 --material=1 --length=430 --qty=3 --name=Rail
nestpro tube-feature DEMO-SIZES.snjob --part=Rail --kind=hole --face=bottom --diameter=20 --along=180
nestpro tube-size-from-part DEMO-SIZES.snjob --part=Rail --size=RailStock
nestpro tube-nest DEMO-SIZES.snjob --inventory=true
```

Use `--size_revision=REV` to require the list revision from `tube-sizes`
when adding, changing or receiving. Use `--replace=REV` with the full
specification to update a size or `tube-size-remove --size=U100
--revision=REV` to remove it. Existing drawings and receipts keep their
values. A saved full length is only a suggestion for new full bars.
Supply a measured length for every drop. Verify the actual seam position
on the stock. A receipt alone cannot establish it.

## Counted bars and measured returns

Stock changes affect the shared Library. Use an isolated demo Library for
this example. Keep the job above and start with empty bar stock.

```sh
nestpro tube-receive DEMO.snjob --part=Bracket --ref=L-01 --length=1450 --qty=1 --remnant=true
nestpro tube-receive DEMO.snjob --part=Rail --ref=U-01 --length=3100 --qty=2
nestpro tube-stock --history=true
nestpro tube-nest DEMO.snjob --inventory=true --trim=10 --tail=200 --gap=5
nestpro tube-bars DEMO.snjob
```

**Bars → Bar stock → Receive bars** copies the section and grade from a
part or saved size. Enter the raw length, count and a unique lot reference. Mark drops
separately. The opening, radii and wall all matter. Select **Use Library
stock** before nesting. The example needs one channel bar and the angle
drop. There is no reservation or deduction. The layout, nominal paths and
bar study carry the source reference. Reopening the job shows the planned
quantities. Use **Refresh stock** to see the latest counts.

The planner tries several length choices, favouring less new material,
then less total stock and fewer bars. It tries a limited repack on small
orders. Failure to find a complete order can mean a shortage or a packing
limit. Try other reserves or split the order after checking the demand.
Use `--inventory=false` to return to unlimited lengths. Only a counted
layout can be issued.

**Review bars used** applies to the entire layout. For a returned drop,
check **Return** on the correct bar and give the measured length. The
prediction excludes the tail. The limit includes the unused tail. The
next plan applies its own trim and tail again. A forecast alone adds
nothing. After checking the list, confirm use. The equivalent command
for a measured 350 mm return on the first bar is
`nestpro tube-issue DEMO.snjob --returns=1:350`. Omit `--returns` for
no returns. Separate multiple bar and length pairs with commas.

The Library records the deduction and any new drop references together.
Inspect **History** or `tube-stock --history=true` before trying to record
a cut again. A second use of the same stock snapshot is refused. Any
intervening stock change requires a new nest. For a stocktake, select
the row and update its count, or give `tube-count` the lot’s `--ref`,
the current `--revision` from `tube-stock` and the new absolute `--qty`.
Zero removes the lot. Job undo never reverses stock. A saved BPX layout
can be checked separately. It never adds bars to the Library.

## Leads, speed levels and marking

In **Study on LT8** use the lead and speed choices for one study. For
example, to compare a proposed setup with the automatic choices on
the same drawing, save each report under a different name.

```sh
nestpro tube-lt8 DEMO.snjob --part=Rail --settings=target.ini --grade=FE --out=auto.json
nestpro tube-lt8 DEMO.snjob --part=Rail --settings=target.ini --grade=FE --lead_limit=2 --short=10 --medium=20 --mark_gas=standard --out=proposed.json
```

Review `technology` and each cut’s `speed_level`. The lead limit is
in mm. A narrow hole, a sloping slot or a corner window can shorten
the lead to keep the pierce in the waste. Supply both length thresholds
together. A path below short takes speed level 1, up through medium
level 2 and above medium level 3. Marking choices are `auto`,
`standard` and `nitrogen`. These choices affect the study of openings
and marks. Bar trimming, end cuts, scrap splits and reposts keep their
separate rules.

Automatic lead length depends on the wall and available space. The
fitted limit agreed within 0.001 mm on 900 openings. Several speed
thresholds match every observed level. The defaults and fitted material
choices are estimates for offline comparison. They do not specify a
piercing cycle or an approved feed or gas setting.

By default, a fresh study requests controller compensation toward the
waste for untabbed openings. Clear **Request controller kerf for untabbed
openings** or give `--controller_kerf=false` to omit it. Inspect
`trace[].kerf_side` in a program or **Path** for the actual code after
the target checks. Zero means no side was posted. The drawn edge stays
in place. The study makes no prediction of the finished cut width.

### Rapid cutting during a cut

An enabled tilting target can lean the head along the stock to reduce
its lengthwise movement while following the surface. In the LT8 study
choose **Automatic**, **Off**, **Marking**, **Cutting** or **Cutting and
marking**. Automatic follows the selected machine and the wall
thickness. A thick wall can leave only marking enabled. A designed
bevel keeps its own tool directions.

```sh
nestpro tube-lt8 DEMO.snjob --part=Rail --settings=target.ini --grade=FE --rapid_cut=auto --paths=true
```

The other choices are `off`, `mark`, `cut` and `both`. An explicit active
request needs an enabled target. Compare against `--rapid_cut=off` on
the same drawing. **Cuts** separates the drawing tilt from the head angle
in the prepared motion. **Path** marks affected cuts and gives the tool
axis and surface normal at each contact. See `calculated.rapid_cut` for
the request, selection, effective mode, angle and span limits, number of
changed groups, transitions, changed cut numbers and peak lean. An
individual cut in the trace has a `rapid_cut` flag. The request can
have no effect, for example on an end cut at constant X.

This is an estimated motion review. No matched part in the reference set
has rapid cutting enabled. An adjustment can change clearance and the
through-wall path even when the surface contact stays put. Review the
movement, entry and exit and check the machine notices. The move into
a cut has a separate setting.

### Travel between cuts

The default study requests a lift. Use **Head down before** on the LT8
material screen to try individual moves. Read the numbered program trace
first. For example, `2,4` asks for the head to stay down before cuts 2
and 4 of program 1. Use `2:3` for cut 3 of program 2. A shared end can
change the numbers. These choices apply to this study only.

```sh
nestpro tube-lt8 DEMO.snjob --part=Rail --settings=target.ini --grade=FE --down_before=2,4 --paths=true
```

In **Path** and the JSON trace, compare `requested_head_down` and
`head_down` for the incoming move. The post can override a request
when the tube turns. The first cut has no preceding move. Review the
clearance separately. The trace does not predict contact with raised
waste, the chuck or accessories.

### Estimate lifts for a study

Select **Estimate lifts** with the numbered field blank. The default
still asks for a lift between every pair of cuts. The estimate leaves
lifts in place on angles, channels and ovals. Program status can check
the same choice. Changing between a manual list and an estimate requires
a new review.

```sh
nestpro tube-lt8 DEMO.snjob --part=Rail --settings=target.ini --grade=FE --down_before=estimate --paths=true
nestpro tube-bench --folder=references --transfer_check=forward,drawn --study=with-repairs
nestpro tube-bench --folder=references --transfer_check=reverse
```

On a box the estimate looks along a single flat. On a cylinder it
develops the shortest turn. It checks the previous openings, including
the cut just finished. Marks leave the wall intact. A touch or overlap
with an earlier cut keeps the lift. The 300 mm travel and one degree
cylinder limits are estimates. Tabs, height checks, a departure from
a split and incomplete checks also retain lifts. In **Path** review
the reason, the actual post decision and any prior cut in the way.
`programs[].estimated_transfers` uses the cut numbers of this program.
No such test can tell if waste will rise or a head will clear the work.

On a saved part inspect `verification.transfer_estimates`. In a folder
the counts are in `verification.estimated_forward` and
`verification.estimated_reverse`. Each direction follows its own order.
For `drawn`, read `fresh.transfers` on the automatic drawing. Inspect
`unexpected_down`, `unexpected_lift` and `limited`. A required comparison
needs at least one move across the selected files and no missing data,
limits or differences. A one-cut part contributes zero moves.

The forward estimate agrees with all 1,133 recorded requests, including
370 requests to stay down. One of those requests still results in a lift.
The return estimate agrees on 1,132 of 1,133 and would keep the head
down once where the reference lifts. New return lists retain their lifts.
The 75 automatic drawings and two proposals match 807 and 326 forward
requests respectively. These checks describe one target and include
no original channel.

## Following a cut into the main program

Open **Path** in either LT8 review. Pick a cut and move the point slider.
The left view shows where the tool meets the section, with Y to the right
and Z up. The right view shows the prepared path. Drag to rotate it and
double-click to reset. The arrow points from the head towards the selected
position. The axis values point out towards the head. A circle marks a
height sample when present. **Show in main** goes to that cut's setup.

The `trace` entries on `tube-bpf` and `programs[].trace` on `tube-lt8` give
one-based inclusive line ranges, X limits, signed turn, maximum tilt along
the bar, sample position and assigned face rows. Add `--paths=true` for
every prepared point. These points include adjusted positions, joins and
face starts. Identical coordinates can carry different normals, switch
requests or cutting rows. A laser switch value of 0 leaves the state
alone, 1 requests on and 2 requests off. These are positions before the
controller resolves conditional cycles. The trace cannot predict actual
head motion, compensation or collisions.

### Follow the stock trim

**Trim path** shows the stock end prepared before the first piece. Select
a point and use **Show in trim** to find its lines in **Straight trim**.
The slider remembers your position separately in each program. One trim
serves all the pieces on that stock. In a saved part that serves as its
own trim, both paths refer to the main cut.

Both operations return `trim_trace`. Add `--paths=true` for the coordinates.
When `verification.calculated.stock_trim_program` is true on a saved part,
read the main `trace` instead. A missing or refused straight trim has no
separate path. Check the output status before interpreting an empty list.

On an angle or channel, the head can begin turning toward the next face
while the beam still meets a flat. **Face max** is the recorded maximum
angle between the axis and the surface normal on that span. **Max head
tilt** is the lean along the bar. A sharp heel can have a 45° surface
angle at zero axial tilt.

**Path** and **Trim path** show the assigned row and how it was chosen.
In JSON check each face's `max_surface_angle_degrees`, `assigned_row` and
`row_selection`. Automatic selection records the face or contour angle,
band, effective corner or flat and speed level. A marking row, forced
contour row or special face setting has its own reason. Check the target
technology table for the actual feed and gas.

### Reading the uncut section

In **Path**, the solid line through the section shows how far the tool line
runs through metal. A dashed extension indicates another wall. On a U-channel
100 mm wide with 4 mm walls, a square cut in the middle of a flange goes
through 4 mm and faces another flange 96 mm from the outside contact.
A square cut in the middle of the web faces the open side. At an angle's
heel the inside fillet can add considerably to the cut depth.

Read `stock.through_mm` and `stock.next_wall_mm` from a contact in
`--paths=true` or a drawing path in `tube-info --points=true`. Both
distances start at the same outside point. A null second distance means
no further inner face was found. A missing `stock` means no measurement
was made. The calculation uses the intact section, ignoring part ends,
openings and earlier cuts. It cannot establish clearance, damage to
another wall or a safe cutting setup.

Where available, **Saved CAM** (`saved_wall_mm`) is a separate measurement
from a saved file. A straight span can have interpolated values. The
depth check leaves the stock gauge, settings and program text alone.

## Keeping a cut-out attached

Pick a hole, slot or rectangle in **Part 3D**. Set **Tabs** to 1–32, enter
the width in millimetres and set **First tab**. With two equally spaced
tabs, a first position of 50% puts their centres one quarter and three
quarters of the way around the cut. The program checks for space between
tabs and at the pierce. Use zero tabs to remove them.

For uneven spacing, start with the count and tick **Individual tabs**.
Each numbered centre is now a percentage of the *entire* path from the
chosen start, in cutting order. The initial positions stay put. For
example, on a 22 × 14 mm sharp window the perimeter is 72 mm. Centres at
10, 35 and 85 percent hold the slug at 7.2, 25.2 and 61.2 mm into the cut.
Leave at least 0.001 mm of cut between tabs and at either side of the
start. This is a drawing check. The process may require more room.

```sh
nestpro tube-feature DEMO.snjob --part=Bracket --face=side --kind=rectangle --width=22 --height=14 --along=90 --tab_width=1.5 --tab_positions=10,35,85
nestpro tube-feature-change DEMO.snjob --part=Bracket --feature=1 --tab_positions=12,40,81
```

The list supplies the count. If you also give `tabs`, it must agree.
Keep the centres in increasing order. Clear **Individual tabs** to
restore equal spacing and change the count, or supply `tab_at` as below.
A reflected flange reverses the list and measures from the reflected
start. A part turned end for end keeps its distances along the cut.
On round stock the percentages and width use the outside developed
outline. The 3D review reports the sampled travel between those points.

```sh
nestpro tube-feature-change DEMO.snjob --part=Bracket --feature=1 --tabs=2 --tab_width=1.5 --tab_at=50 --optional_tabs=true
nestpro tube-program DEMO.snjob --part=Bracket --out=bracket-tabs.json
```

The same options work on `tube-feature`. The preview keeps both standard
and optional tabs in place. Amber spans in the solid and flat views show
where the laser is off. The review includes tab boundaries, cut distance
and restart counts. The native LT8 study assumes a direct restart at the
far edge. No reference part in the paired set has tabs. Joint cycles,
widths and restart paths have synthetic tests only. Holding strength and
process settings require separate verification.

## Coping a leg or flange

In **Part 3D → End cuts → Leg copes**, choose a free leg and enter the
setback along the bar. A **Land** measures from the outside of that leg
to the lengthwise return. **Chamfer** gives the 45° transition on the
long side in mm. The drawing length stays at the long points. On an
angle leave one leg at full length. On a channel either flange can have
its own setback. These examples use the job above.

```sh
nestpro tube-end DEMO.snjob --part=Bracket --end=both --cope=side --setback=25 --land=10 --chamfer=4
nestpro tube-end DEMO.snjob --part=Rail --end=left --cope=both --setback=30 --chamfer=5
nestpro tube-end DEMO.snjob --part=Rail --end=left --cope=other-side --setback=42
nestpro render DEMO.snjob --tube=Rail --view=unrolled --out=rail-flat.png
```

A zero setback clears one cope. Use `--square=true` alone to clear the
whole end. Copes take a square base. The transition must finish beyond
the root and leave a full-length flat. Check the shortest length and
the web around each hole, then nest the edited pieces again. A coped
end cannot share a square separation. One paired angle supports the
outside path. The inside exit, channel copes and the new CAM still need
independent checks.

For a sharp cope **Keep measured end positions** can preserve the
position beside a chamfer as a guide to the local cutting angle.
It leaves the shoulder, the path and the wall thickness unchanged.
The study reports a `chamfer_guides` count for the end. Inspect the
angle at both sides of the join. The axial leg can have a zero front
angle at the same place as the end of the inclined cut.

```sh
nestpro tube-bench --folder=references --cut_check=angle/any/span-front-angles,angle/any/span-blocks
nestpro tube-end DEMO.snjob --part=Bracket --end=left --clear_readings=true
```

The last command clears the readings from a copied left end while
keeping its dimensions. In a trial with 3,000 generated parts,
7,200 chamfer readings on L, mirrored L, U and C matched. Across
523,090 contacts the guide did not alter any movement. This tests
the calculation separately from the one saved coped angle.

## Mitres, tongues and notches

For a **radial mitre**, choose a single Top or Side slope and tick the
radial box for that end. The head stays square to the bar axis. The cut
follows the limiting edge of the wall, so the axial span of a 45° Top
mitre on 60 × 40 × 3 mm box is 57 mm. The ordinary tilted cut spans
60 mm. A radial cut needs a sharp corner or an outside radius at least
1.5 times the wall. Check the actual bend before choosing this mode.
Round stock uses an estimated radial path.

On box stock the study divides each sloping flat by its actual length.
At a sharp corner it keeps the two surface directions at the tip.
A complete rounded bend with an outside radius twice the wall can
use more points on the steeper mitre. The study estimates the spacing
and checks the wall contacts again after placing the final spans.
On other radii and incomplete bends it uses the geometric subdivision.
Check the start, finish and restart positions as well as the shape.
The point spacing on a product cut is independent of the straight
stock trim.

**End cuts → Tongues and notches** adds permanent steps to a square end
on box or round tube. The length includes the longest tongue. All tongues share
a base, so a 10 mm tongue beside a 25 mm tongue finishes 15 mm short
of the long point. A notch removes its depth from the end. On box tube keep the
shoulders on a straight flat. Each end can have up to four steps of
the same type. Steps and temporary holding tabs have different purposes.

```sh
nestpro tube-add DEMO.snjob --name=Rafter --section=rectangular --width=60 --height=40 --wall=3 --corner=0 --length=300
nestpro tube-end DEMO.snjob --part=Rafter --end=both --top=45 --radial=true
nestpro tube-add DEMO.snjob --name=Brace --section=rectangular --width=80 --height=50 --wall=3 --length=400
nestpro tube-end-step DEMO.snjob --part=Brace --end=left --kind=tongue --face=top --width=18 --depth=24
nestpro tube-end-step DEMO.snjob --part=Brace --end=right --kind=notch --face=side --width=20 --depth=25
nestpro tube-end-step DEMO.snjob --part=Brace --end=right --step=1 --across=3
nestpro tube-info DEMO.snjob --part=Brace --points=true
nestpro render DEMO.snjob --tube=Brace --view=unrolled --out=brace-flat.png
```

Use `--step=1 --remove=true` to remove the first step. Later steps move
up one place. Omit the number to add a step. Giving just the kind adds
an initial size on a free face. Specifying a face allows several separate
steps on one wall. The web check includes both sides of every return.
Use `--end=both` to apply the same edit to both ends in one operation.

For a round end, give the angle in degrees and the **arc length** along
the outside in mm. A tongue can straddle zero. Check both ends in the
unrolled view. When copying a two-level round end, the retained sections
at full length become tongues. The cut alone cannot distinguish those
from the complementary set of notches.

```sh
nestpro tube-add DEMO.snjob --name=Connector --section=round --width=80 --wall=4 --length=350 --qty=2
nestpro tube-end-step DEMO.snjob --part=Connector --end=both --kind=tongue --around=355 --width=16 --depth=22
nestpro tube-end-step DEMO.snjob --part=Connector --end=both --kind=tongue --around=120 --width=24 --depth=22
nestpro tube-info DEMO.snjob --part=Connector --points=true
```

## Choosing where an opening starts

Select the opening in Part 3D and tick **Set entry**. Zero degrees
points along the bar, 90° toward positive Across and 180° back along
the bar. The slot angle controls the long axis separately. Choose the
start in the drawing plane even on wrapped or fixed head openings.
The first tab is measured from the chosen point. The lead starts inside
the waste. Check the new pierce and tab positions in the study.

```text
nestpro tube-feature DEMO.snjob --part=Box --kind=slot --face=top --along=75 --length=24 --width=8 --angle=30 --entry_angle=90
nestpro tube-feature-change DEMO.snjob --part=Box --feature=1 --entry_angle=-45
nestpro tube-feature-change DEMO.snjob --part=Box --feature=1 --auto_entry=true
```

The last command restores the usual start. For marks, entered contours
and scrap splits the stroke itself defines the start.

### Bringing the cut onto the edge on a tangent

Select a hole, slot or rectangle in **Part 3D**. Choose **Lead type →
Tangent arc**. Set the **Lead radius** in mm and the **Lead sweep** in
degrees. The white ring is the pierce. Follow the green curve to the
selected entry. Hover over the detail drawing to enlarge it.

```sh
nestpro tube-feature-change DEMO.snjob --part=Bracket --feature=1 --entry_angle=0 --lead_radius=2 --lead_sweep=90
nestpro tube-info DEMO.snjob --part=Bracket --points=true
nestpro tube-lt8 DEMO.snjob --part=Bracket --settings=target.ini --grade=FE --paths=true --cam_check=require --package_check=report
```

Use `lead_radius` to start a new arc. The sweep defaults to 90° and
can range from 1° to 180°. A 2 mm quarter circle travels about 3.14 mm
in the drawing. Use that length when checking a study limit. The radius
and arc length must each be at least 0.01 mm. Keep the entire circle
inside the waste except for the contact. On a sharp rectangle choose
a point along an edge. Clear measured wall or wrap guides first.

On wrapped stock, lay out the arc on the unrolled surface. On a
projected opening the estimated entry keeps the head direction fixed,
including at the pierce. Check the opposite wall and head access
separately. `entry_preview` includes `arc_uv`, `arc_length_mm`, `fixed_axis`
and surface stations. An individual tab still uses a direct restart.
Choose **Automatic** or `auto_lead=true` to remove a manual entry.

An independent reader checked 40 synthetic documents with 120 initial
arcs and 816 tabs. All 455,887 compared numeric values agreed. A separate
32-document test covered 912 individual tabs and 330,414 values. These
are exchange checks. No original pair verifies the cutting cycle for
arcs or tabs. Keep either one under process review.

### Choosing a straight lead

On the selected hole, slot or rectangle, choose **Lead type → Straight**.
Length is in the drawing plane. Angle describes the move **from the
pierce toward the edge**, from Along toward Across. It is independent
of the entry bearing from the centre. The pierce must be strictly
inside the waste, including on a slot cap or rounded corner.

With playback stopped, select an opening. The ring marks the pierce
and the green line goes to the cut start. Check the magnified view
beside the dimensions for a short lead or a view looking along the
move. `tube-info --points=true` returns `entry_preview` with the two
positions relative to the centre and the move in part coordinates.
The preview uses the default LT8 estimate or your straight lead. The
nominal run times the outline separately. Use **Study on LT8** to
check any limit you set for a specific study.

```sh
nestpro tube-feature-change DEMO.snjob --part=Box --feature=1 --entry_angle=90 --lead_length=2 --lead_angle=90
nestpro tube-feature-change DEMO.snjob --part=Box --feature=1 --auto_lead=true
```

When a fixed head enters a hole in two moves, check the intermediate
position on the outside of the cylinder. A straight line in the
opening plane and a straight line on the unrolled tube can put it at
different places. The pierce and the entry stay fixed. **Copy straight
lead dimensions** or `tube-import-bpf --leads=true` can retain a small
measured difference at this one point. In Part 3D, hover over
**Clear lead reading** in the **Lead midpoint** row to see the along and across distances.

`tube-info` reports these two changes under `lead.midpoint` in mm.
The drawing preview rounds positions to 0.001 mm. For an exact
comparison use the numbered positions in the `tube-lt8 --paths=true`
trace. Press **Clear lead reading** or use
`tube-feature-change --part=1 --feature=1 --clear_lead_midpoint=true`
to keep the lead and recalculate its middle. Changing the lead or
mirroring the feature also removes the reading.

Give `lead_length` on a new straight lead. If you omit `lead_angle`
the app uses the existing or automatic direction. A chosen length
overrides the wall estimate. A shorter explicit `--lead_limit` stops
the study. Check pierce clearance for the actual process.

### Setting the closing spans on an opening

Select a hole, slot or rectangle on a flat face or a fixed-head hole
or slot on round tube. Leave tabs off and tick **Set finish**.
**Begin finish** and **Last span** are both distances back from closure
along the actual edge. On an arc, use the distance around the curve.
Keep the second distance smaller than the first. The nominal distances
are 5 and 1 mm where they fit. These positions divide the path for
the post. Speed selection remains separate.

On a flat wall, a hole and a slot parallel to the bar can finish on
the same quarter-circle. Leave **Set finish** clear and tabs off.
Use the automatic entry or zero degrees toward positive Along.
The estimate applies where 5 mm covers 31% to 76% of the quadrant.
For a broader cap, it applies again once 5 mm covers at most 25% of
the quadrant, up to a 40 mm diameter. The sizes between these bands
keep the nominal distances. A rotated slot or a displaced entry can
finish on a different part of the curve.

On a 12 mm hole the estimate is 4.999882 and 1.003014 mm. On a 36 mm
hole and a 64 × 36 mm axial slot the estimate is 5.000124 and 1.000071 mm.
The outside dimensions remain unchanged. The six decimals are for
comparing files and do not describe a physical machining tolerance.

Look for **Estimated finish** in the editor. The amber dots show the
two positions. The LT8 cut list also shows the estimated distances.
For exactly 5 and 1 mm, tick **Set finish** and leave those values
in the boxes. Clear the setting to follow changes to the hole or slot size.
In a script, use `tube-feature-change` with `--finish_begin=5` and
`--finish_last=1`, or use `--auto_finish=true` to recalculate.

On a hole, **Join along bar** places the two joins between semicircles
on the diameter parallel to the bar. Clear it to join across the face.
This keeps the hole dimensions and entry location. The two closing
positions appear in amber in the enlarged view.

For other joins on a projected hole, tick **Arc angles** and enter
**First join** and **Second join**. Measure each from positive Along
toward Across in the head view. Use two different bearings in the
range 0° to just below 360°. A start at a join uses it once. If the
start lies part way round an arc, the two parts share a spacing grid.

On a projected hole, a hole on a flat or a flat slot with separate
caps, **Extra stops** allows one or two distances between **Begin finish**
and **Last span**. Give all distances in descending order with at least
0.001 mm between them. Each stop divides a span without turning off
the laser. Set **Extra stops** to zero or give `--finish_stops=none`
to keep the other distances and remove only the intermediate stops.

On a flat, an entry just before the positive axial radius can pass
through that point as one turn. The point stays on the grid. An
explicit stop there or a join along the bar keeps a division there.
**Copy to job** can retain this finish when the start, sample at the
radius and the following joins agree. A split slot keeps the grid
from its tangencies. A short interval can appear on either side of
the start. Check **Cap run** before using extra stops. A grouped cap
needs its own measurements (TL433–436, TU702–708).

Use `tube-info --points=true` for `finish_preview`. The first and last
positions are `begin_uv` and `last_uv`. All positions are listed under
`stations_mm` and `stations_uv`. The preview also gives `join_along`
and any custom `arc_joins_uv`, in mm relative to the opening centre.
The `basis` field in the preview and in `tube-lt8` → `programs` →
`cuts` → `finish_plan` is `estimated-quarter`, `specified` or
`nominal`. A nominal distance longer than the opening produces no
corresponding division. Check the prepared points on very small holes.

For a projected hole or slot the distances follow the outside of the cylinder.
The coordinates still describe the view along the head. A projection
away from the centre line can take more travel on one side of the hole
than the other. Automatic mode estimates a join along the bar when a
quarter of the drawn circle is at most 5 mm. On a small centred hole
with that join the study also estimates the intermediate point spacing
from a curve through chords. Both closing positions stay fixed. Other
projections use the actual outside distance without this adjustment.

For a projected slot the view along the head still shows straight
sides. The actual cut can curve along the tube wall. Where a side
passes over the crown, the post can start a new face at that point.
The nearest end of a slot can also be divided by an entry or a closing
position. The two caps keep their own tangencies. **Arc angles**,
**Join along bar** and **Extra stops** are unavailable on projected slots.

A saved transverse slot can also have a slightly different **wall
height at entry**. On **Copy to job**, measured finishes can bring
that height across for a centred, untabbed slot. Both sides and both
rounded ends must support the fit. A new slot uses the nominal cylinder.
The height stays with the slot after reopening a job. An opposite copy
reverses the transverse entry coordinate.

**Set finish → Clear guide** returns to the nominal projection, keeping
both closing distances. Clear the reading before resizing the slot,
changing the diameter or moving the entry. `tube-info` with points
reports `projection_reading` in the finish preview. The LT8 study
shows it in the finish plan.

```sh
nestpro tube-feature-change DEMO.snjob --part=1 --feature=1 --clear_projection_reading=true
```

The approach spacing and guide curves are estimates. Each contact
can move by up to 0.001 mm relative to the nominal walls. The study
reserves that amount within the chord tolerance. The estimate applies
to shallow slots whose radius is 20 to 40 percent of the outside
radius and whose half straight is at most half the cap radius. The
furthest point is within 55 percent of the bore radius. A slot that
does not meet those conditions keeps its nominal walls.

The inside of a projected opening can turn more sharply than the
outside. The estimated LT8 study uses both turns for circular holes
and slot caps.
On untabbed projected holes, slots and rectangles it also checks the
curve across the whole interval at both walls. The 0.02 mm chord
tolerance describes geometric sampling. It does not predict the size
or finish of the cut.

```sh
nestpro tube-feature DEMO.snjob --part=Round --kind=slot --length=14 --width=8 --angle=90 --around=0 --projected=true --along=135 --entry_angle=0 --finish_begin=5.15 --finish_last=1.25
nestpro tube-feature DEMO.snjob --part=Round --kind=hole --along=85 --around=90 --projected=true --diameter=16 --across=3 --finish_begin=5.013 --finish_last=0.995
nestpro tube-feature DEMO.snjob --part=Channel --kind=slot --face=side --along=130 --length=40 --width=20 --entry_angle=355 --finish_stops=4,1.0025
nestpro tube-feature-change DEMO.snjob --part=Round --feature=1 --arc_joins=45,225 --finish_stops=4,3
nestpro tube-feature-change DEMO.snjob --part=Round --feature=1 --finish_stops=none --join_along=false
nestpro tube-feature-change DEMO.snjob --part=Angle --feature=1 --finish_begin=5.01 --finish_last=1.005 --join_along=true
nestpro tube-feature-change DEMO.snjob --part=Angle --feature=1 --auto_finish=true
nestpro tube-import-bpf DEMO.snjob --file=DEMO.bpf --material=steel --finishes=true
```

Use **Copy measured finishing spans** or `--finishes=true` to carry these
dimensions into the job. Check `drawing.finishes` in `tube-bpf` first.
The reader checks each fitted edge, its joins, continuity and the order
of the boundaries. The first and last closing distances must be within
0.025 mm of 5 and 1 mm. On a projected circle they can enclose up to
two intermediate stations. If neither ordinary diameter fits, the reader
can recover two arc bearings within 1° of opposite. It requires a single
fitting layout. `measured` identifies the cut and feature. `skipped` lists
eligible flat and projected feature numbers that keep automatic settings. When there are
no measurements, omit the option. Copying the lead is independent.

### Rectangles wrapped around round tube

Set **Around**, **Width** along the tube and **Height** along the outside.
For a sharp rectangle with the standard entry and no tabs, set **Begin
finish** and **Last span** in Part 3D or supply the distances in mm.

```sh
nestpro tube-feature job.snjob --part=1 --kind=rectangle --along=155 --around=20 --width=12 --height=50 --finish_begin=12 --finish_last=3
nestpro tube-info job.snjob --part=1 --points=true
```

The example fits a 50 mm diameter tube. A guide at two-degree intervals
shapes each curved side of eligible openings between 4° and 180°. The
two short steps can be at different ends. The automatic spacing is an
estimate. Other sweeps use ordinary surface tracing.

When copying an original, choose measured finishes or use
`tube-import-bpf --finishes=true`. Look for **Measured wrapped sides**
or `finish_preview.wrapped_reading`. The copy needs both straight sides,
all seven cutting runs and a unique fit for each uneven grid. Moving the
opening keeps the two directions and entry offset. To resize it choose
**Clear wrap** or `tube-feature-change --clear_wrapped_reading=true`.
The closing distances remain. To return to automatic finishing use
`--auto_finish=true` on its own.

Six openings on two drawings reproduced all 524 indexed contacts and
all six blocks with measured choices. These examples cover three arc
lengths. See TL445–447, TU728–736 and TUB-235.

### Short returns on a narrow rectangle

When the two finishing stations sit on opposite sides of a corner, the distances
on both straights matter. Copy with **Copy measured finishing spans** or
`tube-import-bpf --finishes=true`. Look for **Short returns** in Part 3D.
Hover over **Clear returns** to see the four lengths and the two small
differences at the corners. The program review shows the same readings.
In `tube-info`, inspect `finish_preview.rectangle_reading`.

Moving the opening keeps the readings. To change its size or entry,
use **Clear returns** or `tube-feature-change --clear_rectangle_reading=true`
on that feature. The change keeps the lead and finish distances.
The sides must be straight, the window must sit on one face and the
measurements must agree with its dimensions within 0.00000001 mm.
This precision matters at an exit decision and at rounding boundaries.

On the saved set, 20 of 80 flat rectangles closed across a corner.
Using the independent lengths and joins resolved five exit changes
and two movement differences. All 80 blocks agree with the available
inputs. The saved set contains no channels. A separate generated angle
tests the two joins, editing, job reopening and package review.
Another 240 generated cases check 10 widths, eight heights and three
pairs of independent corner differences.
TL425–426, TU671–676. Other shapes and widths still need comparison.

### Keep a straight run with the end of a slot

On the flat side of a tube, angle or channel, pick a continuous slot
in **Part 3D**. Turn on **Set finish**. **Cap run** is the length of
straight travel grouped with the rounded end on each side of each cap.
At zero, each join is at the tangent point. Leave at least 0.001 mm
between the two runs on each straight. The four squares in the entry
preview mark these joins. Hover over it to enlarge the view. A change
in grouping can move the intermediate contacts and the restart marks
without changing the hole dimensions.

```sh
nestpro tube-feature DEMO.snjob --part=Mount --kind=slot --face=side --along=145 --angle=17 --length=32 --width=14 --cap_run=2.6
nestpro tube-pattern DEMO.snjob --part=Mount --feature=1 --stations=2 --pitch=100 --opposite=true
nestpro tube-info DEMO.snjob --part=Mount --points=true
nestpro tube-feature-change DEMO.snjob --part=Mount --feature=1 --cap_run=0
```

**Measured caps** appears on a copied drawing only when the four
joins and both rounded ends support a small elliptical correction.
Use `--finishes=true` on import to include this reading. The full
curve must stay within 0.001 mm of the nominal slot. The fit stores
dimensions and the order of the guide on each end. It does not store
the original point list. Two saved examples share the same size.
Their complete cut blocks match with the measured inputs. The guide
spacing is an estimate for other examples.

The entry must then be on a straight between the joins. Before
resizing, select **Clear reading** beside **Nominal caps** or use
`tube-feature-change --clear_cap_reading=true` on that feature.
This retains the cap run and both closing distances. Changing
the run also removes the reading. Clearing **Set finish** or using
`--auto_finish=true` clears all these choices. See TL389–TL393,
TU546–TU568 and TUB-202.

### Measured spacing on a projected hole

When copying an eligible drawing with **Copy measured finishing spans** or
`tube-import-bpf --finishes=true`, the app can retain how closely
the intermediate contacts are spaced around a projected hole. The
measurement is a small change in distance along the outside of the
tube. It never changes the opening size or supplies a cutting command.
The entry, arc joins, closing positions and final contact stay fixed.

The faces and nominal grid must agree. A small centred hole keeps its
usual guide when that guide already fits. A near-axial entry can have
one additional short interval at the start, subject to the same circle,
wall and tool checks and with no extra laser switch. The app retains
at most 32 controls and at most half the interior measurements. The
largest shift allowed is
0.00005 mm. A new path still has to meet the length, angle and chord
checks on both walls. Such small differences matter for comparison
of printed words. They say nothing about the precision of a machine.

In Part 3D choose **Clear spacing** to retain the closing distances
and joins with the ordinary spacing. Moving or rotating the same
hole along or around the bar can retain the measurements. A reflected
pattern uses new spacing. Changing a measured dimension requires
clearing the reading or importing a new one.

```sh
nestpro tube-info job.snjob --part=1 --points=true
nestpro tube-feature-change job.snjob --part=1 --feature=1 --clear_arc_spacing=true
```

Inspect `finish_preview.arc_spacing` for the number of stations,
largest adjustment and residual in mm. On 56 holes in four drawings,
the fit retained 32 stations and the maximum residual was below
0.00000167 mm. All 56 blocks matched, including the restart, extension
and exit distances. For dense readings the fit minimises the largest
spacing error. Within the final 2 mm it works back from closure using
the measured chord lengths on the outside. It checks both the chord
positions and the measured bearings. No program text is used for this
calculation. The four drawings were used to study the fit. Independent
drawings are needed. See TL416–417, TL448, TU631–639, TU737–739 and
TUB-214.

A second fit handles several short runs with a common change in pitch.
Look for `pitch_change` as a fraction and `first_interval_mm` in the
same preview. Each counts as one control. The fit uses the outside
distance, with more weight near entry and closure. If either tolerance
fails, the hole keeps calculated spacing. The short first interval and
the change of pitch are estimates tested on the four separate end
repair proposals. They remain part of **Clear spacing**. See TL460–462,
TU762–766 and TUB-246.

## Choosing where a closed end starts

Under **End cuts → End start positions** choose the left or right
start. Measure around the outside from the centre of Top toward Side,
in mm. The left and right cuts travel in opposite directions. The
dimension always uses the same direction. A selected left cut needs its
own space on the bar. The study places separate spans 5 mm and 1 mm
before returning to the chosen position, following the finished edge
around corners and along returns. An angle or channel already has its
starting toe.

```sh
nestpro tube-end DEMO.snjob --part=Box --end=right --start_at=65
nestpro tube-end DEMO.snjob --part=Box --end=left --auto_start=true
```

For a measured profile that crosses the chosen position more than
once, use **Choose by setback** or add `--start_setback=14` to choose
the edge 14 mm into the part. A new `start_at` replaces any previous
setback selection. The app refuses a start on an axial shoulder.

### Keeping a straight run beside the bend

For square or stepped ends of box tube, **End cuts → Corner runs**
adds a division on the flat beside each bend without adding a pierce.
Measure from the tangent where the flat meets the bend. Choose a distance
less than half the shortest flat. The outside corner radius must be at
least one and a half walls. A left run requires a separate start cut.
Clear that run to allow a shared start again.

```sh
nestpro tube-end DEMO.snjob --part=Box --end=both --corner_run=3
nestpro tube-info DEMO.snjob --part=Box --points=true
nestpro tube-end DEMO.snjob --part=Box --end=left --corner_run=0
```

Check `ends[].corner_run_mm` in the drawing. A recovered drawing carries
this dimension only if all eight tangencies have straight spans and the
seven longest agree. One may be shorter at a shoulder or another division.
The study resamples the finished flats and complete rounded turns after
moving the start and placing the closing spans. The bar trim keeps its
own sampling.

In the LT8 **Cuts** view, compare the drawing length with **Programmed X**.
A piece can need only one separation cut at X zero when a stock trim or a
shared end already provides the start. Such a program has a zero-width X
interval. The full length still counts on the bar. The two limits are in
`programs[].programmed_x_mm` in the LT8 review.

## Drawing a measured end

In **End cuts → End profiles**, enter pairs of distances in mm. The
first number measures around the outside from the centre of Top
towards Side. The second is the setback into the part from that end.
Use `end` for the full perimeter and repeat the first setback there.
Keep at least one zero setback to hold the full drawing length.

```sh
nestpro tube-end DEMO.snjob --part=Frame --end=left --profile="0,0 8,0 16,10 12,18 22,18 30,0 end,0"
nestpro tube-info DEMO.snjob --part=Frame --points=true
```

This example suits an 80 × 50 mm sharp box. The cut comes back from
16 mm to 12 mm while increasing the setback to 18 mm. At 14 mm around
the surface it leaves a short strip of metal, a gap, then the main wall.
The developed and solid views retain both pieces of metal. A return
can stay within a face. It must clear the wrap seam, the corner and the
opposite end. Inspect the full outline near other features.

**Apply profile** replaces the whole end. Clear it with **Square end**
or `--square=true`. Keep the opposite tool transverse. For an angle or
channel, use a leg cope. To test a recovered end through the post,
require `--require=rectangular+end-profile+native-study`.

On a sharp box end, a shoulder, its chamfer and the next straight
are separate runs even when they use the same flat. The face centre
need not split the straight. At the corner, watch the tool turn before
it reaches the tip. It keeps the direction at the tip while the face
normal changes. For a measured slope the drawing vertices matter.
The study estimates extra points on sparse turns and closing distance
on curves. An absent drawing vertex cannot establish a previous start
or an extra straight division.

## One opening across two flats

Choose **Add feature → Kind → Contour**. Set the anchor as for a hole.
Supply each vertex as offsets along and across from that anchor in mm.
Pick a vertex to edit it, or paste the outline in **Contour points**.
Repeat the first vertex at the end. On round tube the outline wraps at
the chosen angle. On box tube, angle and channel the Across dimension
can continue over corners.

```sh
nestpro tube-add DEMO.snjob --name=Frame2 --section=rectangular --width=80 --height=50 --wall=3 --corner=0 --length=250
nestpro tube-feature DEMO.snjob --part=Frame2 --kind=contour --face=top --along=105 --across=-34 --path="-18,-18 18,-18 18,12 -18,11 -18,-18"
nestpro tube-split DEMO.snjob --part=Frame2 --feature=1 --face=side --across=19 --gap=0.5
```

The opening starts from Top and continues onto Side. The red edges stop at
each flat boundary in the unrolled view. The solid and path review show
one continuous cut. On a sharp corner the tool starts to turn on the flat
before the surface normal changes.

**Split scrap** inserts an open cut along the bar inside the selected
opening. It becomes feature 1 in this example, moving the opening to
feature 2. Keep both ends clear of the opening edge. A split requires
one untabbed opening, one flat and more than 5 mm of travel. If moving,
removing or reordering a feature strands the split, fix its position or
remove it before programming. Select `--require=corner-opening+editable-split+native-study`
to require a passing fresh study with both features on one part.

### One window across angle or channel

Choose **Contour** on the first face. Negative Across follows the order
in the face table. From Side on a U this runs down the first leg, across
Bottom and up Other side. Across in the feature panel locates the anchor.
The offsets in the point list start there. The panel shows their limits
at the two free edges. Leave room at both toes. Keep ordinary holes,
rectangles, slots and surface marks on the available flats.

For example, use a U 100 mm wide, 60 mm high with a 4 mm wall. An outside
radius of 2 mm gives about 79.142 mm between adjacent centres. This
24 mm window runs from one leg onto the other. The split is down the
middle of the bottom face.

```sh
nestpro tube-add DEMO.snjob --name=Rail --section=channel --width=100 --height=60 --wall=4 --corner=2 --root=6 --toe=2 --length=360
nestpro tube-feature DEMO.snjob --part=Rail --kind=contour --face=side --along=110 --path="-12,0 12,0 12,-158.283 -12,-158.283 -12,0"
nestpro tube-split DEMO.snjob --part=Rail --feature=1 --face=bottom --across=0 --gap=0.25
nestpro tube-info DEMO.snjob --part=Rail --points=true
```

Read `section.heel_pitch_mm` and `faces[].window_across_mm` for the full
reach from a face centre. Add the anchor Across to each entered offset
before checking those limits. Each entered window reports
`crosses_heel`. At the root inspect the tool direction and the distance
through the material. An inside exit can reach a second opening even
where the outside edges are clear. Check the complete cut in Part 3D
and the individual edges on the unfolded faces.

The turning method is estimated. It follows the actual inside root and
outside arc, with separate distances along each. For a bevel the end
margin uses the nominal plane. The split needs a straight line inside
the waste on both surfaces, clear of the turning zone. Check a saved
example with `--require=channel+heel-opening+editable-split+native-study`
on `tube-bench`. This requires a matching channel with all those
conditions. No existing paired example covers this window.

### Finishing an entered window

In **Part 3D**, select the contour and choose **Set finish**. Measure
**Begin finish** and **Last span** backwards from the repeated start
point. Follow the outside across each bend. The numbers stay in mm,
including over a heel or around round stock. Hover over the small
drawing to check the waste-side pierce, entry and both amber stops.
A stop exactly on a corner uses the existing point.

For the channel above, set the last 35 mm and 2 mm of the window
before adding the scrap split. The split is a separate cut.

```sh
nestpro tube-feature-change DEMO.snjob --part=Rail --feature=1 --finish_begin=35 --finish_last=2
nestpro tube-info DEMO.snjob --part=Rail --points=true
nestpro tube-feature-change DEMO.snjob --part=Rail --feature=1 --auto_finish=true
```

Check `entry_preview` and `finish_preview.stations_uv` in the same
coordinates as the entered path. The ordinary automatic distances
are 5 and 1 mm. If the whole opening is shorter than 5.001 mm the
study uses thirds and reports `estimated-window`. A window does not
use arc joins or extra intermediate stops.

**Copy measured finishing spans** or `tube-import-bpf --finishes=true`
can retain two straight closing runs on a flat. A finish on a radius,
a missing join or a last side too short to confirm both positions
leaves the measurement unavailable. Check `finishes.contour_openings`,
the measurements and the skipped feature numbers before using them.

All four single-wall and eight corner windows on box tube reproduce
their cut blocks with measured inputs. All 1,372 indexed product
contacts align, with some signed front-angle differences up to
0.00541°. A separate set of 10,080 generated windows checked the two
travel directions, turn spacing and material thickness between
the outside and the inside, including 7,200 on angles and channels. Those checks
do not establish how the original post handles open-section windows.
See TL439–444, TU713–727, TUB-77, TUB-169 and TUB-233.

## Cutting a hole from one direction

On round stock **Fixed head** measures the shape in the plane facing the
head. The study starts the lead perpendicular to the wall and turns
to the chosen direction by the edge of the opening. That direction
stays fixed along the product edge. Across is the lateral
offset from the centre of the bar as seen from there. Leave the box clear
to wrap the drawing around the outside and turn the tube along the path.
The same diameter gives different openings with the two methods.

```sh
nestpro tube-add DEMO.snjob --name=Sleeve --section=round --width=40 --wall=5 --length=300
nestpro tube-feature DEMO.snjob --part=Sleeve --kind=hole --along=80 --around=90 --projected=true --across=2 --diameter=16
nestpro tube-feature-change DEMO.snjob --part=Sleeve --feature=1 --around=270
nestpro tube-info DEMO.snjob --part=Sleeve --points=true
```

Both sides of the projected opening must clear the bore. The example
has an inside radius of 15 mm and the outside edge of the hole is 10 mm
from the head centre line. The preview checks both skins and whether two
features cross between them. To return to a wrapped outline set
`--projected=false --across=0`. Use `--require=round+projected-feature` to
require an editable example in the reference set.

## Marking on the surface

In **Part 3D**, choose **Mark** and enter text or a single stroke. Use
the existing Rail example for these commands.

```sh
nestpro tube-label DEMO.snjob --part=Rail --face=side --along=200 --text=U-01 --height=12
nestpro tube-feature DEMO.snjob --part=Rail --face=side --along=200 --across=-11 --kind=mark --path="-26,0 26,0 26,3" --joins=2
nestpro tube-info DEMO.snjob --part=Rail --points=true
```

The label is centred on the anchor. Use `--angle` in degrees. Each
continuous stroke becomes an editable mark. To change the wording, remove
the strokes and add the new label. In a path, each pair is a displacement
along and across in mm from the anchor. Repeat the first pair to close
a mark. An outline made this way leaves the metal inside it in place.
Use `--around` on round tube, adding `--projected=true` for a fixed head.
The stock check catches marks crossing an opening even at the seam.

The example starts a second span at point 2 of the stroke. Select an
interior point in Part 3D and tick **Join spans here**. It shares one
contact between spans while the laser stays on. For several joins use
`--joins=2,5` in increasing point order. The first point is number 1.
Use `tube-feature-change` with `--joins=none` to remove the joins. A new
`--path` replaces the old joins. Adding a point in the editor keeps
each existing join with its vertex. Separate strokes need separate
marks.

The run and nominal paths report marking length separately. A mark adds
no pierce or lead. Only points with `mark_to_next` draw a mark to the next
point. The same mark cannot also have `cut_to_next`. Validate the process
settings separately. The saved marking examples are all on round tube.

### Chord starts and measured marks on round stock

A mark normally follows the cylinder. A closed stroke from a 3D
drawing can start partway along a straight chord instead. To draw
this in **Part 3D**, close the stroke and select **Join spans here**
at point 2 and at the last distinct point. Centre point 1 between
those neighbours on the unrolled drawing and select **Chord start**.

For example, use a 50 mm outside diameter on a new part named Round.

```sh
nestpro tube-feature DEMO.snjob --part=Round --kind=mark --around=0 --along=80 --path="0,0 0,0.25 3,0.25 3,-0.25 0,-0.25 0,0" --joins=2,5 --mark_chord=true
```

The centre of that chord sits about 0.00125 mm inside the circle.
The stroke finishes at the same point. For an imported part, review
**LT8 from BPF → Copy to job → Copy mark heights**, or inspect
`drawing.mark_heights` with `tube-bpf`. Select `--mark_heights=true`
on `tube-import-bpf` to retain the checked heights. Review skipped
marks separately. The default copy stays on the nominal cylinder.

**Mark heights** in Part 3D shows the number and largest magnitude
of the radial offsets. Hover for point numbers or read the full
`kind.mark.heights` in `tube-info`. Positive values move outward.
These are dimensions of the drawn stroke. Stock diameter, stand-off
and tool direction stay unchanged. Moving or rotating the entire
mark keeps the readings. Replacing the path or editing its vertices
clears them. **Clear heights** or `tube-feature-change` with
`--clear_mark_heights=true` keeps all the points and joins on the
nominal cylinder. Use `--mark_chord=false` to change only the start.

Each measured vertex must stay within 0.0025 mm of the cylinder.
The estimate keeps radial deviations at a resolution of 0.000001 mm,
including each shared vertex once. The whole move must stay within
the 0.02 mm inward chord limit. The stroke must close without a jump
and need no extra contact between its points. Recheck on a different
tube or with a different process. TL423–424 and TU661–670.

## Metal left between openings

In **Part 3D**, clear the feature selection to see **Cut spacing**.
The two numbers measure the web on the outside and inside of the
section. **First opening** and **Second opening** select the closest
pair. Set **Minimum web** in mm to check a drawing requirement. Set
it to zero to turn the limit off. The app still checks for overlaps.

On a channel the measurement follows the metal around the heel.
There is no shortcut from one free edge to the other. On a box a
cut can pass through a corner. On round tube the cut can cross 0°.
A projected opening can give a tighter gap on either surface. Both
numbers matter.

```sh
nestpro tube-add DEMO.snjob --name=Post --section=channel --width=100 --height=60 --wall=4 --corner=2 --root=6 --toe=2 --length=400
nestpro tube-feature DEMO.snjob --part=Post --kind=hole --diameter=8 --face=side --along=100 --across=-14
nestpro tube-feature DEMO.snjob --part=Post --kind=hole --diameter=8 --face=bottom --along=100 --across=34
nestpro tube-clearance DEMO.snjob --part=Post --min_web=15
nestpro tube-info DEMO.snjob --part=Post
nestpro tube-feature-change DEMO.snjob --part=Post --feature=2 --along=140
```

In this example the outside web is 23.1416 mm. The inside web is
13.4248 mm. The second hole needs moving to meet the chosen 15 mm
limit. Short webs stay editable. Resolve them before creating a
part program, a bar program or an LT8 study. A copy keeps the limit.
`web.closest` gives both distances and the two feature numbers.
`web.below_minimum` counts all failing pairs. `web.conflicts`
shows the tightest pair for each affected feature, removing duplicates.
`web_error` explains an unavailable measurement.

These are estimated distances on the two nominal surfaces before kerf.
The check uses complete opening edges even where tabs are planned.
It excludes marks, waste splits, leads and end cuts. A separate check
covers end clearance. A pass cannot establish the minimum through the
wall, process allowances, heat effects or head clearance. Use the
drawing and process requirements for the actual work.

## Keeping cuts away from a weld

For round and box tube, open **Part 3D**, clear the feature selection
and use **Weld seam**. Choose the angle on round tube or a face and
signed distance across on box tube. Use the same signs as a hole.
**Find position** puts the line where it has the most room on this
drawing. **Not set** removes it. There is no assumed seam on angle or
channel.

Set **Keep clear** to the required distance in mm from the weld centre
line, including any allowance you need for seam width. Zero still shows
crossings. A positive requirement blocks offline programming if the
gap is short. A fixed-direction hole can meet the seam between the
surfaces even when both visible edges clear it. The check includes
marks on the outside and splits in waste. It excludes end cuts,
lead moves, kerf, thermal effects and actual variation in the stock.

```text
nestpro tube-info DEMO.snjob --part=1 --points=true --suggest_weld=true
nestpro tube-clearance DEMO.snjob --part=1 --weld=auto --weld_clearance=5
nestpro tube-clearance DEMO.snjob --part=1 --weld=top --weld_across=12
nestpro tube-clearance DEMO.snjob --part=2 --weld=round --weld_around=90
nestpro tube-clearance DEMO.snjob --part=2 --weld=off
```

The examples use a rectangular first part and a round second part.
**tube-info** can suggest a position without changing the drawing.
**tube-clearance** saves it. Moving a cut keeps the chosen weld in
place. A later change of position keeps the clearance unless you
change or remove it. The minimum web between openings is independent.

Every piece with a specified weld on a given bar must agree on where
it goes. The bar plan, printout and program reviews show the required
position. On the printout the purple diamond locates the weld on the
end view, with positive Y to the right and Z up. Check it on the actual
stock. No search or alignment command
is added to the LT8 program. A saved part angle and a BPX request for
alignment are separate items. A missing request stays unknown. All
nine checked orders had alignment off. Enabled alignment, variations
in stock and machine behaviour still need independent checks
(TL322–323, TU337–346, TUB-165).

## Checking a part before nesting

**LT8 from BPF → Checks → Part nesting** shows both drawing length and
geometry span. On a piece starting at the bar trim, the furthest cut
can be well short of the drawing end. A blank with just a separation at
zero has a span of zero. Keep the drawing length when ordering stock.

Run `tube-bench --folder=paired-parts --nesting=true` to require a
matching part nest as well as the strict program checks. Missing
records fail this check. For unshifted metric paths, the comparison
checks lengths, cut references, trim types and limits to an estimated
0.005 mm. Shaped samples must use distinct positions and have the recorded
extremes. A saved common-cut entry describes a possibility. It does
not prove two parts will fit together.

For a shaped end the software compares the outside edge at each degree
around the bar. It follows each line of the cut in order. Where several
segments pass the same degree, the one closest to the end of the bar sets
the edge there. On open stock the short extensions beyond the toes count.
There is no invented edge across the opening.

On 11 of the 100 shaped ends, the raw cut reaches 0.33 to 0.87 mm further
in than the outside edge. All 100 outlines agree with the saved positions.
The report keeps the difference from the raw cut box in
`inner_difference_mm` and shows the profile comparison separately.
An edited interior sample can fail this check even with unchanged limits.
Use `--require=angle+shaped-end` to require a matching shaped angle. Tilted
and shifted ends, other versions and channel examples still need checks.

### Checking both ends against the actual cuts

Select **Part ends** on an LT8 study or a saved part. The high end
starts the piece. The low end separates it. Choose **Cut 1** at a separately
cut start to inspect the first contact. Use the separation link to
see the last contact. A supplied start uses the edge already prepared
on the bar. Check the bar plan before assuming a shared edge.

The type describes what happens at the two ends. An angle and a tube
can have the same type.

| Type | Start | Separation | Paired examples |
| --- | --- | --- | ---: |
| 1 | Supplied | Square | 21 |
| 2 | Shaped | Square | 10 |
| 3 | Shaped | Shaped | 45 |
| 3 | Square | Shaped | 0 |
| 4 | Square | Square | 1 |
| 5 | Supplied | Shaped | 0 |

**Two combinations give type 3.** A channel with a separate square
start and a mitre at the far end keeps both cuts. The type alone
would recover two shaped ends. Look for
`end_check.type_alone_loses_start` and check `start` and
`separation` separately. A type of 99 on an old drawing can take a
regular type from a separate end index for that specific machine.
The app reports both values. There is no example of this substitution
in the paired set.

The independent CAM reader kept the square start and shaped
separation on 192 generated programs, 24 on each of eight section
orientations. It also matched 1,115,302 other field values on
those drawings. The reader test used expanded CAM text. The internal
check reopened all 192 three-piece bar layouts. No paired original
with this end combination was available (TL481–483, TU846–848,
TUB-171).

Hover on a chart to read X and tilt at any occupied degree. Follow the
outline from the top towards negative Y. A dot marks a saved row.
A change to either X or tilt needs a row. A blank sector has no value. Approach and departure angles use the tool
direction towards positive Y. The two angle readings run in opposite
directions.

The app checks the drawing before individual cut shifts. It compares
the geometry limits separately from the cutting limits. First round the
two geometry limits as stored, subtract them, then round the difference
for the span. The older `cut_span_mm` key in the nesting report keeps this
span. Use `cut_limits_mm` for the actual programmed extremes.

```text
nestpro tube-lt8 DEMO.snjob --part=1 --settings=DEMO.ini --grade=FE --end_check=true --cam_check=require
nestpro tube-bpf --file=DEMO.bpf --end_check=true --paths=true
nestpro tube-import-bpf DEMO.snjob --file=DEMO.bpf --material=steel --end_check=true
nestpro tube-bench --folder=references --end_check=true --rebuild=true
nestpro tube-bench --folder=references --require=angle+packed-ends+part-type-3+open-end-sector
```

* On new work, inspect `programs[].end_check`. The estimate uses the
  start treatment of each program, builds both ends, packs them and
  reads them back. It assumes zero offsets and no shared-cut settings.
  Confirm real alignment, clearance, trim and stock before use.
* On a saved part, inspect `verification.end_check`. The part index and
  the nesting record list the ends in opposite order. The check compares
  both records with the unshifted cuts, including the full signed angle,
  printed limits and distinct degree rows. It compares packed bytes when
  present. A raw XML record can pass the field check only.
* For the folder, `--end_check=true` also requires the strict saved
  program tests. `verification.ends` keeps calculated profiles, matching
  rows and complete packed matches separate. Use `part-ends`, `end-angles`,
  `end-rows`, `packed-ends`, `target-end-type`, `part-type-1` through
  `part-type-5`, `square-then-shaped`, `both-shaped`, `common-square`,
  `common-shaped`, `common-span` or `open-end-sector`
  to require examples. Combine cases with a plus sign to require them
  on the same part.
* For a shared end, inspect the gain and both offsets. The saved entry
  only describes eligibility. The paired bar layouts give no evidence
  that the two neighbouring pieces can use the same cut.
* Leave off `--end_check` to study an incomplete record. The ordinary
  nesting test measures the physical distance independently. A small
  difference within 0.005 mm can still fail the exact row test.

### A tilted cut on angle or channel

In **Part ends**, hover on the chart to inspect the signed tool tilt
and X at the same station. The upper line shows X and the lower line
shows tilt. The upper and lower limits can come from different visits
to a station. The correction for the far wall can move X outward by up
to one nominal wall. The actual distance travelled through a heel can
be longer. **Package** reports tilted wall exits separately.

For example, make a channel with a compound cut on each end. The
settings must include the section, material and tilting head.

```sh
nestpro new DEMO-CHANNEL.snjob
nestpro tube-add DEMO-CHANNEL.snjob --name=Crossmember --section=channel --width=80 --height=50 --wall=3 --length=500 --qty=3
nestpro tube-feature DEMO-CHANNEL.snjob --part=1 --face=bottom --kind=slot --along=221 --length=30 --width=8
nestpro tube-end DEMO-CHANNEL.snjob --part=1 --end=left --top=12 --side=-7
nestpro tube-end DEMO-CHANNEL.snjob --part=1 --end=right --top=-13 --side=-24
nestpro tube-nest DEMO-CHANNEL.snjob
nestpro tube-lt8 DEMO-CHANNEL.snjob --bar=1 --settings=DEMO.ini --grade=FE --settings_check=true --paths=true --cam_check=require --end_check=true --package_check=require
```

* The drawing left end is the start at high machine X. The right end
  is the separation at low X. `profile` gives X in mm. When tilted,
  `profile_tilt_deg` uses the same station keys. Inspect `runs` before
  expanding a row. A gap stays empty even when both sides have the same
  value and the next occupied sector needs no new row.
* `peak_tilt_deg` is the greatest magnitude. `max_shift_mm` measures
  the largest wall correction. `max_angle_error_deg` compares stored
  and calculated tilt. A range of 0.1 mm or less can store only its
  limits. When `limits_only` is true the displayed positions come
  from the cut and there are no saved angles to compare.
* On a compound mitre the actual long point can lie under a toe or
  between two samples. When the outside path falls short of the
  drawing length, the check fits a plane to each inclined end. It
  requires a complete turn or a continuous toe-to-toe path and
  compares `plane_limits_mm` with the drawing. `cut_limits_mm` still
  reports just the programmed motion.
* `package_check.contacts` reports the physical tilted wall range,
  the number of contacts leaving through a free toe and any missing
  exits. `first_unresolved_tilt` gives the first cut, face and point
  starting from 1. `first_unresolved_mm` gives X, Y and Z. Review
  the root and tool direction before relying on a cut with no
  verified exit. This condition blocks a package match.

**Locating a missing exit.** Check **Part 3D** before choosing a target.
For each inclined end, `tube-info` reports `ends[].tilted_wall`.
With `--points=true`, look up the first missing exit at
`path[first_unresolved - 1]` on that end. A `toe_exit` can have zero
travel. A point with no verified exit has no `stock` entry. Use
`--end_walls=true` to require this check. After a drawing change, nest
again and review the prepared package.

In **Package**, **Show missing exit** opens **Path** at the first
matching cut and prepared point. For a script, use `--paths=true`
with `--package_check=report`. The two numbers in
`package_check.contacts.first_unresolved_path` start at one. Count
points across every face in that cut, including leads. Look at
`first_unresolved_tool` and `first_unresolved_mm` for the tool
direction and position. The link appears only if the position and
direction match on the same cut. Heading changes and inserted stops
can change the point numbers between drawing, CAM and review.

In `tube-coverage`, an end with only limits cannot satisfy
`end-rows` or `open-end-sector` (TU842–845).

The numerical comparison covered 97,454 occupied stations on
2,400 generated paths. On 208 ends across eight section orientations
it also matched all 37,763 calculated row pairs before omitting the
tables on short ranges. A separate check reopened 104 three-piece bars.
In a wider test of 4,800 combinations of end cuts and sections, 4,785
fit the estimated stock. The other 15 had 150 contacts without an
identified exit at a sharp heel. Each of those 15 failed a separate
package review. The saved set has no tilted ends or channels. These
are software checks. The bevel allowance on a production bar,
approaches, handling and machine acceptance still need independent
evidence (TL476–480, TU829–841, TUB-262).

## Making an editable copy

Run **LT8 from BPF** and look under **Checks**. If the whole part is
recognised, **Copy to job** shows the dimensions, source grade, features
and fit. Choose a job material, name and quantity. **Add editable copy**
opens the new design in Part 3D. A rejected copy leaves the original
review available and gives the first problem. The source file stays
unchanged. Nest the order again after adding or changing parts.

```sh
nestpro tube-bpf --file=part.bpf --out=checked.json
nestpro tube-import-bpf DEMO.snjob --file=part.bpf --material=steel --name=Copy --qty=2
nestpro tube-info DEMO.snjob --part=Copy --points=true
```

A copy needs matching part nesting, a consistent stock profile when
present, and unshifted metric paths. Supported ends include square cuts,
recognised leg copes, single-axis radial mitres, square-shouldered steps
and measured profiles on box and round tube.
A front stock trim can supply the first end. The importer checks each
hole, rectangle, slot or continuous mark. Some skew windows and openings
that continue across box corners can be recovered as entered contours.
On angle and channel a window spanning a heel also needs matching
contacts, normals, tool directions, wall depths and recorded face limits.
The reader rejects a shortcut across the opening or a missing turn.
A separate axial split needs a matching opening immediately after it. Tabs, partial cuts, bevels and
other shaped ends stay in the original review. A copy omits machine
programs, offsets, common cuts and technology settings. Program it as
a new drawing and check the geometry against the design.

By default a copy uses automatic leads. Use **Copy straight lead
dimensions** or `tube-import-bpf --leads=true` to retain the measured
length and angle for **every** regular opening. See
`drawing.straight_leads` for the measurements by feature number.
A missing, curved, reversed or poorly fitted lead prevents this transfer.
The ordinary copy remains available when the drawing passes.
This choice carries no sampled path or motion instructions.

Open **Compare cuts** to find the exact cut that prevents a copy.
**Inspect cut** takes you to the prepared path. In the JSON report,
`verification.editable_copy.paths` gives the number, purpose, recognised
geometry and measured fit or a reason for each refusal. A match on its
own does not enable a partial copy. Use `--require=round+fixed-head-cut`
to check for a saved round cutting path with a fixed head, even if the
complete drawing cannot be recovered.

`verification.editable_copy.comparison` measures each original cutting
point against the nearest segment on its own new path and repeats the
test in reverse. Both maximum gaps must be within an estimated 0.025 mm.
This tests sampled paths. It cannot prove the intended feature type,
machining accuracy or tolerance of the finished part. Use
`--require=angle+editable-copy` to require a verified angle that also
passes the drawing checks. Use `--require=radial-mitre+tongue,rectangular+end-notch`
to require a part with both a recognised radial mitre and a tongue,
and a rectangular part with a recognised notch.

### Reviewing a round end that failed the fit

Start in **Checks**. When a round part fails only at its shaped ends,
**Review repair** may offer a separate drawing. Read the original
reason and check each numbered change against the drawing. Locations
give the station around the stock from the top and the setback from
the end, in mm. The original file and its scores stay unchanged.

| Proposed change | Estimated limit |
| --- | --- |
| Project a contact back to the stock radius | 0.010 mm |
| Use the nominal wall at a radial point | 0.020 mm |
| Follow a verified endpoint substitution on the earlier face | 0.080 mm |
| Join a gap directly if the stored path cannot confirm it | 0.080 mm |
| Remove a short return along an edge at the same depth | 0.001 mm |

A **posted join** means the main program moves straight to the next
face start. It replaces the earlier endpoint. Use **Show posted join**
to inspect that move. The review keeps the earlier measurement and
shows the new position. Only a single unconditional move qualifies.
The saved outputs, indexes, coordinate frames and prepared motion must
all agree. A matching program establishes what the post requested.
Compare the proposed shape with the design before accepting it.

A proposed **missing span** means the route remains unknown. The
comparison assumes a straight connection. Check the original drawing
for any intervening cut. The radius, wall and missing span adjustments
apply only above the usual 0.005 mm check. Posted joins can be smaller.

The app checks every normal and tool direction, rejects beam stops,
requires a complete closed lap and checks the whole drawing again.
Each proposed end is limited to 4,096 product contacts. A drawing
can have at most 64 changes.

To accept the complete list, tick **Use repaired ends** and add the
copy. **Imported end changes** on the part retains the original
decisions even after later edits. The agent workflow uses
`verification.repair.changes`, `verification.repair.fit` and
`verification.repair.study` in `tube-bpf`. Check `repair_drawing`
before requesting the copy. On a `posted-join` change, `point` is
the original product contact and `prepared_point` includes the lead
and face starts. The move is `program_line` in the main file. All three
numbers start at one. Require a verified example with
`tube-bench --study=with-repairs --require=posted-join+repaired-study`.

```sh
nestpro tube-bpf --file=round.bpf --paths=true --out=review.json
nestpro tube-import-bpf DEMO.snjob --file=round.bpf --material=steel --name=Sleeve --repair=true
nestpro tube-info DEMO.snjob --part=Sleeve
```

Omitting `repair` requires the original fit. Asking for a repair
on an ordinary drawing also fails. Use `import_repairs` to review
the history on the saved part.

Some repaired spans have a local CAM gauge. In **Review repair** or
`repair_drawing.round_end_gauges`, check the numbered span and its
effective gauge at the outside radius. The span numbers start at one
on each end. They exclude the lead and exit. A single reading must
predict every other original point on the span within 0.0000001 mm.
Where a verified join moves an endpoint, its recomputed value must
still agree within 0.0002 mm.

**Keep measured end positions** also keeps these gauges. After copying,
inspect them in **Part 3D → End cuts** or `tube-info`. Clear the
positions to return to the nominal gauge. The recorded changes remain
in the history. A different CAM gauge does not alter the physical
wall, the material order or the thickness in the program header.

## Checking a newly prepared part package

Choose **Study on LT8 → Check package** before selecting the grade.
Open **Package** for the selected program. For example, three pieces
on a channel bar can use two programs. Check the first piece with its
own start, then use **Next program** to check the two pieces that share
their starts. The part check covers the cutting programs for these
starts. The bar check below also verifies placement and program links.

```sh
nestpro tube-lt8 DEMO-001.snjob --part=1 --settings=target.ini --grade=FE --package_check=report
nestpro tube-lt8 DEMO-001.snjob --bar=1 --settings=target.ini --grade=FE --package_check=require --out=bar-study.json
```

1. Each distinct program must first pass **CAM read-back**. This includes
   the travel between cuts. The app uses the same packed drawing for the
   next step.
2. From the drawing, build the end profiles, initial shifts and a separate
   display of the stock. Check support at 360 positions. The display can
   simplify a rolled toe. The cutting path keeps the actual toe radius.
3. Use only the selected settings, even when taken from a saved part.
   Add three indexes, two clean message records and the four outputs for
   angle and channel. Include weld pre-clean when applicable for tube.
4. Reopen the package in the saved-part reader. Check the drawing, end
   record, shift rows, stock, settings and every calculated index field.
   Repost and compare every applicable output, then rebuild the package
   and check all stored payloads, lengths and the layout.

Read `programs[].package_check`. With `report`, an unfinished check
has a `stage`, an `error` and the checks available to that point.
A tilted cut can pass CAM read-back and stop at **restored geometry**
when the tool has no verified exit. See **Show missing exit**. Use `require` to
decline a study if any program fails. Neither choice saves machine
files. The JSON includes the record sizes and SHA-256 values. It
omits the package bytes and the original contents of the settings file.

If only a process notice remains, the app still compares the second
rebuild. A completed rebuild can have `status=review`. Check `notices`
and the counts, particularly for arc leads and holding tabs. The
`require` option still declines that program.

**What a match means.** The app can read its own draft consistently.
It uses one target, metric units, no cut shifts and a stock centre.
Original identifiers, software history and measured production times
are absent. The display centre is not a finished part centre of mass.
This does not verify the process settings or the finished material
properties. Independent reading, actual channel examples, handling
equipment and machine acceptance still require verification.

### Let the bar planner reverse pieces

In **Bars**, tick **Allow end-for-end reversal**. This is off initially.
The original part keeps its position and feature order in the job. The
bar planner tries the entire turned part only when it still fits the same
stock, including its weld requirements. Unequal angle legs need the
other stock orientation. Use **Copy part** and review both sizes first.

For example, four 300 mm U rails each have a cope at one end and a
square cut at the other. In the original order the three gaps take
15 mm. With alternating rails, two pairs of square ends share their cuts.
One 5 mm gap remains between copes. With 10 mm front trim and 45 mm
tail reserve, the four pieces now fit exactly on a 1,260 mm bar.

```sh
nestpro tube-nest DEMO.snjob --length=1260 --trim=10 --tail=45 --gap=5 --common=true --reverse=true
nestpro tube-bars DEMO.snjob
nestpro tube-program DEMO.snjob --bar=1
nestpro tube-print DEMO.snjob --out=DEMO-bars.pdf
```

Read `reversed` on each piece, the total in the report and
`reverse_exclusions` for any drawings held in one orientation.
`--reverse=false` restores the original order policy. The existing
packing is always a candidate. The planner compares stock usage, bar
count, occupied length, separate starts and extra turns. A fixed
sequence is checked both ways at each joint. Other groupings may fit
better. This option also works on counted lots.

In a bar study the prepared part program already includes the turn.
A second reversal in the layout fails the package check. The printed
list and LT8 study identify which copies are reversed. This internal
check has no paired reversed program for comparison. The nine saved
orders contain rotations only. In 4,800 generated jobs, 462 improved
the stock length used or the number of bars. The geometry checks
covered 87,189 placements. See TU772–777 and TUB-248.

### Nesting matching mitres

In **Bars** choose **Nest matching mitres** to put complementary ends
closer together. The gap is measured along the stock. **Share planar
mitres** allows the first part’s separation to supply the next start
when both cut planes coincide. The square sharing option is independent.
Existing jobs keep their original nesting settings until you change them.

```sh
nestpro tube-add DEMO.snjob --section=channel --name=Rail --width=80 --height=48 --wall=3 --length=300 --qty=3
nestpro tube-end DEMO.snjob --part=1 --end=left --top=-45
nestpro tube-end DEMO.snjob --part=1 --end=right --top=45
nestpro tube-nest DEMO.snjob --length=850 --trim=10 --tail=60 --gap=5 --mitres=gap
nestpro tube-bars DEMO.snjob
nestpro tube-nest DEMO.snjob --mitres=share
nestpro tube-program DEMO.snjob --bar=1
```

For that channel in an empty job the three 300 mm pieces need two
850 mm bars when matching is off. Each pair of mitres can save 80 mm.
With matching on, all three fit on one bar.

| Setting | Positions from the stock front in mm | End cuts | Free after reserves |
|---|---|---|---|
| `gap` | 10–310, 235–535, 460–760 | 6 | 30 mm |
| `share` | 10–310, 230–530, 450–750 | 4 | 40 mm |

Use `--mitres=off` to restore ordinary spacing. In `tube-bars`, `used`
is the sum of the drawing lengths, `gain` the reduction from matching
ends and `occupied` the length in parts after that reduction. Here those
values are 900, 160 and 740 mm. Add the gaps, trim, tail and leftover
to 740 to reconcile the stock. Slanted boundaries in the view and
printout illustrate this reduction. Check the actual shape in Part 3D.

* Keep the same section, material and weld position. For matching or
  sharing, the signed angles must be exactly opposite at the mating ends. The app uses the actual
  stock outline for compound inclinations on angle and channel.
* A chosen start or corner run retains a separate start. The planner
  skips bevels, copes, steps, measured profiles and end contact readings.
  Radial ends on closed tube always use two cuts. Their maximum saving
  depends on the inside dimension. Use a positive gap for separate cuts.
* The planner tries to follow a compatible slope before returning to
  larger parts. It also considers the previous packing order and checks
  the quantities in counted lots. It does not prove a global optimum.

**Review only.** Verify the process allowance, kerf, approach space,
stock grip and removal. An inclined common start cannot yet pass the
LT8 part and bar package checks. The saved orders do not demonstrate
shared tilted cuts. [BLM describes common cutting of complementary ends](https://blog.blmgroup.com/how-to-optimize-material-usage-in-tube-laser-cutting)
as a nesting option. Availability for this target remains unverified.

### Fitting unequal mitres

Select **Fit unequal mitres** in **Bars** to try both matching slopes
and unequal planes. This option keeps two separate mitre cuts. The
closest point on the stock must retain the positive axial gap. On
angle and channel the tight spot can be a rounded toe or a heel.
The planner uses the entire section, including positions between
whole degrees. A gap along the bar does not specify kerf or head clearance.

Try this on a new job with the same 300 mm piece length. The next
example uses a 50 mm leg, different angles and a 948 mm stock length.

```sh
nestpro tube-add DEMO.snjob --section=channel --name=Rail --width=80 --height=50 --wall=3 --length=300 --qty=3
nestpro tube-end DEMO.snjob --part=1 --end=left --top=-15
nestpro tube-end DEMO.snjob --part=1 --end=right --top=30
nestpro tube-nest DEMO.snjob --length=948 --trim=10 --tail=60 --gap=5 --mitres=fit
nestpro tube-bars DEMO.snjob
nestpro tube-lt8 DEMO.snjob --bar=1 --settings=DEMO.ini --grade=FE --package_check=report
```

With these settings each adjacent pair saves 21.436 mm. All six end
cuts remain. The three pieces use 857.128 mm after the reduction. Add
10 mm for gaps, 10 mm front trim and 60 mm tail reserve. The free
length is 10.872 mm. Matching slopes alone would require a second bar.

The planner retains the equal-slope layout as another candidate, even
when trying both orientations. Above 64 distinct slopes it considers
the exact match and up to 32 other directions each way. It compares
whole orders, first by new stock required, then overall stock length,
bar count and occupied length. A different order may still improve yield.

### Comparing two prepared ends

Open **Study on LT8 → Bar layout** for a bar with adjacent shaped cuts.
The **Facing mitres and profiles** table groups repeated program pairs
in feed order. Its data is in `bar_check.end_pairs` when checking a bar
with `--package_check=report` or `require`.

* **Placed** is the saving restored from the layout for one joint. The
  bar totals and diagram include each occurrence.
* **Sampled** compares the separation and next start at whole degrees,
  using the two prepared end profiles. **Mean extra** gives the average
  space above the smallest of those separations. Hover over the estimate
  to see the peak forward tilt reach through one wall and its projection
  past the end. The two values can differ.
* **Degrees** counts only positions occupied by both profiles. A missing
  leg contributes no fictitious wall. No comparison is possible if the
  profiles have no common positions.
* **Trial rotation** compares relative rolls of the first profile at 1°
  on round, 90° on square and 180° on rectangular or flat oval stock.
  A weld position, an incomplete profile or open stock holds the trial
  fixed. No part in the layout moves.

These estimates can exceed the space between the actual surfaces.
Do not use them to set part spacing. Confirm the section, approach,
other wall, weld, kerf, support and material handling independently.
The available saved orders have no matching part files to verify the
choice of rotation, tilt allowance or savings.

### Checking a complete bar

When you select a bar, **Check package** also opens **Bar layout**.
Select a program in a row to inspect that part package. If two rows
point to different programs for the same part, check the start treatment.

* **Own cut** means the part makes its own start.
* **Stock trim** supplies a square start on the first closed section.
* **Previous separation** supplies an adjacent shared start. It needs a
  preceding separation at the same station and no intervening gap. Only
  the square case is qualified for internal package read-back.

The bar check builds a single layout in memory. It subtracts each printed
length and gap less the matched gain from the stock after trim, in millionths
of a millimetre. The saved-order reader opens the result. The check then
compares the program links, copies, gap, gain, length and stock positions with
the job. Each internal program name includes its package digest. No file
path is followed.

For a piece from 310 to 610 mm on a 6,000 mm bar, its offset from the
tail is 5,390 mm. Local X starts at the separation. Subtract an X of
50 mm from the placement end to put that point 560 mm from the stock
front. **Outside** and **Inside** show the range of sampled cutting
contacts in this frame. A lone number means a single axial station. The
check ignores lead and exit moves and counts only the outside of marks.

For a bevel, **Piece** shows the nominal drawing limits. Hover to see the
reserved stock and both allowances. A 45° bevel through a 3 mm wall
requires an estimated 3 mm beyond the drawing at a flat. On a sharp
angle with no root radius the diagonal through the heel increases this
to 4.243 mm. Rounded turns also need a check between the flat and the
diagonal. The internal bar record allocates the full blank without
altering the trim, gap or grip settings. In `bar_check.rows` compare
`front_mm`, `reserved_mm`, `bevel_allowance_mm` and `tilted_wall_mm`.
These allowances are estimates for the local stock check.

Look at `bar_check` for the stage, reason, layout digest, positions,
program numbers and largest difference. `--package_check=require`
needs both the part packages and this layout to pass. No bar order is
released. The check uses job reserves and does not infer a gripper
selection, feed reversal or extra kerf gap. A matched gain is compared
against both ends of the drawing.
A wall range cannot verify a collision-free transfer or unloading.

### Reading a saved bar order

```sh
nestpro tube-bpx --file=DEMO.bpx
nestpro tube-bpx --file=DEMO.bpx --counters=true --out=layout-check.json
```

In **Check bar nest**, **Left** includes this placement and later ones
of the same part across all layouts for this stock section. Count the
layout rows before repeating bars. For example, two positions repeated
on four bars make eight pieces. Their counters read 2 and 1. Check
`accounting` for active counters, distinct parts and independently
compared times. The app does not assign a unit to the saved times.

Use `--counters=true` for a complete single-instance order with active
counters. Without it the app can still inspect a layout that omits
counts or says to ignore them. A calculated count has no verified
source value in that case. A recorded, applicable count that disagrees
stops either review.

A saved gain can shorten the space between two parts or overlap their
projected lengths. Neither a gain nor a kerf-sized gap proves a common
cut. The nine reference orders contain 90 gains and 73 overlapping
pairs. Common cutting is off in all nine. There are no confirmed links
between their 37 part records and the available saved part packages.
The review does not establish physical fit for those pairs.

In a saved part, hover over the gain in **Ends** to see the recorded
offsets. On recognised square and rectangular mitres the app checks
the range along X of the cutting contacts and projects the axial offset
onto the cut normal. Use `tube-bench --folder=references --require=common-span`
to require a file where every marked shaped end passes both comparisons
within 0.000001 mm. All 22 marked shaped ends on 15 files passed.
The nominal wall and angle predicted only 14 gains and 16 axial offsets
within 0.00001 mm. The app keeps these estimates separate from the
contact check. No part allowance by itself identifies a shared pass.

## Reading a new program a second time

Choose **Study on LT8** and tick **Check CAM read-back** before selecting the
stock grade. **CAM read-back** opens on the first program. For a bar, use
**Next program** to inspect a different start treatment or drawing. A shared
cut changes which end belongs to the program. Repeated copies using the
same program are checked once.

```sh
nestpro tube-lt8 DEMO-001.snjob --part=1 --settings=target.ini --grade=FE --cam_check=report
nestpro tube-lt8 DEMO-001.snjob --bar=1 --settings=target.ini --grade=FE --cam_check=require --out=checked.json
```

The app packs the cutting data and both travel lists into memory and reads
them through its saved CAM reader. The check compares every field from the first drawing,
including the complete contact sequence, switches, tabs, moves, cutting
choices and support heights. It separately checks the added version, target
and record counts. The app posts the recovered drawing again at the same
date and compares the calculations and each available program byte for
byte. The main program, straight trim, supports, scrap and eligible weld
pre-clean have separate results. A reported line number starts at one.

Read `programs[].cam_check` in the saved study. A match requires agreement
across both passes. A difference reports the failed comparison. Unverified
means the check could not finish. Use `report` to keep details of a failed
check. Use `require` to refuse to save a study unless every program matches.
Omit the option for a single pass. The job and the settings file stay
unchanged. The app writes no machine package.

Open **Show reverse travel** for the second visit order and its approach to
each cut. New studies estimate that order and assume lifted transfers,
even if you requested head-down moves in the forward direction. They keep
the height sample with its destination and a scrap split immediately
before its opening. The strokes still run the same way. The program
comparison uses the forward list only.

This check uses an internal target and a plain ASCII material code. It
omits production identity, editing history, automatic reverse choices
and other data outside the cutting subset. It cannot
confirm a loader, a machine setup, the choice of cutting technology or agreement
with a CAM programmer. Use an independent paired drawing for that comparison.

## Comparing a fresh study

A matching saved program shows how well the post handles the original
prepared CAM. To check a new program made from recovered geometry, read
`verification.native_study` in **Checks** or the JSON report. The new
study borrows the indexed target and original grade. The app compares
the prepared product paths in order, including the distinction between
marks and openings. Distances are measured in both directions. The
comparison excludes lead moves, cutting settings and controller motion.

```sh
nestpro tube-bench --folder=references --study=eligible --require=angle+native-study,round+round-step+mark+native-study
nestpro tube-bench --folder=references --study=all
```

Both commands also require the saved programs to pass strict checks.
The first requires a passing study for every complete drawing and the
two specified combinations. The second fails if even one reference
cannot become a drawing. Set `--minimum_studies=75` to prevent the
verified count from dropping below 75 distinct CAM inputs in a set
like the one below. Copies of the same input count once for this limit.

To check every file while allowing a separate repair proposal, use
`--study=with-repairs`. This also applies requested `--preparation`
tests to those proposals. It never relaxes the minimum for ordinary
studies. Use `--require=round+round-end-repair+repaired-study` to
require a verified round example. Neither option changes any job.

## Comparing all five outputs from an editable drawing

Open **LT8 from BPF → Fresh outputs**. Read each row across.

* **Saved CAM** starts from the original prepared cuts.
* **Automatic** starts from the recovered drawing and uses the normal
  preparation for a new study.
* **Est. lifts** prepares the same automatic drawing and estimates only
  the requests between cuts. The cut count here compares whole blocks.
* **Measured** uses the same drawing with available head-down requests,
  measured straight leads, closing distances and wrapped mark heights.
  Check how many were available at the top. A measured agreement still depends on those
  choices.

The reference in every column is the saved output. Check main, straight
trim, supports, scrap and, when applicable, weld pre-clean. Review the
first changed line and the new cut number where available. **Compare
cuts** lets you investigate the path in more detail. Proposed repairs are
marked separately. When a drawing cannot be recovered, the missing
comparison stays unavailable.

**Match** permits only a valid generation time and a valid support timer
to be aligned. **Source only** means every other byte agrees and the
new program omits exactly the original path, document ID and CAM ID at
their expected position. The new drawing has its own identity. A changed
unit label, another footer difference or changed line endings still
counts as a difference. Inch drawings keep their unit label through
copy, revision and study. `tube-info` shows `drawing_unit` and Part 3D
identifies inch sources. Dimensions and programmed distances remain in
millimetres.

```text
nestpro tube-bpf --file=DEMO.bpf --fresh_check=automatic
nestpro tube-bpf --file=DEMO.bpf --fresh_check=measured --allow_source_only=true
nestpro tube-bench --folder=references --study=eligible --fresh_check=automatic/support,measured/scrap
nestpro tube-bench --folder=references --require=angle+measured-content,rectangular+fresh-content
```

Use `--fresh_check=automatic`, `estimated` or `measured` to require the whole applicable
set. To require a particular output, use the pass followed by a slash
and `main`, `straight_trim`, `support`, `scrap` or `weld_pre_clean`. A named
output has to be present. Include multiple checks separated by commas.
The flag requires a verified original and a matching drawing study.
It can also protect an import with `tube-import-bpf`. Only add
`--allow_source_only=true` when the original identity may be omitted.
For a report on a difference, run again without either option.

Inspect `verification.native_study.fresh` or
`verification.repair.study.fresh` on one part. Each pass lists its
`outputs`. Folder totals in `verification.fresh_outputs` and
`verification.repair_outputs` keep original drawings and proposed
repairs apart. Review `attempts`, `compared`, `complete`, `content_complete`
and `by_output` together. A comparison that failed to run cannot pass.
Choose `--study=with-repairs` to include proposed repairs in required
checks. The coverage names `fresh-main`, `measured-main`, `fresh-outputs`
and `measured-outputs` require exact agreement after clock alignment.
`fresh-content` and `measured-content` allow the identity omission across
the whole set. A coverage name asks for an example on an original
drawing. A fresh check tests every drawing in the selected study group.
For estimated lifts use `estimated-main`, `estimated-outputs` or
`estimated-content` in the coverage list. The new pass matched 43 of
75 output sets with source identity aside, including both angles,
18 square, 21 rectangular and two round drawings. Neither repair matched
on that pass. With source identity required, every fresh set differs.

## Comparing the two prepared programs

### Cutting-front angles

In **Path**, select a contact to read its signed cutting-front angle.
This measures how the tool leans along the cut. The same location can
have two different angles on adjoining faces. The value is separate
from head tilt, which is measured along the bar. With `--paths=true`,
read `cam_front_degrees` in the output from `tube-bpf` for a saved
value or `tube-lt8` for an estimate. A join inserted by the post has no
source measurement. Where the post moves an endpoint onto the next start,
`before_join` gives the previous position, tool, normal and size of the gap.
The angle and saved wall measurement still describe that previous point.

The app estimates the tangent of a projected hole or straight edge on
the cylinder. On a full box bend it follows a fitted curve. The estimated
tangent on a sloping corner uses the inclined plane of the cut. A chord
between samples can give a different result. Marks, partial turns, tab
boundaries, sloping flanks and inside-driven curves need further checks.

On a closed mark wrapped around round stock, a stroke can continue
across the point where the laser starts. The front calculation joins
these spans for the tangent only. It checks the measured heights and
the direction of travel at every vertex. A straight stroke can follow
a chord or an evenly divided curve. On the short sides of a narrow
rectangle the last step can be longer than the first. A failed fit
keeps the ordinary radial estimate. The drawing, switch points and
post text stay unchanged (TL464–465, TU791–793).

```sh
nestpro tube-bench --folder=references --front_check=true
nestpro tube-bench --folder=references --cut_check=round/feature/projected-hole/span-front-angles
```

The first command requires a value on **every saved point**, including
the approach and return moves. The second compares the saved and new
values at each product point of the named cuts, using the available
finishing dimensions. The estimated tolerance is 0.0001°. Compare the
signed values without wrapping. In `contacts.front`, `unaligned` means
the ordered contacts or face divisions differ. For aligned faces the
report counts missing and differing angles and locates the largest gap.
Both copies of a repeated contact matter. Check `front-angles` by itself
for default choices or add `supplied-`, `process-` or `span-` for the
successive input choices. A folder can require examples with
`recorded-fronts`, `prepared-front-angles` or `span-front-angles`.

### Check the CAM gauge on prepared paths

At a cut there are three separate measurements. The stock has a wall
thickness. A ray from the tool through uncut metal can reach a different
depth, particularly on a corner or an inclined face. The CAM drawing
also has a value at each point. Check it separately in **Path**. A saved
point shows `saved_wall_mm`. A fresh point shows `prepared_wall_mm`.
Both can be compared with `stock.through_mm` on a cut. The CAM gauge on
a mark does not set engraving depth or power.

```sh
nestpro tube-bench --folder=references --preparation=depths
nestpro tube-bench --folder=references --preparation=span-depths --study=eligible
nestpro tube-bench --folder=references --cut_check=angle/any/span-depths
nestpro tube-bench --folder=references --require=channel+span-depths
```

The first two checks require every eligible cut to agree, first with
ordinary drawing choices, then with available measurements. Use
`supplied-depths` for the travel requests alone or `process-depths` for
travel and measured straight leads. The third checks all selected angle
cuts. The fourth requires at least one qualifying channel file. It fails
when that evidence is absent. A passing `prepared-depths` or `span-depths`
coverage case means a whole drawing passed that check.

In **Compare cuts**, read **CAM gauge** alongside **Contacts** and
**Faces**. A comparison needs the same order, positions, directions,
surface normals and face divisions. Both copies at a face start count.
`contacts.depths` gives the first missing or differing contact and the
largest gap in mm. Explicit blank gauges on both sides of a scrap split
are counted separately. An actual omission, a nonpositive cut reading
or an inserted join cannot pass. The comparison band of 0.0002 mm
is for diagnosis. It does not set the machine's tolerance.

- On a rolled angle with almost no flat left at the tip, one measured
  profile fits a gauge calculated with an extra 0.1 mm on the inner
  arc. The estimate is restricted to normal contact and a remaining
  land of at most 0.1 mm. The drawing and stock keep the original
  radii. The application to channels is unconfirmed.
- On sharp rectangular stock the tool turns along the two flats.
  The gauge follows the beam to the bore, with a peak at the vertex.
- For a closed mark wrapped around a round tube, the gauge follows
  the radius of each point. Use **Half CAM gauge** in Part 3D or
  `--mark_half_gauge=true` on `tube-feature` or `tube-feature-change`
  for the half-value convention. **Copy mark heights** and
  `tube-import-bpf --mark_heights=true` include the half value only
  when every reading supports it. Replacing the path or clearing
  heights restores full gauge. The choice of gas or material alone
  cannot establish the convention.

See TL468–471, TU811–819, TUB-103, TUB-114 and TUB-258.

### Prepared motion and output

Use **Compare cuts** to see why a new cut differs.
The saved CAM goes through the same post as the independent drawing.
The comparison uses those two prepared traces. A changed pierce on
a closed cut can be a substantial distance from its earlier position
while the two finished edges agree.

```sh
nestpro tube-bench --folder=references --preparation=ordered,tool,switches
nestpro tube-bench --folder=references --study=all --preparation=entry,rows,changes,blocks
```

The first command requires those comparisons on every complete drawing.
The second also requires a complete drawing for every part. Use
`--preparation=all` for all the checks below. To require just one example,
use `--require=angle+ordered-paths+prepared-entries+prepared-rows`.
`prepared-blocks` requires matching cut text across that example.
Use the folder alone to keep the full report when a requirement fails.

| Check | Comparison |
|---|---|
| `operation` | Same type of cut in the same position in the program |
| `ordered` | Same direction and position along the product edge within 0.05 mm. Compare all vertices on both paths at equal fractions of travel. Allow a different start on a closed cut or end |
| `tool` | Direction within 0.1° at those same stations using interpolated vectors |
| `approach`, `entry`, `finish`, `exit` | Actual first point of the whole cut, first and last points on the product and final point of the whole cut, respectively |
| `kerf` | Compensation side after the target checks |
| `rows` | Sequence of product rows with adjacent repeats removed |
| `stages`, `changes` | Sequence of face type, row and tracking on all moves, then the same sequence including the position where each stage starts |
| `switches`, `events` | Beam requests in order, then the same requests including their positions |
| `sample`, `release` | Height sample and start of the release face, respectively. Two absent values agree |
| `turn`, `points` | Total signed stock turn within 0.01° and total number of prepared points, respectively |
| `contacts`, `faces` | Matching product contacts by index, and matching divisions of the contacts by face type and point count, respectively |
| `blocks` | Identical text including line endings from setup through cut terminator |
| `restarts`, `restart-sides` | Complete restart mark text and matching side steps at paired contacts, respectively |
| `lift` | Incoming lift decision with default travel |
| `supplied-lift`, `supplied-blocks` | Incoming lift and complete cut text when given the saved travel requests |
| `process-approach`, `process-turn`, `process-lift`, `process-blocks` | First point, total turn, incoming lift and complete text after supplying travel requests and measured straight leads |
| `span-points`, `span-blocks` | Point counts and complete cut text with travel requests, lead dimensions and available closing dimensions |

Use `contacts` to compare every point on the cut edge or scrap split,
including repeated points, in the original order. The two counts must
agree. Each position must agree to 0.025 mm and each tool and surface
normal to 0.1°. The comparison reports the first failed contact and
the largest gaps with their one-based contact numbers. Different counts
give no indexed gaps. `faces` compares the division into faces, so a
repeated join can change the result even when the posted moves agree.
Both take `supplied-`, `process-` or `span-` for the additional inputs
below. The saved CAM badge covers the original programs, checked
index fields and coordinates. The new drawing badge counts complete
cut blocks made from that drawing alone. **Compare cuts** shows the
details. **Inspect cut** opens the first failed contact when counts
agree. The full trace numbers `original_point` and `prepared_point`
include approaches, exits and repeated points. A count mismatch
leaves the point numbers empty and opens the start of the cut.

To check just one kind of work, use `--cut_check`. Each group needs an
example and **every selected cut** must pass. The following checks all
contacts on angle stock and the division of every radial box separation
with the available inputs.

```sh
nestpro tube-bench --folder=references --cut_check=angle/any/contacts,any/separation/radial-mitre/span-faces
nestpro tube-bench --folder=references --cut_check=channel/feature/flat-hole/span-blocks
nestpro tube-bench --folder=references --cut_check=round/feature/projected-hole/span-contacts,round/feature/projected-hole/span-faces
```

Choose section, optional role, geometry and a check. Use `any` in place
of the section, role or geometry. Inspect `verification.cut_groups`
for the names, total cuts, completed comparisons and passes per test.
The default covers complete drawings. With `--study=all` every source
must be editable. Use `--study=with-repairs` to include the separately
listed `repair_cut_groups` in each requirement. The channel example
fails when no channel with a flat hole is available.

The supplied comparison uses the same drawing plus the original
requests for travel with the head down. The post checks the new paths
and can override the requests. Both text checks include every setup
line. Only the default comparison measures how well the study selects
travel on its own. Use `--require=head-down,forced-lift` to check that
the reference set exercises both outcomes.

The third study takes the straight lead dimensions for every eligible
opening as well as the requested lifts. If a drawing has no regular
openings the second study already has all these inputs. An incomplete
lead transfer fails the process checks. Use `--require=measured-leads`
to require at least one verified part with a measured lead.

The fourth comparison adds the available closing dimensions, including
the diameter choice for holes. It reuses the previous result if none
are available. All cuts remain in the totals. Each cut's `spans` entry
identifies whether it used measurements, how many points it produced
and the first line that differs, if any. Use `--require=measured-finishes`
to exercise this option. `--require=angle+matching-finishes` requires an
angle with every regular flat opening measured and every one of those
opening blocks matching. Use
`--require=round+projected-feature+matching-finishes` to require the
same for projected openings on round tube. `--require=angle+span-blocks` also tests
the other cuts on that part. Combine the names with `+` if the part
must satisfy all these conditions.

Position checks other than ordered travel use 0.025 mm. All tolerances
are estimates for review. The automatic comparison is limited to 250,000
original points. See `verification.preparation` for counts on matching
studies and each part’s `verification.native_study.preparation.cuts`
for differences, rows, line ranges and gaps. A cut block excludes
the rest of the program. The tool-angle comparison samples directions
at the vertices, without simulating interpolation by a controller.

### Checking the setup before each cut

In the LT8 study or a saved program open the main path or stock trim,
choose a cut and select **Cut setup**. Check the approach, active flats,
head travel, compensation, handling and measurements. Select a line
to see the actual request. A calculated number may be more precise than
the value the controller receives. A low-move request can still result
in a lift. The table shows the final request after that decision.

```sh
nestpro tube-bpf --file=DEMO.bpf --paths=true --setup_check=true
nestpro tube-coverage --folder=references --setup_check=true --require=angle+printed-setup:2
nestpro tube-lt8 DEMO.snjob --part=1 --grade=FE --settings=DEMO.ini --setup_check=true --move_check=true
```

On a saved file the check requires verified program text, frames and
indexes. It reads the original main and trim separately from their
newly generated counterparts. It also works with `tube-import-bpf`
before changing the job and with `tube-bench` over a folder. A fresh
study checks its generated requests on each applicable start. If two
records share the same trim, they must agree and it counts once.

Each cut has six base requests with eighteen fields in all. Count the
flat mask as one field and any quoted name as a single value, including
commas. Also check any active gain, drawn exit, pierce selection, angles,
steady rest, waste handling, named call, measurement modes or following
switches. The reader checks the order, count, fields, cut number,
marking flag, start position range and boundaries. The movement check
covers the subsequent path. Neither can confirm that a machine responded
as requested.

The comparison of the **new drawing** is a separate question. In
Compare cuts, the Setup column covers every line from the heading
through cut start, including line endings. The detail names the field
and gives its line and printed value on each side. A request that
appears on only one side is a change. A request absent from both
programs adds no evidence. Check the actual source files with
`--setup_check=true` before treating regenerated source CAM as a
reference for this comparison.

```sh
nestpro tube-bench --folder=references --setup_check=true --cut_check=angle/any/setup,angle/any/span-setup
nestpro tube-bench --folder=angles --preparation=setup,supplied-setup,process-setup,span-setup --require=angle+prepared-setup:2
```

In the 75 eligible drawings, the two angle drawings agreed on all five
cut setups at every stage. Across the whole set the additional inputs
show which choices still matter.

| Cumulative inputs | Check on a cut | Case for every cut of a file | Exact setups out of 882 |
|---|---|---|---:|
| Drawing and target | `setup` | `prepared-setup` | 593 |
| Add saved low moves | `supplied-setup` | `supplied-setup` | 868 |
| Add measured straight leads | `process-setup` | `process-setup` | 876 |
| Add measured finishing distances | `span-setup` | `span-setup` | 882 |

In the first row the effective lift differed on 277 cuts. In the last
row all printed approach distances agreed. A matching setup can still
have a different lead or restart later in the block. The two proposed
drawing repairs are separate and contribute none of these 882 cuts.
A missing or incomplete comparison never earns a match. Inspect
`verification.preparation.setups` for the counts by request and by
field, and the part's `verification.native_study.preparation.cuts` for
the individual values. Rules TL361–366 and TU458–475 apply.

A fraction of a degree can decide which way the bar turns. On a
projected round hole the editable drawing keeps the actual entry near
a guide join, even where the rest of the guide can stay whole. On a
sharp box, two equal readings at opposite flats can settle how to round
a half size. The job keeps that reading with the part. The stock size
used to group parts for nesting stays unchanged. Changing section clears
the extra reading. Those estimates resolved the last four differences
in the final row on this set (TL367–371, TU476–481).

When opposite heights differ at the last decimal, keep both support
heights. Only change the rounding of the drawn plane when each wall
agrees independently. At least two numbered positions on each wall
must support the same choice and outnumber all alternatives on that
wall. With fewer readings or split evidence, keep the usual rounding
of drawn positions (TL378–379, TU492–495).

On all 77 saved files the reader verified 9,170 rows in 1,210 main
cuts and 616 rows on 77 trims, or 28,398 fields in total. Six cuts
requested a rest adjustment. Separate tests on 98 additional generated
programs checked 10,740 rows and 31,188 fields. Across both sets the
reader detected all 126,564 deliberate changes to rows, counts, values
or boundaries. The settings tests for selected piercing, following,
gain, names and measurement modes are synthetic. The original files
do not cover those active requests or any U or C channel.

### Check head clearance within a cut

In **Study on LT8** or **LT8 from BPF**, open **Head**. A channel can
put the side of the head close to a flange even when the cutting point
sits squarely on the web. Use **Head cut** to see the uncut section, the
limiting part of the head and the gap in end view.

1. Enter `height:radius` pairs in mm, nearest to the cut first. Measure
   each height from the cutting point along the tool axis, including
   the working gap. Use the outside **radius** at that height. Use two
   equal radii for a cylinder, two different ones for a taper and two
   radii at the same height for a step. Check that the outline encloses
   the entire installed assembly between these heights. Peaks between
   pairs and anything outside the first and last heights are omitted.
2. If the selected target supplies a usable body outline, leaving
   **Head profile** empty checks only the listed body. It uses the
   selected nozzle and extension lengths to place it. The nozzle
   outline and actual stand-off are still unknown. Hover over **Target
   body only** or **Entered profile** to see the pairs used.
3. Set **Head margin** to the extra space you want reviewed and press
   **Check head**. **Closest gap** shows the smallest lower bound.
   **Next warning** cycles through cuts at or below the margin. Tick
   **First warning** to see the earliest flagged position or move on
   that cut. **Open on path** visits the point or the end station of
   the move in **Path** or **Trim path**.

The following numbers only illustrate the input format on a demo part.
Use measured values for your own offline review.

```sh
nestpro tube-lt8 DEMO.snjob --part=1 --settings=DEMO.ini --grade=FE --head_check=report --head_profile=1:1.2,4:2.5,10:3,25:9,40:21,110:68 --head_margin=1.25
nestpro tube-lt8 DEMO.snjob --bar=1 --settings=DEMO.ini --grade=FE --head_check=report --head_profile=1:2,8:2,8:5,30:9
nestpro tube-bpf --file=DEMO.bpf --head_check=require --head_margin=1 --out=head-review.json
```

`report` gives the counts, the first warning and the smallest gap for
each cut, including the straight trim. `require` also refuses the
review before writing the file if any lower bound is at or below the
margin. Neither changes a path, the order, the settings or the program.
A bar review checks the prepared cuts in each distinct program.

**How to read the numbers.** The estimate extends the uncut section
indefinitely along the bar. It checks each prepared point, including
entries and exits, and the intervals within each cut. It assumes straight
tip movement and the shortest rotation between directions. Between
stations it encloses the swept profile in smaller steps as the tool
turns. It rounds the gap down and can flag stock that would already
be gone. **Possible contact** means a lower bound of zero. Inspect
it even when both endpoints show clearance.

The default check covers only the cutting paths. TL385–TL388 describe
the target dimensions. TU513–TU545 cover the estimate and its review.

### Checking an incoming approach

In **Head** tick **Include approaches** and press **Check head**.
Switch between **Approaches** and **Cuts**. Start with **Closest
approach** or **Next approach warning**. **First approach warning**
shows the first link or position within the margin of that approach.
**Show approach setup** opens the destination cut and its station list.
Station numbers start at zero, as in the setup.

```sh
nestpro tube-lt8 DEMO.snjob --bar=1 --settings=DEMO.ini --grade=FE --head_check=report --head_approach=true --head_profile=1:2,8:2,8:5,30:9
nestpro tube-bpf --file=DEMO.bpf --head_check=require --head_approach=true --head_margin=0.5
```

The approach check uses the same uncut section and head as the cutting
check. The app checks the gap from the previous exit to station zero,
the incoming distance stations, the actual destination direction and
any move from a height sample to the entry. For a change over one degree
at a sample it checks both a turn there followed by the move and a
direct link from the original sample orientation to the entry.

Read `head_check.approaches` separately from `head_check.cuts`.
`from_location` and `to_location` identify the link, while `from` and
`to` give the tool and position of the limiting interval. A single
position has no `from_location`. In `require` mode any warning in either
check prevents saving the result. A request for a required approach
check also needs at least one known route or height sample.

Across the 77 saved programs and independent trims, the model checked
1,133 routes with 9,855 stations, six samples, 12,131 additional positions
and 10,994 links. In 635 cases station zero was over 0.0001 mm from the
preceding exit. With the six-pair demo outline above and a 0.5 mm
margin, seven parts flagged only when approaches were included. Use these
demo dimensions only to reproduce the test.

**Limits.** The post calculates a distance using these stations even
when requesting a lift. They do not establish the actual route. Each
of the 154 first arrivals has an unknown machine origin. A first cut
can still have a known sample and entry. The model does not cover
interprogram moves, unloading, restart motion, the controller’s
interpolation, supports, clamps or chuck. Machine validation remains
open in TUB-196, TUB-200 and TUB-218. TL421–422, TU652–660.

### Finding the reason for a lift

Choose **Path → Cut setup → Approach travel**. Start with the lift
reason. A low move can be overruled by the tool turn or the prepared
turn. A half turn rounded to three decimals requires a lift. For
non-round stock a turn over 1° after rounding also requires a lift
if the sideways component exceeds 5 mm. Both limits are strict.
The lift test is made before the final exit adjustment.

For cut two onwards read the travel distance separately. The adjusted
exit is the starting reference. The destination may be a height sample.
The raw difference between turns picks the shorter direction, retaining
its sign at exactly 180°. A small change near that point can reverse the
turn even when the whole millimetres on the program line agree.

The station table explains the distance calculation. X, Y and Z are
in the part frame. The stock height is in the turned frame. The running
distance begins at point zero, which may already have risen towards a
corner. The **start gap** from the previous exit is excluded. A final
correction may add an extra target. These construction points are
neither additional program moves nor a test of physical clearance.

```sh
nestpro tube-bpf --file=DEMO.bpf --setup_check=true --paths=true --out=approach.json
nestpro tube-lt8 DEMO.snjob --part=1 --settings=DEMO.ini --grade=FE --paths=true --setup_check=true --out=review.json
nestpro tube-coverage --folder=references --setup_check=true --require=angle+approach-paths:2,half-turn,sample-approach
```

In a trace, `setup.travel.lift` gives the tests and result.
`setup.travel.route` gives the endpoints and construction, with
`stations` when requesting detailed paths. The first approach has no
route. The setup summary includes counts under `travel`. Coverage also
recognises `forced-half-turn-lift`, `forced-side-lift` and
`extra-approach-target`. Each case needs a verified example.

In **Compare cuts**, or the four setup comparisons from `tube-bench`,
look for a travel note when the printed length changes, two near half
turns have opposite signs, the interval count or target choice changes,
or the first gaps differ by more than 0.0001 mm. The counters
`travel_differences` and `opposite_half_turns` are independent of the
exact text score.

With all available process choices supplied, 23 approaches on round
tube still flag a difference despite the printed setup matching.
The first gap changed on 22. One is just across a 10° interval
boundary. Among those 23 the largest unrounded distance change is
under 0.000393 mm. None of these reverse a near half turn. Check
restart direction separately.

On the 77 saved inputs, 1,133 transfers used 9,855 construction points.
There were 123 near half turns, 118 of them exact, and two approaches
to a sample. An independent calculation checked all station positions
and turn choices, plus 1,217 transfers in newly generated paths and
4,032 constructed cases. The latter exercise the extra target rule
that is absent from the saved set. The reference for a saved program
is its printed request. The other checks test the calculation only.
See TL372–377, TU482–491 and TUB-196.

### Checking printed movements

In **Path** or **Trim path**, use **Next move** and **Previous move** to
visit the points with printed commands. **Move lines** opens the
highlighted command range. A point can also own a second range, for
example at the start of an extension. Use **Boundary lines** for that
range. **Next point** still visits every prepared point, including
the face references and the samples the post skipped. Each view
keeps its own position and numbers its lines from one.

```sh
nestpro tube-bpf --file=DEMO.bpf --move_check=true --paths=true
nestpro tube-coverage --folder=references --move_check=true --require=angle+printed-moves:2
nestpro tube-lt8 DEMO.snjob --part=1 --grade=FE --settings=DEMO.ini --move_check=true --cam_check=require
```

The saved-file check also requires agreement with the saved output,
coordinate frames and indexes. It works on `tube-import-bpf` before
the job changes and on `tube-bench` across a folder. A new study
checks its own printed programs, including each start variant and
a shared trim once. A passing new study alone tells us nothing about
agreement with a saved drawing. Use the fresh output comparison for
that question.

The check reconstructs the order of positions from the faces, then
reads the printed coordinates, direction, conditions and cycle fields.
The two starting samples of a face are references. A sample below
both 0.005 mm of travel and 0.1° of turn from the **last printed**
position can be skipped. A required move that disappears at the
chosen decimals fails the check. With `paths=true`, each point's
`output` gives the reason, the previous written point when applicable
and any `spans`. Each span gives the type, inclusive `program_lines`,
a conditional flag and the cycle count. Counts are available without
returning every point.

The 77 paired drawings and their trims cover 124,936 prepared
positions. There are 23,438 reference samples, 118 suppressed
positions and 18 outside-exit samples. The remaining 101,362 moves
include 7,944 conditional moves. The readback also checked 23,880
cycle calls for a combined 708,383 numeric fields. No paired program
in this set contains a tab cycle. The generated checks include 162
tab calls. These checks describe the alternatives printed in the
file. Which condition is active, the actual travel between samples
and the time on the machine are separate questions (TUB-184).

### Reviewing a whole prepared program

Choose **Path** or **Trim path**, select the starting cut and point,
then **Play path**. **Pause** holds the current event. Drag the event
slider, use the numbered field or step in either direction. **Rewind**
returns to the first event. **Turn stock** follows the prepared tool
direction and **Focus cut** fits one cut in the 3D view. **Open line**
takes you to the selected command or restart comment. **Point details**
keeps the contact selected in the ordinary path view.

An event can be a height sample, arrival, change of face, release,
laser request, movement, cycle or restart marker. Several events can
refer to the same point. A condition on an entry or exit cycle can
share a group with an unconditional move. Each entry in the point's
`output.spans[].commands` gives the printed line, prepared endpoint
and its own condition when present. The playback links directly to
that line.

```sh
nestpro tube-bpf --file=DEMO.bpf --playback=trim --move_check=true
nestpro tube-lt8 DEMO.snjob --part=1 --settings=DEMO.ini --grade=FE --playback=main
nestpro tube-lt8 DEMO.snjob --bar=1 --settings=DEMO.ini --grade=FE --playback=2 --out=DEMO-run.json
```

The last example requires a nested bar with at least two programs.
For several different starts choose a number from `programs` starting
at 1. A stock trim shared by all programs has its own path. When the
main program also serves as the stock trim, both choices follow that
same trace. Playback automatically includes the detailed paths.

The `playback.events` array follows contact order. Its cut, face,
point in the cut and point within the face all count from 1. A height
sample points to the first contact and has its own position. The
review shows all alternatives. It treats each restart marker as a
place the control can return to. The event count includes no added
pierce for that marker. Chord distance adds only movement lines,
including conditional moves. A new cut starts at its own entry and
adds no straight line across the stock. The displayed speed is in
review events per second. Machine timing and clearance remain open.

The paired trials reproduced 154,637 review events for 77 parts and
77 stock trims, including 13,726 interior restart markers. A further
98 generated examples and their trims produced 168,925 events.
Movement, cycle and restart totals agree with the individual checks
in each program.

### Checking restart directions

In **Path** or **Trim path**, use **Next restart** and **Previous
restart** to select the actual contact, even at a repeated position.
**Restart line** jumps to the numbered line. The row can come from a
later face. The side is the direction for that restart. The entry and
exit cycles can use different directions.

The post tries two directions across the cut. It compares their
angles to the incoming height sample, lift or previous cut. Equal
angles keep the first side. If the contact is the incoming point,
the post takes the second side. It then reverses a side that would
step past the left end. A step landing exactly on the limit stays
as proposed. The signed projection measures how far the incoming
point lies along the first side. The displayed left clearance is
measured before a reversal. Values within 0.0001 mm of either
threshold are highlighted for review. The post still uses the
unrounded comparison.

```sh
nestpro tube-bench --folder=references --restart_check=true --require=restart-decisions
nestpro tube-bpf --file=DEMO.bpf --paths=true --out=DEMO-restarts.json
```

`restart_check` requires strict agreement with the saved programs
and checks every main and separate straight-trim restart against the
source path. It counts a main file that also serves as a trim once.
Boundary-only cuts have no side to check. Require `restart-decisions`
to include at least one interior contact. Additional coverage filters
are `restart-tie`, `restart-small-projection`, `restart-near-limit`,
`restart-reversal` and `restart-across-faces`. The report separates
`restart_main` and `restart_trim`. With `--paths=true`, each cut in
`tube-bpf` and `tube-lt8` includes `restarts.decisions` keyed by mark
number and line. The point number includes joins. The pair in `at`
locates the contact within the face. All four indices start at one.

The saved checks cover 11,570 intermediate restarts on 1,210 main
cuts plus 2,156 on 77 trims. The contact and the row came from
different faces at 2,473 main and 427 trim restarts. A separate
calculation agreed on every side choice including 2 main and 2,154
trim reversals at the left limit. A complete trace still leaves the
comparison against newly drawn work below.

### Keep the fine detail of a measured end

On some square and rectangular tubes a level end has slightly
different measured positions on the two sides of a join. A dimension
displayed to three places can hide a difference in the tenth place.
An exact comparison of the incoming and outgoing directions can still
select a different side for a restart.

**Copy to job → Keep measured end positions** keeps the drawing’s
numbered outside positions on sharp profiles and radial mitres.
On rounded mitres the bend centre determines the normal and tool
again. The measured position must agree with the arc within 0.001 mm.
The option starts on. A new design has no imported readings. On an
editable copy the program uses only a nearby reading on the same wall
and end of a face. A reading must be less than 0.001 mm away, and the
new unit tool direction must differ by less than 0.001 in vector length.
The drawing determines the cuts and the post calculates directions,
thickness, lead movements, restarts and settings again. A measurement
that would reverse or collapse an end move stops the study.

In **Cuts**, hover over the positions used to see how many moved and
the greatest change. The figure is relative to the newly prepared end.
It does not measure the accuracy of the machine. The recorded length
and nesting size stay unchanged. Editing an end clears readings for that
side. Changing the length, section or roll clears both.

```sh
nestpro tube-import-bpf DEMO.snjob --file=box.bpf --material=steel --name=Box --end_readings=true
nestpro tube-info DEMO.snjob --part=Box
nestpro tube-lt8 DEMO.snjob --part=Box --settings=box.bpf --grade=FE --setup_check=true --paths=true
nestpro tube-end DEMO.snjob --part=Box --end=left --clear_readings=true
```

Use `end_reading_counts` for the left and right counts, and
`programs[].cuts[].end_readings` for the readings, candidates,
matches, changes and largest shift. **Clear readings** in Part 3D
keeps the fitted end. Use `--end_readings=false` to omit both sets at
copy time. A fresh comparison that relies on them requires them to
be retained. Older jobs have no end readings (TL380–384, TU496–512).

An earlier test reopened copies and prepared programs again for 79 ends
on 46 of the first 73 editable drawings. The app used all 10,346 readings
at 11,103 candidate positions. It changed 4,019 positions, by less
than 0.000911 mm. The resulting main text changed on 36 drawings.
Clearing the end readings gave the same fitted drawing as omitting
them during import.

### Earlier breaks and a finish on a rounded corner

A new start on an end can leave divisions at another position on the
drawing. On a sharp box profile, **Keep measured end positions** looks
for one end and one start on the same flat. They can mark a division
inside a straight or two nearby vertices at the tip of a recess. The
tip keeps both vertices. A straight is divided only at an agreed
position on the drawn line. Clearing the readings also removes these
measured divisions. The nominal shoulders and the current entry stay
in the drawing. All 57 measured end profiles matched with available
inputs (TL427–428, TU677–683).

At a rounded shoulder on a flat, a pair can also indicate a division
at an existing vertex. Near a closed start, the app checks for a
separate reading on the first chord. It needs a unique start, end
and interior sample, with the short interval in the direction of
travel. This can change the indexed contact list even when the
printed program stays identical (TL437–438, TU709–712).

For a stepped box end, the entry or either closing point can shorten
a corner turn. On radii at least 1.5 walls the new turn keeps each
22.5° boundary it crosses. Each side of that boundary has its own
spacing. When two curved runs meet within 0.002 mm of a nominal stop
at 5 or 1 mm before entry, the program can retain the measured bearing.
The entire remaining cut has to stay at one depth and lead back to
the entry. An interrupted cut, a reversed run or a shoulder rules it out.

Read the distances in **Copy to job** or **End cuts**. In `tube-bpf`
and `tube-info`, `end_corner_stations_mm` lists the left and then
right end. The numbers measure travel around the nominal perimeter
back from the entry. They do not measure the length of a chord.
Use **Clear readings** or `tube-end --clear_readings=true` with a
part and end to restore nominal finishes. The final cut review counts
matching stations. Check all numbered movements and exits as well.

Of 13 box tongue blocks, three had a shortened corner. One matched
with the calculated spacing alone. The other two each needed one
measured closing station. All 13 now match with those choices. Four
more tongues on round tube are a different construction. A check for
the box turns can be run separately.

```sh
nestpro tube-bench --folder=references --cut_check=any/any/end-profile/span-blocks,square/any/tongue/span-blocks,rectangular/any/tongue/span-blocks
```

On a tighter radius the tool turns on the adjacent flats as well as
on the curve. The pivot is set in 1.5 wall thicknesses. Part 3D and
the LT8 study use it at the selected start and the finishing stations
on level square and stepped box ends. The normal follows the actual
surface. The program checks where the tool ray reaches the inside.
Sharp edges keep their separate construction.

Generated comparisons covered 2,400 square and rectangular parts,
both ends, all four corners and ten entry positions. A separate set
of 2,720 tight-radius parts checked 687,040 contacts against independent
ray intersections on the outer and inner surfaces. No position on
the outside differed by as much as 0.000001 mm. This is a numerical
comparison. Original stepped product programs with tight turns remain
unverified (TL429–432, TU684–701, TUB-225 and TUB-227).

### Square separations on round stock

A stock trim can supply the first end. When it does, the first
product cut in an otherwise plain piece is its separation. For a
separate square end the app starts at the selected outside station,
divides the turn at each side diameter and closes the lap with breaks
about 5 and 1 mm before entry. Left and right ends travel in opposite
directions. The separate trim keeps its own geometry and calculations.

On import, **Keep measured end positions** also covers the small
number of stations that locate a round separation. The ordinary
case retains three positions. A relocated entry can leave two
additional positions at the original seam. The drawing must have an
uninterrupted turn with both side joins, radial directions and
consistent closing distances. Each new study recomputes all contacts
on the inner and outer circles, the tool direction and the cutting
front. Interior positions and process commands are never imported as
round end readings. The automatic lead option and the measured lead
option both use retained end readings when available.

Use `tube-import-bpf --end_readings=false` for a plain copy. For an
existing drawing use `tube-info` to see the two counts and
`tube-end --part=1 --end=right --clear_readings=true` to discard only
the right readings. The ordinary drawing start stays in place.

In six saved square round separations the fresh cut text agreed
exactly with the original when end readings were retained. A separate
calculation checked 403,486 moves in 3,024 constructed turns across
27 radii, 56 starts and both directions. Maximum departure at the
chord was 0.019998 mm outside and 0.016398 mm inside, rounded up.
The study deliberately includes sizes outside any one machine's
range. Start direction, clipped intervals and the sampling limit
remain estimates outside the observed cases. See TL413–415,
TU624–630 and TUB-212.

### Straight chords on a shaped round end

A steep return can have an extra contact halfway along a straight
line in space. That point sits a little inside the nominal diameter.
**Copy to job** shows the end, span, length and depth of a verified
chord. Use **Keep measured end positions** to retain its span boundaries.
In Part 3D, open **End** to see the same dimensions after saving the job.

```sh
nestpro tube-bpf --file=DEMO.bpf --paths=true
nestpro tube-import-bpf DEMO.snjob --file=DEMO.bpf --material=steel --end_readings=true
nestpro tube-info DEMO.snjob --part=1
nestpro tube-end DEMO.snjob --part=1 --end=left --clear_readings=true
```

Read `drawing.round_end_chords` in the first report or
`tube_parts[0].round_end_chords` for the first design. The two lists
cover left and right in the drawing. Each `span` is one-based on that
end. `length_mm` measures the straight distance. `midpoint_below_mm`
measures the depth below the outside cylinder.

The two ends must be on the cylinder. The middle position, wall
distance, normal and tool must all agree with a single chord. The
app reconstructs the whole lap, including each small change in slope
at the top. A verified chord needs no radius repair. With readings
retained, the study recalculates the midpoint from the two endpoints.
Other intermediate heights can refine an existing vertex by at most
0.001 mm. Clearing the readings keeps the fitted shape and returns
to nominal sampling. Gaps and doubled cuts still require separate
review (TL466–467, TU794–801).

### Tongues and notches on a round end

Use **End cuts** in Part 3D. Set **Around** from Top and measure width
along the outside. A shoulder runs along the tube at a fixed bearing.
Only the circular portions count toward the 360° turn. Both portions
count toward the distance back from entry.

```sh
nestpro tube-end-step job.snjob --part=1 --end=right --kind=tongue --around=30 --width=15 --depth=6
nestpro tube-info job.snjob --part=1 --points=true
nestpro tube-bench --folder=references --cut_check=round/any/tongue/span-blocks,round/any/tongue/span-front-angles
```

**Keep measured end positions** can preserve three or five positions
per stepped end. A shifted entry can leave a second pair of breaks.
The copied drawing keeps a direction and a possible extra division per
turn. The importer tests both directions, the full lap and each axial
return against the drawing, including tool, normal, wall and any
available cutting-front angle. Ambiguous uneven grids stay nominal.

Look for **Shoulder** or **Arc** in the import and end panels. In
`tube-bpf` and `tube-info`, `round_end_returns` lists both ends in
travel order. Distances are in mm before entry. Clear one end with
**Clear readings** or `tube-end --part=1 --end=right --clear_readings=true`.
Changing the end also drops its readings. With nominal settings the
curved portions sit on the cylinder and the return distances are 5 and
1 mm.

Both ends of two measured drawings agree on every indexed contact,
front and printed cut block. In 14,400 constructed ends covering one to
four tongues or notches, both directions and 18 diameters, the largest
chord deviation was under 0.02 mm. These checks establish geometry on
the sample. Independent notch programs, variable depths and other
target settings remain to be checked. See TL449–454, TU740–750 and TUB-239.

### Compare the directions on newly prepared cuts

A cut can have matching travel and compensation and still restart to
the opposite side. In **Compare cuts**, look for the
first changed mark and the original and prepared program lines. When a
side direction is opposite, the check shows it ahead of other changes.

```sh
nestpro tube-bench --folder=references --preparation=restart-sides
nestpro tube-bench --folder=references --preparation=span-restarts
```

`restarts` compares complete printed marks, including travel, row,
position, tool, side and line ending. `restart-sides` requires every
intermediate numbered contact to have a partner within 0.025 mm and
0.1° of tool direction with the same side vector. A missing mark or
invalid sequence fails. A cut with only start and finish has no side
vectors to compare. A different distance or row can fail `restarts`
while passing `restart-sides`.

Both checks accept `supplied-`, `process-` or `span-` prefixes, in
the same order as the studies above. See `preparation.restarts` and
`preparation.span_restarts` for totals and each cut’s `restarts`,
`supplied_restarts`, `process.restarts` and `spans.restarts` for the
first differences. The fields `first_difference`, `first_side_difference`
and `first_opposite` include absolute line numbers. An opposite direction
is within one degree of the reverse of its paired vector. Count unmatched
positions separately. The start and finish of the block are boundary
marks. The entry cycle and the other program lines still need the full
`blocks` comparison.

## Checking individual cut shifts

Use **LT8 from BPF → Cut shifts** when a correction table is present.
Choose a cut number to inspect its path. Compare **Saved** with
**Applied** and the original and final X limits. The limits include
the approach and exit. A drawing may have a shifted opening even when
the program reports zero change between the ends.

**Initial shifts** compares the complete zero table for one straight
metric group. This includes positions, roles and rows for scrap splits.
The group starts at the drawing's original station, rounded to 0.001 mm.
It can start below zero even when every change is zero.

```text
nestpro tube-bpf --file=DEMO.bpf --rebuild=true
nestpro tube-bench --folder=paired-parts --require=rebuilt-offsets
```

Read `verification.offsets.initial` for the row count, original start,
generated byte count and first different body line. The app keeps a
short declaration and comment when present. Of 77 files, all 1,210
default rows matched. The 132,176 generated bytes exclude 5,313 retained
bytes. A nonzero correction, incomplete row or shared trim remains an
input. A match here says nothing about the effect of an edited table.

In the example below the datum is cut 3. The offsets are in mm.
The group origin of −1.25 mm has no effect on them.

| Cut | Role | Saved X | Applied X | Original X | Final X |
|---|---|---:|---:|---|---|
| 1 | Start | 2 | 0 | 300 | 300 |
| 2 | Window | 5.5 | +3.5 | 200 to 220 | 203.5 to 223.5 |
| 3 | Separation | 2 | 0 | 0 | 0 |

Read `verification.offsets.cuts` in **tube-bpf**. Numbers start at 1.
`row_for_cut` points to the row supplying a value. A gap takes the next
entry and a missing suffix stays zero. For a multi-cut trim,
`trim_from_cut` identifies the final piece that sets the shift. On a
round section keep the correction signed and read the resulting
contact within one revolution. Only the X correction applies on
angle, channel and box stock. The review flags ignored turns.

The two adjacent travel endpoints follow the cut. Only the first
height sample takes its X correction. The end values refer to the
original outermost cuts, even when a different cut now reaches furthest.
Check the corrected limits against the stock. The nesting comparison
uses the drawing before corrections. A shifted part stays in review.

```text
nestpro tube-bpf --file=DEMO.bpf --paths=true
nestpro tube-bench --folder=paired-parts --require=angle+cut-roles
nestpro tube-bench --folder=paired-parts --require=round+turn-shift,channel+axial-shift
```

`cut-roles` requires a role checked on every cut. `shifted` means that
the table was active. `axial-shift`, `turn-shift`, `internal-shift`,
`split-shift`, `sample-shift`, `sparse-shifts` and `changed-high-cut`
each check their own condition. Use + to require several on one part.

All 1,210 saved roles agreed on 77 parts. For 129 ends the assignment
came from path type and distance to the end. All individual corrections
were zero. The movement calculation was checked separately on 7,000
generated paths with 110,390 contacts and on 308 modified copies
of the saved drawings held in memory. Those comparisons do not supply
independent machine programs with active corrections (TUB-167).

## Checking a supplied kerf correction

Use **Checks** to see how many cuts correct to the left or right on
the controller and how many report an offset in CAM. The path view
marks affected cuts. `tube-bpf` reports the individual cut numbers in
`verification.calculated.compensation`. The `requested`, `applied`
and `cam_mode` lists can differ. A reported applied correction keeps
the saved coordinates. Its value supplies no nominal dimensions.

The review stops if a cut reports an offset and still sends a
controller side, if only the request is present, or if correction
is reported on a mark. A corrected or CAM-mode outline cannot be
copied into a new job as a nominal drawing. The option does not
reconstruct a kerf width. Check the original drawing and technology.

Use `--require=cam-kerf` in `tube-bench` to require a reported offset
or `--require=controller-kerf` to require a nonzero posted side.
The original set has 900 controller requests and 310 other cuts,
with no reported CAM offsets. Active CAM offsets and refusals use
generated examples.

## Checking an intermediate unload

An existing program can release an intermediate piece before its last
cut. Use `tube-bpf --file=DEMO.bpf --paths=true` and check the cut
numbers in `verification.calculated.intermediate_unloads`. The Checks
view lists them at the top. Each of these cuts and the
last separation has a release turn. The part program and the target
index carry the intermediate count separately. Inspect the scrap
allowance and any disabled reduction. Use `--require=intermediate-unload`
on `tube-bench` for a verified example with the option active.

The 02.01 check accepts a single complete end cut followed by more
work. Check unsupported names, unloader overrides, split or tabbed
ends and a request on the last cut in the source program. The review
keeps a multi-piece program out of single-part drawing import. A fresh
bar study continues to keep the individual part programs separate.
Only generated tests exercise active unloads. No shop unload or machine
transfer has been tested.

## Checking coverage before relying on a folder

Choose **Programming → LT8 coverage** and select a folder containing
BPF files. It also checks subfolders. Close the review to stop after the
current part. The job and the input files stay unchanged. **Save review**
writes a local JSON record. It contains relative file names and checksums.

1. **Stock sections** shows the evidence for each profile. *No data*
   means there is no reference. A listed section with a failed replay
   still counts in Files. The other columns require a verified replay.
   Stock checks a fresh blank. Inputs checks the target settings and
   Rebuilt checks the stored records. Editable counts copies that need
   no repair. Study counts matching paths from those drawings.
   Auto and Measured require the entire corresponding program content,
   allowing only the omission of the original file identity. The separate
   totals below the table retain literal results after time alignment.
2. **Targets** groups by settings fingerprint and software. Choose a
   fingerprint to see that target's stock sections. Slot numbers belong
   to individual BPF files. Two different slots can use the same settings.
3. **Cases** includes every named condition, including those with no
   examples. Select **Missing examples only** for cases with no verified
   example. Use the same case names in a command.
4. **Files** lists each result. Search by section, case or file name.
   Select the file for the individual BPF review. A proposed drawing
   repair stays out of both whole-program counts.

```text
nestpro tube-coverage --folder=references --out=reference-review.json
nestpro tube-coverage --folder=references --require=angle+both-open-ends+fresh-content:2
nestpro tube-bench --folder=references --require=angle+measured-content:2 --minimum_settings=1
```

The first command gives a compact report. Inspect `coverage.sections`,
`coverage.targets`, `coverage.cases`, `coverage.total` and `files`.
The detailed `tube-bench` report contains the same breakdown under
`verification.coverage`. A file that cannot be read appears as
unclassified. A complete set fingerprint requires all the file hashes.

The second command asks for two distinct angle CAMs with open cuts at
both ends and matching automatic program content on each.
The conditions joined by `+` must apply to the same part. A comma
starts another group. The last command asks for two distinct matching
angles using measured choices and at least one verified settings file.
The count after a colon and `minimum_settings` can each range from
1 to 5,000. Without a count, each group needs one matching input.

A renamed or copied CAM image cannot fill two places in the same group.
A second export of the same drawing can have different CAM bytes.
Review the drawings before treating examples as independent. The
reference fingerprint includes repeated copies and the selected slots.
Use `--expect=` with the previously reviewed `set_sha256` to notice a
change. Either folder operation requires every file to replay correctly
when a coverage requirement, minimum settings count, expected set or
`--strict=true` is present. `--redraw=true` also requires the independent
stock comparisons. Use `--machine=` if a slot needs explicit selection.

## Checking stock and the complete reference set

The **Checks** view shows whether the separate stock drawing agrees with
the part. The app compares dimensions and material, rebuilds both borders
and checks each of the 360 support heights against the CAM and a new drawing.
The two contacts and five angles for every resting position stay in their
original order. The centre of mass may describe either the stock or the
finished part. The result says which one matches.

On angle, the stored display border has square returns even when the
drawing has rounded toes. Use the cutting geometry for a new part. A
conflicting profile blocks **Copy to job** while leaving the original paths
available for inspection. Older partial files can lack the profile entirely.

```sh
nestpro tube-bench --folder=references --profile=true
nestpro tube-bench --folder=references --package=true --require=angle+both-open-ends+shaped-end+editable-copy
```

The first command requires strict output and index checks plus the stock
profile. The second adds the native stock outputs, part nesting and a full
directory check for the compact single-target layout. It requires all
expected blocks with their observed encodings, block and file checks, intact
trailers and no notices. It also requires an editable angle with a shaped
end and two open ends. A missing item fails the command. Use just the folder
to see every comparison, including any failures.

For a repeat run, take the 64 digits in `data.verification.coverage.set_sha256`
and add `--expect=YOUR_DIGEST` with that value. Add `--rebuild=true` to
require both compact and storage checks. The digest covers every byte of each file
and its selected machine slot. Moving or renaming files is fine. Duplicating,
losing or replacing a part changes the digest. This check identifies the
reference set. Its value cannot establish the origin of the files.

The frame check turns each saved contact using its recorded angle. It
compares the result to the position under the head, checks the direction
against the turn, and checks supplied angle fields against the vectors.
The limits of 0.0001 mm, 0.0001° and 0.00001 in vector length are estimates.
A discrepancy blocks strict success and an editable copy even when the
output text is unchanged. A checked return visit does not establish
the clearance of a reversed part on the machine.

Use `--require=reference-angles` for an example with complete contact
angles and recorded peaks. Near a box corner the head can be square
to a flat while at an angle to the ray from the turning pivot. The
checks use both directions and calculate the peaks before offsets.

Add `--require=angle+signed-limits+travel-links+reverse-links` to require
one angle with all three checks. **signed-limits** checks the smallest and
largest axial and transverse angles at each face, cut and part. A range can
exclude zero. **travel-links** checks both sides of each cut in order,
including the one-sided first and last moves. **reverse-links** checks
the separate saved chain for one visit to every cut and matching positions,
tool directions, normals, turned positions and turns. The reverse order can
keep a scrap split ahead of a window. Read `frames.travel.reverse_order` for
the recorded sequence. Lists without indexed links earn no coverage.

Use `tube-bench --travel_check=true` to require both travel lists on
**every** part. Each needs the start, finish, travel choice between cuts,
all twenty values at each linked endpoint and all the same values on
each paired height sample for the selected target. The reverse order
must match the observed rule. A different but connected order needs
review. Forward programs by themselves cannot prove any of this. The
checked forward reader stops at the start of the reverse list.

Use `--require=angle+complete-travel+reverse-samples,rectangular+split-order`
to demand examples of both cases. In **Show reverse travel** each number is
a cut in the original drawing. `frames.travel.reverse_down_before` and
`reverse_samples` give the destination cut numbers in visit order. A
head-down request describes the chosen approach before any override.
It cannot guarantee clearance.

Read `verification.wall_check` for the original product cut points.
This excludes marks, separate face starts, entries, scrap splits, exits
and joins inserted during posting. `samples` counts those records,
`measured` counts geometric results and `compared` requires a positive
stored value as well. `within_band` uses a diagnostic band of 0.0002 mm.
`next_wall` counts possible further walls. The maxima are meaningful
only with measurements or comparisons respectively.

Use `--require=angle+wall-samples` for an angle with all the cut points
measured, `--require=round+wall-match` to also require every stored value
to agree within the band, or `--require=channel+opposite-wall` to demand
a paired U-channel where a tool line meets another wall. These are
separate from the normal output checks.

### Check every stored record

**LT8 from BPF → Stored records** appears when the compact comparison
passes. The app builds a second package in memory. Review a record’s
source before using the result. From the command line use

```text
nestpro tube-bpf --file=DEMO.bpf
nestpro tube-bench --folder=references --rebuild=true
nestpro tube-bench --folder=references --require=angle+rebuilt-package
```

* `--package=true` checks the structure, decoded programs and tables,
  selected index fields, stock, nesting, coordinates and angle records.
  Each compressed data block must contain one correctly sized gzip member.
* `--rebuild=true` requires all of that **and** matching stored bytes,
  original sizes, directory, block headers, checksums and read-back for
  every part. `--require=angle+rebuilt-package` requires one such angle.
* The part report under `verification.rebuild` shows which records agree.
  For a difference, check `storage.checks` for the first changed byte
  (counted from one), original length or read-back problem. If they all
  agree but the layout differs, check the directory and record headers.
  Run with the folder alone for details after a failed batch check.

The saved CAM is unpacked and repacked. **Calculated ends** identifies
an independent nesting record built from CAM. On other records,
**Repacked XML** means the original document supplied the values. Use
`--end_check=true` to require the independent check. **Initial shifts** identifies
a default correction table calculated from CAM with a retained prefix.
Edited or incomplete tables, the display profile and target settings
come from the supplied part. The app keeps record
order and any empty final CAM group. It recalculates the expected post
outputs, rebuilds the two clean message records, and writes the three
indexes into memory. Known document and run fields, checked program dates
and the support timer come from the source. Their values are **retained**.
Agreement here cannot verify who created the file or when.

The app compares every stored payload. The two layout fingerprints
exclude owner text and specific alignment bytes. The full file and set
fingerprints include even these bytes. A second read compares the decoded
records to the inputs used for the rebuild. For packed XML the original
length check uses formatting rules inferred from the records. A matching
length alone cannot recover every space in the original document.

This is a check of a saved job. A new part still needs its own validated
CAM, technology, machine settings, complete part and bar files and a
qualified load. The app discards the in-memory package.

## What was checked on 2026-12-16

The local paired set contains 77 parts for **one settings configuration and
software 02.01.00**. It covers 12 round tubes, 24 square tubes, 39 rectangular
tubes and two equal-leg angles. The CAM is version 24.1 and uses millimetres with inch drawing
metadata. The 1,210 contours include 175 marking paths. There are four
height samples and no true tilted cutting examples.

**New programs from the drawing.** After generation time alignment,
zero new drawings matched all original records literally. Each new
program omits three original source records. Counting those differences
separately, 18 of the 75 editable drawings agreed on the entire program
content with automatic process choices (12 square, four rectangular
and both angles). With only the lift estimates added, 43 agreed (two
round, 18 square, 21 rectangular and both angles). With measured choices,
all 75 agreed (ten round, 24 square,
39 rectangular and both angles). All three studies use the recovered drawing,
including any compatible measured end positions. These figures do not
predict the result of drawing a new part from scratch. Both proposed
round repairs also agreed with measurements. Neither agreed with
automatic choices. Across all 77 parts, all three passes agreed on
77 support and 77 scrap records. Only the original
identity differed on all 77 straight trims and 75 applicable weld
pre-clean programs. These figures compare new programs with saved text.
Replaying the original preparation is a separate check.

**Uncut stock.** The geometry calculation agreed with 77 areas and
balance points, both series of 27,720 measurements, both sets of radii,
258 resting lines and all 1,032 directional limits. In 39 rectangular
parts the true radius exceeded the sampled value by up to 0.000871 mm.
Only three distinct rounded rectangular sizes support the half-degree
estimate for outer limits. The 2,420 motion flags agreed with all
requests, including 370 head-down transfers.

The independent outline comparison matched 400 outside edges and 384
inside edges. Together they accounted for 516 lines, 244 quarter turns
and 24 complete circles. One angle retained a flat only 0.00508 mm long
at each toe. Changing a toe in a separate test drawing stopped the
editable copy while the main program text still agreed.

A separate test compared the section calculation with the volume and
centre of mass of 6,178 independently constructed solids. These included
2,352 L or mirrored L, 1,163 U, 2,256 C or mirrored C and 407 tubes. The
largest relative volume difference was under 0.000000000000016 and the
largest centre difference under 0.000000000002 mm. The 66,264 individual
edges, including 25,584 curves, matched the independently modelled solids.
This is a numerical
test of the same ideal dimensions. It cannot establish the actual weight
of purchased material, a loading setup or machine support.

**Angles and travel.** All 44,504 recorded signed limits agreed with the
numbered points. All 2,420 forward and 2,420 reverse endpoints agreed with
their adjacent cuts across 77 programs. One reverse sequence retained two
scrap splits ahead of their openings. Both lists had 1,287 moves. All
96,880 copied values agreed, including the four height samples on the two
angles. There were 370 forward requests to stay down and 218 in reverse.
Of 1,127 interior moves with the same two cuts in the opposite order,
179 changed the request. All axial limits in the paired sample
are zero. Nonzero axial ranges still need an independent drawing.

**Separate forward CAM test.** In the earlier trial, 73 complete drawings, four separately
accepted repair proposals and 21 synthetic drawings gave 98 forward CAM
documents. The synthetic cases covered round, square, rectangular, L,
mirrored L, U and C, each with straight ends, bevels or six tabs. A separate
test with the original data reader accepted all 98 documents and matched
2,043,380 numeric values, including the active fields of 970 stock edges,
324 resting lines, 42 tabs and their face references. Our own read-back
checked 119,145 positions, including 2,658 in the added reverse lists, and
reproduced 476 of 476 forward outputs. A separate comparison matched
105,760 copied values across both directions, including the estimated
cutting-front angles. The original forward reader omits that angle.
It returned the same 2,043,380 values before and after adding the field.
These counts describe data exchange. They add no independent paired channel
program, machine load or cutting trial.

**What the folder exercises.** The 77 decoded CAM records are distinct.
Both L parts cut both open ends, one has a rounded toe. Six round parts
account for every mark. One rectangular part has two open cuts in closed
stock. Neither cut supplies a channel example.

Use `verification.coverage.cases` to see the counts for each case. The
three columns count parts read, parts with matching outputs and selected
indexes, and the subset of those with matching independent stock checks.
These are counts of files. `distinct_cam_inputs` and
`distinct_verified_inputs` compare the decoded CAM text, so copying an
identical part under a different name does not increase those counts.
This cannot establish who produced a file or how it was tested.

`--require` turns on strict checking and fails if any requested example
is missing. A comma allows separate parts, while a plus requires both
conditions in one part. For example `angle+both-open-ends,round+mark`
requires an angle with both ends and a marked round tube. Add
`--redraw=true` to require the stock check as well. The three-profile
example above intentionally fails on this set until both channels are
represented. Use the case names in the report. An open cut on closed
stock is `open-cut`. The stock cases are `angle`, `channel`, `c-channel`,
`angle-mirrored` and `c-channel-mirrored`. A `tilt` case needs a tool axis
inclined along the bar beyond the target tolerance on a cutting face.
An ordinary turn around the heel does not qualify. To require an actual
rapid-cut adjustment use `--require=rapid-cut`. Enabling the setting
alone does not satisfy that check.

Use `--require=angle+effective-options` for an angle with a saved option
record. On these parts the post writes 56 values per part including defaults
and overrides. The check rebuilds those values from the inputs. A missing,
additional or changed option fails the comparison even if every program
still matches. Only two options vary across the 77 saved results. The
drawing and machine indexes are checked against the original drawing before
target overrides. This covers section area, volume, part centre, the right
end's common-cut setting, counts and the original target. The saved pierce
count includes marks on these parts. The document reference is compared
privately. The report identifies a difference by field name.

Read `index_fields_checked`, `index_fields_unchecked` and
`index_fields_unrecognized` together. Known document history and details of
the original run are counted as unchecked. An unfamiliar field is included
in both the unchecked and unrecognized totals. It prevents a compact
package match even if the selected values and every program line agree.
The original and effective option checks are separate. A saved override
can agree with the final settings while disagreeing with the source
drawing. Other target families, derived settings and re-pierce counts need
independent examples (TUB-108).

The `trim-program` case asks for a part programmed as the bar trim. Its
main program is also the trim, so a separate trim from stock dimensions
is unavailable. This case and nondefault option combinations currently
have synthetic tests only.

| Comparison | Result | Interpretation |
|---|---:|---|
| Main programs | 77 / 77 | 154,082 lines agree |
| Straight trims | 77 / 77 | Stock cut generated separately from each part |
| Support tables | 77 / 77 | One row per degree with turning points |
| Scrap tables | 77 / 77 | X boundaries computed from head and steady-rest motion |
| Weld pre-clean | 75 / 75 | Both L parts correctly omit this output |
| All expected outputs | 383 / 383 | 210,180 lines including the main programs |
| Checked index fields | 10,703 / 10,703 | 4,466 part fields, 1,925 machine fields, 4,312 final options |
| Unchecked index values | 1,740 | 277 document and 1,463 run fields. No unrecognized fields |
| Stock rebuilt from dimensions | 77 / 77 | Independent geometry, 27,720 support heights, straight trim and eligible weld pass |
| Initial correction tables | 77 / 77 | 1,210 rows and 132,176 generated bytes. Preambles excluded |
| Saved stock profiles | 77 / 77 | 780 border elements, 258 resting planes, 57 section centres and 20 finished part centres |
| New three-piece bar layouts | 75 / 75 | 225 placements, 97 program links, 44 shared starts and 386,821 surface contacts checked. Internal drafts, one per editable design |
| Internal packages from editable drawings | 150 / 150 | Automatic and measured preparation of the same 75 drawings. Reopened 2,246 records and compared 746 outputs with their own first pass. Two repair cases excluded |
| Complete compact packages | 77 / 77 | 1,153 blocks across 75 five-output and two four-output files |
| Rebuilt packages with read-back | 77 / 77 | All 1,153 stored payloads and 1,153 original sizes match across 5,998,569 file bytes. Layout checks exclude 5,242 owner and padding bytes |
| Repacked documents and data | 154 XML, 768 gzip | 1,817 XML streams. Kept 15 optional empty groups, 229 program dates and 77 support timers |
| Rebuilt indexes | 231 / 231 | 10,703 calculated fields and 1,740 retained fields. No evidence for the correctness of the retained history |
| Drawing lengths, geometry spans and cutting limits | 77 / 77 | Separate nesting record compared with CAM |
| Reconstructed end records | 77 / 77 | 79,188 packed bytes and all original lengths. 1,892 header and end fields, including 33 square and 22 shaped shared-cut settings |
| Start and separation directions | 154 / 154 | Includes 21 supplied starts. Both saved angles use explicit starts |
| Part nesting including shaped ends | 77 / 77 | 100 profiles and all 11,467 sparse rows reproduced exactly. 35,668 positions also checked for distance |
| Saved coordinates | 110,891 / 110,891 | Cutting and approach points, separate face starts, samples and moves including 2,424 records for reverse travel |
| Reference angles and peaks | 110,891 / 110,891 contacts | 22,252 face, cut and part maxima checked separately |
| Wall depths on original cut points | 79,268 / 79,385 within 0.0002 mm | All measured. 50 differences on angle and 67 on round tube. The largest gaps were 3.116 mm on angle and 0.0166 mm on round tube |
| Individual product paths | 1,207 / 1,210 | Includes 175 marks, 539 projected holes and four projected slots. Three end paths refused |
| Editable copies | 75 / 77 | 24 square, 39 rectangular, two angles and ten round. 501 holes, 86 rectangles, 58 slots, 12 entered contours, two scrap splits and 94 marks |
| Proposed round-end copies, counted separately | 2 | 324 features, including 243 projected holes and 81 marks |
| Fresh paths from those proposals | 328 / 328 | 25,917 saved and 27,567 prepared points. The verified moves resolve the five apparent gaps above 0.005 mm |
| Prepared product paths from new drawings | 882 / 882 | 75 complete studies, 68,252 saved points and 75,033 prepared points |
| Prepared travel and tool directions | 882 / 882 | Largest ordered gap 0.014810 mm and largest sampled tool gap 0.000055° |
| Product entries | 882 / 882 | Compared before any shift around a closed path |
| Approach, finish and exit | 882 / 882 each | Compared to 0.025 mm, including the regenerated lead |
| Release positions | 882 / 882 | After placing finishing spans on the actual end |
| Total turn | 874 / 882 | Within 0.01° |
| Incoming lift, default | 605 / 882 | Fresh travel requests a lift between cuts |
| Incoming lift, given travel requests | 882 / 882 | 278 requests for head down, one lift override |
| Total prepared point counts | 729 / 882 | Counts include approaches, repeated contacts and exits |
| Every indexed product contact | 733 / 882 by default, 882 / 882 with available inputs | Including position, tool and normal. All five cuts on two angles agree |
| CAM point gauges on aligned product faces | 657 / 882 by default, 882 / 882 with available inputs | 74,781 numeric readings within 0.0002 mm and 26 paired blanks on two scrap splits |
| All signed cutting-front angles on aligned product faces | 307 / 882 by default, 754 / 882 with available inputs | With inputs, 128 cuts differ despite full alignment. A program-text match is independent |
| Product face divisions | 733 / 882 by default, 882 / 882 with available inputs | Face type and point count, independent of posted text |
| Product row sequences | 882 / 882 | 882 when checking face type, row and tracking on all moves |
| Posted compensation side | 882 / 882 | Actual side code for each cut including zeros |
| Complete fresh cut blocks | 261 / 882 | A separate text comparison for each newly prepared cut |
| Complete blocks with estimated requests | 436 / 882 | No saved travel flags, measured leads, finishes or mark heights supplied |
| Complete blocks given travel requests | 436 / 882 | All lines compared after supplying that extra process choice |
| Measured straight leads | 645 / 645 | On 53 of the 75 editable drawings |
| Approach, turn and lift given travel requests and leads | 882 / 882 each | Largest first point gap 0.00188 mm, largest turn gap 0.00000086° |
| Complete blocks given travel requests and leads | 436 / 882 | The additional entry dimensions improved rotation accuracy |
| Closing dimensions available | 657 / 657 | All 339 flat openings, 12 entered windows, six wrapped rectangles, 296 projected holes and four projected slots |
| Measured openings with exact blocks | 657 / 657 | 339 flat, 12 entered windows, six wrapped, 296 projected holes and four projected slots. The slots repeat one size on two drawings |
| All cuts with travel requests, leads, available finishes and mark heights | 882 / 882 exact blocks | 882 matching prepared point counts. A redundant point can change the count without changing a line |
| Radial box mitres with the available inputs | 14 / 14 matching product point counts | All 14 complete blocks match, including the setup and restarts |
| Complete restart marks per cut | 836 / 882 by default, 882 / 882 with all available inputs | 12,197 original marks including 10,433 intermediate contacts |
| Restart sides | 856 / 882 by default, 882 / 882 with all available inputs | All 10,433 paired directions agree with the available inputs. A missing partner still fails the cut |
| Saved bar layouts | 9 / 9 | 26 layouts, 259 placements before repeats, 48 bars and 447 pieces after repeats |

The largest gap between saved and regenerated CAM gauges with
measurements was below 0.000108 mm. On both angles all 281 readings
agreed to within 0.000009 mm. On the two optional repair proposals,
all 328 cuts agreed on 28,293 readings. Three local gauges account
for 18 of these readings, including the repeated face starts. The
largest difference on the proposals was below 0.000011 mm.
The separate comparison with uncut material still records 50 differences
on angle and 67 on round tube. None was removed by the CAM check.

All 110,891 saved positions had a cutting-front angle. Of 74,807
aligned product records on complete drawings with available inputs,
69,692 matched the angle test. Both angles matched all five cut paths
for position, tool, normal and cutting front, including all 281 product
angle records. The largest signed front difference on those cuts was
under 0.000056° with the chamfer guides. The two optional repairs had
259 of 328 matching cuts. The remaining 69 differed at 2,945 of the
28,293 aligned product records.

On a diagonal mark the cutting direction can turn less than the part.
When the usual guide misses the measured stroke, test a second spacing
based on that change of direction. On measured cylindrical ends, join
the portions of an arc that continue through the first contact. Some
shortened arcs keep the angle at the original end of the curve. Accept a
guide only when its intermediate positions support it. TL492–495 and
TU884–887 describe the limits. These estimates brought 204 more signed
readings within 0.0001° across both sets, including repeated starts.
The other contact fields stayed fixed. Curved lettering and partly
trimmed guides still need independent checks.

All four projected slots on two drawings agree on both the number
and order of product contacts and face divisions. The largest gap
across 396 contacts with the available inputs is below 0.000013 mm.
With the measured wall and lead, all four blocks agree on all 570 lines.
Use `--cut_check=round/feature/projected-slot/span-blocks` to require this
result. Signed angles still differ at 50 contacts. Check those separately
with `--cut_check=round/feature/projected-slot/span-front-angles`.

A second check varied the diameter, cap size, straight length, entry and
orientation in 9,600 synthetic trials. Of those, 5,904 met the limits for a
test reading. The largest distance to the nominal cut across 542,848
chords sampled at 21 positions on both walls was below 0.01915 mm.
Only 3,176 trials also provided the separate evidence needed to recover
a reading from the prepared contacts. A study generated from a specified
height need not contain enough samples to identify the original guide.

With the available settings, all 296 projected holes on the complete
drawings have matching product contacts, face divisions and all 21,833
cutting-front angles. The largest angle difference was below 0.000067°.
The largest gap at corresponding product points was under 0.00000167 mm
with measured arc spacing. The text matched on all 296, including the
return and restart words. On the two separate repair proposals, all 243
projected holes agree, including the six with a short extra step at
the start. With measured settings all 328 cuts agree at every indexed
contact and match the cut text, including both starts and separations.
Both proposals agree on all applicable output content apart from the
source identity fields. They still require explicit acceptance.

An independent geometric check sampled 31 positions inside each
of 2,049,097 moves on 9,918 generated projected circles. The largest
measured chord departures were under 0.01992 mm outside and 0.01998 mm
at the bore. A further 36 at the bore limit were refused. These are
geometric checks on simulated openings only.

The 175 marks on round tube include 94 on complete drawings and 81 on
the two proposals. All 1,715 spans match their divisions. All 16,479
indexed contacts including span starts agree within tolerance. With
the available process inputs but heights set to the design cylinder,
66 of 94 and 52 of 81 mark blocks matched. Resolving the 47 confirmed
chord starts raised that to 79 of 94 and 60 of 81. A further 831
radial offsets on 13,049 distinct drawing vertices brought the
measured comparison to 94 of 94 and 81 of 81. All 17,208 printed
lines agree, including the approach and restart records. The maximum
distance at a measured contact was below 0.000001 mm. These checks
cover six drawings. They do not establish the automatic heights
for lettering on an unrelated part or performance on a machine.

Separate, isolated comparisons covered 2,367 generated section outlines,
including 392 U channels and 392 C channels. All 5,531,040 high and low
position checks agreed after correcting the case of a missing turning
point. These tests cover section geometry and support calculations.
They supply no channel cutting programs.

In the initial 73 drawings, 90 closed ends started away from the default. An editable
copy preserves the outside position of the first product contact and
a setback on two returned edges. Another 13 entries require a change
of bearing on a circle or slot to match the start within tolerance.
The projected hole study also retains small displacements that can
affect the final approach. With default starts the score was 757 of
860. Keeping end starts raised that to 847 and keeping opening starts
raised it to 860. This tests recovery of the start dimensions. The study regenerates
its own lead and exit moves. Fourteen ends on eight drawings have
a measured corner run. Moving from default lifts to the saved travel
requests adds 168 exact blocks on the expanded set. Each still fails the default comparison.
Eight projected holes have a slight side angle in the lead. Their
signed turn agrees when the lead dimensions are supplied. The
closing dimensions bring the flat-hole score to 205 of 205, including
the hole on the angle. Flat slots reach 54 of 54, rectangles 80 of 80
and projected holes 296 of 296. With the saved travel choices, 54 of 54
start cuts and 75 of 75 separations match exactly. These include all 25
square ends on box stock, six plain round separations, six round tongue
ends, 13 box tongues, two box notches, all 59 measured
profiles, all 14 radial mitres and all four angle ends. Both ends of each angle now agree
even with default lifts. The automatic estimate on the second angle
also reproduces its entire hole block. The sharp heel estimate takes the normal change of
inside depth into account. That brings both restart distances on the
coped separation into agreement without rounding them differently.

Across all 882 editable cuts the available measurements restored every
cut block. This includes all four ends of two round parts with tongues,
all 12 entered box windows and all six wrapped rectangles. The comparison
fails even when only the last printed digit differs. A fresh program can
still differ in the origin fields outside the cuts. To require the full
applicable output and all indexed product contacts on eligible drawings,
use the following checks together.

```sh
nestpro tube-bench --folder=references --strict=true --study=eligible --fresh_check=measured --allow_source_only=true --preparation=span-blocks,span-contacts,span-faces,span-points,span-restarts,span-restart-sides,span-setup
```

Check the number of eligible drawings, the sections present and the
settings separately. The above result covers one target. The two
proposed repairs are counted separately and there is no channel pair.

The flat-hole estimate brought the ordered contacts closer on all 172
holes in its range. Of these, 78 agree on the full printed block with
automatic travel, 103 with recorded travel choices and all 172 with the
available measured inputs. The diameter alone cannot establish how
the original drawing split its arcs. The angle hole was excluded when
fitting the estimate. There is no corresponding saved channel example.

At the end of a lead the post compares the unrounded travel since the
last mark with 2 mm. Only a value strictly above 2 mm passes. Two leads
printed with the same length can give different restart lines. Use
the restart and cut-block comparisons together when reviewing a change.

A further check of 10,400 synthetic parts covered L, mirrored L, U and C
stock with straight and coped ends. For 698,148 contacts on curved
tool movements, the largest difference from a separate inside ray was
below 0.0002 mm. This checks the geometry. Only the two equal angles
were used for calibration and comparison with original outputs.

Before retaining positions, six box starts and three separations
gave 44 opposite restart directions. At 43 contacts the choice
changed between a tie and the second side. At one the decision to
reverse at the left limit changed. Using the measured positions
resolved these 44 on this set. With the available inputs, all 12,197
marks match exactly. All 10,433 intermediate contacts have a partner
with matching direction.
Grouping the short straight runs and measuring both elliptical ends
resolved ten more changes on flat slots. Reconstructing the wall
and cap contact spacing resolved the final two paired differences on
projected slots. The remaining unpaired contacts on the two round
parts with tongues were resolved by dividing the turns at the actual
shoulders and accounting for earlier closing marks. Look for changes in
`side_changes` under the corresponding restart check.
An opposite with a tie on only one path counts in `opposite_tie_changes`.
One with a limit reversal on only one path counts in
`opposite_limit_changes`. Both conditions can hold at once.

The automatic study still has to choose the process settings itself. None of the assisted scores
predicts the original design software’s selection of those inputs.

The largest point-to-path gap from the saved path to a drawing was
0.01999 mm and the reverse gap was 0.01968 mm. Through the native post,
the corresponding gaps were 0.01206 and 0.01481 mm. Ten drawings have
a radial mitre, thirteen have tongues, two have end notches and 31
have a measured end profile. Eight entered contours span multiple
flats and four have tapered sides on one flat. Two scrap splits belong to
one part. Two round drawings require review of the original end
records and the replacements made by the post. Each study counts separately
from the saved-program comparison.

Two more drawings passed after four positions were confirmed as the
midpoints of straight chords. Their two start cuts match all 279
indexed contacts, with a maximum position error below 0.000001 mm.
Both cuts still have differences in the signed front angle. In 640
synthetic combinations of diameter, clock position, direction and chord
depth, every contact was reconstructed. Checks against the unchanged
drawing rejected all 2,560 altered cases.

The two proposals list 13 endpoint replacements and 15 contacts with
a different local gauge. The longest replacement moved a point
0.0791 mm. Two apparent returns disappeared when the earlier
endpoints were replaced. The largest gaps on the fresh product paths
were 0.01942 mm to the study and 0.00297 mm in reverse. Of 328 complete
cut blocks, 15 matched by default, 56 with saved travel requests and
all 328 with available measurements. The four rebuilt ends matched
all 1,213 prepared positions within 0.000001 mm.

The ordinary copies and two proposals together account for 1,210 matching
cut blocks covering 152,234 lines with measurements. The two proposals
also matched 1,793 restart marks and 1,137 intermediate directions.
Both were imported to new jobs, saved and reopened. Internal package
checks passed for each part and a three-piece bar of each design.
Check `repair_preparation`, `repair_distances`
and `repair_outputs` separately. There were 75 ordinary copies, and
the two proposals never contribute to `minimum_studies`. Signed fronts
on 212 cuts still differ even when the controller text matches.

For the text comparison, the decoded payloads must agree including line
endings. Each valid header timestamp is aligned separately. A valid support
calculation duration is the only other variable field. Review files use a
zero duration. No archive packing, checksum rewrite or controller execution
is implied. The separate stock test rebuilds from dimensions and radii using
native defaults. It retains document identification and drawing units for
the comparison. It does not reproduce the part’s other machining paths.

- `exact` is the older line-only main score. Read `verification` for the full check.
- `--strict=true` fails on unreadable input, a refused part, a missing,
  unexpected or different expected output, or a failing selected index.
- `--redraw=true` includes strict checking and also requires the independent
  stock check. A different drawing tolerance can fail redraw with a perfect
  repost. Inspect both results. Omit all check switches to list differences.
- Check the drawing and CAM units independently. An inch drawing can
  contain metric paths. The reader converts inch path lengths to mm.
  Version 1.9 already stores the support heights in mm. Inch path input
  has synthetic tests only. The report lists the CAM version and both
  units per part, with totals in `cam_formats`, `cam_units` and
  `drawing_units`.
- For a shifted part, read the cut count and net X and turn in
  `verification.offsets`. The end cuts can have zero net change even if a
  hole moved. A saved group origin alone does not shift any cuts. All
  paired files have zero per-cut corrections. See [individual cut
  shifts](#checking-individual-cut-shifts) for the separate geometry and
  simulated correction checks.
- A BPX report checks completed orders and saved quantities, gaps, gains and
  reserves. It preserves the recorded rotation and reversal. A small gap
  alone does not establish a common cut. No stored path is opened. The
  report does not decide if shaped ends can physically overlap.

### Additional tests with synthetic rapid-cut settings

All 77 saved sets of paths were also studied using a synthetic enabled
target. The six input states, including the two automatic codes, gave
462 studies. Across the 106,043 contacts in each pass, positions, normals
and laser requests stayed fixed. Both automatic codes selected the same
effective mode for each part. With cutting and marking requested together,
76 parts changed and one straight trim stayed fixed. With marking alone,
six parts changed. These results test the implementation against the
rules. There are zero paired enabled examples in the saved set.

The direction calculations were checked separately on 34,608 combinations
of reach, gain, turn and lean. Tool components and rotated positions
agreed to within 0.000000001, and all decisions at the 0.01° change
threshold agreed. This checks individual directions. Group selection
and the resulting programs still need an independent enabled target.

## What full tube CAM coverage still requires

The **02.01 post** and **modern programming software** have different scopes.
The [BLM LT8.20 programming overview](https://www.blmgroup.com/en-us/lasertube/lt8.20/programming)
describes exchange formats, weld positioning and joint placement. The
[ArTube overview](https://www.blmgroup.com/en-us/software/artube) describes
profile families and how to manage the release of scrap.
[Lantek Flex3D Tubes](https://www.lantek.com/cad-cam/tube-cutting-software)
also describes parametric editing, collision detection, stock reuse and
interactive nesting. [Lantek’s laser cutting overview](https://www.lantek.com/cutting-machine-technologies/laser-cutting)
includes management of the cut sequence. These are workflow benchmarks. They do not establish
what any specific older LT8 installation accepts.

| Shop task | Current limit | Next evidence or capability |
|---|---|---|
| Program channel and mirrored stock | Native estimates. No paired U, C or mirrored examples | Independent parts with the opening, toe/root sizes, high-X start and separation identified. Include unequal L, different roller sizes and near-edge features |
| Read a customer assembly | Single STEP solids, design preview checks, typed sections and limited BPF recovery | Other CAD formats and assembly import, section and connection libraries, saddles and other ends that cross bends |
| Position a weld | Choose or calculate a line, check drawings, nest compatible pieces and show the position on the printout | Enabled alignment in saved orders, machine detection and verification on stock |
| Choose machining | Native estimates, editable tabs, manual lettering, selected post options and checks | Technology tables, automatic and editable leads, kerf, paired tab cycles, serial numbering, corner behaviour and true bevel examples |
| Order cuts | Single-part travel or turn priority, marks, holds, split pairs and optional LT8 steady-rest constraints | Measured cycles, heat, shared starts, grippers and whole-bar motion |
| Prove post branches | One configuration, no paired rapid cutting, true tilt, crops or optional devices | Other targets, orientations, tool changes, travel and reduction failures, different option lists, explicit unsupported work and other software versions |
| Use material efficiently | Counted or unlimited stock, end-for-end placement, matching mitres, measured returns, whole orders and separate BPX review | Reservations, partial use, other shaped matches and verified reversed stock-to-program alignment |
| Qualify delivery | Offline studies, paired package rebuilds and nominal 3D playback | New part and bar packaging, all required inputs and checks, machine-specific simulation of grippers, head, supports and unload, independent controller and shop acceptance |

See [FEATURES](../FEATURES.md) under TUB and [MECHANICS](../app/MECHANICS.md)
under TU and TL for the remaining work and the confidence of each rule.
