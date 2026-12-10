# One program, three workspaces over the same jobs

The shop cuts sheet on its lasers, plasma and waterjet, and also cuts tube on a tube laser (a BLM
LT8), and bends parts on press brakes. Tube programs come today from the tube laser maker's own
software, apart from everything else. We want tube cutting in this program, and press brakes after
it (TUB, PBR in `FEATURES.md`).

We considered a second program for tubes, sharing only the Library folder. That would split one
work order across two programs: the planner's order holds sheet parts and tube parts together, and
the same programmer programs both. We chose **one program with three workspaces**: 2D cutting, Tube
cutting and, later, Press brakes. All three work on the same jobs, the same Library and the same
work orders. The program opens on a start screen with a tile for each workspace (APP-36), and a
switcher in front of the screen tabs moves between them without closing the open jobs (APP-37).

## Consequences

- A job stays one job per work order. Its parts each have a **route**: sheet, tube or bent. The
  route decides which workspace programs the part; the part, its quantity, material and work order
  are shared.
- A tube part is new data in the job (TUB-3): its section, length, end cuts and the features on its
  faces. It goes into `JobFile` with `#[serde(default)]`, so older jobs open with no tube parts and
  older program versions ignore the field (and never save over a newer job, UP7).
- Each workspace has its own tabs: 2D cutting keeps Jobs, Nesting and Part; Tube cutting has Jobs,
  Bars and Part 3D. The Jobs list is the same list in both.
- Tube CAM (the part model, the cut paths, leads and joints on a tube, nesting on bars) is shared by
  every tube laser. What differs per machine is its **post** and its machine limits, as with the
  sheet machines (ADR 0004, 0007). The BLM LT8 post is the first; others come later (TUB-21).
- Tube cutting is built in `app/src/engine/` like everything else and reached by agents through
  operations in `engine/ops.rs` (TUB-19). A tube button has its line in `GUI_MAP`.
- Press brakes stay a tile and a feature row (PBR-1) until tube cutting is done.
