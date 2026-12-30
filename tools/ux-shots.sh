#!/usr/bin/env bash
# Repeatable desktop review with demo data. See docs/interface.md.
# tools/ux-shots.sh [--list | --cases] [--narrow|--extra-large] [--dark] [--out DIR] [--only CASE] [GROUP...]
set -euo pipefail
tools="$(cd "$(dirname "$0")" && pwd)"
out="$tools/../app/shots/interface"
size=desktop
theme=light
list=false
cases=false
groups=()
flags=(--ui-review)
run=
only=
captured=0
while (($#)); do
  case "$1" in
    --list) list=true ;;
    --cases) list=true; cases=true; run=. ;;
    --out) shift; out="${1:?missing output folder}" ;;
    --only) shift; only="${1:?missing case name}" ;;
    --narrow) size=compact ;;
    --extra-large) size=extra-large ;;
    --dark) theme=dark; flags+=("$1") ;;
    jobs|sheets|part|tube|files|stock|settings|erp|setup|recovery|updates) groups+=("$1") ;;
    *) echo "Unknown option or group: $1" >&2; exit 2 ;;
  esac
  shift
done
case "$size" in
  compact) flags+=(--narrow) ;;
  extra-large) flags+=(--extra-large) ;;
esac
dest="$out/$size-$theme"
if ! $list; then
  mkdir -p "$dest"
  # Keep the build and display paths under the invoking user's environment.
  # Each app process gets a private home, temporary folder and Library.
  unset FULCRUM_API_TOKEN FULCRUM_API_URL CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR
  unset USERPROFILE APPDATA LOCALAPPDATA NESTPRO_FAKE_RELEASES
  export USER=Programmer USERNAME=Programmer LOGNAME=Programmer HOSTNAME=DEMO-PC COMPUTERNAME=DEMO-PC
  run="$(mktemp -d)"
  run="$(cd "$run" && pwd)"
  trap 'rm -rf "$run"' EXIT
  cp "$tools/ui/releases.json" "$run/releases.json"
fi
shot() {
  local group=$1 name="$1-$2"
  shift 2
  if ((${#groups[@]})) && [[ " ${groups[*]} " != *" $group "* ]]; then return; fi
  if [[ -n $only && $only != "$name" ]]; then return; fi
  ((captured+=1))
  local base=()
  case "$group" in
    jobs|sheets|part|tube) base=(--shop-demo=none) ;;
  esac
  # The same cases drive headless tests, CI captures and individual screenshots.
  # One field per argument preserves spaces and quotes without shell evaluation.
  if $cases; then
    printf '%s' "$name"
    printf '\t%s' "${flags[@]}" "${base[@]}" "$@"
    printf '\n'
    return
  fi
  if $list; then echo "$name"; return; fi
  local demo="$run/$name"
  mkdir "$demo" "$demo/Library"
  printf 'Capturing %s\n' "$name"
  # Use a fresh PNG. A stale file left over from yesterday must never pass.
  if ! TMPDIR="$demo" NESTPRO_SHOT_HOME="$demo" LANTEK_DIR="$demo/no-install" \
    "$tools/shot.sh" "$demo/frame.png" "--library-dir=$demo/Library" "${flags[@]}" "${base[@]}" "$@" > "$demo/log" 2>&1 ||
    ! test -s "$demo/frame.png"; then
    cat "$demo/log" >&2
    exit 1
  fi
  mv "$demo/frame.png" "$dest/$name.png"
}

shot jobs explorer --jobs
shot jobs empty --empty=jobs
shot jobs empty-tube --workspace=tube --empty=jobs
shot jobs issues --jobs --overlap --job-sheets=tiles
shot jobs layouts --jobs --job-sheets=list
shot jobs check --jobs --job-sheets=list --overlap
shot jobs products --jobs --product-menu=2,4
shot jobs recent --open-job-menu --jobs
shot jobs options --options --jobs
shot jobs floating --float-panel
shot jobs feedback --feedback
shot jobs switch --workspace=tube --jobs
shot jobs feedback-tube --workspace=tube --feedback

shot jobs wip --jobs --lib-save --lib-tree-open
shot jobs hidden --jobs --hide-ribbon
shot jobs saved --jobs --lib-save-job

shot sheets home
shot sheets notice --keep-notices
shot sheets empty --empty=sheets
shot sheets first --empty=first
shot sheets sheet --sheet-tab
shot sheets material --sheet-tab --material-open=sheet_tab:steel
shot sheets technology --part-tab=technology
shot sheets machining --part-tab=machining
shot sheets view --part-tab=view
shot sheets simulation --sim
shot sheets simulation-3d --bevels --sim3d --sim-at=0.6
shot sheets hidden --hide-ribbon
shot sheets cutoff --cutoff
shot sheets remnant-tools --cutoff '--ribbon-group=Remnants & cut lines'
shot sheets technique --tech-result
shot sheets path --path
shot sheets pattern --select=1 --pattern=120,80
shot sheets window '--window=40,50;1000,740'
shot sheets search --find-part=Square --expand-tray
shot sheets list --parts-list --expand-tray
shot sheets turn --select=1
shot sheets ring --radial --select=1
shot sheets manual --manual
shot sheets place --ghost
shot sheets issues --overlap
shot sheets report --times
shot sheets cycles --cycles
shot sheets drops --drops
shot sheets verify --verify
shot sheets program --program-panel
shot sheets program-held --program-panel --bystar-demo
shot sheets export --export-review --machines-demo
shot sheets export-issues --overlap --export-review --machines-demo
shot sheets export-spacing --spacing-off --export-review
shot sheets drag --select=1 --turn-drag=145
shot sheets inches --ghost --units=inch
shot sheets pocket --ghost-ring
shot sheets sheet-ring --radial
shot sheets sweep '--manual-sweep=60,40;550,55;1080,64'
shot sheets remnant --remline=6 --remnant-mark
shot sheets drops-choices --drops --drops-wide
shot sheets drops-layout --drops --drops-wide --drops-layout=2
shot sheets zoom --sheet-zoom=2 --sheet-at=470,350
if [[ "$size" == extra-large ]]; then
  # Short views open with a folded parts tray. Also inspect it expanded.
  shot sheets tray-result --import-card --expand-tray
  shot sheets tray-tech --tech-result --expand-tray
  shot sheets play-tray --sim --expand-tray
fi
shot sheets both-results --tech-result --import-card --expand-tray
if [[ "$size" != desktop ]]; then
  shot sheets modify-menu --ribbon-group=Modify --select=1
fi

shot part drawing --part
for tab in technology machining view simulation notes utilities missing; do
  shot part "$tab" --part "--part-tab=$tab"
done
shot part playback --part --part-sim-at=0.3 --part-tab=simulation
shot part ring --part --radial
shot part contours --part --part-tab=machining --order-menu --order-quality --demo-qualities
shot part paint --part --paint-panel --demo-qualities
shot part bevel --part --bevel-panel
if [[ "$size" != extra-large ]]; then
  # In large text both are further down than the panel or the page shows.
  shot part bevel-refused --part --bevel-panel --bevel-fault
  shot settings tilting-head --settings=machines --bevel-panel --settings-jump=Machine
fi
shot part leads --part --lead-pick=0 --lead-card-menu
shot part joint-features --joints=features
shot part joints --joints=joint --joint-type=angled
shot part spacing --joints=count --joint-rules
shot part ranges --cut-ranges --demo-qualities
shot part quality-help --cut-ranges --about-qualities --demo-qualities
shot part pitch --joints=joint --joint-type=corner
shot part contour-guide --part --part-tab=machining --order-card=manual --demo-qualities
# CO11: picking through a built-in shape reports why it uses automatic
# order. Use a drawing with holes to exercise actual box and sweep selection.
order_drawing=--import=../examples/drawings/DEMO-BASE-PLATE.dxf
shot part contour-sweep --part --part-tab=machining "$order_drawing" '--order-sweep=8,35;383,35' --order-sweeping
shot part contour-box --part --part-tab=machining "$order_drawing" '--order-box=12,12;270,236'
shot part contour-click --part --part-tab=machining "$order_drawing" '--order-click=24,35;354,215'
shot part contour-ready --part --part-tab=machining "$order_drawing" --order-pick
shot part lead-offer --lead-offer
shot part lead-same --lead-same
shot part hole-leads --part --part-name=Clip --lead-scope=holes --lead-position=5 --lead-delete
shot part paint-guide --part --paint-panel --paint-card=mark --demo-qualities
shot part clear --part --part-tab=machining --part-cleared
shot part zoom --part --part-zoom=2.5 --part-at=110,60 --part-tab=view
shot part check-machining --part --part-tab=machining --part-check --order-menu
shot part smooth --smooth-window --part
shot part resize --resize=0.508 --part
shot part text --part --edit-text
shot part check --part --part-check
shot part inspect --part --part-tab=machining --order-menu
shot part manual --part --part-tab=machining --order-pick
shot part technology-detail --part --part-tab=technology --paint-contours --demo-qualities
shot part lead-type --part --lead-menu=corner
shot part shred --part --part-tab=technology --shred=cross '--ribbon-group=Shred cutouts'
shot part lead-position --part --lead-pick=0 --lead-shape=arc
shot part measure --part '--part-measure=distance:0,0;190,190'
shot part break --part --modify=break --modify-hover=0,100
shot part bridge --part --modify=bridge
shot part pan --part --part-pan
shot part hidden --part --hide-ribbon

shot tube part --workspace=tube --tube-feature=2
shot tube start --workspace=tube --empty=part
shot tube no-bars --workspace=tube --empty=bars
shot tube pending --workspace=tube --tube-screen=pending
shot tube profile-material --workspace=tube --tube-new --material-open=tube_new
if [[ "$size" == desktop ]]; then
  # Wide displays show Parts, Details and the flat faces side by side.
  shot tube bar-stock --workspace=tube --tube-screen=bar-stock
  shot tube bar-print --workspace=tube --tube-screen=bar-print
  shot tube order --workspace=tube --tube-screen=order
  shot tube pattern --workspace=tube --tube-screen=pattern
  shot tube copy-part --workspace=tube --tube-screen=copy-part
  shot tube presets --workspace=tube --tube-screen=presets
  shot tube program-status --workspace=tube --tube-screen=program-status
  shot tube solid --workspace=tube --tube-feature=2 --tube-panel=solid
else
  shot tube details --workspace=tube --tube-feature=2 --tube-panel=details
  shot tube check --workspace=tube --tube-part=3 --tube-feature=1 --tube-panel=details
  shot tube unrolled --workspace=tube --tube-feature=2 --tube-panel=unrolled
  shot tube seam --workspace=tube --tube-part=2 --tube-feature=1 --tube-panel=unrolled
fi
if [[ "$size" == extra-large ]]; then
  shot tube features --workspace=tube --ribbon-group=Feature
  shot tube positions --workspace=tube --tube-screen=pieces
fi
shot tube round --workspace=tube --tube-part=2 --tube-feature=2
shot tube rectangular --workspace=tube --tube-part=3 --tube-feature=1
shot tube full --workspace=tube --tube-full
shot tube playback --workspace=tube --tube-run=0.8
shot tube during --workspace=tube --tube-feature=3 --tube-run=6.8
shot tube end --workspace=tube --tube-feature=3 --tube-run=32.0
shot tube new --workspace=tube --tube-new
shot tube hole --workspace=tube --tube-add=hole
shot tube slot --workspace=tube --tube-add=slot --tube-part=2
shot tube rectangle --workspace=tube --tube-add=rectangle
shot tube bars --workspace=tube --tube-screen=bars
shot tube program --workspace=tube --tube-screen=part-program
shot tube bar-review --workspace=tube --tube-clean --tube-screen=bar-program
shot tube held --workspace=tube --tube-screen=bar-program
shot tube selected --workspace=tube --tube-clean --tube-screen=selected-bar
shot tube hidden --workspace=tube --hide-ribbon --tube-feature=2

shot files import --import=../examples/drawings --import-pick=DEMO-BEND-PLATE.dxf
shot files layers --import=../examples/drawings --import-pick=DEMO-LAYERED-PLATE.dxf --import-panel --demo-qualities
shot files measure --import=../examples/drawings --import-pick=DEMO-FLANGE-200.dxf '--import-measure=distance:5,15;120,35'
shot files open-sketch --import=../examples/drawings --import-pick=DEMO-OPEN-SKETCH.dxf
shot files result --import-card --shop-demo=none
shot files edited --import=../examples/drawings --import-pick=DEMO-LAYERED-PLATE.dxf --import-panel '--import-paint=1=mark' --demo-qualities
shot files missing-folder "--import=$run/Unavailable"
shot files mark --import=../examples/drawings --import-pick=DEMO-BEND-PLATE.dxf --import-panel --import-row=mark
shot files unavailable --library
shot files empty --library --shop-demo=none
shot files library --library --shop-demo=none --lib-save
shot files repeat --shop-demo=none --lib-save --part-library
shot files compare --shop-demo=none --lib-save --part-library --part-compare
shot files products --library --shop-demo=none --lib-save --library-products --lib-tree-open
shot files search --library --shop-demo=none --lib-save --library-products --library-search=plate
shot files database-tube --workspace=tube --db-preview=jobs
for page in jobs tables error; do shot files "database-$page" --jobs "--db-preview=$page"; done

shot stock list --shop-demo=none --stock --stock-demo
shot stock remove --shop-demo=none --stock --stock-demo --stock-review
shot stock committed --shop-demo=none --stock --stock-demo --sheet-list --stock-review
shot stock cards --shop-demo=none --stock --stock-demo --stock-cards
shot stock first --shop-demo=none --stock
shot stock new --shop-demo=none --stock --stock-new
shot stock fields --shop-demo=none --stock --stock-new --stock-fields
shot stock material --shop-demo=none --stock --stock-new --material-open=new_sheet
shot stock options --shop-demo=none --stock --stock-options
for page in line remnants drops; do shot stock "$page" --shop-demo=none --stock "--stock-page=$page"; done
shot stock sheets --shop-demo=none --stock-demo --sheet-list --focus-tree
shot stock add --shop-demo=none --stock-demo --sheet-list --sheet-list-add
shot stock size --shop-demo=none --stock-demo --sheet-list --sheet-list-add --sheet-list-size
shot stock names --shop-demo=none --name-remnants
shot stock empty --shop-demo=none --sheet-list --sheet-list-empty --focus-tree
shot stock find --shop-demo=none --stock --stock-demo --material-find=steel
shot stock other --shop-demo=none --stock --stock-demo --stock-other
shot stock no-matches --shop-demo=none --stock --stock-other --material-find=alu --stock-find=NO-MATCH
shot stock absent --stock

for page in general appearance shortcuts connections nesting agents about; do
  shot settings "$page" "--settings=$page"
done
shot settings shop --settings=shop --shop-demo
shot settings backup --settings=shop --shop-demo --settings-jump=Backups
shot settings machines --settings=machines --machines-demo
shot settings programs --settings=machines --machines-demo --settings-jump=Programs_folder
shot settings preview --settings=machines --machines-demo --settings-jump=Program_preview
shot settings gcode --settings=machines --settings-jump=Program_preview
shot settings fiber --settings=machines --bystar-demo --settings-jump=Program_preview
shot settings holes --settings=machines --demo-qualities --settings-jump=Hole_order
shot settings posts --settings=posts --machines-demo
shot settings folders --settings=folders --machines-demo
shot settings materials --settings=materials --shop-demo=none '--settings-material=Mild steel'
shot settings find --settings=machines --settings-find=quality --machines-demo
shot settings equipment --settings=general --settings-find=equipment
for page in qualities sizes order; do shot settings "$page" "--settings=machines-$page" --demo-qualities; done
shot settings switches --settings=machines-switches --bystar-demo
shot settings changed --settings=machines-own-switches --bystar-demo
shot settings agent-commands --settings=agents --settings-jump=Claude_Code
shot settings moving --settings=nesting --settings-jump=Moving_parts_by_hand
shot settings scale --settings=appearance --settings-jump=Interface_size
shot settings rules --settings=general --settings-jump=Marking_text
shot settings import --settings=general --settings-jump=Smoothing_on_import
shot settings connection --settings=connections --db-preview=connection
shot settings login --settings=connections --db-preview=login --settings-jump=Connection
shot settings machine-details --settings=machines --machines-demo --settings-jump=Machine
shot settings blm --settings=machines --machines-demo '--settings-jump=BLM_/_Siemens_post'
shot settings iso --settings=machines --settings-jump=Post_library
shot settings post-code --settings=machines-switches --bystar-demo --post-find=B014
shot settings post-local --settings=machines-switches --bystar-demo --post-changed
shot settings defaults --settings=nesting --settings-jump=New_jobs_start_with
shot settings in-use --settings=general --settings-jump=Jobs_in_use
shot settings naming --settings=general --settings-jump=Part_data_from_the_file_name
shot settings commands --settings=general --settings-jump=Commands
shot settings table --settings=machines-switches --bystar-demo --settings-jump=Post_codes
shot settings columns --settings=machines-switches --bystar-demo --settings-jump=Technology_table:_ByStar_Fiber_columns
shot settings hide-post --settings=posts --post-off=omax
shot settings refresh --settings=folders --shop-demo=none --settings-jump=Auto-refresh --refresh-minutes=10
shot settings location --settings=folders --shop-demo=none '--settings-jump=Lantek_Expert_install_(optional)'
shot settings unrecorded --settings=shop --shop-demo=unrecorded
shot settings grade --settings=materials --shop-demo=none --settings-material=Aluminium '--settings-jump=Aluminium_(material_2)'
shot settings alias --settings=materials --shop-demo=none --material-find=S355
shot settings review --settings=materials --shop-demo=none --settings-material=Aluminium --settings-jump=Review_materials
shot settings library --settings=folders --shop-demo=none --settings-jump=Library_folder
shot settings create --settings=folders "--library-pick=$run/New"
shot settings local --settings=shop --shop-demo=none
shot settings pcs --settings=shop --shop-demo --settings-jump=PCs_in_this_shop
shot settings agent-script --settings=agents --settings-jump=Scripts
shot settings codex --settings=agents --settings-jump=Codex

shot erp connector --settings=erp
shot erp profile --erp --settings=erp --erp-preview=draft
shot erp passed --erp --settings=erp --erp-preview=passed --settings-jump=Connection_test
shot erp failed --erp --settings=erp --erp-preview=failed --settings-jump=Connection_test
shot erp mapping --erp --settings=erp --settings-jump=Work_stations
shot erp queue --jobs --erp
shot erp waiting --jobs --erp --erp-waiting
shot erp linked --jobs --erp-demo
shot erp tube --workspace=tube --erp --settings=erp --erp-preview=app --settings-jump=Work_orders
shot erp import --jobs --erp --erp-preview=waiting
shot erp no-results --jobs --erp --erp-preview=none
shot erp linked-sheets --shop-demo=none --erp-demo-tree --sheet-tab
shot erp drawing --erp --settings=erp --settings-jump=Drawing_import
shot erp jobs --jobs --erp-demo-tree
shot erp reporting --erp --settings=erp --settings-jump=Nest_reporting
shot erp ownership --erp --settings=erp --settings-jump=Work_orders

shot setup welcome --first-run
for step in way join this-pc start machines programs backups finish leave; do shot setup "$step" "--first-run=$step"; done
shot setup ownership --settings=shop-admin --shop-demo

for prompt in file material technology movement close; do shot recovery "$prompt" "--decision=$prompt"; done
shot recovery save --save-question=job
shot recovery product --save-question=part
shot recovery in-use --in-use=ask
shot recovery takeover --in-use=taken
shot recovery reload --reload-note=ask
shot recovery restore --settings=shop --shop-demo=restore
shot recovery confirm-restore --settings=shop --shop-demo=restore-ask
shot recovery interrupted --settings=shop --settings-jump=Backups --shop-demo=restore-stopped
shot recovery restoring --closing-restore
shot recovery restored --restore-note
shot recovery crash --crash-note
shot recovery unknown-material --unknown-material
shot recovery in-use-note --in-use=note
shot recovery in-use-warning --in-use=warning
shot recovery merged --reload-note
shot recovery read-only --shop-demo=none --read-only
shot recovery agent --shop-demo=none --review-questions
shot recovery questions --shop-demo=none --part --review-open

releases="--fake-releases=$run/releases.json"
shot updates notes --shop-demo=none "$releases" --whats-new --settings=about
shot updates offer --shop-demo=none "$releases" --settings=shop --settings-jump=Updates
shot updates public --shop-demo=none "$releases" --update-chosen --settings=shop --settings-jump=Updates
shot updates tube --shop-demo=none "$releases" --workspace=tube --tube-feature=2
shot updates rollback-refused --shop-demo "$releases" --rollout-demo=rollback-refused --settings=shop --settings-jump=Updates
for state in warning ready trial trial-stop rollback; do
  shot updates "$state" --shop-demo "$releases" "--rollout-demo=$state"
done
shot updates shop --settings=shop --settings-jump=Updates --shop-demo "$releases"
if ((captured == 0)); then echo "No matching cases" >&2; exit 2; fi
if ! $list; then printf 'Review %s images in %s\n' "$captured" "$dest"; fi
