// @generated once by docs/civil-nx/gen_registry.py from the Civil NX research
// snapshot (docs/civil-nx/civil_nx_ribbon.json); hand-edited since.
// Wire a placeholder by turning its `todo(..)` into `done(..)` / `part(..)`.

use super::*;

/// The application (File) menu.
pub const FILE_MENU: NxTab = tab(
    "File",
    None,
    &[mode(
        "",
        &[
            panel(
                "Project",
                &[
                    done("New Project", C::New),
                    done("Open Project", C::Open).note(".apm files"),
                    part(
                        "Close Project",
                        C::ClearProject,
                        2,
                        "clears the model; no multi-document",
                    ),
                    done("Save", C::Save),
                    done("Save As", C::SaveAs),
                    part("Save Results (.aps)", C::SaveResults, 9, "EXT1 extra (not a Civil NX command): current analysis results (cases/combinations, dynamics, moving, stages, cable, spring/link/rigid reports) plus current analysis-round slots (time history / harmonic / pushover / nonlinear / optimisation) written to the same-stem .aps beside the .apm model, with a SHA-256 model fingerprint; stale results are refused and excluded stale slots are named, never silently dropped; partial: moving-load surface re-solve base and design-check results are not stored (recorded in the file, design checks recompute from the loaded analysis)"),
                    part("Load Results (.aps)", C::LoadResults, 9, "EXT1 extra (not a Civil NX command): results loaded from the same-stem .aps only when its model fingerprint matches the current model — mismatch is an explicit refusal, never a silent apply; loaded results join the ordinary staleness rules (any later edit marks them stale) and the recorded solver backend is adopted with a message; partial: as Save Results (.aps)"),
                    part("Save Current Stage As", C::W1(W1::SaveStageAs), 7, "W1: standalone project of the chosen stage (end of stage) — inactive members and inactive boundary-group supports/springs removed through the delete cascade, stage list cleared, current model untouched; partial: load cases/combinations kept whole (loads not pruned by stage), tendon/age state not baked, plates/solids stay (no structure groups)"),
                    part("Import", C::Io(Io::ImportMgt), 9, "MGT/MCT text command subset (units/nodes/materials/VALUE sections/elements/constraints/loads/combinations), DXF drawing import (LINE/LWPOLYLINE/POLYLINE bulge/ARC/CIRCLE/INSERT one level, $INSUNITS conversion, preview report with explicit skipped list, layer mapping to beam/column/truss/ignore with section/material names, GUI-editable merge tolerance and arc segments), CSV/TSV table batch import (nodes/elements/sections/materials/nodal-loads templates, column mapping, error-row report) and IFC import (bounded axis/profile subset, skipped report); replace or merge with confirmation, one undo step. MGT core tables calibrated on a real Civil NX 9.6.5 sample (PP4b); boundary data (springs/links/linear constraints/end offsets/seismic devices/plate releases+kind/prescribed support values) travels in Apus extension sections (*APUS-*, X1a/X1b — not Civil dialect, real Civil spring/link sections have no sample and are skipped with a coverage warning, never guessed); partial: DXF/IFC import not yet calibrated against a real PKPM/YJK/AutoCAD/Revit sample, nested blocks and OCS-extruded entities skipped and reported, DWG/xlsx not read (save as DXF/CSV); MXT and other Civil import formats not supported").sub(&[
                        "MGT/MCT File",
                        "AutoCAD DXF File",
                        "DXF Underlay (Tracing)",
                        "Table File (CSV/TSV)",
                        "IFC File",
                    ]),
                    part("DXF Underlay", C::Io(Io::DxfUnderlay), 9, "extra (not a Civil NX command): DXF drawing as a read-only tracing layer (path + offset/scale/rotation/opacity in the project file, not in the model or undo stack, missing file shown invalid); direct modeling snaps to underlay endpoints/mid-points/intersections; partial: linework only (no text/dimensions/hatches), large-drawing frame rate unverified on real hardware"),
                    part("Table Import (CSV/TSV)", C::Io(Io::ImportTable), 9, "extra (not a Civil NX command): CSV/TSV paste-or-file batch import with nodes/elements/sections/materials/nodal-loads templates (template save/copy), delimiter and header auto-detection, column mapping preview, GUI-editable length-unit scale and coincident-node tolerance, error-row report with skip-or-abort, dry-run preview counts, whole batch one undo step; partial: no xlsx (save as CSV or paste), header aliases not yet calibrated against a real PKPM/YJK/Excel sample"),
                    part("IFC Import", C::Io(Io::ImportIfc), 9, "extra (not a Civil NX command): bounded IFC STEP import — IfcBeam/IfcColumn/IfcMember axis placement (local-placement chains) with rectangular/circular/I/hollow profiles creating sections, IfcPlate/IfcSlab/IfcWall plates, length unit from IfcSIUnit/conversion unit, material names from associations, skipped/unsupported report, preview before replace/merge, one undo step; own IFC export round-trips; partial: real profile outlines beyond the parametric set, property sets, openings, curved axes and analysis-view entities not imported, material elastic values are defaults by name, not yet calibrated against a real Revit export"),
                    part("Export", C::Io(Io::ExportMgt), 9, "Gen MGT (calibrated core subset + *APUS-* boundary extension sections X1a/X1b + FRAME-RLS semi-rigid spring values partial; uncarried classes counted in export warnings, never silently dropped), MIDAS JSON (DBG) export EXT2 (the importer 14 keys + PJCF/STYP basics, KN/M, VALUE sections + isotropic materials, uncarried classes counted; partial: verified by Apus re-import only, Civil NX opening unverified), whole-model wireframe DXF with optional deformed layer, IFC4 STEP (rectangular profiles, no property sets, no external validator). MXT and Frame Section for Solid/Plate not supported").sub(&[
                        "Gen MGT File",
                        "MIDAS JSON File",
                        "MXT File (for FEA/GTS)",
                        "AutoCAD DXF File",
                        "Frame Section for Solid",
                        "Frame Section for Plate",
                        "IFC File",
                    ]),
                    part("Merge data file", C::Io(Io::MergeDataFile), 9, "X3b: independent entry merging an Apus project (.apm) or Civil MGT/MCT/JSON file into the current model (renumbered append, load cases renamed on clash); dry-run preview lists added counts and every uncarried block (stages/tendons, design settings, tapered groups, solids counted, never silent), confirmation tick, one undo step; partial: merge subset as Import merge, no coincident-node stitching of the two models"),
                    part("Print", C::W1(W1::Print), 9, "W1: calculation-report HTML written and opened in the browser for printing (paper/margin/orientation from Print Setup); partial: no native printer API (browser Ctrl+P), viewport figures not captured here"),
                    part("Print Preview", C::W1(W1::PrintPreview), 9, "W1: print HTML generated and opened in the browser as the preview; partial: browser preview, not an in-app page preview"),
                    part("Print Setup", C::W1(W1::PrintSetup), 9, "W1: paper (A4/A3/Letter), margin 5-50 mm and portrait/landscape orientation of the report/print HTML @page rule, stored per project; partial: printer/copies in the browser print dialog"),
                    part(
                        "Graphic Files",
                        C::Capture(Cap::Capture),
                        9,
                        "viewport PNG capture (current view or front/top/side/iso batch), 1x native framebuffer, 2x/4x nearest-neighbour upscale (no higher-resolution offscreen re-render, partial), white/transparent background, legend + title block (project/result/scale/local-timezone date) options, remembered folder; BMP screenshot remains on Ctrl+Shift+S; no EMF/WMF meta files",
                    ),
                    todo("Print Meta Files", 9).note("not planned (W1 decision 2026-12-26): Civil meta-file format has no sample and unverified semantics; print goes through the report HTML instead; kept as a placeholder so the ribbon shape matches Civil NX"),
                ],
            ),
            panel(
                "Sample models",
                &[
                    done("Sample: Portal Frame", C::LoadPreset(PresetModel::Portal))
                        .note("extra (not a Civil NX command)"),
                    done(
                        "Sample: Inclined Frame",
                        C::LoadPreset(PresetModel::Inclined),
                    )
                    .note("extra (not a Civil NX command)"),
                    done("Sample: Grid 1x1", C::LoadPreset(PresetModel::Grid1x1))
                        .note("extra (not a Civil NX command)"),
                    done("Sample: Grid 3x3", C::LoadPreset(PresetModel::Grid3x3))
                        .note("extra (not a Civil NX command)"),
                    done("Sample: Grid 10x10", C::LoadPreset(PresetModel::Grid10x10))
                        .note("extra (not a Civil NX command)"),
                    done(
                        "Sample: Composite Bridge",
                        C::LoadPreset(PresetModel::CompositeBridge),
                    )
                    .note("extra (not a Civil NX command): steel-concrete composite demo girder, design-ready"),
                    done(
                        "Sample: Seismic Frame",
                        C::LoadPreset(PresetModel::SeismicFrame),
                    )
                    .note("extra (not a Civil NX command): GB 50011 seismic demo frame, design-ready"),
                    done(
                        "Sample: Storey Frame",
                        C::LoadPreset(PresetModel::StoreyFrame),
                    )
                    .note("extra (not a Civil NX command): 3-storey frame with storeys / grids / floor loads (round 3)"),
                    done(
                        "Sample: Building Design",
                        C::LoadPreset(PresetModel::BuildingDesign),
                    )
                    .note("extra (not a Civil NX command): SRC frame + punching demo, design-ready"),
                    done(
                        "Sample: Bridge Design",
                        C::LoadPreset(PresetModel::BridgeDesign),
                    )
                    .note("extra (not a Civil NX command): composite girder with fatigue / stiffener / deck crack / bearing assignments, design-ready"),
                    done(
                        "Sample: Nonlinear Demo",
                        C::LoadPreset(PresetModel::NonlinearDemo),
                    )
                    .note("extra (not a Civil NX command): portal frame with softening hinges and a slack gap tie, nonlinear settings preset"),
                    done("Exit", C::Exit).note("extra (not a Civil NX command)"),
                ],
            ),
        ],
    )],
);

/// The main ribbon tabs, in Civil NX order.
pub const TABS: &[NxTab] = &[
    tab(
        "Project",
        None,
        &[
            mode(
                "",
                &[
                    panel(
                        "Management",
                        &[
                            part("Project Information", C::ProjectInformation, 2, "Inspector Project summary (U4b, single home; no standalone dialog): editable project name + description persisted in the project file (additive field, old files fall back to the file name), editing never stales results; partial: no Civil NX project-info fields beyond name/description (company / engineer / dates not modelled)"),
                            done("Preferences", C::Preferences).note("U2: general / view / render / snap / units / AI / updates in one dialog; existing settings commands deep-link to their section"),
                            part("Project Status", C::ProjectInformation, 2, "same Inspector Project summary as Project Information (U4b): analysis status, node/member/plate/solid/load-case/combination/material/section counts, units, file path and unsaved-changes state; partial: no Civil NX status fields beyond these"),
                        ],
                    ),
                    panel(
                        "Settings",
                        &[
                            done("Unit System", C::UnitSystem).note("force / length / heat / temperature; display + input only, model stays SI; live in the status bar"),
                            part("Structure Type", C::Dynamics(Dt::StructureType), 9, "3-D / X-Z / Y-Z plane frame / X-Y plane (out-of-plane DOFs restrained), editable gravity acceleration, self weight → masses with GUI-editable factor (default 1.0, members/plates/solids, B3c), consistent / lumped mass; gravity direction fixed −Z (Z up, as Civil NX); no Constraint RZ / align-top-of-beam options"),
                        ],
                    ),
                    panel(
                        "Group",
                        &[
                            done("Structure Group", C::Stage(St::StructureGroup)).note("named element groups; activated / removed by construction stages (Tree Menu > Group)"),
                            part("Boundary Group", C::Stage(St::BoundaryGroup), 8, "groups of support / spring / link nodes (links switch with the boundary group of either end node in construction stages, CSa); no per-group support release toggle"),
                            part("Define Load Group", C::Stage(St::LoadGroup), 8, "a load group = the loads of whole static load cases (self weight applied per activated element); no per-load group assignment"),
                            part("Tendon Group", C::Stage(St::TendonProfile), 8, "each tendon profile is stressed on its own (stage activation by name); no named tendon groups"),
                            done("Change Boundary Group", C::Stage(St::BoundaryGroup)).note("V1a: inside the Boundary Group dialog — move the selected nodes into the selected group; preview lists stages referencing affected groups + post-move counts; exclusive move by default, add-only explicit; dialog Apply = one undo step; AI change_group"),
                            done("Change Load Group", C::Stage(St::LoadGroup)).note("V1a: inside the Define Load Group dialog — tick load cases and move them into the selected group; same preview / exclusive-default / one-undo rules as Change Boundary Group; AI change_group"),
                        ],
                    ),
                    panel(
                        "Bill",
                        &[
                            part("Bill of Material", C::Storey(Sy::Bom), 9, "concrete volume, steel weight, rebar estimate (design As or assumed ratio), tendon length/weight, headed studs; editable density/waste/lap coefficients (partial), CSV export + BOM table"),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "View",
        None,
        &[
            mode(
                "",
                &[
                    panel(
                        "View",
                        &[
                            done("Initial View", C::ResetView),
                            done("Previous View", C::SnapView(Sv::PreviousView)).note("history of the last 20 camera states incl. projection (depth is a GUI choice); Shift+Z"),
                            done("Redraw", C::Redraw),
                            part("View Point", C::StandardView(StandardView::Iso), 2, "Iso here; Front/Top/Right/Back/Left/Bottom via the view toolbar and palette"),
                            builtin("Pan", 2, "middle-drag / Shift-drag in the viewport"),
                            part("Zoom", C::SnapView(Sv::ZoomWindow), 2, "Zoom Window (drag a rectangle or click two corners, Z; ortho + perspective) + Zoom Fit (F) + mouse wheel; no Zoom Dynamic / Zoom In-Out buttons"),
                            builtin("Rotate", 2, "right-drag orbit in the viewport"),
                            done("Named View", C::SnapView(Sv::NamedViews)).note("save / restore / rename / delete; stored in the project file (optional field, older files load)"),
                            part("Named Plane", C::DefineUcs, 2, "V2b minimal: named UCS list in the Define UCS dialog, stored in the project file (additive field, older files load); activate sets the project UCS and turns the camera to the plane normal; partial: drawing stays on the axis-aligned work plane (no arbitrary-plane drawing, no UCS grid)"),
                            part("Capture", C::Capture(Cap::Capture), 2, "viewport PNG (current or front/top/side/iso), 1x native, 2x/4x upscale only (partial), white/transparent background, legend/title options; BMP on Ctrl+Shift+S"),
                            part("Capture Option", C::Capture(Cap::Capture), 2, "scale, background, legend/title toggles saved in the project file; export folder remembered in app settings; no print-area / DPI / meta-file options (partial)"),
                            part("View Options for C.S.", C::Results(Rv::CsViewOptions), 2, "inactive elements hidden / grey / wireframe, not-yet-activated groups on / off, active / newly activated highlight, displayed result stage total / increment / final; with the viewport stage slider; saved in the project file; option set and defaults are GUI choices (Civil NX dialog content not verified)"),
                            done("Fit", C::Fit).note("extra (not a Civil NX command)"),
                            done("Zoom to Selection", C::ZoomSelection).note("extra (not a Civil NX command); Shift+F, disabled with no selection"),
                            done("Front", C::StandardView(StandardView::Front)).note("extra (not a Civil NX command)"),
                            done("Top", C::StandardView(StandardView::Top)).note("extra (not a Civil NX command)"),
                            done("Right", C::StandardView(StandardView::Right)).note("extra (not a Civil NX command)"),
                        ],
                    ),
                    panel(
                        "Display",
                        &[
                            part("Display", C::DisplaySettings, 2, "Inspector Display group (U4b, single home; no standalone dialog): result selector, result view mode, deformed scale with reset, local axes / grid / node + element labels, plate + solid show/contour/free-edge switches, internal-force diagrams; partial: Civil NX Display dialog content not verified, V1a added Shrink and V1b the member / plate / solid alpha sliders to the same group; V2a per-structure-group member alpha sliders + per-group hide/show in the same group (members only; plates/solids stay global, partial)"),
                            part("Display Option", C::ViewOptions, 2, "Preferences \u{203a} View section (linked from the Inspector Display group, not duplicated): corner triad, perspective/FOV, crossing selection, hover info/values, pick radius, box-select limit, stage slider, selection filter; partial: Civil NX Display Option dialog content not verified"),
                            part("Hidden", C::HideSelected, 2, "Hide Selected / Hide Others (extra entry below) / Show All (Activations) + status-line hidden count (click to unhide); view-only, hidden entities skipped by pick/box/select-all; V2a per-structure-group hide/show batch buttons in Inspector Display (members only; plates/solids are not in structure groups, partial)"),
                            done("Hide Others", C::HideOthers).note("extra (not a Civil NX command): isolate the selection, attached end nodes kept"),
                            part("Shrink", C::ToggleShrink, 2, "V1a: members / plates / solids shrink toward centroid / centreline, selection overlay same coefficient, per-end inset clamped to 40% of member length, coefficient default 0.85 GUI-editable 0.5-1.0 with Reset in the Inspector Display group, per-viewport (layout save); deformed shape / diagrams / load arrows and picking never shrink; partial: contour colours stay keyed to original nodes while positions move, node markers / support glyphs unshrunk, free-edge lines shrink per segment"),
                            part("Transparency", C::DisplaySettings, 2, "V1b: three global alpha sliders (members / plates / solids, default 1.0, GUI 0.1-1.0 with Reset) in the Inspector Display group, per-viewport (layout save / presets); alpha 1.0 keeps the unchanged opaque path; alpha < 1 goes to a single-sided transparent batch (each plate / solid face emitted once, no culling, lit from the facing side) drawn after all opaque geometry with blending on, depth test on and depth write off; excluded from the SSAO / edge prepass and the section-cut cap; transparent entities stay pickable (visible = selectable; no pick-through toggle); not in the AI command surface; partial: no depth sorting, so overlapping transparent surfaces can composite in the wrong order; V2a per-structure-group member alpha (global x group, multi-group min, floor 0.1, per-viewport by group name in the settings layout, same-named group in another project inherits; members only, plates/solids global) and single-viewport alpha persists (layout key always written); deformed shape stays opaque; selection highlight drawn opaque; software renderer only fades member lines"),
                            part("Rendering Option", C::ToggleShading, 2, "shading on/off only (GPU renderer)"),
                            done("Perspective", C::TogglePerspective).note("extra (not a Civil NX command); default off (orthographic)"),
                            done("View Options", C::ViewOptions).note("extra (not a Civil NX command)"),
                            done("Global Axes (Corner)", C::ToggleCornerTriad).note("extra (not a Civil NX command)"),
                            done("Local Axes", C::ToggleLocalAxes).note("extra (not a Civil NX command)"),
                            done("Section Cut", C::ToggleSectionCut).note("extra (not a Civil NX command)"),
                            done("Section Cap", C::ToggleCap).note("extra (not a Civil NX command)"),
                            done("GPU Renderer", C::RendererGpu).note("extra (not a Civil NX command)"),
                            done("Software Renderer", C::RendererSoftware).note("extra (not a Civil NX command)"),
                            done("MSAA", C::ToggleMsaa).note("extra (not a Civil NX command)"),
                            done("Render Quality", C::RenderQuality).note("extra (not a Civil NX command)"),
                            done("Light / Dark", C::ToggleTheme).note("extra (not a Civil NX command)"),
                            done("中文 / English", C::ToggleLanguage)
                                .note("extra (not a Civil NX command)"),
                        ],
                    ),
                    panel(
                        "Activations",
                        &[
                            part("Active", C::ShowAll, 2, "Show All (unhide) only; activate/deactivate planned"),
                        ],
                    ),
                    panel(
                        "Select",
                        &[
                            done("Select", C::SelectAll).note("Select All (visible nodes, elements, plates) + click / box select in the viewport; Shift/Ctrl add, Ctrl+Shift remove; left-to-right box = window (all nodes inside), right-to-left = crossing (also intersecting the border, as Civil; option in View Options)"),
                            done("Select Polygon", C::Select(Sl::Polygon)).note("polygon in the viewport; same window rule and modifiers as the box"),
                            done("Select by Number", C::Select(Sl::ById)).note("node / element / plate number lists, 1,3,5-9 · 10to20 · 1to9by2; replace / add / remove"),
                            done("Select Identity", C::Select(Sl::ByProperty)).note("by material (elements + plates), section, structure group, boundary group, plate thickness"),
                            done("Select Plane", C::Select(Sl::ByPlane)).note("XY / XZ / YZ plane at an offset or through 3 nodes; tolerance editable (default 0.001 m); nodes, elements, plates"),
                            done("Select by Rule", C::Select(Sl::ByRule)).note("extra (not a Civil NX command): storey / grid line (tolerance capture) / orientation (column / beam / diagonal, angle tolerance editable) / length range, AND-combined with live count; feeds Batch Modify and the edit operations"),
                            done("Invert Selection", C::Select(Sl::Invert)).note("among the visible entities"),
                            part("Select Intersect", C::SnapView(Sv::ToggleCrossing), 9, "crossing select is implemented as the right-to-left drag rule (box + polygon, View Options toggle, this entry toggles that option); no separate armed intersect mode (partial)"),
                            done("Select Volume", C::Select(Sl::ByVolume)).note("V1a: axis-aligned box, min / max single x,y,z fields (min>max auto-swaps and refills), window / crossing toggle default crossing, tolerance editable with Reset, hidden / type-filter / section-cut filtering shared with box select, replace / add / remove"),
                            done("Select Previous", C::SnapView(Sv::SelectPrevious)).note("re-selects the set replaced last; again swaps back"),
                            done("Unselect", C::ClearSelection),
                        ],
                    ),
                    panel(
                        "Grid / Snap",
                        &[
                            done("Grids", C::ToggleGrid).note("ground grid"),
                            part("Define Grid", C::Storey(Sy::DefineGrid), 9, "named X/Y grid lines with labels + spacing generator, radial rays (snap only, partial); point picking snaps to grid lines; parametric drive (M3): changing an axis position previews and translates nodes within the editable tolerance (default 0.001 m, can be switched off, one undo step; radial axes not driven, partial)"),
                            part("Storeys", C::Storey(Sy::Storeys), 9, "extra (not a Civil NX command): storey definitions (base elevation, height, rigid diaphragm), auto assignment by elevation band + manual override, storey table (mass, stiffness estimate, drift/shear), copy storey + batch copy by height list (M3, one undo step), height / elevation parametric drive (M3: this-and-above default or this-storey-only, preview counts), storey selection; seismic drift levels use defined storeys"),
                            done("Snap", C::SnapView(Sv::SnapSettings)).note("node / element end-point / mid-point / work-plane axis / point-grid / storey grid-line snap for viewport point picking and M1 direct modeling on an XY/XZ/YZ work plane; status-bar toggles, F9, capture radius editable; Line Grid Snap not implemented; defaults partial"),
                        ],
                    ),
                    panel(
                        "Window",
                        &[
                            done("New Window", C::NewWindow).note("P3a floating window: copies the active viewport (camera / display / result) into its own OS window (egui immediate child viewport) and activates it; floating + tree viewports share the GUI-editable cap (View Options, default 8), refused with a hint at the cap; native OS decorations (partial: root window keeps its custom title bar); child holds viewport + vertical legend only, dialogs / command palette / tables stay in the root window (partial); quick-edit / boundary popups disabled in floating windows with a hint (partial); P3b adds camera / legend linkage including floating viewports, Next/Previous cycling with Focus raise, and layout persistence (additive floating_views key, reopen on startup, off-screen rescue, Reset Layout closes floating); immediate hosting couples repaint with the root window (partial); main-window-minimized behaviour unverified on Windows; Civil NX MDI semantics unverified"),
                            done("Close", C::CloseWindow).note("P3a: closes the active floating window only (OS close button / Alt+F4 too); tree viewports close through Close Viewport; active falls back to the first tree viewport"),
                            done("Close All", C::CloseAllWindows).note("P3a: closes every floating window, active falls back to the tree; root window stays"),
                            done("Next", C::CycleViewport).note("P3b: the existing Next Viewport cycle extended over tree leaves + floating windows (one Next command, no duplicate); a floating target is Focus-raised"),
                            done("Previous", C::CycleViewportPrev).note("P3b: reverse of the Next cycle over tree leaves + floating windows, floating target Focus-raised"),
                            todo("Cascade", 2).note("not planned (P3 decision): OS window management supersedes MDI cascade; egui has no monitor enumeration to clamp cascade offsets on-screen"),
                            part("Tile Horizontally", C::ViewLayout(2), 2, "P3b degraded mapping (partial): maps to Two Viewports side-by-side in-tree tiling (Split Right for a free split); true OS-window tiling not planned"),
                            part("Tile Vertically", C::SplitViewportDown, 2, "P3b degraded mapping (partial): maps to Split Down stacked in-tree tiling; true OS-window tiling not planned"),
                            done("Tree Menu", C::ToggleLeftPanel).note("extra (not a Civil NX command)"),
                            done("Properties", C::ToggleRightPanel).note("extra (not a Civil NX command)"),
                            done("Message / Table", C::ToggleBottomDock).note("extra (not a Civil NX command)"),
                        ],
                    ),
                    panel(
                        "Coordinate System",
                        &[
                            done("GCS / UCS", C::ToggleCoordSystem).note("also the status-bar switch; coordinates shown and entered in the active system"),
                            part("Define UCS", C::DefineUcs, 9, "X-Y plane by origin + angle, or three points; V2b named planes in the same dialog (activate = UCS + camera normal); no UCS grid"),
                        ],
                    ),
                    panel(
                        "Screen",
                        &[
                            done("Full Screen", C::ToggleFullScreen),
                            done("Reset Layout", C::ResetLayout).note("extra (not a Civil NX command): dockable panes + single tree viewport; P3b reset also closes every floating window"),
                            done("Dock Dialogs", C::ToggleDockDialogs).note("extra (not a Civil NX command)"),
                            done("Single Viewport", C::ViewLayout(1)).note("extra (U4c1 multi-viewport preset layouts; per-viewport camera/display, global selection, drawing in the active viewport only)"),
                            done("Two Viewports", C::ViewLayout(2)).note("extra (U4c1: side-by-side, draggable splitter, Iso | Top seed)"),
                            done("Four Viewports", C::ViewLayout(4)).note("extra (U4c1: 2x2 grid, draggable splitters; U4c2 adds per-view result comparison, camera/legend linkage, free splitting and layout save; P3a/P3b floating windows live in the Window panel with linkage and layout persistence)"),
                            done("Link Viewport Cameras", C::ToggleCameraLink).note("extra (U4c2: inactive viewports follow the active camera; default off, View Options; P3b linkage includes floating viewports)"),
                            done("Link Legend Ranges", C::ToggleLegendLink).note("extra (U4c2: viewports showing the same field share one colour range; default on, manual range wins; P3b linkage includes floating viewports)"),
                            done("Split Viewport Right", C::SplitViewportRight).note("extra (U4c2 free splitting; viewport cap in View Options, default 8, shared with P3a floating windows)"),
                            done("Split Viewport Down", C::SplitViewportDown).note("extra (U4c2 free splitting)"),
                            done("Close Viewport", C::CloseViewport).note("extra (U4c2)"),
                            done("Next Viewport", C::CycleViewport).note("extra (U4c2; P3b cycle includes floating viewports, same command as Window Next)"),
                            done("Workspace: Modeling", C::WorkspacePreset(1)).note("extra (U4c2 workspace presets: module + panels + viewport layout + result mode)"),
                            done("Workspace: Analysis", C::WorkspacePreset(2)).note("extra (U4c2 workspace preset)"),
                            done("Workspace: Design", C::WorkspacePreset(3)).note("extra (U4c2 workspace preset)"),
                            done("Workspace: Results", C::WorkspacePreset(4)).note("extra (U4c2 workspace preset: two viewports, displacement | deformed, linked camera/legends)"),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Structure",
        Some(M::Model),
        &[
            mode(
                "",
                &[
                    panel(
                        "Base Model",
                        &[
                            done("Beam", C::General(G::Beam)).note("continuous beam wizard: span list, divisions, supports; inputs persisted in the project file, reopen refills (M3; regeneration merge/replace explicit, generated entities not tracked, partial)"),
                            done("Column", C::General(G::Column)).note("column wizard: segment heights, divisions, base support; inputs persisted in the project file, reopen refills (M3; regeneration merge/replace explicit, generated entities not tracked, partial)"),
                            done("Arch", C::General(G::Arch)).note("parabolic / circular arch wizard: span, rise, divisions, fixed / pinned springings; inputs persisted in the project file, reopen refills (M3; regeneration merge/replace explicit, generated entities not tracked, partial)"),
                            done("Frame", C::General(G::Frame)).note("plane / space frame wizard: bay and storey spacing lists, Z bays; inputs persisted in the project file, reopen refills (M3; regeneration merge/replace explicit, generated entities not tracked, partial)"),
                            done("Truss", C::General(G::Truss)).note("Pratt / Howe / Warren / K truss wizard: panels, height, pin-jointed webs; inputs persisted in the project file, reopen refills (M3; regeneration merge/replace explicit, generated entities not tracked, partial)"),
                            done("Plate", C::General(G::Plate)).note("rectangular plate mesh wizard (X–Y plane): size, divisions, thickness, thin / thick, quads or triangles, edge supports; inputs persisted in the project file, reopen refills (M3; regeneration merge/replace explicit, generated entities not tracked, partial)"),
                            done("Shell", C::General(G::Shell)).note("cylindrical shell wizard: radius, length, opening angle (up to a closed tube), divisions, thickness, end diaphragms / side supports; inputs persisted in the project file, reopen refills (M3; regeneration merge/replace explicit, generated entities not tracked, partial)"),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Bridge",
        Some(M::Model),
        &[
            mode(
                "",
                &[
                    panel(
                        "RC Structure",
                        &[
                            part("R.C. Slab Bridge Wizard", C::Bridge(Br::RcSlab), 8, "0.18a wizard-foundation validation: span arrangement, plate mesh with bearing lines aligned to mesh nodes, haunch/edge thickening, DL self weight + SIDL pressure (separately accounted in the generation report), surface lanes with JTG 550 kN vehicle, ULS/FRQ/QP combinations with GUI-editable factors; ownership-marked regeneration replaces only owned objects, manual edits refuse until confirmed, defaults carry provenance; partial: straight non-skew only, point bearings, JTG lane load (qk+Pk) not converted onto surface lanes, no construction stages, combination factors verified (JTG D60 §4.1) wizard defaults"),
                            part("R.C. Frame/Box Wizard", C::Bridge(Br::RcFrameBox), 8, "0.18b on the wizard foundation: span arrangement, spine beam with piers/walls at every support line, rigid or pinned pier-girder joint, optional soil spring at pier bases, DL + SIDL + deck-overhang cases separately accounted, traffic lanes, ULS/FRQ/QP combinations; ownership-marked regeneration, manual edits (incl. owned loads/springs) refuse until confirmed, defaults carry provenance; partial: single spine beam, diagonal soil spring only, no construction stages, unverified wizard defaults"),
                        ],
                    ),
                    panel(
                        "PSC Bridge",
                        &[
                            part("PSC Box Bridge", C::Bridge(Br::PscBox), 8, "multi-step wizard: span arrangement, parametric box (depth haunch, diaphragms), segment division, span/straight/continuity tendon templates, span-by-span / balanced-cantilever / full-span stages, bearings or integral piers, SIDL + traffic lanes, PSC design data + D60 combinations, preview counts; single spine beam, straight non-skew only, cantilever needs integral piers"),
                            part("PSC Bridge Option", C::Bridge(Br::PscOption), 8, "opens the PSC box wizard at the tendon/construction option steps; options persist in the project with the generated model"),
                            part("Prestressed Composite Bridge Wizard", C::Bridge(Br::PrestressedComposite), 8, "0.19a wizard-foundation finale: precast prestressed T/I girders + cast-in-place deck, girder count/spacing, diaphragms, per-girder draped tendon as entry-level prestress beam loads (constant P, no losses), erection + prestress -> deck casting (wet deck counted once, bearer switch girder-only/composite) -> composite effective (CSb composite-section definitions, transformed section) -> SIDL/long-term stages, traffic lanes, ULS/FRQ/QP combinations with GUI-editable factors incl. gamma_P; ownership covers stages/groups/TD/composite/prestress entries, manual edits refuse until confirmed, defaults carry provenance; partial: straight non-skew, girders continuous over piers, deck transverse bending by diaphragms only, coaxial transformed section, static cases exclude composite action, unverified wizard defaults"),
                        ],
                    ),
                    panel(
                        "Steel Bridge",
                        &[
                            part("Composite Option", C::Bridge(Br::CompositeOption), 8, "opens the composite girder wizard at the bracing/stud and construction option steps; options persist in the project with the generated model"),
                            part("Steel Composite Girder Bridge Wizard", C::Bridge(Br::SteelComposite), 8, "multi-step wizard: spans, girder count/spacing, steel I/box + deck grillage, cross bracing, stud layout, steel erection / deck cast zones / superimposed / long-term stages, traffic lanes, composite design sections/assignments/stage roles, preview counts; deck is a beam grillage, design role forces from the completed model"),
                        ],
                    ),
                    panel(
                        "Cable Bridge",
                        &[
                            part("Suspension Bridge", C::Cable(Cb::SuspensionWizard), 10, "3-span single-plane wizard: towers, deck, main / side cables, vertical hangers, nonlinear DL case; every input editable with reset; no 3-D cable planes, no suspended side spans, no saddle / clamp offsets"),
                            part("Suspension Bridge Form-Finding", C::Cable(Cb::SuspensionWizard), 10, "funicular main cable through the midspan sag under hanger loads (deck + girder weight) + cable weight per arc length (iterated, partial); H checked against wL²/(8f); catenary unstressed lengths at the form-finding H, so the nonlinear DL state reproduces the geometry (H within 0.2 %, deck |dy| 22 mm in the demo)"),
                            part("Cable Stayed Bridge", C::Cable(Cb::StayedWizard), 10, "two-pylon single-plane fan / harp wizard: unit pretension case per symmetric cable group, ULF set-up (zero deck / pylon-top displacements, cable force ≥ Tmin, factors ≥ 0), optional forward stages; no H / A pylons, two planes, auxiliary piers"),
                        ],
                    ),
                    panel(
                        "RSI",
                        &[
                            todo("Rail Track Analysis Model", 9).note("deferred / not planned (yan decision 2026-12-21): railway cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Rail Track Analysis Report", 9).note("deferred / not planned (yan decision 2026-12-21): railway cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                        ],
                    ),
                    panel(
                        "Bridge Analysis",
                        &[
                            shortcut("Moving Load Code", C::Moving(Mv::Code)),
                            shortcut("Traffic Line Lanes", C::Moving(Mv::Lanes)),
                            shortcut("Vehicles", C::Moving(Mv::Vehicles)),
                            shortcut("Moving Load Cases", C::Moving(Mv::Cases)),
                            shortcut("Define Construction Stage", C::Stage(St::Stages)),
                            shortcut("Tendon Profile", C::Stage(St::TendonProfile)),
                            shortcut("Backward Construction Stage Analysis", C::Cable(Cb::Backward)),
                            shortcut("Cable Force Tuning", C::Cable(Cb::Tuning)),
                            shortcut("Perform Design", C::Psc(Ps::Perform)),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Node / Element",
        Some(M::Model),
        &[
            mode(
                "",
                &[
                    panel(
                        "Direct Modeling",
                        &[
                            done("Modeling / Selection Mode", C::ModelingMode).note("extra (not a Civil NX command); M toggles modeling vs selection mode, crosshair + status/panel feedback, Esc cancels then exits"),
                            done("Draw Node", C::Draw(Dr::Node)).note("extra (not a Civil NX command); N, left-click places a node on the XY/XZ/YZ work plane with snap, coordinate box for exact points, one undo step each"),
                            part("Draw Beam", C::Draw(Dr::Beam), 9, "extra (not a Civil NX command); B, two clicks + continuous chain, rubber band with length/angle readout, default section/material assigned on create; no divisions / eccentric / cable types, mid-point snap does not split the member"),
                            part("Draw Plate", C::Draw(Dr::Plate), 9, "extra (not a Civil NX command); P, polygon clicks closed by first point / Enter / right-click, default thickness/material; over 4 vertices fan-triangulated, concave outlines not ear-clipped"),
                        ],
                    ),
                    panel(
                        "Edit",
                        &[
                            done("Linear Array", C::ModelTool(Op::LinearArray)).note("extra (not a Civil NX command); MODELING M2: copy the mixed selection (nodes / elements / plates / solids) at equal spacing, Ctrl+D, ghost preview + dry-run counts, property / boundary / load carry-over options (X3b: supports, springs, links, dynamic loads, masses, settlements, groups, design parameters carry per the id-reference registry; links need both ends, tendon profiles/lanes/storey assignment warn instead of silently dropping), coincident-node reuse tolerance"),
                            done("Polar Array", C::ModelTool(Op::PolarArray)).note("extra (not a Civil NX command); MODELING M2: rotate-copy the mixed selection about an axis, step or total angle, ghost preview, carry-over options as Linear Array (X3b full carry with per-class warnings)"),
                            part("Mirror Selection", C::ModelTool(Op::MirrorSelection), 9, "extra (not a Civil NX command); MODELING M2: mirror the mixed selection in an XY / XZ / YZ plane + offset, keep or delete original, Shift+M, plate winding / solid connectivity corrected, member local qz sign flipped; oblique-plane support pattern and global pressure direction partial"),
                            done("Transform Selection", C::ModelTool(Op::TransformSelection)).note("extra (not a Civil NX command); MODELING M2: move / rotate / scale the whole mixed selection in one undo step, optionally as copies"),
                            done("Split Element at Ratio", C::ModelTool(Op::SplitElementAt)).note("extra (not a Civil NX command); MODELING M2: split at a length ratio or a distance from node i, loads and releases carried over"),
                            part("Extend / Trim Element", C::ModelTool(Op::ExtendTrimElement), 9, "extra (not a Civil NX command); MODELING M2: move one end along the axis by distance, to a plane, to a projected point or to another element axis; the old end node is not dragged"),
                        ],
                    ),
                    panel(
                        "General",
                        &[
                            done("Create Nodes", C::ModelTool(Op::CreateNodes)).note("coordinates + copies, or Pick a snapped point in the viewport; also Node Table / Properties panel"),
                            part("Create Element", C::ModelTool(Op::CreateElements), 4, "BEAM (3-D frame); by two points with divisions (both pickable in the viewport with snap), or node i / j in the Element Table; cable type via Cable Control › Cable Elements (P10)"),
                            done("Translate Nodes", C::ModelTool(Op::TranslateNodes)).note("move or n copies at equal spacing"),
                            done("Translate Elements", C::ModelTool(Op::TranslateElements)).note("move or n copies; copies keep section / releases, not loads"),
                            done("Divide Nodes", C::ModelTool(Op::DivideNodes)).note("equal divisions between two selected nodes"),
                            done("Divide Element", C::ModelTool(Op::DivideElements)).note("equal divisions, or unequal parts from a length list (sub-entry); loads and releases carried over").sub(&["Divide Element (Unequal)"]),
                            done("Merge Nodes", C::ModelTool(Op::MergeNodes)).note("all / selected within tolerance; lowest number kept; every registered reference re-points (springs/masses sum, survivor wins, self-links drop — X3a)"),
                            part("Merge Elements", C::ModelTool(Op::MergeElements), 9, "collinear, same-direction elements with matching properties"),
                            done("Delete Nodes", C::DeleteSelection).note("deletes the selection; attached elements cascade"),
                            done("Delete Elements", C::DeleteSelection).note("deletes the selection"),
                            done("Rotate Nodes", C::ModelTool(Op::RotateNodes)),
                            done("Rotate Elements", C::ModelTool(Op::RotateElements)),
                            done("Mirror Nodes", C::ModelTool(Op::MirrorNodes)),
                            done("Mirror Elements", C::ModelTool(Op::MirrorElements)),
                        ],
                    ),
                    panel(
                        "Numbers",
                        &[
                            done("Node Numbering", C::ToggleNodeLabels),
                            done("Element Numbering", C::ToggleElementLabels),
                            done("Renumbering Node", C::ModelTool(Op::RenumberNodes)).note("by coordinate order X/Y/Z, start number; every registered node-id reference follows (X3a registry: springs/links/dynamic loads/groups/design params/…)"),
                            done("Renumbering Element", C::ModelTool(Op::RenumberElements)).note("by mid-point coordinate order; every registered element-id reference follows (X3a registry)"),
                            done("Compact Node Numbers", C::ModelTool(Op::CompactNodes)).note("every registered node-id reference follows (X3a registry)"),
                            done("Compact Element Numbers", C::ModelTool(Op::CompactElements)).note("every registered element-id reference follows (X3a registry)"),
                        ],
                    ),
                    panel(
                        "Node Detail",
                        &[
                            done("Edit Nodes", C::ModelTool(Op::ScaleNodes)).note("Scale Nodes, Project Nodes (onto a plane along its normal / a direction, or onto a line) + quick edit / Node Table").sub(&["Project Nodes", "Scale Nodes"]),
                            done("Node Table", C::OpenTable(TableKind::Node)).note("editable: cells, add / delete rows, undoable; Node Local Axis Table in the Table window; all tables: per-column filter, header sort, column visibility/order, filtered CSV/TSV export (tail round G); per-table raw-values (unrounded) filter/sort toggle, default off — core model + reaction/beam-force tables supply raw values, others fall back to displayed values, labelled in the dialog (partial); PP2b group statistics (by column or section/storey/structure-group metadata, count/sum/mean/min/max) and conditional formatting rules (text colour, NG always red, per-table persisted; cell background partial)").sub(&["Node Local Axis Table"]),
                            done("Node Local Axis", C::Boundary(Bt::NodeAxes)).note("angles about X / Y / Z; supports, springs and nodal loads act in node axes"),
                        ],
                    ),
                    panel(
                        "Element Detail",
                        &[
                            part("Edit Elements", C::ModelTool(Op::IntersectElements), 9, "Intersect Elements; Extrude Elements node → line, line → plate and plate → solid (extrude / revolve, step or axis, layers, material; Mesh panel)").sub(&["Extrude Elements", "Intersect Elements"]),
                            part("Advanced Create", C::General(G::CurveLine), 9, "Create Line Elements on Curve (circular arc / parabola between two points, rise, divisions); no eccentric elements").sub(&["Create Line Elements on Curve", "Create Eccentric Elements"]),
                            done("Display Free Edge / Face", C::Plate(Pl::FreeEdge)).note("Free Edge of plate meshes and Free Face of solid meshes (toggles, highlighted in the viewport)").sub(&["Display Free Edge", "Display Free Face"]),
                            done("Element Table", C::OpenTable(TableKind::Element)).note("editable node i / j, add / delete rows, undoable; filter/sort/columns/export as Node Table").sub(&["Elements Table", "Element Detail Table", "Element Weight Table"]),
                            done("Check Element Local Axis", C::ToggleLocalAxes).note("for the selected element"),
                            part("Change Element Parameters", C::ModelTool(Op::ChangeElementParams), 3, "reverse direction, reference vector, density, releases, copy section; element type / material in P3; β / releases / material / section for many elements at once via Batch Modify"),
                            done("Check and Remove Duplicate Elements", C::ModelTool(Op::RemoveDuplicates)),
                        ],
                    ),
                    panel(
                        "Mesh",
                        &[
                            part("Auto-Mesh Planar Area", C::Solid(So::FreeMesh), 9, "free Delaunay triangular mesh of an arbitrary polygon with holes in a working plane (XY / XZ / YZ + offset), target size + min-angle target, point/line refinement zones, flip/smooth polish, preview with quality stats; triangles only (no quad paving), coordinate-table input (no viewport polygon picking)"),
                            part("Map-Mesh 4-Node Area", C::Solid(So::AreaMesh), 9, "bilinear structured mesh between 4 corner nodes (nx × ny, bias, thickness, thin / thick, triangles); no free-form boundary"),
                            part("Define Domain", C::Solid(So::FreeMesh), 9, "minimal form: the Auto-Mesh region polygon + holes in a working plane; no persistent domain objects, no curved edges (partial)"),
                            part("Define Sub-Domain", C::Solid(So::FreeMesh), 9, "minimal form: point/line refinement zones with local size + radius in the Auto-Mesh dialog; no persistent sub-domain objects (partial)"),
                            part("Create Solid Elements", C::Solid(So::Create), 9, "extra (Civil NX: Create Elements, solid): one tet / wedge / hex / tet10 from a node list, material + integration; no viewport picking yet"),
                            part("Solid Box Mesh", C::Solid(So::BoxMesh), 9, "extra (not a Civil NX command): structured hex mesh of an axis-aligned box (divisions + bias per axis); general axes only in the model API"),
                            part("Extrude Plate to Solid", C::Solid(So::Extrude), 9, "extra (Civil NX: Extrude Elements, plate to solid): extrude along a step or revolve about an axis, quads become hexes and triangles wedges; the plates stay"),
                            part("Assign Solid Face Pressure", C::Solid(So::Pressure), 9, "extra (Civil NX: Pressure Loads on solid faces): uniform pressure per face and case, positive into the solid; no variable pressure"),
                            part("Solid Properties", C::Solid(So::Properties), 9, "extra (not a Civil NX command): material + full / reduced integration per solid (ID list or selection)"),
                            part("Mesh Quality Check", C::Solid(So::Quality), 9, "extra (not a Civil NX command): aspect ratio / skewness / Jacobian / warpage of quad plates, aspect / min angle / mean ratio of triangle plates, hex / tet solids, worst-first table, click to select, minimum-angle histogram, Markdown/CSV export; thresholds editable in the dialog and saved with the project; wedges counted only, not assessed (partial)"),
                            part("Mesh Smoothing / Quality Optimization", C::Solid(So::Quality), 9, "extra (not a Civil NX command): edge flips + Laplacian/optimisation smoothing of triangle plates (only improving changes, before/after stats, one undo step); boundary and referenced nodes fixed, no boundary sliding (partial)"),
                            part("Adaptive Mesh Refinement", C::Solid(So::Adaptive), 9, "extra (not a Civil NX command): ZZ-style error indicator from the von Mises field (simplified recovery, marking only), editable marking fraction, conforming longest-edge refinement with closure (no hanging nodes), CSV export; not an error bound (partial)"),
                        ],
                    ),
                    panel(
                        "Select",
                        &[
                            shortcut("Select Polygon", C::Select(Sl::Polygon)),
                            shortcut("Select by Number", C::Select(Sl::ById)),
                            shortcut("Select Identity", C::Select(Sl::ByProperty)),
                            shortcut("Select Plane", C::Select(Sl::ByPlane)),
                            shortcut("Invert Selection", C::Select(Sl::Invert)),
                            done("Batch Modify", C::BatchModify).note("extra (not a Civil NX command): common properties of a multiple selection — members material / section / β / releases, nodes offset / support, plates thickness / material / type; filter within the selection, preview, one undo step"),
                        ],
                    ),
                    panel(
                        "Query",
                        &[
                            done("Query Nodes", C::Query).note("Query window: coordinates (active system / units), connectivity, support, loads"),
                            done("Query Elements", C::Query).note("Query window: nodes, length, section, releases, loads"),
                            part("Model Checker", C::ModelChecker, 9, "extra (not a Civil NX command): isolated/duplicate nodes, degenerate/duplicate elements, dangling material/section links, no-path-to-support, unshared-end and released-plate-edge rotation-mechanism hints (B3c); click a row to select, delete isolated nodes with confirm (one undo); connectivity hints do not prove a mechanism (partial)"),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Properties",
        Some(M::Section),
        &[
            mode(
                "",
                &[
                    panel(
                        "Material Properties",
                        &[
                            part("Time Dependent Material", C::Stage(St::TdMaterial), 8, "JTG 3362-2018 App. C (tables or formula) and CEB-FIP 1990 creep / shrinkage, E(t) by βcc^0.5; every coefficient editable with reset + status; no user-defined φ(t) curves / fib 2010").sub(&["User Define", "Creep/Shrinkage", "Comp. Strength"]),
                            part("Material Properties", C::Properties(Pt::Material), 3, "Steel / Concrete DB (GB 50017, JTG 3362 verified, EN 1993 / 1992, ASTM) + User; material table bodies are constants — effective design values are editable per material in the design dialogs (steel f/fv/fy/fu/fy nominal, concrete fc/ft/ftk/Ec, rebar fy/fy′/fyv/Es; 0 = table); no SRC / plastic data / other national codes; X2 removed the dead Time Dependent placeholder (old field still loads, never saved — real TD material lives under Time Dependent Material)"),
                            done("Change Property", C::Properties(Pt::Assign)).note("assign material / section to the selected elements; also drag & drop from Works > Properties"),
                            done("Material Link", C::Stage(St::TdLink)).note("time-dependent material ↔ model material (creep, shrinkage, comp. strength together)"),
                            part("Plastic Material", C::AnalysisRound(An::Nonlinear), 9, "NL: named plastic-material library in the Nonlinear dialog (fy MPa / hardening ratio / bilinear model, GUI-editable + Reset, generic partial defaults) with member assignment; solver replaces the member axial stiffness with a bilinear axial spring (Ny=fy*A, hardening tangent, elastic unloading with residual plastic elongation, state relayed across stages/TH); partial: axial spring only — P-M hinge coupling follows the GUI mode (elliptical coupled scaling by default since 0.20b, check+warn, or off with warning; hinge on the same member warned), fibre conflict refused by name, MGT/JSON not carried (named warning)"),
                        ],
                    ),
                    panel(
                        "Section Properties",
                        &[
                            part("Section Data", C::Properties(Pt::Section), 3, "DB (crate tables) / User (8 shapes) / Value / PSC 1Cell-2Cell-nCell-T-I / Tapered, preview + crate properties, J estimate + FEM refine; no SRC / Combined / Composite / Steel Girder").sub(&["Section Properties - Common", "Section Properties - DB/User", "Section Properties - Value", "Section Properties - SRC", "Section Properties - Combined", "Section Properties - PSC", "Section Properties - Tapered", "Section Properties - Composite", "Section Properties - Steel Girder"]),
                            part("Section Manager", C::W1(W1::SectionManager), 8, "W1: section library with usage counts and computed A/Iy/Iz/J/depth/width + CSV, jump to the Section Table; partial: stiffness scale factors / reinforcement / stress points / virtual section not modelled").sub(&["Element Stiffness Scale Factor", "Section Manager - Stiffness", "Section Manager - Reinforcements", "Section Manager - Stress Points", "Plate Stiffness Scale Factor", "Virtual Section Definition"]),
                            part("Thickness", C::Plate(Pl::Properties), 9, "thickness, material and thin / thick type per plate (ID list); no Thickness ID table, in / out-of-plane thickness or offset"),
                            part("Tapered Section Group", C::Properties(Pt::TaperedGroup), 3, "element chain, d(t) = di + (dj - di) t^n, symmetric option; each element is a true non-prismatic solver element (P4)"),
                            part("Effective Width Scale Factor", C::W1(W1::EffectiveWidthFactor), 8, "W1: per composite section factor (default 1.0, GUI-editable + Reset) multiplying the final effective deck width (entered or estimated) in the composite design check; partial: the width estimate itself stays partial; the auto-estimated b_eff is marked estimated in the design report"),
                        ],
                    ),
                    panel(
                        "Inelastic Properties",
                        &[
                            part("Inel. Control Data", C::AnalysisRound(An::Nonlinear), 9, "re-homed (X2): hinge / fibre control data lives in the Nonlinear dialog; no separate inelastic-result output selector").sub(&["Select Inelastic Hinge Result Output", "Inelastic Properties Control Data"]),
                            part("Inelastic Hinge", C::AnalysisRound(An::Nonlinear), 9, "NL: named inelastic-hinge property library in the Nonlinear dialog (My/Mu/theta_y/theta_u/residual, GUI-editable + Reset, partial defaults); hinge assignments reference a property by name (empty = global backbone, My override wins and scales Mu), dangling/duplicate/illegal entries refused by name; partial: no FEMA 356 table verified, backbone/hysteresis limits as in the Nonlinear dialog, MGT/JSON not carried (named warning)").sub(&["Inelastic Hinge Properties", "Assign Inelastic Hinge Properties"]),
                            part("Inelastic Material", C::AnalysisRound(An::Nonlinear), 9, "NL: named inelastic-material sets in the Nonlinear dialog (concrete+steel fibre parameter set, GUI-editable + Reset, partial defaults); the fibre section references a set by name (empty = embedded parameters, geometry unchanged), dangling/duplicate/illegal entries refused by name; partial: fibre division stays in the Fibre Section dialog, material laws as there, MGT/JSON not carried (named warning)").sub(&["Fiber Division of Section", "Inelastic Material Properties"]),
                            part("Moment Curvature Curve", C::AnalysisRound(An::FibreSection), 9, "re-homed (X2): M-φ preview in the Fibre Section dialog"),
                        ],
                    ),
                    panel(
                        "Damping",
                        &[
                            part("Group Damping : Element Mass & Stiffness Proportional", C::Gd(Gd::MassStiffness), 6, "GD: per-structure-group alpha/beta (C_g = alpha*M_g + beta*K_g, GUI-editable + Reset, base values for ungrouped shares); modal zeta from group mass/stiffness shares; replaces uniform zeta/Rayleigh in RS CQC, modal TH, harmonic and (equivalent Rayleigh pair anchored at zeta1/zeta2, partial) direct/nonlinear TH — mutual exclusion, never superposed; partial: Civil native fields unverified, member mass lumped, strain energy from nodal shape + end forces; RS spectrum ordinates are not damping-corrected per mode (named warning in the RS result)"),
                            part("Group Damping : Strain Energy Proportional", C::Gd(Gd::StrainEnergy), 6, "GD: per-structure-group modal damping ratio weighted by modal strain-energy share (GUI-editable + Reset, base zeta for ungrouped/plate/solid/spring shares); replaces uniform zeta/Rayleigh in RS CQC, modal TH, harmonic and (equivalent Rayleigh pair anchored at zeta1/zeta2, partial) direct/nonlinear TH — mutual exclusion, never superposed; partial: Civil native fields unverified, releases/eccentricity approximated, spectrum ordinates unchanged (no damping correction; named warning in the RS result)"),
                        ],
                    ),
                    panel(
                        "Property Tables",
                        &[
                            part("Property Tables", C::OpenTable(TableKind::SectionLib), 3, "Material / Section tables (editable) + Element Property table, with per-column filter, sort, column visibility/order and filtered CSV/TSV export; no thickness / inelastic / scale-factor tables").sub(&["Material Table", "Section Table", "Thickness Table", "Change Element Dependent Material Property Table", "Inelastic Hinge Property Table", "Plate Stiffness Scale Factor Table", "Effective Width Scale Factor Table"]),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Boundary",
        Some(M::Model),
        &[
            mode(
                "",
                &[
                    panel(
                        "Supports",
                        &[
                            done("Define Supports", C::AddSupport).note("6-DOF fixed / pinned / custom at the selected node; no boundary group"),
                        ],
                    ),
                    panel(
                        "Springs",
                        &[
                            part("General Spring", C::Boundary(Bt::GeneralSpring), 4, "full symmetric 6×6 per node, linear / comp.-only / tension-only; B2a one-sided iterated per component with D·K·D scaling in the linear static cases (q > 0 = separation; dynamics/stages/nonlinear bidirectional); V2a spring force result table + CSV (F=-K*u on node, node axes, released components exactly 0, Add combinations, mixed status); no named spring types").sub(&["General Spring Supports", "Define General Spring Type"]),
                            part("Point Spring Supports", C::Boundary(Bt::PointSpring), 4, "6 diagonal springs (node axes); B2a comp./tension-only iterated per component in the linear static cases (q > 0 = separation, ground on the negative side; dynamics/stages/nonlinear bidirectional, combinations not exact); V2a spring force result table + CSV (F=-K*u on node, node axes, released components exactly 0, Add combinations, mixed status)"),
                            part("Surface Spring Supports", C::Boundary(Bt::SurfaceSpring), 4, "B1a face springs on plates: ks (N/m³, preset tiers partial/secondary), global-Z / plate-normal direction with flip, lumped nodal areas; compression-only (default) / tension-only active-set iteration per load case with lifted-node report, soil-pressure cloud (vertical legend) + table + CSV; partial: no tangential friction, one definition per plate, dynamics / RS / moving / stages / nonlinear bidirectional"),
                        ],
                    ),
                    panel(
                        "Links",
                        &[
                            part("General Link", C::Boundary(Bt::GeneralLink), 4, "B2b named property layer: General / Rigid / Comp.-only / Tens.-only types truly effective (comp./tens. iterated per component on δ since B2a, rigid = exact master–slave); bulk assign pairs selected nodes in order, editing a property changes every link, referenced-property and duplicate-name deletes hard-rejected; partial: Hook / Cable types not offered (gap needs the nonlinear dialog), existing elastic / rigid links not migrated; MGT carries general links in *APUS-* extension sections (X1a, not Civil dialect); V2a general-link force result table + CSV for spring types (F=k*delta, Fx>0 tension, released exactly 0; V2b Rigid constraint force result table + CSV for the Rigid type (force on the slave, global axes, uncoupled DOF —, master reaction already includes it — do not add; ST + Add CB, envelope cleared)").sub(&["General Link Properties", "Change General Link Property"]),
                            part("Elastic Link", C::Boundary(Bt::ElasticLink), 4, "General type, 6 springs at mid-length; B2a comp./tension-only iterated per component on the local deformation δ (δx > 0 = elongation); gap iteration with friction in Analysis > Nonlinear dialog; no rigid / hook / cable types (partial); V2a elastic-link force result table + CSV (F=k*delta, Fx>0 tension, released exactly 0, Add combinations)"),
                            done("Rigid Link", C::Boundary(Bt::RigidLink)).note("exact master–slave constraint (slave DOFs eliminated), DOF mask, chains; V2b constraint force result table + CSV (force on the slave, global axes, uncoupled DOF —, chain back-substitution; master reaction already includes it — do not add; ST + Add CB, envelope cleared)"),
                        ],
                    ),
                    panel(
                        "Release / Offset",
                        &[
                            part("Beam End Release", C::Boundary(Bt::BeamEndRelease), 2, "rotational rigid/pin/semi-rigid spring ends (B3a, bulk dialog + inspector + AI); translational/warping releases unsupported, spring rotation not displayed, MGT semi-rigid springs travel as FRAME-RLS values (partial, semantics uncalibrated)"),
                            done("Beam End Offsets", C::Boundary(Bt::EndOffset)).note("element-axis lengths or global vectors (rigid end zones)"),
                            part("Plate End Release", C::Boundary(Bt::PlateEndRelease), 3, "B3c weak-form corner hinge: selected plate edges hinged about their tangents by generalised condensation (corner normal moments vanish exactly, mid-edge normal moment residual shrinks O(h^2) under refinement, shared corners partly soften adjacent edges); bulk dialog on selected plates + table + AI set_plate_release + model-check mechanism hint; partial: no edge springs, mass matrix not condensed, MGT carries releases + plate kind in *APUS-PLATE-RELEASE (X1b), a released edge held by nothing else is a rotation mechanism; weak-form approximation named warning in the result/report"),
                        ],
                    ),
                    panel(
                        "Advanced",
                        &[
                            part("Seismic Device", C::Seismic(Se::Isolation), 6, "F3 isolation/damping devices: lead-rubber / friction-pendulum bearings, viscous and metallic dampers placed between nodes, equivalent stiffness in the linear solver, bilinear/viscous links in the nonlinear solver and nonlinear time history (F4), parameters GUI-editable (partial: horizontal links only)").sub(&["Seismic Device Properties"]),
                            part("Soil Spring", C::Boundary(Bt::SoilSpring), 4, "B1b pile soil springs by the m-method: kh = m*z below a definition ground elevation, K = kh*b0*L per pile node (tributary length, multi-chain definitions), m preset tiers partial/secondary, b0x/b0y + factor GUI-editable with section-width fill, generation preview, spring force / displacement / soil-pressure result table + CSV and resultant cloud (vertical legend); partial: global X/Y directions (inclined piles flagged), vertical tip/shaft springs manual, one-sided kind iterated per component Kx/Ky since B2a (released force/pressure 0, status in the table), tributary interval clipped at the ground surface, kh still at node depth"),
                            part("Linear Constraints", C::Boundary(Bt::LinearConstraint), 3, "B3b subset: u_slave = sum coeff*u_term, no constant term, coefficients in node local axes (global when none), exact elimination merged with rigid links (mixed chains resolve, cycles / doubly constrained slaves rejected), variable-length term dialog + table + AI linear_constraint; modal participation phi^T M_r r_free (effective masses sum to the total) and time-history slave output exact; partial: construction stages / nonlinear / pushover ignore them (warned), MGT carries them in *APUS-LINEAR-CONSTRAINT extension sections (X1b, not Civil dialect), Define Constraint Label Direction is the W1 annotation entry; V2b multiplier in the Rigid constraint force table + CSV (slave node frame, equation in-row; ST + Add CB, envelope cleared)"),
                            part("Define Constraint Label Direction", C::W1(W1::ConstraintLabel), 4, "W1: display label + direction per linear constraint (annotation only, no solver effect), carried in MGT *APUS-CONSTRAINT-LABEL; partial: Civil label semantics unverified"),
                            part("Panel Zone Effects", C::Boundary(Bt::PanelZone), 4, "PZ shear-spring panel zone (partial): mode shear_spring default softening / rigid_offset stiffening / combined warning, per-element end+axis assignment, four GUI-editable partial coefficients with provenance, series with semi-rigid ends, pin ends skipped with warning; nonlinear yield skeleton reported only, MGT/JSON not carried (counted warning), Civil rigid-offset semantics unverified"),
                        ],
                    ),
                    panel(
                        "Tables",
                        &[
                            part("Boundary Tables", C::OpenTable(TableKind::Support), 4, "supports, point / general / surface / soil spring, elastic / rigid / general link (properties + assignments), beam / plate end release, linear constraint, end offset tables (read-only)").sub(&["Supports Table", "Point Spring Supports Table", "General Spring Supports Table", "Surface Spring Table", "Soil Spring Table", "Change General Link Property Table", "Elastic Link Table", "General Link Table", "Beam End Release Table", "Beam End Offsets Table", "Plate End Release Table", "Rigid Link Table", "Linear Constraints Table"]),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Load",
        Some(M::Load),
        &[
            mode(
                "Static Loads",
                &[
                    panel(
                        "Create Load Cases",
                        &[
                            part("Static Load Cases", C::SwitchModule(M::Load), 5, "add / rename / delete cases in the Properties panel (Load); no load-case type"),
                            part("Create Load Cases Using Load Combinations", C::Loads(Lt::ComboToCase), 5, "Add combinations only: every case-tagged load of the (recursively expanded) terms copied + scaled into a new load case, solving it reproduces the combination exactly; Envelope / ABS / SRSS and RS / moving / stage terms rejected with an explanation; partial: analysis references, stage membership and design case references not copied"),
                        ],
                    ),
                    panel(
                        "Static Loads",
                        &[
                            part("Self Weight", C::SwitchModule(M::Load), 5, "per-case toggle + factor (default 1.0) and direction vector (default -Z), GUI-editable with reset, applied to members/plates/solids; partial: cable weight uses the -Z component only, construction stages share the first self-weight case vector (both named warning in the result/report)"),
                            done("Nodal Loads", C::AddNodeLoad).note("at the selected node, active load case"),
                            part("Element Beam Loads", C::Loads(Lt::Trapezoid), 5, "uniform / concentrated (Load panel) + trapezoidal / partial-span in local or global direction + projected loads (L1, Global projection subset: q per projected length, scaled sqrt(1-(axis.n)^2)) + concentrated / distributed moment loads about local or global axes (L2, exact equivalent nodal loads incl. tapered / shear-flexible path, diagram sampler follows)"),
                            part("Line Beam Loads", C::Loads(Lt::LineBeam), 5, "uniform/trapezoidal parameters entered once, applied to the selected / rule-selected beam chain as one undo step, optional projected (Global subset); partial: no named line-load definition kept after applying"),
                            part("Typical Beam Loads", C::Loads(Lt::TypicalBeam), 5, "template library in app settings (cross-project): relative-position uniform/trapezoidal/concentrated items expanded into ordinary beam loads on the selection, one undo step; partial: no binding after expansion (editing a template does not update applied loads)"),
                            done("Specified Displacements of Supports", C::Loads(Lt::Settlement)).note("per load case; DOFs must be restrained (legacy all-case support values still honoured)")
                        ],
                    ),
                    panel(
                        "Masses",
                        &[
                            done("Nodal Masses", C::Loads(Lt::NodalMass)).note("translational + rotational, global axes; used by the eigenvalue / RS analysis"),
                            done("Loads to Masses", C::Dynamics(Dt::LoadsToMasses)).note("−Z (gravity) part of nodal + member equivalent loads → nodal mass F/g × factor, mass directions"),
                            part("Nodal Body Force", C::Loads(Lt::BodyForce), 5, "uniform acceleration vector (single-field input) x translational nodal masses, all mass nodes or the selection, mass-in-scope shown with a no-mass warning; partial subset: element mass and rotational mass / angular acceleration not included"),
                        ],
                    ),
                    panel(
                        "Pressure Load",
                        &[
                            part("Define Pressure Load Type", C::Storey(Sy::PressureLoadType), 9, "uniform / trapezoidal / hydrostatic / earth pressure definitions on plates (partial: lumped to plate nodes, named warning in the result/report when assigned)"),
                            part("Assign Pressure Loads", C::Plate(Pl::Pressure), 9, "uniform pressure per plate and case: local z or global X / Y / Z; variable (trapezoidal/hydrostatic/earth) pressure via Assign Plane Loads (partial)"),
                            part("Hydrostatic Pressure", C::Storey(Sy::Hydrostatic), 9, "p = rho*g*depth below the water surface on selected plates, direction editable; resultant exact for linear field, nodal lumping partial"),
                            part("Define Plane Load Type", C::Storey(Sy::PlaneLoadType), 9, "plane load types: uniform / trapezoidal / hydrostatic / earth (Ka, gamma editable, partial)"),
                            part("Assign Plane Loads", C::Storey(Sy::AssignPlaneLoads), 9, "assign plane pressure to selected plates per load case, resultant preview; nodal lumping partial (named warning in the result/report)"),
                            part("Define Floor Load Type", C::Storey(Sy::FloorLoadType), 9, "dead (finishing) + live area loads by use category; preset values are editable GUI defaults (partial, verify against the load code)"),
                            part("Assign Floor Loads", C::Storey(Sy::AssignFloorLoads), 9, "rectangular panels per storey, distribution to edge beams (tributary 45 deg / one-way / two-way yield-line estimate partial / plate pressure), total load conserved, alternate-span pattern cases LL-PAT-A/B; lumping approximation named warning in the result/report"),
                            part("Finishing Material Loads", C::Storey(Sy::FloorLoadType), 9, "the dead part of a floor load type is the finishing material load (partial: no finishing material library)"),
                        ],
                    ),
                    panel(
                        "Static Load Tables",
                        &[
                            part("Static Load Tables", C::OpenTable(TableKind::NodalLoad), 5, "nodal, beam (uniform / concentrated / trapezoidal / moment), specified displacement, nodal mass, nodal body force, floor load, storey and BOM tables; no pressure / summary tables").sub(&["Nodal Body Force Table", "Nodal Masses Table", "Nodal Loads Table", "Specified Displacements Table", "Beam Loads Table", "Floor Load Type Table", "Floor Loads Table", "Finishing Material Loads Table", "Pressure Loads Table", "Plane Loads Table", "Mass Summary Table", "Load Summary Table"]),
                            done("Beam Load Table", C::OpenTable(TableKind::BeamLoad)).note("extra (not a Civil NX command)"),
                            done("Load Case Table", C::OpenTable(TableKind::LoadCase)).note("extra (not a Civil NX command)"),
                        ],
                    ),
                ],
            ),
            mode(
                "Temperature",
                &[
                    panel(
                        "Temperature Loads",
                        &[
                            done("Element Temperatures", C::Loads(Lt::ElementTemp)).note("uniform ΔT, α from the element material"),
                            done("Temperature Gradient", C::Loads(Lt::Gradient)).note("beam ΔT y / z over a depth (free curvature α·ΔT/h)"),
                            part("Beam Section Temperatures", C::Loads(Lt::SectionTemp), 5, "linear two-point profile (uniform + gradient); no multi-point / self-equilibrating stresses"),
                            done("Plate Thickness Temperatures", C::Loads(Lt::PlateTemp)).note("top/bottom face temperatures on selected plates: mean membrane + through-thickness gradient curvature, alpha from the plate material; system / nodal temperatures also act on plates (membrane)"),
                            done("System Temperature", C::Loads(Lt::SystemTemp)).note("initial → final temperature, all elements of the load case"),
                            part("Group Temperature", C::Storey(Sy::TempGroup), 9, "extra (not a Civil NX command): uniform dT + through-depth gradient on a selected member set per load case; partial: members only (no plates/solids), gradient about local z only, section depth h entered manually (default 0.6 m, not read from the section)"),
                            part("Nodal Temperatures", C::Loads(Lt::NodalTemp), 5, "per node and load case; partial: member takes the average of its two end values, an undefined end counting as 0 (uniform along the member); plate the average of its corner values, an undefined corner counting as 0 (membrane only); averaging named warning in the result/report"),
                        ],
                    ),
                    panel(
                        "Temperature Load Tables",
                        &[
                            part("Temperature Load Tables", C::OpenTable(TableKind::Gradient), 5, "element / gradient / beam section / plate thickness / nodal / system temperature tables").sub(&["Nodal Temperatures Table", "Element Temperatures Table", "Temperature Gradient Table", "Beam Section Temperatures Table"]),
                        ],
                    ),
                ],
            ),
            mode(
                "Prestress",
                &[
                    panel(
                        "Prestress Loads",
                        &[
                            part("Tendon Property", C::Stage(St::TendonProperty), 8, "internal post-tension strand: Ap, duct (Table 6.2.2 μ/κ), anchor (Table 6.2.3 slip), relaxation, σl6 and σl4 constants — all editable; no pretension / bars; external duct (μ/κ rows ≥5) warns in the Tendon Property UI and stage warnings that it is computed as internal — bonded μ, σcon limit 0.75, no deviators (partial)"),
                            part("Tendon Profile", C::Stage(St::TendonProfile), 8, "2-D profile (x, e) along an element chain in local y or z, parabolic triples or straight; jacking begin / end / both; no 3-D spline / round / reference-line input"),
                            part("Change Tendon Profile", C::X2(X2::ChangeTendonProfile), 8, "X2 batch transform e'=s·e+o, x'=x+Δ, all-or-nothing validation, one undo; Civil NX semantics unverified (partial)"),
                            part("Tendon Location for Composite Section", C::CsPs(CsP::TendonLocation), 8, "CSb: per tendon/member location record (part1/part2/composite eccentricity reference) in the CsPsData block; member must carry a composite or pre-composite definition and belong to the tendon chain (refused by name otherwise); stage warnings name the recorded reference when stressing at/after composite effectiveness — equivalent loads are not recomputed for the neutral-axis shift (partial)"),
                            part("Tendon Prestress Loads", C::Stage(St::Stages), 8, "tendons are stressed in the stage that lists them (σcon from the property); equivalent loads with friction, anchorage set, elastic shortening; time-dependent losses over the stages, station-varying per span since F4; partial: an external duct is still computed as an internal bonded tendon (named warning), and the σl6 σpc basis (default prestress alone; permanent loads optional) is stated in the stage report"),
                            part("Prestress Beam Loads", C::CsPs(CsP::PrestressBeam), 8, "CSb: per load case/member parabolic tendon equivalent loads {P, e_end, e_mid} (eccentricity downward positive) via the shared tendon-packet path — upward uniform load 8P(e_mid-e_end)/L2, end moments and axial pair; a member already covered by a tendon profile is refused by name (double-count guard); GUI-editable (partial: native fields unverified)"),
                            part("Pretension Loads", C::Cable(Cb::Pretension), 10, "per load case and cable / truss element: linear = initial strain −T/(E_eq·A), nonlinear = unstressed length shortened by T·L/(EA); undoable, saved; no external-type load case"),
                            part("External Type Loadcase for Pretension", C::CsPs(CsP::ExternalType), 8, "CSa: per-load-case external_pretension marker (single-field switch, no numeric fields) in the CsPsData block; applied as an external force pair without stiffness redistribution, P-Delta / buckling / Gap-Hook combinations refused by name at analysis (current NX manual; older manuals allowed P-Delta, noted in the dialog) (partial)"),
                            part("Approximate Estimate of Time Dependent Tendon Losses", C::OpenTable(TableKind::TendonLoss), 8, "JTG 3362 §6.2.6 / 6.2.7: σl5 with Table C.3.1 development, σl6 with σpc from prestress alone (partial); F4 station-varying σpc/age/relaxation per span with per-span remaining-force curves in the staged solver (uniform mode kept as an option); shown in the Tendon Loss table"),
                        ],
                    ),
                    panel(
                        "Prestress Load Tables",
                        &[
                            part("Prestress Load Tables", C::OpenTable(TableKind::TendonProfile), 8, "tendon property / profile tables + Pretension Loads table (P10)").sub(&["Prestress Loads Table", "Pretension Loads Table", "Tendon Prestress Loads Table"]),
                        ],
                    ),
                ],
            ),
            mode(
                "Moving Load",
                &[
                    panel(
                        "Moving Load Code",
                        &[
                            part("Moving Load Code", C::Moving(Mv::Code), 9, "China JTG D60-2015 only: qk / Pk(L0) / class-II ratio 0.75 / 1.2·Pk / 550 kN vehicle / placement / impact μ verified via secondary sources; partial: multi-lane ξ1 = 1.20 (ξ2–ξ8 secondary), longitudinal reduction table (pre-2015 sources)"),
                        ],
                    ),
                    panel(
                        "Moving Load Analysis Data",
                        &[
                            part("Traffic Line Lanes", C::Moving(Mv::Lanes), 9, "ordered element chain, eccentricity (adds e·P torque), width, direction, stations per element; no span start / skew / lane supports; lateral distribution via Traffic Surface Lanes (MVa partial)"),
                            part("Moving Load Optimization (Line Lanes)", C::Moving(Mv::OptimizationLine), 8, "MVb entry-level partial: scans the existing critical-arrangement search over the loaded-lane count (case min..max) for a chosen component, governing arrangement reported; no new optimization algorithm, Civil native optimization semantics unverified"),
                            part("Traffic Surface Lanes", C::Moving(Mv::SurfaceLanes), 8, "MVa: plate-set surface lanes (heading/offset/width/direction/distribution width, GUI-editable + Reset) + selected response channels (cap 200 default, GUI-editable, refused before solving); user surface load q+P and vehicles only (no JTG lane-load width conversion); line/surface mixing and transverse overlap rejected; partial: discrete placement scan, mesh-dependent peaks, Civil native fields unverified"),
                            part("Moving Load Optimization (Surface Lanes)", C::Moving(Mv::OptimizationSurface), 8, "MVb entry-level partial: loaded-lane-count scan of the critical placement for a selected influence-surface channel only (unselected components unavailable, not zero); Civil native optimization semantics unverified"),
                            part("Vehicles", C::Moving(Mv::Vehicles), 9, "JTG lane load 公路-I/II级 + 550 kN vehicle, user lane load (q, P, P-shear), user axle train and MVa user surface load (q N/m2 + P, surface lanes only); wheel track GUI-editable (default 1.8 m); HL-93 / EN LM1 / AS 5100 presets via Vehicle Library (partial, secondary values); no variable spacing / fatigue vehicles"),
                            part("Moving Load Cases", C::Moving(Mv::Cases), 9, "one vehicle on a set of lanes, scale factor, min / max loaded lanes with JTG multi-lane factors, span L0 (auto = longest supported span); MVb vehicle-class assignment (envelope / weighted sum, partial)"),
                        ],
                    ),
                    panel(
                        "Advanced",
                        &[
                            part("Lane Supports All Forces/Moments", C::Moving(Mv::LaneSupports), 8, "MVb partial: lane support at an interior pier, scope all member end forces/moments at the support ends reduced by f = clamp(1 − k·b/L, min, 1); width/span/coefficient/min factor GUI-editable + Reset, coefficients not verified code values"),
                            part("Lane Supports (Negative Moments at Interior Piers)", C::Moving(Mv::LaneSupports), 8, "MVb partial: hogging-moment envelope at the pier reduced by the support-width factor (GUI-editable coefficients, partial); unselected surface components skipped and counted, never zero-filled"),
                            part("Lane Supports (Reactions at Interior Piers)", C::Moving(Mv::LaneSupports), 8, "MVb partial: support reaction envelope reduced by the support-width factor (GUI-editable coefficients, partial)"),
                            part("Plate Elements for Influence Surface", C::Moving(Mv::SurfaceLanes), 8, "MVa: lane plates are the influence-surface domain; load points are plate nodes in the strip, wheel loads distributed by plate shape functions (distribution width GUI-editable, default 0 = point wheel); partial: peak ordinates mesh-dependent, spacing warning threshold GUI-editable"),
                            part("Concurrent Reaction Group", C::X2(X2::ConcurrentReaction), 8, "X2: moving-load cases only; critical arrangement re-traced, every row read from that one result (never splices envelope extremes); no combination / construction-stage concurrency (partial)"),
                            part("Concurrent Joint Force Group", C::X2(X2::ConcurrentJointForce), 8, "X2: moving-load cases only; critical arrangement re-traced, no envelope splicing; no combination / construction-stage concurrency (partial)"),
                            part("Vehicle Classes", C::Moving(Mv::VehicleClasses), 8, "MVb partial: named vehicle sets combined into a case as component-wise envelope (governing vehicle reported, tracer re-traces it) or weighted sum in entry proportions (factors GUI-editable); line and surface lanes, availability mask preserved; Civil native semantics unverified"),
                            todo("Railway Dynamic Factor", 8).note("deferred / not planned (yan decision 2026-12-21): railway cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Railway Dynamic Factor by Element", 8).note("deferred / not planned (yan decision 2026-12-21): railway cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Railway Dynamic Factor by Element Table", 8).note("deferred / not planned (yan decision 2026-12-21): railway cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                        ],
                    ),
                ],
            ),
            mode(
                "Dynamic Loads",
                &[
                    panel(
                        "Response Spectrum Data",
                        &[
                            part("Response Spectrum Functions", C::Dynamics(Dt::SpectrumFunctions), 9, "user T–Sa points + GB 50011-2010 generator (verified) + JTG/T 2231-01-2020 shape (Ci/Cs/Cd user input = partial); no file import / other codes"),
                            part("Response Spectrum Load Cases", C::Dynamics(Dt::RsCases), 9, "SRSS / CQC, X/Y/Z factors with SRSS or 100/30/30 direction combination; absolute results; in load combinations as ±|R| (max / min results); X2: plate (8 resultants) and solid stress/strain combined by the same SRSS/CQC rule, von Mises / principal recomputed from combined absolute components (conservative convention, partial; named warning in the result/report when plate/solid stresses are present); no accidental eccentricity / sign restore"),
                        ],
                    ),
                    panel(
                        "Time History Analysis Data",
                        &[
                            part("Time History Load Cases", C::AnalysisRound(An::TimeHistory), 9, "TH1a/TH1b: Newmark-β direct (Rayleigh ζ anchored modes 1-2, α/β read-only) / modal / nonlinear direct; ground (synthetic / embedded library function / legacy record file), dynamic nodal loads and time varying static loads superpose; mass source shown, excitation summary in CSV; no multiple support, not in combinations or construction stages (partial)"),
                            part("Time History Functions", C::AnalysisRound(An::TimeHistoryFunctions), 9, "TH1a/TH1b: embedded time-function library (polyline points + unit dimensionless/g/m/s² + outside-interval zero/hold, preview with tails) scaling dynamic nodal and time varying static loads or carrying ground acceleration; ground records imported into the library with chosen unit, non-uniform sampling kept and reported; no Civil NX function-type catalogue, native layout unverified (partial)").section("Time History Functions"),
                            part("Ground Acceleration", C::AnalysisRound(An::TimeHistory), 9, "TH1a: uniform X/Y/Z ground acceleration (same record at every support; no multiple-support excitation) from synthetic record, embedded library function (unit-checked) or legacy record file with explicit unit; dt/duration/PGA editable; superposes with dynamic nodal / time-varying static loads (partial)"),
                            part("Dynamic Nodal Loads", C::AnalysisRound(An::DynamicNodalLoads), 9, "TH1a+TH2b: node + 6-component global amplitude × factor × dimensionless time function, several loads on different functions superpose (direct/modal/nonlinear, slave force via C^T); arrival time (exactly zero before, function shifted, time history only) and harmonic phase (degrees, ground reference 0, positive leads); Civil NX native layout unverified, plate/solid-node loads unvalidated (partial)"),
                            part("Time Varying Static Loads", C::AnalysisRound(An::TimeHistory), 9, "TH1b+TH2b: whole static load case × factor × dimensionless time function through the multi-pattern channel (direct/modal/nonlinear, superposes with ground + dynamic nodal loads); function = total load history from zero initial state, sudden-application warning; arrival time (exactly zero before, function shifted); pattern includes nodal + member equivalent nodal + plate/solid surface loads and case self weight when on, specified displacements excluded with warning; Civil NX native layout unverified (partial)"),
                            todo("Multiple Support Excitation", 6).note("deferred (TH1 decision 2026-12-26): no support-excitation solver entry (pseudo-static decomposition / large-mass method is a separate round); placeholder kept so the ribbon shape matches Civil NX"),
                            part("Define Result Functions", C::AnalysisRound(An::ResultFunctions), 9, "TH1b+TH2a: named displacement/velocity/acceleration/base-shear channels plus run-time-recorded member-force (local N/Vy/Vz/T/My/Mz i/j), reaction (global, dynamic-equilibrium) and general-link-force channels with peak value/time, curve and CSV; force channels defined/re-pointed after a run need a rerun, cap GUI-editable default 200; Civil NX native layout unverified (partial)"),
                            part("Define Concurrent Result Groups", C::AnalysisRound(An::ResultFunctions), 9, "TH1b+TH2a: members (displacement and force channels mixed) read at the governing result function's peak instant (same instant, never spliced peaks, per-row units) with own peaks alongside, CSV included; distinct from the moving-load concurrent reaction/joint-force groups (partial)"),
                            todo("Train Load Generator", 6).note("pending railway boundary confirmation by yan (TH1 decision 2026-12-26, railway cluster deferred 2026-12-21); not implemented, placeholder kept so the ribbon shape matches Civil NX"),
                        ],
                    ),
                    panel(
                        "Time History Analysis Load Table",
                        &[
                            done("Dynamic Nodal Loads Table", C::OpenTable(TableKind::DynamicNodalLoad)).note("TH1a+TH2b: real tables in the Table window — dynamic nodal loads (node/function/factor/components/arrival/phase/enabled), time functions, time varying static loads, result functions and concurrent result groups"),
                        ],
                    ),
                ],
            ),
            mode(
                "Construction Stage",
                &[
                    panel(
                        "Construction Stage Data",
                        &[
                            done("Define Construction Stage", C::Stage(St::Stages)).note("activate / deactivate element (with age), boundary, load groups; tendons; duration; additional steps; removing a spring / elastic link releases its current force (skipped with a named warning when its node carries no active member) and member self-weight is subtracted exactly once on removal (X4b); a load group / tendon first applied onto inactive members/nodes, a load group switched off after its member was removed, and non-zero prescribed support / specified displacements in stages are refused by name (X4c, partial)"),
                            part("Composite Section for Construction Stage", C::CsPs(CsP::Composite), 7, "CSb: two material/section parts with effective stage by name; pre-effective increments on part 1, from the effective stage on the transformed section (part 2 scaled by E2/E1, J by G2/G1), history frozen; wet-concrete self weight applied once (bearer steel part default / composite section, factor GUI-editable default 1.0); incomplete or part-1-mismatched definitions refused by name at the stage run; coaxial parts assumed — centroid offset / neutral-axis shift not modelled, static/PostCS results exclude composite action (partial)"),
                            part("Time Loads for Construction Stage", C::CsPs(CsP::TimeLoads), 7, "CSa: named age-offset entries {name, structure group, activating stage, age_offset_days} in the single CsPsData block, read directly by the staged solver; activating stage must follow the members' activation stage (same stage refused by name), overlapping entries and creep-override overlap refused (one creep path per member), stage durations stay the single elapsed-time source; increments land in the Creep/Shrinkage sources (Summation and design by default); age offset GUI-editable default 0 (partial: native semantics unverified)"),
                            todo("Set-Back Loads for Nonlinear Construction Stage", 7).note("deferred (CSa decision 2026-12-28): official semantics is suspension-bridge tower-top saddle preset displacement, acting only on Saddle-type elastic links; Apus has no saddle link type, so a generic version would be a fake feature — bound to a future saddle round, placeholder kept and not counted in the 0.16.0 completions"),
                            part("Creep Coefficient for Construction Stage", C::X2(X2::CreepCoefficient), 7, "X2: per structure group scale or constant φ override (0–10), validated at Apply; no per-element / per-stage table (partial)"),
                            part("Group Activation of Construction Stage", C::Stage(St::Stages), 8, "activation grid of the Define Construction Stage dialog (per stage)"),
                        ],
                    ),
                    panel(
                        "C.S Load Tables",
                        &[
                            part("C.S Load Tables", C::OpenTable(TableKind::CsStage), 8, "construction stage and group tables; no time loads table; creep coefficient editable via Creep Coefficient for Construction Stage (X2)").sub(&["Time Loads for Construction Stage Table", "Creep Coefficient for Construction Stage Table"]),
                        ],
                    ),
                ],
            ),
            mode(
                "Heat of Hydration",
                &[
                    panel(
                        "Heat of Hydration Analysis Data",
                        &[
                            todo("Ambient Temperature Functions", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Convection Coefficient Functions", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Element Convection Boundary", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Prescribed Temperature", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Heat Source Functions", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Assign Heat Source", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Pipe Cooling", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Define Construction Stage for Hydration", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                        ],
                    ),
                    panel(
                        "Heat of Hydration Load Tables",
                        &[
                            todo("Heat of Hydration Load Tables", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX").sub(&["Element Convection Boundary Table", "Prescribed Temperature Table", "Assign Heat Source Table"]),
                        ],
                    ),
                ],
            ),
            mode(
                "Settlement",
                &[
                    panel(
                        "Settlement Analysis Data",
                        &[
                            part("Settlement Group", C::Storey(Sy::SettlementGroup), 9, "specified-displacement pattern on a support-node set per load case (DOFs must be restrained)"),
                            part("Settlement Load Cases", C::Storey(Sy::SettlementGroup), 9, "settlement groups are assigned per static load case (partial: no dedicated settlement analysis type)"),
                        ],
                    ),
                ],
            ),
            mode(
                "Misc.",
                &[
                    panel(
                        "Etc.",
                        &[
                            part("Pre-Composite Section", C::CsPs(CsP::PreComposite), 9, "CSb: two-part section composite from the member activation stage (converted to a composite definition effective at activation, wet weight on the composite section); conflict with a composite definition on the same member refused by name; static cases warn composite action excluded (partial)"),
                            part("Load Sequence for Nonlinear", C::AnalysisRound(An::Nonlinear), 9, "stage load-case sequence with hinge/gap state carry-over in the Nonlinear dialog (partial: stage totals, no tangential install)"),
                            todo("Wave Loads", 9).note("deferred (0.18 decision 2026-12-29): no deep-water pier / marine scenario evidence and no verified hydrodynamic coefficients; placeholder kept so the ribbon shape matches Civil NX, restart when a wave scenario with source data exists"),
                        ],
                    ),
                    panel(
                        "Initial Forces",
                        &[
                            part("Initial Forces for Geometric Stiffness", C::InitialForces(IfT::Geometric), 9, "IFa: per-member axial N0 (tension +) entering geometric stiffness only — buckling constant term, P-Delta coupling (add/fixed/ignore), optional modal/RS stress stiffening (default off); coverage + effective-path reporting, no-effective-path warning, cable conditional rejection, frozen non-current table preserved; partial: N0 not included in design axial forces/reactions, Civil NX native fields unverified, bending/torsion/shear geometric stiffness and axial variation not included, plate/solid initial stress not supported"),
                            part("Equilibrium Element Nodal Forces", C::InitialForces(IfT::EquilibriumNodal), 9, "IFb: read-only export table of the equivalent nodal forces -A^T f0 (global axes, CSV via the table window); never auto-applied — an explicit convert-to-nodal-loads action warns that the semantics change to a maintained preload; partial: Civil NX native fields unverified"),
                            part("Initial Forces Control Data", C::InitialForces(IfT::ControlData), 9, "IFa/IFb: mode (geometric / equilibrium, non-current table frozen), GUI-editable global/P-Delta/buckling/modal factors with reset, P-Delta coupling and buckling participation selectors, modal stress-stiffening switches (geometric default off, equilibrium baseline default on), element-balance tolerances; partial: Civil NX native fields unverified"),
                            part("Initial Element Forces", C::InitialForces(IfT::Element), 9, "IFb: per-member eigenstress end forces f0 (f = k*u + f0, RHS -A^T f0 as a pair; deformation releases/redistributes f0), element-balance residual check with separately normalised force/moment tolerances (GUI-editable), N/My/Mz constant-fill helper with locked sign basis (tension f = [-N, .., +N]), pin-released-end rejection, baseline counted exactly once in cases/combinations/envelopes/reactions/design; partial: Civil NX native semantics unverified, plate/solid initial stress and hinge/fibre coupling not included"),
                            part("Initial Element Forces (CS)", C::InitialForces(IfT::ElementCs), 9, "IFb: stage-tagged f0 applied as an increment in the named construction stage (member must be active then, renamed/deleted stage errors), new Initial source included in Summation (CS) and design by default, later stages redistribute/relax (creep history included); no-stage entries do not enter stages and warn; partial: Civil NX native semantics unverified"),
                        ],
                    ),
                    panel(
                        "Misc. Load Tables",
                        &[
                            part("Misc. Load Tables", C::W1(W1::MiscLoadTables), 9, "W1: record counts per load class + CSV; IFa: Initial Forces Geometric Stiffness sub-table included as a real table (member / table N0 / effective N0 / tension-compression) with CSV export; partial: read-only table, edit in the Initial Forces dialog").sub(&["Initial Forces Geometric Stiffness Table"]),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Analysis",
        Some(M::Analysis),
        &[
            mode(
                "",
                &[
                    panel(
                        "Analysis Control",
                        &[
                            part("Main Control Data", C::X2(X2::MainControl), 5, "X2: read-only overview of every control block with jumps to the owning dialogs and Run; partial: no single Civil NX Main Control form — each block is edited in its own dialog"),
                            done("P-Delta Analysis Control", C::Dynamics(Dt::PDeltaControl)).note("iterative K + K_G(N) of a P-Δ combination; every static case solved with it"),
                            done("Buckling Analysis Control", C::Dynamics(Dt::BucklingControl)).note("variable / constant load cases, positive or both signs; shift-invert Lanczos with Sturm check (subspace fallback)"),
                            part("Eigenvalue Analysis Control", C::Dynamics(Dt::EigenControl), 9, "shift-invert block Lanczos (default, auto / user shift) or subspace iteration + Sturm sequence check with re-solve; no Ritz vectors or frequency range"),
                            todo("Heat of Hydration Analysis Control", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            part("Moving Load Analysis Control", C::Moving(Mv::Control), 9, "impact factor μ (JTG §4.3.2 from an eigen mode / user f, or fixed), 1.2·Pk for reactions, longitudinal reduction; lane-load / vehicle extremes exact over stations, scaled by the partial longitudinal / multi-lane coefficients (see Moving Load Code)"),
                            part("Nonlinear Analysis Control", C::Cable(Cb::Nonlinear), 10, "cable large displacement in this dialog (Newton-Raphson, catenary / tension-only cables, P-Delta outer passes); material hinge / gap / arc-length in Analysis > Nonlinear (Hinge/Gap/Arc-Length); no co-rotational beams, no hysteresis (partial)"),
                            part("Construction Stage Analysis Control", C::Stage(St::Control), 8, "creep / shrinkage / tendon time losses switches, log-uniform time steps; final stage to CS load cases in combinations; nonlinear hinge/gap stage carry-over in the Nonlinear dialog; no tangential install / restart (partial)"),
                            part("Boundary Change Assignment to Load Cases/Analyses", C::CsPs(CsP::BoundaryChange), 7, "CSb: named change sets (boundary groups + 16 boundary-type check bits) and assignment to load cases / analyses; intersection semantics — checked types keep only assigned groups that are active in the final stage, unchecked types follow the PostCS baseline, ungrouped always apply; 12 types switch (core 8 plus stiffness reduction, beam/plate end release, beam end offset), soil spring / seismic device / node axes / gap-hook named not switched; hooks for eigen/RS/moving/buckling/P-Delta/time-history/pushover/nonlinear, construction-stage and settlement assignments named unhooked; stiffness-reduction factor GUI-editable default 1.0, member-only (partial: Civil NX 16-type list unverified)"),
                        ],
                    ),
                    panel(
                        "Perform",
                        &[
                            part("Analysis Options", C::SolverBackend(SolverBackend::Auto), 5, "linear solver backend selection only").sub(&["Perform Batch Analysis", "Restart Construction Stage Analysis"]),
                            done("Perform Analysis", C::RunAnalysis).note("linear static (optional P-Δ), eigenvalue, buckling, response spectrum; all cases + combinations"),
                            todo("Import Analysis Result", 9).note("deferred (0.18 decision 2026-12-29): foreign-result mapping semantics unverified (no Civil sample) and mis-attached results are a silent-wrong-result hazard; .aps load-results covers same-model results; restart with a Civil export sample or a concrete scenario"),
                            part("Time History Analysis", C::AnalysisRound(An::TimeHistory), 9, "analysis round: Newmark-β / modal / nonlinear direct (F4), synthetic or imported record, plot + CSV (partial: frame only); X2: Rayleigh anchoring failure warns (dialog, summary, CSV header) instead of silently using zero damping; results revision-checked, outdated hidden and export blocked"),
                            part("Nonlinear Time History (F4)", C::AnalysisRound(An::TimeHistory), 9, "F4 nonlinear time history: Newmark-beta + Newton with hinge hysteresis, fibre elements, gap links and isolation/damping device links (bilinear LRB/FPS/metallic, velocity-power viscous), gravity preload, adaptive sub-stepping, dissipated energy (extra, partial: frame only, small displacement, Rayleigh on initial tangent)"),
                            part("Section Optimization", C::AnalysisRound(An::SectionOptimize), 9, "F4 discrete section optimisation: steel members grouped by section resized from the section library by iterated analysis + GB 50017 check to a target ratio, proposal preview and one-undo apply (extra, partial: steel only, area power-law prediction)"),
                            part("Harmonic Response Analysis", C::AnalysisRound(An::Harmonic), 9, "analysis round: modal steady-state sweep over the retained modes (truncation partial), amplitude/phase, resonance detection, plot + CSV (extra); time functions, arrival times and time-varying static loads are excluded from the sweep and named in the result summary (partial)"),
                            part("Time History Spectrum (FFT)", C::AnalysisRound(An::Spectrum), 9, "extra (PP2a): hand-written radix-2 FFT amplitude spectrum (Hann + demean defaults, zero-pad partial), per-channel peak statistics, absolute-acceleration channel from the stored excitation, SDOF floor response spectrum scan, CSV export"),
                            part("Hysteresis Viewer", C::AnalysisRound(An::Hysteresis), 9, "extra (PP2b): recorded hinge theta-M / device d-F (viscous force captured at commit) / fibre member-end kappa-M loops from nonlinear time history, backbone overlay, dissipated-energy curve, CSV export; record cap GUI-editable default 10000 points with equal-stride sampling (partial: sample-point recording, fibre loop-work trapezoidal)"),
                            part("Auto Load Combinations", C::AnalysisRound(An::AutoCombo), 9, "analysis round: GB 50068-2018 / ASCE 7 LRFD+ASD from typed cases, editable factors (partial defaults), preview + generate (extra)"),
                            part("Lateral Load Generator", C::AnalysisRound(An::Lateral), 9, "analysis round: GB 50009 wind storey forces / GB 50011 seismic ELF as a static case, editable coefficients (partial) (extra)"),
                            part("Vehicle Library", C::AnalysisRound(An::VehicleLibrary), 9, "analysis round: HL-93 / EN 1991-2 LM1 / AS 5100 SM1600 presets into the moving-load library, editable after insertion (partial) (extra)"),
                            part("Nonlinear (Hinge/Gap/Arc-Length)", C::AnalysisRound(An::Nonlinear), 9, "material/contact nonlinear: concentrated hinge backbone with softening, compression-/tension-only gap links with simplified friction, load / displacement / arc-length control, stage carry-over, curve + hinge/gap/fibre status + CSV/Markdown report (partial: frame only, small displacement); fibre relay carries the exact internal subdivision-node displacements across stages/runs — a state stored before that (none carried) interpolates between member ends with a named partial warning, in nonlinear time history too (X4c) (extra)"),
                            part("Fibre Section (M-φ / P-M)", C::AnalysisRound(An::FibreSection), 9, "F2 fibre section: RC rectangle/circle + steel I/box/tube fibre grids with rebar, concrete Kent-Park + confinement factor, steel bilinear/Menegotto-Pinto, moment-curvature + P-M interaction preview, assignment to members for the nonlinear solver and fibre pushover (partial: displacement-based elements with subdivision, shear/torsion elastic, no bond slip) (extra)"),
                            part("Hinge Hysteresis (Bilinear/Clough/Takeda)", C::AnalysisRound(An::Nonlinear), 9, "F2 hinge hysteresis laws: bilinear kinematic, Clough stiffness-degrading and Takeda pinching rules with editable alpha/pinching, dissipated-energy reporting, state carried across construction stages (partial: no inner-loop memory or cyclic strength degradation) (extra)"),
                            done("Solver: Dense", C::SolverBackend(SolverBackend::Dense)).note("extra (not a Civil NX command)"),
                            done("Solver: Skyline LDLT", C::SolverBackend(SolverBackend::SkylineLdlt)).note("extra (not a Civil NX command)"),
                            done("Solver: Sparse LU", C::SolverBackend(SolverBackend::SparseLu)).note("extra (not a Civil NX command)"),
                            done("Solver: CG", C::SolverBackend(SolverBackend::Cg)).note("extra (not a Civil NX command)"),
                            done("Solver: ICCG", C::SolverBackend(SolverBackend::Iccg)).note("extra (not a Civil NX command)"),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Results",
        Some(M::Results),
        &[
            mode(
                "Analysis Result",
                &[
                    panel(
                        "Combination",
                        &[
                            part("Load Combination", C::Loads(Lt::ComboType), 5, "Add / Envelope (max, min, absmax) / ABS / SRSS, combinations of combinations; terms in the Load panel; code auto generation GB 50068 / ASCE 7 in Analysis › Auto Load Combinations (partial factors)"),
                            done("Combination Table", C::OpenTable(TableKind::Combination)).note("extra (not a Civil NX command)"),
                        ],
                    ),
                    panel(
                        "Result Display",
                        &[
                            part("Reactions", C::ResultMode(ResultViewMode::Reaction), 5, "reaction indicators; B1a soil pressure of generated surface springs (cloud + table + CSV, compression +) and B1b m-method pile soil-spring force/pressure; V2a spring/link force tables split spring/link components from support totals (do not add both); no reaction search").sub(&["Reaction Forces/Moments", "Search Reaction Forces/Moments", "Soil Pressure"]),
                            part("Deformations", C::ResultMode(ResultViewMode::Deformed), 5, "deformed shape; contour via Displacement Contour").sub(&["Deformed Shape", "Displacement Contour", "Search Displacements"]),
                            part("Forces", C::ToggleDiagrams, 5, "beam M / V / N diagrams; plate forces / moments (contour + table) via the sub-entry; no truss forces; cutting line via Probe / Section Cut Resultant (PP1)").sub(&["Truss Forces", "Beam Forces/Moments", "Beam Diagrams", "Plate Forces/Moments", "Plate Cutting Line Diagram", "Resultant Force Diagram"]),
                            part("Stresses", C::Plate(Pl::Results), 9, "plate top / bottom σx σy τxy and von Mises (contour + table); solid stresses via the sub-entry; beam section stresses in the Results CSV export; no truss / plane-strain / axisymmetric stresses").sub(&["Truss Stresses", "Beam Stresses", "Beam Stress Diagrams", "Beam Stresses (Equivalent)", "Beam Stresses (PSC)", "Plane-Stress/Plate Stresses", "Plane-Strain Stresses", "Axisymmetric Stresses", "Solid Stresses"]),
                            part("Solid Stresses", C::Solid(So::Results), 9, "extra (Civil NX: Stresses, Solid Stresses): centroid σx σy σz τxy τyz τzx, von Mises and principal stresses, contour + table; beam section stresses in the Results CSV export"),
                            part("Diagram", C::W1(W1::Diagram), 5, "W1 Define/Plot: internal-force diagram components (N/V/M), amplitude scale (GUI-editable + Reset) and all/selected member scope of the viewport overlay; partial: no named diagram definitions").sub(&["Define Diagrams", "Plot Diagrams"]),
                            done("Displacement Contour", C::ResultMode(ResultViewMode::Displacement)).note("extra (not a Civil NX command)"),
                            done("Member End Forces", C::ResultMode(ResultViewMode::MemberEndForces)).note("extra (not a Civil NX command)"),
                            done("Model Only", C::ResultMode(ResultViewMode::Model)).note("extra (not a Civil NX command)"),
                            done("Legend", C::Results(Rv::Legend)).note("extra (Civil NX: Contour legend options): per result type lock / manual min-max, divisions, symmetric ±, out-of-range colour; PP1 vertical on the right by default (horizontal optional), bar length / offsets editable, vertical legends stacked without overlap; saved in the project file"),
                            part("Contour Lines", C::Results(Rv::ToggleContourLines), 9, "extra (Civil NX: Contour): marching-triangle level lines with numeric labels on plate / solid surface contours, level count / labels / line width editable in the Probe dialog, saved in the project file (partial: nodal-averaged field); V2b single-layer isosurface of the solid contour in the Probe dialog (marching tetrahedra, deterministic shared-face diagonal, level/opacity/triangle cap editable, follows hidden solids, no Shrink, not pickable; partial: scalar-then-average basis, Tet10 corners only, custom fields excluded, envelope has no solid field)"),
                            part("Extrema Markers", C::Results(Rv::ToggleExtrema), 9, "extra (not a Civil NX command): max / min location markers with values on the displayed contour field (partial: nodal extrema of the displayed field only — no in-member / in-element peak search)"),
                            part("Probe (Along-Line Sampling)", C::Results(Rv::Probe), 9, "extra (Civil NX: Plate Cutting Line Diagram): section forces along the selected member or contour-field values along an arbitrary polyline, curve + min/max + CSV export, sample count editable (partial: polyline points typed, no click-picking)"),
                            done("Hover Values", C::Results(Rv::ToggleHover)).note("extra (not a Civil NX command): tooltip with the value under the cursor — node displacements / reactions, beam N / V / T / M at the hovered station, plate contour value; PP2a envelope governing source per component; default on"),
                            part("Envelope Governing Source", C::Results(Rv::EnvelopeSource), 9, "extra (PP2a): per-component governing term of an envelope combination (recomputed on demand, factor labelled, sub-combination jumps to itself, RS/moving/CS interval terms), click-to-jump, governing columns in the result tables + cross-combination envelope table (partial: no moving station / plate / solid / in-member xi source)"),
                            part("Influence Line Linkage", C::Capture(Cap::InfluenceLinkage), 9, "extra (PP2a): moving-load animation linked to the influence line — case/lane/component selection, axle markers in the 2D plot and viewport, current value incl. q integral, hover ordinate readout, travel-direction single-sided limit at shear jumps (partial: selected-lane value, lane q full-length animation convention)"),
                            part("Deformation Animation", C::Capture(Cap::Animation), 9, "extra (Civil NX: Deformations, animation): static ramp (triangle/sine/once), construction stages, time history, pushover and moving-load position playback with play/pause/step/speed/loop + frame counter; GIF export (256-colour palette, 960 px cap, partial) and PNG frame sequence; display-only interpolation, no re-analysis"),
                            part("Capture PNG", C::Capture(Cap::Capture), 9, "extra (Civil NX: Graphic Files): viewport PNG with legend/title options, white/transparent background, preset-view batch; 2x/4x are upscales, not re-renders (partial)"),
                            part("Calculation Report", C::Report(Rp::Report), 9, "extra (PP3a): unified calculation report (cover/contents/model/loads/analysis/design summary) auto-assembling the 11 design report_markdown modules, configured ones recomputed with per-module timing, unconfigured listed as skipped; Markdown + self-contained HTML (browser print to PDF, paper/margin editable, no docx); auto-captured viewport figures via the capture job or an existing PNG folder (partial: hand-rolled Markdown subset converter)"),
                            part("Drawing Atlas", C::Report(Rp::Atlas), 9, "extra (PP3a): load case/combination x view batch capture into a folder + HTML/Markdown album index with frame/title block in the album only (PNGs clean); per-step result + display-mode selection with restore, vanished results skipped and reported, matrix cap editable default 48 with truncation list (partial)"),
                            part("Reinforcement Section DXF", C::Report(Rp::Rebar), 9, "extra (PP3b): suggested bar selection derived from design As (count rounded up, clear-spacing / double-row / diameter step-up, utilisation per face, partial) drawn as beam/column rectangular section DXF (CIRCLE/TEXT, OUTLINE/REBAR/STIRRUP/TEXT/DIM/LEGEND layers, English codes + legend, companion Markdown list); non-rectangular / non-concrete members skipped and listed"),
                            part("Dual-Model Comparison", C::Results(Rv::ModelCompare), 9, "extra (PP4a): reference .apm loaded read-only and solved in memory (serial job slot, editing locked), entities matched by (kind, id) with unmatched lists and same-id coordinate warnings, cases/combinations auto-matched by name then id with manual override saved by name, node displacement/reaction + element end-force diff table (absolute + relative % with GUI-editable floors) and CSV, diff cloud via custom-field injection (node/plate/solid nodal fields, member governing segments; vertical legend right, symmetric ±, magenta out-of-range by default); partial: RS/moving/stage and design-utilisation diff deferred, no coordinate fallback matching"),
                            part("External Result Comparison", C::Results(Rv::ExternalCompare), 9, "extra (PP4b): external CSV/TSV/text table (UTF-8/GBK/UTF-16, title+header+unit rows, whitespace delimiter, thousands/parenthesis numbers) mapped by header name (preset saved in project), external force/length/angle units converted to SI with header unit hints, node displacement/reaction + element end-force diff by id (absolute + relative % floors, ID offset) with unmatched/missing lists and CSV export; partial: plate/solid external diff deferred, sign/local-axis as exported, no xlsx"),
                            part("Result Sanity Checks", C::Results(Rv::SanityCheck), 9, "extra (PP4b): equilibrium balance from solver applied-load resultant vs constrained reactions (cases + Add combinations, envelope/SRSS not checked), magnitude outliers by median ratio and adjacency end-force jumps with support/release/section-change suppression, thresholds GUI-editable, click-to-select hints only; partial: springs/prescribed displacement residual expected non-zero"),
                        ],
                    ),
                    panel(
                        "Detail Result",
                        &[
                            part("Local Direction Force Sum", C::Results(Rv::SectionResultant), 9, "PP1 section-cut resultant: N / V / T / M integrated where the cut plane crosses members (section forces at the crossing) and plates (membrane / bending / shear traction along the intersection), along-cut distribution curve + CSV (partial: solids excluded, nodal resultants interpolated, sign = traction on the +normal face)"),
                            part("Reduction Moment at the Inner Pier", C::Moving(Mv::ReductionMoment), 5, "MVb partial: pier moment/reaction envelope before → after the lane-support width reduction, per support × case, dialog + table + CSV; unavailable (unselected channel) shown as unavailable, not zero; coefficients partial"),
                            part("Beam Detail Analysis", C::X2(X2::BeamDetail), 5, "X2: section forces along one member at editable stations (default 11, Reset), min/max with location, CSV; no stress recovery (partial)"),
                            part("Element Detail Results", C::X2(X2::ElementDetail), 5, "X2: stored member end forces / plate centroid+nodal resultants / solid centroid+nodal stresses; envelope, moving and RS combined plate/solid states not listed; no Gauss-point dump (partial)"),
                        ],
                    ),
                    panel(
                        "C.S/Nonlinear",
                        &[
                            part("Stage/Step History Graph", C::Stage(St::History), 8, "cumulative reaction / displacement / beam end force over every stage step; no multi-function graphs / text output"),
                            done("Stage Slider", C::Results(Rv::ToggleStageSlider)).note("extra (Civil NX: stage selection in the toolbar): slider at the viewport bottom, ← / → keys, stage name + time; drives the displayed stage step (same result as the dialog step click); no re-analysis"),
                        ],
                    ),
                    panel(
                        "Moving Load",
                        &[
                            part("Influ. Lines", C::Moving(Mv::InfluenceLines), 9, "unit-load influence lines of reactions, displacements and beam end forces per lane (viewport + table); no truss / plate / stress lines").sub(&["Reactions", "Displacements", "Truss Forces", "Beam Forces/Moments", "Plate Forces/Moments", "Beam Stresses", "Solid Stresses"]),
                            part("Influ. Surfaces", C::Moving(Mv::InfluenceSurfaces), 5, "MVa: adjoint influence surfaces for selected channels only (displacement / reaction / beam end force / plate centroid Nx Ny Nxy Mx My Mxy Qx Qy), viewport contour + vertical legend, ordinate/envelope tables + CSV; unselected components explicitly unavailable (never zero-filled into combinations); envelope = selected channels, concurrent result by true re-solve of the critical placement; partial: no truss/stress channels, discrete placement, Civil native fields unverified").sub(&["Reactions", "Displacements", "Truss Forces", "Beam Forces/Moments", "Plate Forces/Moments", "Beam Stresses", "Solid Stresses"]),
                            part("Moving Tracer", C::Moving(Mv::Tracer), 9, "critical lane-load / vehicle arrangement of a reaction, displacement or beam end force drawn in the viewport, concurrent result selectable; MVa surface cases: selected channels incl. plate centroid, critical placement truly re-solved (full concurrent components); no links / stresses / MVLTRC conversion").sub(&["Reactions", "Displacements", "Truss Forces", "Beam Forces/Moments", "Elastic Link Forces/Moments", "General Link Forces/Moments", "Plate Forces/Moments", "Beam Stresses", "Batch Conversion from MVLTRC to Static Load"]),
                        ],
                    ),
                    panel(
                        "Mode Shape",
                        &[
                            done("Vibration Mode Shapes", C::Dynamics(Dt::VibrationModes)).note("viewport deformed shape, static or animated (normalised)"),
                            done("Buckling Mode Shapes", C::Dynamics(Dt::BucklingModes)).note("viewport deformed shape, static or animated (normalised)"),
                        ],
                    ),
                    panel(
                        "Damping",
                        &[
                            part("Modal Damping Ratio based on Group Damping", C::Gd(Gd::ModalRatio), 5, "GD: per-mode damping ratio table (period/frequency/zeta + CSV) from the last modal run with group damping enabled, warnings shown, stale hidden; partial: same approximations as the definition"),
                        ],
                    ),
                    panel(
                        "Response Spectrum",
                        &[
                            part("Nodal Results of RS", C::X2(X2::RsNodal), 5, "X2: per-mode signed + combined rows; combined values are all absolute (signs/equilibrium do not apply); nodal only, no per-mode member/plate table (partial)"),
                        ],
                    ),
                    panel(
                        "Analysis Result Tables",
                        &[
                            done("Results CSV Export", C::Io(Io::ResultsCsv)).note("extra (not a Civil NX command): displacements/reactions/beam forces/beam section + solid stresses/combination envelope/design results as CSV/TSV with UTF-8 BOM option; any Table-window table also exports its filtered view / all / selected rows"),
                            part("Result Tables", C::OpenTable(TableKind::ResultBeamForce), 5, "reaction / displacement / beam force tables for every case, combination (max / min with RS / moving terms), RS and moving-load case (max / min) + eigenvalue (with Sturm check), participation mass, buckling, influence line and tracer tables; plate / solid / beam section stress tables via the sub-entries and the Results CSV export; per-column filter, header sort, column visibility/order and filtered CSV/TSV export on every table; concurrent reaction / joint force tables for moving-load cases via the X2 concurrent groups (partial); V2a spring force + elastic/general link force result tables (point/general springs, elastic/general-link spring types, seismic devices equivalent-linear; ST + Add CB, envelope cleared with note row, stage/spectrum/moving partial); V2b Rigid constraint force result table + CSV (rigid links, Rigid general links, diaphragms, linear-constraint multipliers; force on the slave, global axes, uncoupled —; master reaction already includes it — do not add; ST + Add CB, envelope cleared)").sub(&["Reaction Result Table", "Concurrent (Max/Min) Reaction Result Table", "Concurrent (Max/Min) Joint Force Result Table", "Displacements Result Table", "Truss Force & Stress Result Table", "Cable Force Result Table (P10: Cable Force table)", "Cable Configuration Result Table", "Cable Efficiency Result Table", "Beam Force & Stress Result Table", "Beam Force Result Table", "Beam Forces(Static Prestress)", "Beam Stress (PSC)", "Plate Force & Stress Result Table", "Plane Stress Force & Stress Result Table", "Plane Strain Force & Stress Result Table", "Axisymmetric Force & Stress Result Table", "Solid Force & Stress Result Table", "Elastic Link Result Table", "General Link Result Table", "Vibration Mode Shape Result Table", "Buckling Mode Shape Result Table", "Effective Span Length Result Table", "Tendon Coordinates Result Table", "Tendon Elongation Result Table", "Tendon Arrangement Result Table", "Tendon Loss Result Table", "Tendon Weight Result Table", "Tendon Stress Limit Check Result Table", "Composite Section For C.S. - Beam Force & Stress Result Table", "Composite Section For C.S. - Self-Constraint Force & Stress Result Table"]),
                        ],
                    ),
                ],
            ),
            mode(
                "Bridge Specialization",
                &[
                    panel(
                        "General Camber",
                        &[
                            part("General Camber Control", C::Bridge(Br::GeneralCamberControl), 8, "camber ordinates from stage displacements (Summation (CS) minus Creep Secondary (CS)) + creep + live-load fraction, editable coefficients (partial), apply as geometry offset (undoable, idempotent) or report only"),
                            part("General Camber Graph View", C::Bridge(Br::GeneralCamberGraph), 8, "station-camber plot per girder line with construction/creep/live displacement parts and support markers"),
                            part("General Camber Table", C::Bridge(Br::GeneralCamberTable), 8, "ordinate table per node/line with displacement parts and applied offsets; Table window kind with filter/sort/CSV export"),
                        ],
                    ),
                    panel(
                        "FCM Camber",
                        &[
                            part("FCM Camber Control", C::Bridge(Br::FcmCamberControl), 8, "same camber control fed by balanced-cantilever stage results; no per-segment erection camber history (partial)"),
                            part("FCM Camber Graph View", C::Bridge(Br::FcmCamberGraph), 8, "station-camber plot for the cantilever-built girder; no segment-by-segment erection graph (partial)"),
                            part("FCM Camber Table", C::Bridge(Br::FcmCamberTable), 8, "ordinate table for the cantilever-built girder; Table window kind with filter/sort/CSV export"),
                        ],
                    ),
                    panel(
                        "ILM Reaction",
                        &[
                            part("Reaction by Position Data", C::Moving(Mv::ReactionByPosition), 8, "MVb partial: reaction node + lane definitions, local frame follows the lane heading or a user angle (GUI-editable + Reset); Civil native layout unverified"),
                            part("Reaction by Position Table (Local)", C::OpenTable(TableKind::ReactionPositionLocal), 8, "MVb partial: reaction ordinates per unit downward load at every lane station in local (longitudinal/transverse/vertical) components + CSV"),
                            part("Reaction by Position Table (Global)", C::OpenTable(TableKind::ReactionPositionGlobal), 8, "MVb partial: reaction ordinates per unit downward load at every lane station in global Fx Fy Fz Mx My Mz + CSV"),
                        ],
                    ),
                    panel(
                        "Cable Control",
                        &[
                            part("Unknown Load Factor", C::Cable(Cb::Ulf), 10, "objectives Square Σw·x² (Lawson–Hanson LDP/NNLS, replaces the P10 active-set QP) / Linear Σw·|x| / Max Abs max w·|x| (two-phase dense simplex, Bland) with =, ≤, ≥, range constraints on displacements, beam forces, reactions, cable forces + factor bounds; create combination / apply factors to pretension loads; Linear / Max Abs names recalled, not verified against Civil NX help (partial)"),
                            part("Cable Force Tuning", C::Cable(Cb::Tuning), 10, "P10b: pick unit-PT unknowns of a ULF group, adjust factors (step, ±, drag), responses update instantly via the influence matrix of the case results (= full re-analysis to 1e-15), OK/NG per constraint, write back as combination or to the pretension loads; Civil NX tuning-graph layout not reproduced (partial)"),
                            done("Cable Elements", C::Cable(Cb::Elements)).note("extra (Civil NX: Element Type › Cable): pretension as tension at i / horizontal force / Lu; linear = Ernst equivalent truss, nonlinear = elastic catenary; Cable Element table + cable force overlay"),
                            part("Backward Construction Stage Analysis", C::Cable(Cb::Backward), 10, "P10b: linear dismantling from the ULF completed state: installation tensions, pre-camber, closure residuals, unstressed lengths, optional forward–backward cable force closure; forward CS cable installation by tension (jacked to N) or unstressed length; creep / shrinkage, removals during erection and geometric nonlinearity not supported (partial); P10c: installation cable-force limit check fpk·A/K (OK / NG columns, optional install-force bounds in the closure solve), closure-segment counterweight / jacking unknowns (weighted least squares, default off), least-squares closure warning").note("extra (Civil NX: Construction Stage Analysis Control › backward / initial force control — concept, options not verified against the help)"),
                        ],
                    ),
                    panel(
                        "Bridge Girder / Tendon",
                        &[
                            part("Bridge Girder Diagrams", C::X2(X2::BridgeGirder), 8, "X2: one member force component along a girder line (wizard metadata or selected nodes), table + CSV, local axes; no PSC / tendon stress diagram (partial)"),
                            part("Tendon Time-dependent Loss Graph", C::Stage(St::TendonProfile), 8, "final tendon stress along x drawn in the Tendon Profile dialog; loss table per station"),
                        ],
                    ),
                ],
            ),
            mode(
                "Time History Analysis",
                &[
                    panel(
                        "Inelastic Hinge Result Tables",
                        &[
                            part("Inelastic Hinge Result Tables", C::W1(W1::InelasticHingeTables), 6, "W1: final hinge state of the nonlinear run (theta/moment/state/ductility theta/theta_y/dissipated) + CSV; partial: event times not stored, truss/GL-link/deformation sub-tables not recorded").sub(&["Event Time Result Table", "Beam Summary Result Table", "Truss Summary Result Table", "GL-Link Summary Result Table", "Deformation Result Table", "Ductility Factor (D/D1) Result Table", "Ductility Factor (D/D2) Result Table", "Force Result Table"]),
                        ],
                    ),
                    panel(
                        "Time History Analysis Result Tables",
                        &[
                            part("Time History Result Tables", C::AnalysisRound(An::TimeHistory), 9, "CSV export of disp/vel/accel histories + base shear; TH2a result-function CSV carries member/truss/general-link force peaks, concurrent rows and wide series for recorded channels; no dedicated TH table window yet (partial)").sub(&["Displ/Vel/Accel Result Table", "Displ./Vel./Accel.(Concurrent) Result Table", "Beam Force Result Table", "Truss Force Result Table", "General Link Result Table"]),
                        ],
                    ),
                    panel(
                        "Time History Results",
                        &[
                            part("Displ./Velo./Accel.", C::AnalysisRound(An::TimeHistory), 9, "output-node displacement / velocity / acceleration histories in the Time History dialog plot + CSV; partial: single output node/direction, frame-only TH solver, no plate/solid histories here (member-force channels via result functions)"),
                            part("Force (Beam/Truss/General Link)", C::AnalysisRound(An::ResultFunctions), 6, "TH2a: member end-force (beam/truss, local N/Vy/Vz/T/My/Mz at i/j), support-reaction (global dynamic-equilibrium, reconciles with base shear) and general-link spring-force time histories recorded at run time for result-function channels defined before the run (direct/modal/nonlinear true hinge/fibre state; time-varying-static fixed-end terms carried; cap GUI-editable default 200, over-cap refused); plate/solid force histories, rigid-link constraint force and nonlinear general-link channels unavailable/partial; Civil NX native fields unverified"),
                            part("Force Diagram (Beam/Truss/General Link)", C::AnalysisRound(An::ResultFunctions), 6, "TH2b: peak-instant end values of recorded member-force channels (component + governing channel selectable) drawn on the member geometry (XZ projection, vertical colour legend) with per-end min/max envelope, in the Define Result Functions dialog; only channels defined before the run are recorded, along-member distribution not recorded (partial)"),
                            part("Time History Text", C::X2(X2::TimeHistoryText), 6, "X2: peaks with times and base shear for the current linear / nonlinear run, hidden when outdated; TH2a member-force histories live in Define Result Functions / Force, not in this text (partial)"),
                        ],
                    ),
                    panel(
                        "Time History Graph",
                        &[
                            part("Time History Graph", C::AnalysisRound(An::TimeHistory), 9, "displacement history plot (output node/direction) in the dialog; partial: single channel, frame-only TH — multi-channel data via CSV / result functions"),
                        ],
                    ),
                    panel(
                        "Fiber Section",
                        &[
                            part("Analysis Results of Fiber Section", C::X2(X2::FiberResults), 6, "X2: per-element maxima over Gauss–Lobatto integration points incl. member ends (curvature, moment, axial at max curvature, yielded/total fibres); no per-fibre stress/strain (partial)"),
                        ],
                    ),
                ],
            ),
            mode(
                "Heat of Hydration",
                &[
                    panel(
                        "Heat of Hydration Result Tables",
                        &[
                            todo("HY Result Tables", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX").sub(&["Stress", "Temperature", "Displacement", "Allowable Tensile Stress", "Pipe Cooling Nodal Temperature"]),
                        ],
                    ),
                    panel(
                        "HY Result Diagram",
                        &[
                            todo("HY Result Diagram", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX").sub(&["Stress", "Temperature", "Displacement", "Allowable Tensile Stress", "Crack Ratio"]),
                        ],
                    ),
                    panel(
                        "Graph",
                        &[
                            todo("Heat of Hydration Analysis Result Graph", 9).note("deferred / not planned (yan decision 2026-12-21): heat-of-hydration cluster is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Pushover",
        None,
        &[
            mode(
                "",
                &[
                    panel(
                        "Control",
                        &[
                            part("Pushover Global Control", C::AnalysisRound(An::Pushover), 9, "target displacement / steps / direction / pattern / gravity case in the Pushover dialog; partial: frame members only, small-displacement stiffness, hinge backbone / ATC-40 defaults partial (GUI-editable)"),
                        ],
                    ),
                    panel(
                        "Load Case",
                        &[
                            part("Pushover Load Case", C::AnalysisRound(An::Pushover), 9, "mass×height or uniform lateral pattern + gravity preload; partial: two pattern shapes only, frame-only small-displacement pushover"),
                            part("Pushover Increment Functions", C::X2(X2::IncrementFunctions), 9, "X2: editable load-fraction points, Reset, one undo; applied by a synchronous repeated sub-run (≤200 steps) — the background Pushover job ignores it; Civil NX semantics unverified (partial); the background run names the ignore in its result warning"),
                        ],
                    ),
                    panel(
                        "Properties",
                        &[
                            part("Define Pushover Hinge Properties", C::AnalysisRound(An::Pushover), 9, "bilinear backbone My/Mu/θy/θu editable, partial defaults, no FEMA 356 table; X2 capacity-spectrum Γ·φ_roof / α GUI-editable (default 1.3 / 0.8, ATC-40 typical, partial, Reset) and echoed in dialog, summary and CSV header; F2 fibre-element pushover option (section from Fibre Section dialog)"),
                            part("Assign Pushover Hinge Properties", C::AnalysisRound(An::Nonlinear), 9, "hinge assignment (all member ends, or selected member/end/axis with My override) in the Nonlinear dialog; X2: selected-member assignments now reach pushover (Nonlinear backbone My/θy/θu + per-hinge My override, switch in the Pushover dialog, off/fibre/pinned/duplicate cases warn explicitly); the Nonlinear residual-ratio and hysteresis-model settings are not read by pushover — its hinge unloading is elastic at the initial hinge stiffness with residual plastic rotation and kinematic hardening, no strength degradation (partial)"),
                        ],
                    ),
                    panel(
                        "Perform",
                        &[
                            part("Perform Pushover Analysis(All)", C::AnalysisRound(An::Pushover), 9, "displacement-controlled lumped-hinge Newton, capacity curve, hinge sequence, ATC-40 style performance point (partial; Γ·φ_roof / α editable, X2), hinge-assignment problems reported as explicit warnings"),
                            part("Perform Pushover Analysis(Select)", C::W1(W1::PushoverSelect), 9, "W1: pushover with hinges only at the selected members ends (both bending axes, Nonlinear backbone, stored settings untouched); partial: Civil (Select) semantics unverified, fibre pushover not used here"),
                        ],
                    ),
                    panel(
                        "Pushover Results",
                        &[
                            part("Pushover Curve", C::AnalysisRound(An::Pushover), 9, "capacity curve + capacity/demand spectrum plot in the dialog; partial: ATC-40 style conversion with partial Γ·φ_roof / α and Ca/Cv defaults (GUI-editable), frame-only small-displacement pushover"),
                            part("Pushover Hinge Status Results", C::AnalysisRound(An::Pushover), 9, "hinge formation sequence listed in the dialog + CSV (partial)"),
                            part("Pushover Graph", C::AnalysisRound(An::Pushover), 9, "X-Y capacity curve plot (partial)"),
                        ],
                    ),
                    panel(
                        "Pushover Diagram",
                        &[
                            part("Reactions", C::W1(W1::PushoverReactions), 9, "W1: support reactions recorded at run time per converged pushover step, step slider + table + all-steps CSV (true augmented-state values); partial: no viewport arrows, fibre pushover does not record"),
                            part("Deformations", C::X2(X2::PushoverDeformations), 9, "X2: stored step displacements — step slider, table, drift profile, all-steps CSV; viewport playback via Deformation Animation (partial)"),
                            part("Forces", C::W1(W1::PushoverForces), 9, "W1: member end forces (local) recorded at run time per converged pushover step, step slider + table + CSV; yielded hinges show the backbone-capped moment; partial: fibre pushover does not record"),
                            part("Stresses", C::W1(W1::PushoverStresses), 9, "W1: extreme-fibre stress estimate from the recorded end forces per step + CSV (same bounding-box formula as the Results beam-stress table); partial: elastic section stress, no fibre stress"),
                        ],
                    ),
                    panel(
                        "Pushover Tables",
                        &[
                            part("Pushover Hinge Result Tables", C::AnalysisRound(An::Pushover), 9, "hinge sequence in the pushover CSV export (partial)"),
                            part("Pushover Hinge Properties Table", C::X2(X2::HingeTable), 9, "X2: pushover / nonlinear global and per-member backbones with jumps to their dialogs; backbone defaults unverified (partial)"),
                            part("Pushover Hinge Table", C::W1(W1::PushoverHingeTable), 9, "W1: hinge rotation/moment/state per converged pushover step, step slider + table + CSV; partial: fibre pushover reports no lumped hinges"),
                        ],
                    ),
                    panel(
                        "Text",
                        &[
                            done("Pushover Text", C::X2(X2::PushoverText)),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Design",
        None,
        &[
            mode(
                "",
                &[
                    panel(
                        "PSC Design",
                        &[
                            part("Design Position", C::Psc(Ps::Position), 9, "JTG 3362 §5.2.8 shear positions generated (h/2 from support centrelines, diaphragm edge, section-change points, conservative snap) with manual extras / every-end override; bent-up bar and anchorage points not modelled (partial)"),
                            part("PSC Design Material", C::Psc(Ps::Material), 9, "JTG 3362-2018 fck/ftk/fcd/ftd/Ec, rebar fsd/f'sd, tendon fpd/f'pd/Ep, ξb/β/εcu/ηθ — every value editable with reset + status; other codes not available").sub(&["Rebar Input for PSC Design"]),
                            part("PSC Result Diagram", C::Psc(Ps::Perform), 9, "viewport colour map of the governing demand / capacity ratio per element + legend; no per-check diagrams along the span"),
                            part("Perform Design", C::Psc(Ps::Perform), 9, "JTG 3362-2018: flexure 5.2.2-5.2.4 (polygon stress block: rect / T / box), shear 5.2.9-5.2.12 (Vcs+Vsb+Vpb, section limit), crack resistance 6.3.1 (full / A / B), principal tension 6.3.3, service stresses 7.1.5-7.1.6, tendon stress, construction 7.2.8 (CS steps), crack width 6.4 (RC / B), deflection 6.5 (ηθ, camber, pre-camber), torsion + shear-torsion 5.5 style (box/solid Wt, space-truss Tu, βt, section limit, minimum reinforcement; partial coefficients), eccentric compression/tension N-M interaction with η magnification, axial stability/tension, biaxial simplified (partial), N-M curve plot; markdown report placeholder; external tendon ULS flexure still counts the tendon as bonded (named warning in the report, partial)").sub(&["PSC Design Parameters", "Design Load Combinations"]),
                        ],
                    ),
                    panel(
                        "Common Parameter",
                        &[
                            part("General Design Table", C::X2(X2::GeneralDesignTable), 9, "X2: one table over all design modules; every module keeps its partial flag, no verified pass (partial)"),
                            part("Definition of Frame", C::Building(Bd::Parameters), 9, "braced (no sway) / unbraced frame definition for frame effective-length K, global with per-member override; no frame grouping or storey assignment"),
                            part("Load Contribution for Non Linear Load Case", C::InitialForces(IfT::LoadContribution), 9, "IFb entry-level partial: per-load-case contribution factors recorded, validated and carried (project file + MGT *APUS-LOAD-CONTRIBUTION) but NOT applied to design combinations — Civil NX native semantics unverified, no invented algorithm"),
                            part("Short/Long Term Load Case", C::Psc(Ps::Combinations), 9, "PSC design roles ULS / frequent / quasi-permanent / characteristic / deflection + JTG D60 §4.1 generator (factors editable, verified)"),
                            part("Unbraced Length (L,Lb)", C::Steel(Sd::MemberParams), 9, "GB 50017 steel l1/l0x/l0y and AISC/EC3 Lb / buckling lengths per member (0 = K·L / L); partial: steel frame K is manual here — SRC/RC design computes frame K from joint stiffness ratios (capped / manual fallback named in the report)"),
                            part("Effective Length Factor (K)", C::Steel(Sd::MemberParams), 9, "GB 50017 and AISC/EC3 Kx/Ky per member with model defaults; SRC/RC members can also take frame K from connectivity (psi = sum beam i / sum column i, alignment-chart stability functions, partial beam factors) in SRC Member Assignment / Concrete Member Parameters"),
                            part("Limiting Slenderness Ratio", C::Steel(Sd::Parameters), 9, "GB 50017 Tables 7.4.6/7.4.7 allowable slenderness (editable, table bodies partial) checked per member"),
                            part("Equivalent Moment correction Factor (Cm)", C::Steel(Sd::MemberParams), 9, "GB 50017 βmx/βtx and EC3 Cm (Table B.3 end-moment row, overridable) / AISC Cb (Eq. F1-1 auto, overridable) per member"),
                            part("Moment Magnifier(B1|Delta_b,B2|Delta_s)", C::W1(W1::MomentMagnifier), 9, "W1: AISC 360 App. 8 style B1/B2 calculator (Cm/alpha/Pr/Pe1/Pstory/Pe,story/Mnt/Mlt GUI-editable, alpha*P/Pe >= 1 rejected); GB 50010 Cm*eta_ns runs inside Concrete Code Check; partial: secondary source, Pe user-entered not from the buckling run"),
                            part("Modify Member Type", C::Steel(Sd::MemberParams), 9, "GB 50017 steel: main / other-support member type for the slenderness limit; exclude flag per member"),
                        ],
                    ),
                    panel(
                        "Steel Design",
                        &[
                            part("Steel Design Table", C::OpenTable(TableKind::SteelDesign), 9, "per-member GB 50017 parameters with resolved grade/class (read-only; edit in Steel Member Parameters)"),
                            part("Design Code", C::Steel(Sd::Parameters), 9, "GB 50017-2017, or AISC 360-22 (LRFD/ASD) / EN 1993-1-1 (EC3) in the AISC/EC3 dialogs; every coefficient editable with code default, reset and verification status (incl. Table 3.5.1 web S1–S4 fitted (a+b·α0^n)·εk coefficients; S3 verified-secondary, S1/S2/S4 partial)").sub(&["Steel Design Parameters", "Steel Design Combinations", "AISC/EC3 Design Parameters", "Steel Design Combinations (AISC/EC3)"]),
                            part("Strength Reduction/Design Resistance/Partial Safety Factors", C::SteelIntl(Si::Parameters), 9, "AISC 360-22 φ (LRFD) and EC3 γM0/γM1/γM2 editable with code defaults, reset and verification status"),
                            part("Modify Steel Material", C::Steel(Sd::Material), 9, "grade override Q235–Q460 and f/fv/fy/fu/fy-nominal (εk) overrides per material (0 = table); Table 4.4.1 body is a constant, by plate thickness (Q420/Q460 partial)"),
                            part("Serviceability Parameters", C::Steel(Sd::Parameters), 9, "Appendix B deflection limit L/n (editable, table body partial) checked from SLS combinations"),
                            part("Bending Coefficient /Equivalent Moment Factor", C::Steel(Sd::MemberParams), 9, "βb (Table C.0.1, partial) and βmx/βtx per member with defaults"),
                            part("Shear Coefficient (Cv)", C::SteelIntl(Si::Parameters), 9, "AISC G2 Cv1 from h/tw and kv (kv editable, unstiffened default 5.34); EC3 shear area Av per §6.2.6 with η editable; transverse stiffener design and tension-field action not modelled"),
                            part("Specify Allowable Stress", C::SteelIntl(Si::Parameters), 9, "AISC ASD safety factors Ω editable with code defaults; LRFD/ASD selectable, combination sets differ and are user-defined with roles"),
                            part("Residual Stress Type", C::SteelIntl(Si::MemberParams), 9, "EC3 buckling curve a0–d per axis (Table 6.2 auto by section/manufacture, overridable) with α editable; AISC column curve has no residual-stress input"),
                            part("Transverse Stiffener of Section", C::BridgeDesign(Bg::Stiffeners), 9, "transverse stiffener spacing/inertia/outstand, web shear buckling tau-cr with k-tau and patch loading (JTG D64 / EN 1993-1-5 style, partial); tension-field action not modelled"),
                            part("Steel Code Check", C::Steel(Sd::Perform), 9, "GB 50017-2017, or AISC 360-22 / EN 1993-1-1 via Steel Code Check (AISC/EC3): AISC tension D2, block shear J4.3 (given areas), compression E3 (+E7 simplified), flexure F2/F3/F6/F7/F8 with Cb, shear G2/G4/G5, combined H1, slenderness notes; EC3 classification Table 5.2, §6.2 resistances, §6.3.1 flexural buckling, §6.3.2 LTB, §6.3.3 Annex B Method 2 k factors; torsional buckling, Class 4 effective sections, shear buckling (EN 1993-1-5), fatigue and connections not modelled. GB 50017-2017 member checks at i/mid/j: axial strength 7.1, axial stability 7.2 (φ both axes, curve by section type), flexural strength 6.1, shear 6.1.3, overall flexural stability 6.2 (φb), combined strength 8.1, compression-bending stability 8.2 in/out of plane, slenderness 7.4, deflection Appendix B; S5 effective section, torsional equivalent slenderness, fatigue and connections not modelled"),
                            part("Steel Design Result", C::Steel(Sd::Perform), 9, "governing ratio per member with check/combination, NG colour map, result table and markdown report (GB 50017 and AISC/EC3)").sub(&["Steel Code Check (AISC/EC3)", "Steel Design (AISC/EC3) Table", "Steel Design Result (AISC/EC3) Table"]),
                            part("Steel/SRC Optimal Design", C::Steel(Sd::Optimal), 9, "0.18c suggestion level only (partial): per-member utilisation, suggested area scale (area power-law), sensitivity to a linear capacity coefficient, SRC required As/Av-s — report only, NO write-back and no one-click apply (locked disposition); partial coefficients listed in the report; settings target/delta/exponent GUI-editable with defaults and Reset"),
                        ],
                    ),
                    panel(
                        "RC Design",
                        &[
                            part("Concrete Code Design", C::Concrete(Cd::Perform), 9, "GB 50010-2010 (2015 ed.) design mode: required As/As′ and Av/s per member (symmetric or given compression steel), minimum reinforcement applied; required values reported, not written back").sub(&["Concrete Design Table", "Concrete Design Result Table"]),
                            part("Concrete Code Check", C::Concrete(Cd::Perform), 9, "GB 50010-2010 (2015 ed.) member checks at i/mid/j: flexure 6.2.10/6.2.11 (rect/T/I/circular), axial compression 6.2.15 (φ), eccentric compression 6.2.17 with Cm·ηns and ea, biaxial eccentric compression 6.2.21 contour (partial), axial/eccentric tension 6.2.22/6.2.23, shear 6.3 with section limit 6.3.1, torsion 6.4.4, crack width 7.1.2, deflection 7.2, minimum reinforcement 8.5.1; punching in Plate/Wall RC, spiral confinement, shear-torsion βt, fatigue and seismic detailing not modelled"),
                            part("Meshed Design", C::Building(Bd::PlateWall), 9, "plate/shell mesh RC design: Wood-Armer design moments per element point (centroid + nodes), required Asx/Asy top/bottom, crack width and minimum reinforcement; membrane tension adds reinforcement, membrane-bending interaction beyond that not modelled (partial)"),
                            todo("Response Modification Factor (R)", 9).note("deferred / not planned (yan decision 2026-12-25): US response modification factor R belongs to the US seismic system and conflicts with the implemented GB 50011/GB 50010 basis; kept as a placeholder so the ribbon shape matches Civil NX"),
                            part("Design Code", C::Concrete(Cd::Parameters), 9, "GB 50010-2010 (2015 edition) only; every coefficient editable with code default, reset and verification status — exception: Table 6.2.15 φ is a verified-secondary constant, not editable (l0/i > 174 clamps at φ = 0.19, named in member warnings)").sub(&["Concrete Design Parameters", "Concrete Design Combinations"]),
                            todo("Strength Reduction Factor/ Resistance / Partial Safety Factors", 9).note("deferred / not planned (yan decision 2026-12-25): US strength reduction factor for RC belongs to the US system and conflicts with the implemented GB 50010 partial-factor basis (steel AISC phi / EC3 gamma are editable under Steel Design); kept as a placeholder so the ribbon shape matches Civil NX"),
                            part("Modify Concrete Materials", C::Concrete(Cd::Material), 9, "grade override C15–C80 and fc/ft/ftk/Ec overrides per material plus rebar fy/fy′/fyv/Es overrides in design parameters (0 = table); material table bodies are constants (Tables 4.1.4/4.1.5, rebar Table 4.2.3 HPB300/HRB400/HRB500); plate/wall RC follows the same overrides"),
                            part("Limiting Maximum Rebar Ratio", C::Concrete(Cd::Parameters), 9, "minimum/maximum reinforcement ratios 8.5.1 editable (table body partial) checked per member"),
                            part("Scale Up Factor for Column", C::W1(W1::ColumnScaleUp), 9, "W1: factor multiplying ULS design moments (both axes) in Concrete Code Check/Design, model default 1.0 + per-member override, applied factor noted in member warnings; partial: Civil column-only semantics unverified (applies to every member it is set on), serviceability untouched"),
                            todo("Special Provision 2.35.2(e)", 9).note("deferred / not planned (yan decision 2026-12-25): clause source unverified (no sample or manual page); kept as a placeholder so the ribbon shape matches Civil NX"),
                            part("Beam Section Data for Design", C::Concrete(Cd::MemberParams), 9, "section type rect/T/I/circular with dimension overrides, As top/bottom, stirrup Av/s, cover, design/check mode per member").sub(&["Concrete Member Parameters"]),
                            part("Column Section Data for Design", C::Concrete(Cd::MemberParams), 9, "Kx/Ky and l0 both axes, symmetric reinforcement option, section/rebar input per member"),
                            part("Beam Section Data for Checking", C::Concrete(Cd::MemberParams), 9, "given reinforcement checked (utilization ratios) with governing combination per check"),
                            part("Column Section Data for Checking", C::Concrete(Cd::MemberParams), 9, "given reinforcement checked incl. Cm·ηns magnification and φ stability"),
                            part("Column General Section Data for Checking", C::Concrete(Cd::MemberParams), 9, "rect/T/I/circular sections; general polygon sections and uniform perimeter rebar (Appendix E) not modelled"),
                            part("Plate Beam Data for Design", C::Building(Bd::PlateWall), 9, "plate/wall assignment data (thickness, grades, cover, provided Asx/Asy) for design; plate-beam element design as such not modelled (partial)"),
                            part("Rebar Input for Plate Beam", C::Building(Bd::PlateWall), 9, "provided plate reinforcement Asx/Asy top/bottom per plate (0 = default ratio); plate-beam rebar layout not modelled (partial)"),
                            part("Plate Beam Data for Checking", C::Building(Bd::PlateWall), 9, "given plate reinforcement checked by ratio per check kind; plate-beam element checking as such not modelled (partial)"),
                            part("Plate Column Data for Design", C::Building(Bd::PlateWall), 9, "wall equivalent-column-strip data (strip width, l0, As per face) for design; in-plane wall moment integration not modelled (partial)"),
                            part("Rebar Input for Plate Column", C::Building(Bd::PlateWall), 9, "wall strip vertical reinforcement per face (0 = default ratio); boundary-element detailing not modelled (partial)"),
                            part("Plate Column Data for Checking", C::Building(Bd::PlateWall), 9, "wall strip axial-flexure checking with stability factor; plate-column element checking as such not modelled (partial)"),
                        ],
                    ),
                    panel(
                        "Timber Design",
                        &[
                            part("Timber Design Parameters", C::Timber(Td::Parameters), 9, "GB 50005-2017 or EN 1995-1-1 (Eurocode 5); EC5 service class, load-duration class and kmod/kdef (Tables 3.1/3.2) with override; every coefficient editable with code default, reset and verification status. GB φ defaults to the verified GB 50005-2017 §5.1.4 form (Table 5.1.4 ac/bc/cc/β/Ek÷fck by material category, printed standard pp.32–33); 2003 segmented form selectable; Ek/fck for dimension/import and glulam is Appendix E (partial)"),
                            part("Modify Timber Material", C::Timber(Td::Material), 9, "grade/class override per material (GB TC11–TB20 design values, EN 338 C14–D70 characteristic values) with fm/fc/ft/fv/E overrides; glued-laminated grades and GB B-group values not tabulated (partial)"),
                            part("Timber Member Parameters", C::Timber(Td::MemberParams), 9, "Kx/Ky with Table 5.1.5 kl presets, l0x/l0y, Lb, An/A net ratio, Table 5.1.4 material category, §5.1.3 notch kind, slenderness-limit override and exclude flag per member with model defaults and selection copy"),
                            part("Timber Design Combinations", C::Timber(Td::Combinations), 9, "strength / serviceability combination roles; combinations are user-defined (GB 50068 / EN 1990) and are not generated or verified"),
                            part("Timber Code Check", C::Timber(Td::Perform), 9, "GB 50005-2017: axial tension/compression, compression stability φ, bending, beam lateral stability φl (partial), shear, combined tension/compression + bending, slenderness, deflection; EN 1995-1-1: §6.1/§6.2 cross-section, kc column buckling §6.3.2, kcrit LTB §6.3.3, km/kcr/kh, combined §6.2.3/§6.3.2, creep deflection. Timber connections (GB Ch. 6 / EC5 §8), tapered/curved beams, fire, vibration and seismic design not modelled (deferred)"),
                            part("Timber Design Result", C::Timber(Td::Perform), 9, "governing ratio per member with check/combination, NG colour map by check group, result table and markdown report (GB 50005 and EC5)").sub(&["Timber Design Table", "Timber Design Result Table"]),
                        ],
                    ),
                    panel(
                        "Connection Design",
                        &[
                            part("Connection Design Parameters", C::Connections(Cn::Parameters), 9, "GB 50017-2017 Chapter 11 or ANSI/AISC 360 Chapter J (LRFD/ASD); every coefficient editable with code default, reset and verification status; butt-weld and bearing strength values partial, μ by surface treatment (Table 11.4.2)"),
                            part("Connection Definitions", C::Connections(Cn::Definitions), 9, "member-end connections (fillet weld, butt weld, ordinary bolts, high-strength friction bolts) with weld size/lengths, bolt diameter/count/shear planes, bearing thickness and grades; add-for-selection both-end defaults; bolt-group eccentricity and prying beyond the stated interaction formulas not modelled"),
                            part("Connection Design Combinations", C::Connections(Cn::Combinations), 9, "strength combination roles; combinations are user-defined and are not generated or verified"),
                            part("Connection Code Check", C::Connections(Cn::Perform), 9, "GB 50017 Ch. 11: fillet welds §11.2 (βf, effective length, αf), butt welds, ordinary bolts §11.4 (shear/bearing/tension), friction bolts (slip resistance, 0.8P); AISC 360 Ch. J basics: fillet-weld metal J2.4, CJP groove weld, bolt shear/tension Table J3.2, bearing/tearout J3.10. Slip-critical resistance J3.8, end-plate/base-plate design, fatigue and seismic connection detailing not modelled (deferred)"),
                            part("Connection Design Result", C::Connections(Cn::Perform), 9, "governing ratio per connection with check/combination, NG colour map per member, result table and markdown report (GB 50017 Ch. 11 and AISC J)").sub(&["Connection Design Table", "Connection Design Result Table"]),
                        ],
                    ),
                    panel(
                        "Seismic Design",
                        &[
                            part("Seismic Design Parameters", C::Seismic(Se::Parameters), 9, "GB 50011-2010 (2016 partial revision noted): fortification intensity, site class, design earthquake group, structural system, seismic grade auto/override, alpha-max/Tg/damping resolved; every coefficient editable with default, reset and verification status (all partial, secondary sources)"),
                            part("Seismic Member Parameters", C::Seismic(Se::MemberParams), 9, "role beam/column/wall/brace auto by orientation with override, corner-column flag, steel fy and effective-length factor per member; reinforcement from GB 50010 parameters"),
                            part("Seismic Design Combinations", C::Seismic(Se::Combinations), 9, "seismic combination selection (empty = all); combinations user-defined or GB 50068 auto-generated, not verified here"),
                            part("Seismic Code Check", C::Seismic(Se::Perform), 9, "GB 50011 global checks (inter-storey drift, minimum shear coefficient, torsion indicator, rare-earthquake elastoplastic drift demand), axial compression ratio, capacity-design adjusted forces eta-c/eta-v, joint core shear (simplified), RC detailing (stirrup spacing/diameter/volume ratio, longitudinal ratios, beam compression-zone ratio), steel slenderness and plate width-thickness; all table values partial. Performance-based summary and isolation/damping in Isolation / Damping Design (F3, partial); masonry/timber and foundation seismic not modelled"),
                            part("Isolation / Damping Design", C::Seismic(Se::Isolation), 9, "F3 GB 50011 / JGJ 297 style isolation and damping (partial, all coefficients editable): LRB/FPS/viscous/metallic device parameters, equivalent-linearisation period and damping, damping-reduction factor beta, bearing displacement / rubber shear strain / pressure / tension, performance levels (frequent/moderate/rare drift), bridge bearing E1/E2 displacement and force; placed devices enter the linear solver at equivalent stiffness and the nonlinear solver/time history as bilinear/viscous links (F4)"),
                            part("Seismic Design Result", C::Seismic(Se::Perform), 9, "governing ratio per member, global check rows, NG colour map, result table, CSV via design tables and markdown report").sub(&["Seismic Design Table", "Seismic Design Result Table"]),
                        ],
                    ),
                    panel(
                        "SRC Design",
                        &[
                            part("SRC Design Tables", C::OpenTable(TableKind::SrcResult), 9, "opens the SRC design result table (filter / sort / column visibility / CSV-TSV export); partial: the SRC assignment table is a separate Table-window kind, not opened by this entry").sub(&["SRC Design Table", "SRC Design Result Table"]),
                            part("Design Code", C::Building(Bd::Parameters), 9, "JGJ 138 style SRC design: default grades, cover, stirrups, ratios, design/check mode, frame type and seismic grade; every coefficient editable with default, reset and partial status in Building Design Coefficients").sub(&["Building Design Parameters", "Building Design Coefficients"]),
                            part("Modify SRC Material", C::Building(Bd::Parameters), 9, "default rebar / stirrup / steel-shape / concrete grades with per-member grade overrides and fa override; concrete grade from the member material or RC grade overrides"),
                            part("Modify SRC Section Data", C::Building(Bd::SrcMembers), 9, "per-member assignment: concrete section override, H-shape dimensions and offset, As top/bottom, stirrup Av/s, cover, K source manual / frame K / explicit l0, braced override, seismic grade, design/check mode; assign selected members").sub(&["SRC Member Assignment"]),
                            part("SRC Code Check", C::Building(Bd::Perform), 9, "SRC checks at i/mid/j: flexure and eccentric compression by fibre strain-compatibility N-M (not the JGJ 138 superposition formulas), axial stability, shear (concrete + stirrup + steel web) with section limit, axial compression ratio by seismic grade, steel/rebar ratios and detailing; biaxial SRC, joint core, shape local buckling and bond/studs not modelled (partial coefficients)"),
                            part("SRC Optimal Design", C::Building(Bd::Perform), 9, "design mode reports required As bottom/top and Av/s per member (not written back); 0.18c Steel/SRC Optimal Design adds utilisation sensitivity report; no section/shape optimisation search and no write-back (partial)"),
                            part("SRC Design Result", C::Building(Bd::Perform), 9, "governing ratio per SRC member with check/combination, NG colour map, result table, CSV via design tables and markdown report").sub(&["Building Code Check"]),
                        ],
                    ),
                    panel(
                        "Plate/Wall RC",
                        &[
                            part("Plate/Wall RC Parameters", C::Building(Bd::Parameters), 9, "extra (not a Civil NX command): default concrete/rebar grades, plate cover, bar diameter and provided-reinforcement ratio; ULS and quasi-permanent combination roles"),
                            part("Plate/Wall RC Assignment", C::Building(Bd::PlateWall), 9, "extra (not a Civil NX command): per-plate thickness/grades/cover/provided Asx-Asy, wall strips and punching columns; concrete plates checked with defaults without an entry"),
                            part("Punching Shear Check", C::Building(Bd::Perform), 9, "extra (not a Civil NX command): GB 50010 6.5 style punching at interior/edge/corner columns, Fl from the column axial-force jump or override, stirrup Asv, section limit; unbalanced-moment transfer off unless its coefficient is set (partial)"),
                            part("Plate/Wall RC Result", C::Building(Bd::Perform), 9, "extra (not a Civil NX command): governing ratio per plate and punching column, NG colour map on plates and members, result tables, CSV via design tables and markdown report").sub(&["Plate/Wall RC Design Table", "Plate/Wall RC Result Table", "Punching Shear Result Table"]),
                        ],
                    ),
                    panel(
                        "Composite Design",
                        &[
                            part("Design Parameters", C::Composite(Cp::Parameters), 9, "JTG/T D64-01 / GB 50917 style composite girder design: bending axis and every coefficient editable with default, reset and verification status (all partial, secondary sources)"),
                            part("Design Material", C::Composite(Cp::Sections), 9, "steel fy/E and concrete Ec/fck/fcd/fcu,k/ftd per composite section definition (entered values, no material database lookup)"),
                            part("Load Combination Type", C::Composite(Cp::Combinations), 9, "stage-role combinations (erection / wet deck / superimposed dead / live incremental, ULS full factored); empty role = no action with warning; combinations user-defined, not generated or verified"),
                            part("Longitudinal Reinforcement", C::Composite(Cp::Sections), 9, "deck longitudinal reinforcement area/fsd/elevation for hogging capacity and transverse reinforcement for deck longitudinal shear; deck crack width in Bridge Design panel"),
                            part("Define Flange & Web", C::Composite(Cp::Sections), 9, "steel top/bottom flange plates, web height/thickness, web count 1 (I) or 2 (box), deck thickness/haunch and effective width (auto estimate or entered); stiffeners in Bridge Design panel"),
                            part("Longitudinal Stiffener", C::BridgeDesign(Bg::Stiffeners), 9, "longitudinal stiffener spacing limit and web panel shear buckling with transverse stiffeners (partial); longitudinal stiffener rigidity / effective width not modelled"),
                            part("Unbraced Length", C::Composite(Cp::Sections), 9, "unbraced length Lb per composite section for construction-stage LTB (0 = skip); bracing layout not modelled"),
                            part("Design Position", C::Composite(Cp::Members), 9, "member assignment to a composite section with shear span and provided stud layout / degree-of-connection override; checks at both member ends i/j only, no midspan position (named warning in the result/report, partial)"),
                            part("Position for Design Output", C::Composite(Cp::Perform), 9, "governing ratio per member with governing end, per-end staged stresses, NG colour map, result table and markdown report").sub(&["Composite Design Table", "Composite Design Result Table"]),
                            part("Shear Connector", C::Composite(Cp::Members), 9, "headed studs: diameter/fu in the section, provided per-row count/spacing/total or degree override per member; required vs provided, spacing vs elastic shear flow; stud group/edge effects not modelled"),
                            part("Transverse Stiffener", C::BridgeDesign(Bg::Stiffeners), 9, "spacing limit min(2hw, cap), required inertia, outstand limit, geometry inherited from the composite section (partial)"),
                            part("Transverse Stiffener of End Support", C::BridgeDesign(Bg::Stiffeners), 9, "bearing stiffener via patch-loading check with bearing length (partial); end-post / bearing stiffener column buckling not modelled"),
                            part("Types of Load Application", C::Composite(Cp::Combinations), 9, "construction/service load application by stage role: erection and wet deck on steel alone, superimposed dead long-term composite, live short-term composite, plus shrinkage and temperature gradient"),
                            part("Lateral Torsional Buckling Data", C::Composite(Cp::Sections), 9, "construction-stage LTB of the unbraced steel girder (classical Mcr, EN 1993 style chi-LT, partial) with editable C1/alpha-LT coefficients; load-height and restraint effects not modelled"),
                            part("Damage Equivalence Factor", C::BridgeDesign(Bg::Fatigue), 9, "Miner damage over an editable stress-range histogram, equivalent constant-amplitude range and life estimate replace a single damage-equivalence factor (bilinear S-N with cut-off, partial)"),
                            part("Fatigue Parameter", C::Composite(Cp::Parameters), 9, "fatigue detail category / reference cycles / S-N slope / gamma editable (partial), per-section detail and cycles; live-role stress range for steel bottom fibre and stud shear; Miner damage in Bridge Design panel"),
                            todo("Curved Bridge Info.", 9).note("deferred (0.18 decision 2026-12-29): no consumer — wizards and composite design are straight-bridge only, so the fields would silently affect nothing; bound to a future curved-bridge round (geometry + design correction together)"),
                            part("Deck Overhang Loads", C::Bridge(Br::DeckOverhang), 9, "0.18b in the Frame/Box wizard: formwork + construction live load + eccentric torsion increment only, wet deck weight stays in DL/SIDL (not double-counted, wet_deck_included=false in the generation report); independent load case excluded from combinations by default, explicit switch to include; partial: defaults unverified, torsion lumped at spine nodes"),
                            part("Print Result/Excel Report", C::Io(Io::ExcelReport), 9, "CSV/TSV Excel report (displacements/reactions/beam forces/stress estimate/combination envelope/design results, UTF-8 BOM option) plus per-table filtered-view export from the Table window; no xlsx, no print pipeline"),
                            part("Design Result Tables", C::Io(Io::DesignTables), 9, "steel/concrete/AISC-EC3/timber/connection/seismic/composite/SRC/plate-wall/punching/bridge result-table buttons plus a PSC flexure-table button (other PSC per-check tables via the Table window; PSC included in the CSV export), virtualised Table window with per-column filter, sort, column visibility/order + filtered/all/selected CSV/TSV export and copy-selected TSV"),
                        ],
                    ),
                    panel(
                        "Bridge Design",
                        &[
                            part("Bridge Design Parameters", C::BridgeDesign(Bg::Parameters), 9, "extra (not a Civil NX command): bending axis, deck crack switch/cover/bar/As override, fatigue and ULS combination roles; every coefficient editable with default, reset and partial status in Bridge Design Coefficients").sub(&["Bridge Design Coefficients"]),
                            part("Fatigue Detail Assignment", C::BridgeDesign(Bg::Fatigue), 9, "extra (not a Civil NX command): detail category, design cycles, editable stress-range histogram or envelope range from fatigue combinations, Miner damage, equivalent range and life (JTG D64 / EN 1993-1-9 style, partial); weld detail classification not modelled"),
                            part("Stiffener Assignment", C::BridgeDesign(Bg::Stiffeners), 9, "extra (not a Civil NX command): transverse/longitudinal stiffener spacing, inertia, outstand, flange outstand, web shear buckling and patch loading per member (partial)"),
                            part("Crack Width / Bearing Assignment", C::BridgeDesign(Bg::CrackBearing), 9, "extra (not a Civil NX command): PSC class B / RC crack width from entered steel stress, composite deck crack width with required deck reinforcement, bearing pressure sizing/recommendation and expansion-joint movement/gap (partial); bearing rotation and horizontal capacity not modelled"),
                            part("Bridge Code Check", C::BridgeDesign(Bg::Perform), 9, "extra (not a Civil NX command): governing ratio per member, NG colour map, result table, CSV via design tables and markdown report").sub(&["Bridge Design Table", "Bridge Design Result Table"]),
                        ],
                    ),
                    panel(
                        "Batch / Section",
                        &[
                            part("Perform Batch Design", C::X2(X2::BatchDesign), 9, "X2: serial run of every configured module, unconfigured listed not dropped, per-module partial kept, no overall verdict, outdated flagged by revision (partial)"),
                            part("Section for Design", C::X2(X2::SectionForDesign), 9, "X2: section list with member usage and A/Iy/Iz/J/depth/width + CSV; module parameters stay in their own dialogs (partial)"),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Rating",
        None,
        &[
            mode(
                "",
                &[
                    panel(
                        "Common Parameters",
                        &[
                            todo("General Design Tables", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Definition of Frame", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled (0.19b census: braced/unbraced frame definition exists as partial under Building Design for frame effective-length K, but no rating consumer reads it); kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Member Assignment", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Unbraced Length(L,Lb)", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled (0.19b census: unbraced/effective lengths exist as partial under Steel Design member parameters, but no rating consumer reads them); kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Effective Length Factor (K)", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled (0.19b census: Kx/Ky exist as partial under Steel Design member parameters incl. frame-K from connectivity, but no rating consumer reads them); kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("Limiting Slenderness Ratio", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled (0.19b census: GB 50017 allowable-slenderness limits exist as partial under Steel Design parameters, but no rating consumer reads them); kept as a placeholder so the ribbon shape matches Civil NX"),
                        ],
                    ),
                    panel(
                        "Steel Bridge",
                        &[
                            todo("AASHTO", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("CS454/20", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                        ],
                    ),
                    panel(
                        "PSC Bridge",
                        &[
                            todo("AASHTO", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                            todo("CS454/20", 9).note("deferred / not planned (yan decision 2026-12-14): Rating is not implemented and not scheduled; kept as a placeholder so the ribbon shape matches Civil NX"),
                        ],
                    ),
                ],
            ),
        ],
    ),
    tab(
        "Apps",
        None,
        &[
            mode(
                "",
                &[
                    panel(
                        "Apps",
                        &[
                            part("MCT Command Shell", C::Io(Io::MctShell), 9, "paste-and-execute MCT commands on the current model (same parser as MGT import, later records win, one undo step); boundary data survives via *APUS-* extension sections + FRAME-RLS spring values, and data the subset cannot carry is listed with an explicit confirm before execution (X1a stop-loss); partial subset"),
                            part("General Section Designer", C::SwitchModule(M::Section), 3, "basic parametric shapes only"),
                            part("Sectional Property Calculator", C::SwitchModule(M::Section), 3, "same section builder as General Section Designer (basic parametric shapes only) with FEM warping / torsion (section-properties crate); partial: no arbitrary polygon / composite section editing"),
                            part("Tendon Profile Generator", C::Stage(St::TendonProfile), 9, "mapped to the Tendon Profile dialog (2-D profile along an element chain) and the PSC wizard tendon templates; partial: no batch profile generator across members/groups"),
                            part("Dynamic Report", C::Report(Rp::Report), 9, "mapped to Calculation Report (static generated Markdown/HTML, recomputed on demand); partial: no live/dynamic-linked report, Civil NX dynamic semantics unverified"),
                            part("Seismic Data Generator", C::AnalysisRound(An::Lateral), 9, "GB 50011 equivalent lateral force generator (αmax/Tg/ζ editable, partial); no full seismic data generation"),
                            todo("Convert Meta Files to DXF Files", 9).note("deferred / not planned (yan decision 2026-12-25): meta-file format has no sample and its semantics are unverified; kept as a placeholder so the ribbon shape matches Civil NX, revisit if a sample is supplied"),
                            part("Text Editor", C::Io(Io::MctShell), 9, "mapped to the MCT Command Shell (model command text, one undo step, uncarried data confirmed before execution); partial: no general-purpose text editor (use the OS editor), and re-saving a Civil file in another encoding is unverified (GBK/UTF-8 auto-detected on read)"),
                            part("Graphic Editor", C::Capture(Cap::Capture), 9, "mapped to Capture (viewport PNG with legend/title options, preset-view batch); partial: no image annotation or editing"),
                            part("Customize", C::Preferences, 9, "mapped to Preferences (general / view / render / snap / units / AI / updates in one dialog); partial: shortcut rebinding and Ribbon customisation not done"),
                            part("API Settings", C::AiSettings, 9, "mapped to AI Settings (provider preset, base URL, model, masked key in the local settings file only); partial: no general API/plug-in settings, key plaintext in local settings (no OS keychain yet)"),
                            part("Connect", C::Io(Io::ImportMgt), 9, "mapped to Import/Export file interchange (MGT/MCT, DXF, CSV/TSV, IFC); partial: no live connection or IPC to other software"),
                            todo("Plug-in", 9).note("deferred (0.19b census 2026-12-29): no plug-in infrastructure and none to be added without a separate security assessment (in-process native code loading is a trust-boundary change); extension stays via templates and the MCT/AI command schema (preview-confirm, one undo step), never in-process native DLL plug-ins; kept as a placeholder so the ribbon shape matches Civil NX"),
                        ],
                    ),
                    panel(
                        "This App",
                        &[
                            done("Command Palette", C::TogglePalette).note("extra (not a Civil NX command)"),
                            done("About", C::About).note("extra (not a Civil NX command): version, embedded git hash and build date, registry counts computed from this registry, log-file path; ribbon + command palette only"),
                            part("AI Assistant", C::AiAssistant, 9, "extra (not a Civil NX command): OpenAI-compatible chat (OpenAI/DeepSeek/Qwen/Kimi/Ollama presets), model-summary context preview, typed command batches previewed and confirmed before applying atomically as one undo step, queries auto-run, analysis-configuration and load-combination commands, result digest interpretation, multi-step plans approved then confirmed step by step with a feedback loop (step digest back to the model, revised remaining steps re-validated and re-approved, GUI-editable round cap), SSE streaming with fallback, import_table nodes/elements, construction-stage/group creation, mesh config/generation, design-check config/run/query commands, viewport-screenshot input for multimodal models (PNG preview + disclosure, size caps GUI-editable), toolbox_check query incl. torsion/punching/local bearing and create_section/create_material definitions (T1/T2); partial: feedback digest may precede a still-running analysis job, screenshot is the whole window not a cropped viewport, set_mesh stored with project views not in undo stack, tool-calling best-effort, API key plaintext in local settings only"),
                            part("AI Template Library", C::AiTemplates, 9, "extra (not a Civil NX command): parametric templates frame / continuous-beam bridge / truss / bent as AI create_template command and GUI picker, parameters GUI-editable with reset and persisted, range-validated, preview-confirm, one undo step; partial: bridge is a single girder line with pier columns (no deck width/bearings/prestress), bent roof beam hinged simplification"),
                            part("AI Screenshot Attachment", C::AiScreenshot, 9, "extra (not a Civil NX command): capture the composited window as PNG, downscale to GUI-editable size caps, thumbnail preview and disclosure before sending to the configured endpoint only; partial: needs a multimodal model, whole window including panels"),
                            part("Structural Toolbox", C::Toolbox, 9, "extra (not a Civil NX command): standalone section-check toolbox (yan 2026-12-23, T1 first batch + T2 torsion/punching/local bearing) — all 11 rows live: axial tension/compression, bending, shear, combined incl. bending-shear-torsion, stability, crack width, deflection, torsion, punching, local bearing, for steel GB 50017 (library / hand shape / hand values) and RC GB 50010 (rect/T/I/circular), same design-module formulas (shear-torsion beta-t interaction, plate punching), clause-referenced Markdown report, coefficients GUI-editable with verification status, AI toolbox_check + create_section/create_material; partial: torsion/punching/local coefficients secondary-sourced, steel warping torsion not modelled, punching unbalanced moment only via editable factor, crack/deflection coefficients partial, no required-As design mode, no model-force import"),
                            part("AI Settings", C::AiSettings, 9, "extra (not a Civil NX command): provider preset, base URL, masked API key, model, temperature, timeout, streaming toggle, max plan steps, max feedback rounds, screenshot size caps, template parameters, resets and connection test; partial: key stored plaintext in the local settings file (no OS keychain yet)"),
                        ],
                    ),
                ],
            ),
        ],
    ),
];

/// Drop-down sub-entries that run a command: `(parent item, sub label,
/// command)`.  Other sub-entries are placeholders.
pub const SUB_COMMANDS: &[(&str, &str, Command)] = &[
    ("Import", "MGT/MCT File", C::Io(Io::ImportMgt)),
    ("Import", "AutoCAD DXF File", C::Io(Io::ImportDxf)),
    ("Import", "DXF Underlay (Tracing)", C::Io(Io::DxfUnderlay)),
    ("Import", "Table File (CSV/TSV)", C::Io(Io::ImportTable)),
    ("Import", "IFC File", C::Io(Io::ImportIfc)),
    ("Export", "Gen MGT File", C::Io(Io::ExportMgt)),
    ("Export", "MIDAS JSON File", C::Io(Io::ExportMidasJson)),
    ("Export", "AutoCAD DXF File", C::Io(Io::ExportDxf)),
    ("Export", "IFC File", C::Io(Io::ExportIfc)),
    (
        "Divide Element",
        "Divide Element (Unequal)",
        C::General(G::DivideUnequal),
    ),
    ("Edit Nodes", "Project Nodes", C::General(G::ProjectNodes)),
    ("Edit Nodes", "Scale Nodes", C::ModelTool(Op::ScaleNodes)),
    ("Edit Elements", "Extrude Elements", C::General(G::Extrude)),
    (
        "Edit Elements",
        "Intersect Elements",
        C::ModelTool(Op::IntersectElements),
    ),
    (
        "Advanced Create",
        "Create Line Elements on Curve",
        C::General(G::CurveLine),
    ),
    (
        "Display Free Edge / Face",
        "Display Free Edge",
        C::Plate(Pl::FreeEdge),
    ),
    (
        "Display Free Edge / Face",
        "Display Free Face",
        C::Solid(So::FreeFace),
    ),
    ("Forces", "Plate Forces/Moments", C::Plate(Pl::Results)),
    (
        "Stresses",
        "Plane-Stress/Plate Stresses",
        C::Plate(Pl::Results),
    ),
    ("Stresses", "Solid Stresses", C::Solid(So::Results)),
    (
        "Result Tables",
        "Plate Force & Stress Result Table",
        C::Plate(Pl::Results),
    ),
    (
        "Result Tables",
        "Solid Force & Stress Result Table",
        C::Solid(So::Results),
    ),
    (
        "Property Tables",
        "Thickness Table",
        C::Plate(Pl::Properties),
    ),
    (
        "Static Load Tables",
        "Pressure Loads Table",
        C::Plate(Pl::Pressure),
    ),
    (
        "Misc. Load Tables",
        "Initial Forces Geometric Stiffness Table",
        C::OpenTable(TableKind::InitialForceGeometric),
    ),
];
