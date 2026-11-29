#!/usr/bin/env python3
"""Register the Football Manager builds measured here but not yet released in `fmsave`.

`fmsave` registers the builds it ships; a build that has been measured from a save on this
machine lives in `layouts/`, beside this module. Each module there names a `BUILD`, its
`KNOWN_BUILDS` and the `LAYOUTS` it registers, and imports its base layouts from the reference
module it was fitted against.

`_build_modules` is the one hook that has to be replaced: `find_layout`, `known_builds` and
`registered_layouts` all call it, so a build registered this way is also the build `fmsave`
reads a save of that build with — which is what lets the differential harness and the layout
generator see a save of a build the installed release does not know.

    import measured_layouts
    measured_layouts.install(fmsave._layouts)   # returns the builds it registered
"""

from __future__ import annotations

import importlib.util
from pathlib import Path

DIRECTORY = Path(__file__).resolve().parent / "layouts"


def install(layouts, directory: Path = DIRECTORY) -> list[str]:
    """Register every measured build in `directory` into the `fmsave._layouts` module.

    Idempotent: a module already on the list is not imported twice, and a build another module
    already registers is an error rather than a silent override.
    """
    registered: list[str] = []
    modules = list(layouts._build_modules())
    for path in sorted(directory.glob("*.py")):
        spec = importlib.util.spec_from_file_location(f"measured_layouts_{path.stem}", path)
        if spec is None or spec.loader is None:
            raise SystemExit(f"{path}: cannot be imported")
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        missing = [
            name for name in ("BUILD", "KNOWN_BUILDS", "LAYOUTS")
            if not hasattr(module, name)
        ]
        if missing:
            raise SystemExit(f"{path}: no {', '.join(missing)}")
        if any(module.BUILD in other.KNOWN_BUILDS for other in modules):
            raise SystemExit(f"{path}: {module.BUILD} is already registered")
        modules.append(module)
        registered.append(module.BUILD)
    if registered:
        layouts._build_modules = lambda: tuple(modules)
    return registered
