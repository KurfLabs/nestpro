"""Choose each live keyboard trigger by its owning layer, role and egui Id."""
from dataclasses import dataclass

RIBBONS = frozenset("""
jobs-explorer jobs-switch sheets-home sheets-sheet sheets-technology sheets-machining
sheets-view sheets-simulation tube-part tube-bars part-drawing part-machining
part-technology part-simulation part-view part-utilities part-notes
""".split())
OPTIONAL = frozenset("""
part-drawing part-machining part-technology part-view part-notes part-simulation
""".split())
PANELS = frozenset("""
jobs-explorer sheets-home sheets-sheet sheets-list part-drawing part-technology
tube-part tube-bars tube-slot tube-rectangle tube-rectangular tube-round tube-full
tube-end tube-hidden tube-hole tube-start
""".split())


@dataclass(frozen=True)
class Probe:
    scene: str
    category: str
    control: str
    key: str
    optional: bool = False


def triggers(scans):
    seen = set()
    for (scene, optional), view in scans.items():
        for t in sorted(view["targets"], key=lambda t: (t["name"], t["id"])):
            kind, name, layer = t["kind"], t["name"], t["layer"]
            target = ":".join((t["id"], t["owner"], t["role"]))
            if scene in RIBBONS:
                yield Probe(scene, "ribbon", name, target, optional)
            if optional or (view["popup_open"] and layer != "Foreground"):
                continue
            if layer == "Background":
                if scene not in PANELS:
                    continue
                if kind not in ("Listbox", "Dialog") and name not in ("Side panels", "Window position"):
                    continue
            # A covered form and the same form after scrolling are distinct.
            # Navigation has a different set of destinations on each page.
            signature = (t["owner"], t["id"], t["role"], name, t["visible"],
                         scene if name == "On this page" else "")
            if signature not in seen:
                seen.add(signature)
                yield Probe(scene, "form", name, target)
