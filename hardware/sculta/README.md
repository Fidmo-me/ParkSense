<!-- AI-DRAFT: written by an AI assistant (Claude Code) on 2026-12-14; the team must review it. -->
# Belt module in Sculta

[Sculta](https://github.com/wrong-nebula/sculta) is a headless 3D modelling engine for AI agents (GPL-3.0-or-later). We run it through npm, so nothing is installed globally:

```bash
npx -y sculta-3d spec          # language reference
```

The model is `belt_module.sculta`. It contains the printed `base` and `lid` parts and `g_*` ghost parts, which stand in for the electronics, the button and the belt.

**Status: unverified fit.** Some sizes are placeholders, marked `PLACEHOLDER` in the file:
- A7670E board, TP4056 charger, DRV2605L and the IMU module 601N1.
- Button body depth, LTE antenna and vibration motor.

The Li-Po size 8 × 22 × 60 mm comes from its name code 802260. Measure the real parts with calipers before printing, see `docs/hardware/dimensions.md`.

## Build

Run these commands from this folder:

```bash
# check geometry and craftsmanship lint for all parts
npx -y sculta-3d eval --strict --critique --scene belt_module.sculta

# printable STL (base as modelled, lid flipped so its plate lies on the bed)
{ cat belt_module.sculta; printf '\nbase = base | move(0, 0, 0)\n'; } | npx -y sculta-3d eval --strict --out out/belt_base.stl -
{ cat belt_module.sculta; printf '\nlid = lid | rot(180, 0, 0) | align_z0(0)\n'; } | npx -y sculta-3d eval --strict --out out/belt_lid_print.stl -

# assembly (GLB), render and 3-view blueprint
npx -y sculta-3d eval --strict --scene --out out/belt_assembly.glb --render ../../docs/hardware/img/sculta_belt_assembly.png --view iso --size 900 --draw out/belt_blueprint.svg belt_module.sculta
```

Without `--scene`, Sculta exports only the last part that was changed. That is why the STL commands above append a no-op line or a rotation line.

## Current result (sculta-3d 0.4.6)

| | Value |
|---|---|
| Outer size with screw ears | 130.6 × 84.2 mm, base height 43.2 mm, total height with lid about 46 mm |
| Checks | All parts are watertight. `--critique` reports no warnings. Lid and base touch without overlap |
| Belt tunnel | Belt 50 × 4 mm plus 2 mm clearance, under the floor |
| Screws | 4 × M3: pilot holes 2.6 mm in the base, clearance holes 3.4 mm with counterbores in the lid |
| USB-C cut-outs | −X wall: XIAO (flashing). +X wall: TP4056 (charging) |

Renders: `docs/hardware/img/sculta_belt_assembly.png`, `sculta_belt_exploded.png`, `sculta_belt_top_open.png`.

## Why the box is large and what would shrink it

- **Height:** set by the button body depth (22 mm placeholder) above the battery. With a shallower button, the height drops by the same amount.
- **Length:** set by the battery (61 mm) next to the A7670E board (43 mm placeholder).
- **Width:** set by two rows of parts. The module is about 84 mm across a 50 mm belt.

Once real sizes are known, change the numbers at the top of the file. The layout is computed from them.

The older OpenSCAD draft `hardware/cad/belt_module.scad` uses the parts list from before 2026-12-14 (FPC antenna, no charger or DRV board); only its battery was already changed to the 802260 cell.
