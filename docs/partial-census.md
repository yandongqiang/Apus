# partial 普查（0.21，2026-12-30）

注册表 374 个 partial（372 part + 2 builtin，registry_data.rs 文件顺序）逐项三档分类：
- **A 静默算错风险（28）**：partial 路径可产出错误数值，且具名警告/拒绝未到达结果/报告层（仅注册表备注或对话框标注不算结果层警告）。0.21 本轮全部硬化：具名双语警告进结果/报告/CSV，或口径修复+手算基准（土弹簧 tributary 地面截断）。
- **B 标注误导（22）**：备注/对话框文案高估或低估覆盖（含过期文案）。0.21 本轮逐项修正。
- **C 诚实缺失/近似（324）**：缺失子功能已具名、近似已在结果/报告层警告、或系数 partial 但 GUI 可编辑+出处标注（0.20a 普查）。本轮不动。

判定口径：系数未核实本身不计 A（已标注+可编辑+改值标记）；导入/导出带 skipped/uncarried 计数警告计 C；同一根因的重复条目只在主条目计 A。复现：按 registry_data.rs 文件顺序提取 part()/builtin() 条目与下表序号对齐；注册表测试 `partial_census_table_covers_all_partials` 断言本表覆盖全部 partial 且档位计数 28/22/324。

## A 档处置摘要

| idx | 条目 | 处置 |
|---|---|---|
| 3 | Save Current Stage As | 保存完成消息具名警告三项保留/未固化，.apm 无标记明示 |
| 44 | PSC Box Bridge | 生成报告警告悬臂束仅合龙张拉 |
| 52 | Draw Beam | 中点捕捉创建时具名警告未分割未连接 |
| 53 | Draw Plate | 凹多边形检测+扇形三角化警告 |
| 86 | Group Damping : Element Mass & Stiffness Proportional | RS 结果警告谱纵坐标未阻尼修正 |
| 87 | Group Damping : Strain Energy Proportional | 同 86 |
| 95 | Plate End Release | 分析结果警告弱形式角点铰+计数 |
| 97 | Soil Spring | 口径修复：tributary 地面截断+手算基准 |
| 104 | Self Weight | 索重 -Z 分量/阶段首向量两条结果警告 |
| 109 | Define Pressure Load Type | 集总近似共享结果警告（109-113/115） |
| 110 | Assign Pressure Loads | 同 109 |
| 111 | Hydrostatic Pressure | 同 109 |
| 112 | Define Plane Load Type | 同 109 |
| 113 | Assign Plane Loads | 同 109 |
| 115 | Assign Floor Loads | 同 109（含屈服线估计） |
| 120 | Nodal Temperatures | 温度均值/未定义=0 结果警告+计数 |
| 130 | Approximate Estimate of Time Dependent Tendon Losses | 损失报告输出 σpc 模式行 |
| 147 | Response Spectrum Load Cases | RS 结果警告派生应力上限口径+过期文案修正 |
| 209 | Local Direction Force Sum | CSV 头注实体排除+跨越计数行 |
| 244 | Pushover Increment Functions | 后台推覆结果警告增量函数被忽略 |
| 262 | Perform Design | PSC 报告警告体外索 ULS 按有粘结计入 |
| 268 | Effective Length Factor (K) | RC frame-K capped/回退具名警告（同 SRC） |
| 283 | Steel Code Check | 钢 GB 逐构件警告进报告/对话框+变截面 i 端警告 |
| 287 | Concrete Code Check | 包络矩形/变截面 i 端逐构件+计数警告 |
| 318 | Seismic Code Check | 轴压比包络面积警告+过期 Notes 修正 |
| 319 | Isolation / Damping Design | 隔震三项方法简化写入报告 Notes |
| 325 | SRC Code Check | SRC 包络矩形警告+报告构件警告节 |
| 339 | Design Position | 组合报告警告仅两端无跨中 |

## 全表

| idx | 条目 | registry 行 | 档 |
|---|---|---|---|
| 0 | Close Project | 19 | C |
| 1 | Save Results (.aps) | 27 | C |
| 2 | Load Results (.aps) | 28 | C |
| 3 | Save Current Stage As | 29 | A |
| 4 | Import | 30 | C |
| 5 | DXF Underlay | 37 | C |
| 6 | Table Import (CSV/TSV) | 38 | C |
| 7 | IFC Import | 39 | C |
| 8 | Export | 40 | C |
| 9 | Merge data file | 49 | C |
| 10 | Print | 50 | C |
| 11 | Print Preview | 51 | C |
| 12 | Print Setup | 52 | C |
| 13 | Graphic Files | 53 | C |
| 14 | Project Information | 127 | C |
| 15 | Project Status | 129 | C |
| 16 | Structure Type | 136 | C |
| 17 | Boundary Group | 143 | B |
| 18 | Define Load Group | 144 | C |
| 19 | Tendon Group | 145 | C |
| 20 | Bill of Material | 153 | C |
| 21 | View Point | 173 | C |
| 22 | Pan | 174 | C |
| 23 | Zoom | 175 | C |
| 24 | Rotate | 176 | C |
| 25 | Named Plane | 178 | C |
| 26 | Capture | 179 | C |
| 27 | Capture Option | 180 | C |
| 28 | View Options for C.S. | 181 | C |
| 29 | Display | 192 | C |
| 30 | Display Option | 193 | C |
| 31 | Hidden | 194 | C |
| 32 | Shrink | 196 | C |
| 33 | Transparency | 197 | C |
| 34 | Rendering Option | 198 | C |
| 35 | Active | 217 | C |
| 36 | Select Intersect | 230 | C |
| 37 | Define Grid | 240 | C |
| 38 | Storeys | 241 | C |
| 39 | Tile Horizontally | 254 | C |
| 40 | Tile Vertically | 255 | C |
| 41 | Define UCS | 265 | C |
| 42 | R.C. Slab Bridge Wizard | 326 | C |
| 43 | R.C. Frame/Box Wizard | 327 | C |
| 44 | PSC Box Bridge | 333 | A |
| 45 | PSC Bridge Option | 334 | C |
| 46 | Prestressed Composite Bridge Wizard | 335 | C |
| 47 | Composite Option | 341 | C |
| 48 | Steel Composite Girder Bridge Wizard | 342 | C |
| 49 | Suspension Bridge | 348 | C |
| 50 | Suspension Bridge Form-Finding | 349 | C |
| 51 | Cable Stayed Bridge | 350 | C |
| 52 | Draw Beam | 390 | A |
| 53 | Draw Plate | 391 | A |
| 54 | Mirror Selection | 399 | C |
| 55 | Extend / Trim Element | 402 | C |
| 56 | Create Element | 409 | C |
| 57 | Merge Elements | 415 | C |
| 58 | Edit Elements | 446 | C |
| 59 | Advanced Create | 447 | C |
| 60 | Change Element Parameters | 451 | C |
| 61 | Auto-Mesh Planar Area | 458 | C |
| 62 | Map-Mesh 4-Node Area | 459 | C |
| 63 | Define Domain | 460 | C |
| 64 | Define Sub-Domain | 461 | C |
| 65 | Create Solid Elements | 462 | C |
| 66 | Solid Box Mesh | 463 | C |
| 67 | Extrude Plate to Solid | 464 | C |
| 68 | Assign Solid Face Pressure | 465 | C |
| 69 | Solid Properties | 466 | C |
| 70 | Mesh Quality Check | 467 | C |
| 71 | Mesh Smoothing / Quality Optimization | 468 | C |
| 72 | Adaptive Mesh Refinement | 469 | C |
| 73 | Model Checker | 488 | C |
| 74 | Time Dependent Material | 505 | C |
| 75 | Material Properties | 506 | C |
| 76 | Plastic Material | 509 | B |
| 77 | Section Data | 515 | C |
| 78 | Section Manager | 516 | C |
| 79 | Thickness | 517 | C |
| 80 | Tapered Section Group | 518 | C |
| 81 | Effective Width Scale Factor | 519 | C |
| 82 | Inel. Control Data | 525 | C |
| 83 | Inelastic Hinge | 526 | C |
| 84 | Inelastic Material | 527 | C |
| 85 | Moment Curvature Curve | 528 | C |
| 86 | Group Damping : Element Mass & Stiffness Proportional | 534 | A |
| 87 | Group Damping : Strain Energy Proportional | 535 | A |
| 88 | Property Tables | 541 | C |
| 89 | General Spring | 564 | C |
| 90 | Point Spring Supports | 565 | C |
| 91 | Surface Spring Supports | 566 | C |
| 92 | General Link | 572 | C |
| 93 | Elastic Link | 573 | C |
| 94 | Beam End Release | 580 | B |
| 95 | Plate End Release | 582 | A |
| 96 | Seismic Device | 588 | C |
| 97 | Soil Spring | 589 | A |
| 98 | Linear Constraints | 590 | B |
| 99 | Define Constraint Label Direction | 591 | C |
| 100 | Panel Zone Effects | 592 | C |
| 101 | Boundary Tables | 598 | C |
| 102 | Static Load Cases | 615 | C |
| 103 | Create Load Cases Using Load Combinations | 616 | C |
| 104 | Self Weight | 622 | A |
| 105 | Element Beam Loads | 624 | C |
| 106 | Line Beam Loads | 625 | C |
| 107 | Typical Beam Loads | 626 | C |
| 108 | Nodal Body Force | 635 | C |
| 109 | Define Pressure Load Type | 641 | A |
| 110 | Assign Pressure Loads | 642 | A |
| 111 | Hydrostatic Pressure | 643 | A |
| 112 | Define Plane Load Type | 644 | A |
| 113 | Assign Plane Loads | 645 | A |
| 114 | Define Floor Load Type | 646 | C |
| 115 | Assign Floor Loads | 647 | A |
| 116 | Finishing Material Loads | 648 | C |
| 117 | Static Load Tables | 654 | C |
| 118 | Beam Section Temperatures | 669 | C |
| 119 | Group Temperature | 672 | B |
| 120 | Nodal Temperatures | 673 | A |
| 121 | Temperature Load Tables | 679 | C |
| 122 | Tendon Property | 690 | C |
| 123 | Tendon Profile | 691 | C |
| 124 | Change Tendon Profile | 692 | C |
| 125 | Tendon Location for Composite Section | 693 | C |
| 126 | Tendon Prestress Loads | 694 | B |
| 127 | Prestress Beam Loads | 695 | C |
| 128 | Pretension Loads | 696 | C |
| 129 | External Type Loadcase for Pretension | 697 | C |
| 130 | Approximate Estimate of Time Dependent Tendon Losses | 698 | A |
| 131 | Prestress Load Tables | 704 | C |
| 132 | Moving Load Code | 715 | B |
| 133 | Traffic Line Lanes | 721 | C |
| 134 | Moving Load Optimization (Line Lanes) | 722 | C |
| 135 | Traffic Surface Lanes | 723 | C |
| 136 | Moving Load Optimization (Surface Lanes) | 724 | C |
| 137 | Vehicles | 725 | C |
| 138 | Moving Load Cases | 726 | C |
| 139 | Lane Supports All Forces/Moments | 732 | C |
| 140 | Lane Supports (Negative Moments at Interior Piers) | 733 | C |
| 141 | Lane Supports (Reactions at Interior Piers) | 734 | C |
| 142 | Plate Elements for Influence Surface | 735 | C |
| 143 | Concurrent Reaction Group | 736 | C |
| 144 | Concurrent Joint Force Group | 737 | C |
| 145 | Vehicle Classes | 738 | C |
| 146 | Response Spectrum Functions | 752 | C |
| 147 | Response Spectrum Load Cases | 753 | A |
| 148 | Time History Load Cases | 759 | C |
| 149 | Time History Functions | 760 | C |
| 150 | Ground Acceleration | 761 | B |
| 151 | Dynamic Nodal Loads | 762 | C |
| 152 | Time Varying Static Loads | 763 | C |
| 153 | Define Result Functions | 765 | C |
| 154 | Define Concurrent Result Groups | 766 | C |
| 155 | Composite Section for Construction Stage | 785 | C |
| 156 | Time Loads for Construction Stage | 786 | C |
| 157 | Creep Coefficient for Construction Stage | 788 | C |
| 158 | Group Activation of Construction Stage | 789 | C |
| 159 | C.S Load Tables | 795 | C |
| 160 | Settlement Group | 830 | C |
| 161 | Settlement Load Cases | 831 | C |
| 162 | Pre-Composite Section | 842 | C |
| 163 | Load Sequence for Nonlinear | 843 | C |
| 164 | Initial Forces for Geometric Stiffness | 850 | C |
| 165 | Equilibrium Element Nodal Forces | 851 | C |
| 166 | Initial Forces Control Data | 852 | C |
| 167 | Initial Element Forces | 853 | C |
| 168 | Initial Element Forces (CS) | 854 | C |
| 169 | Misc. Load Tables | 860 | C |
| 170 | Main Control Data | 877 | B |
| 171 | Eigenvalue Analysis Control | 880 | C |
| 172 | Moving Load Analysis Control | 882 | B |
| 173 | Nonlinear Analysis Control | 883 | C |
| 174 | Construction Stage Analysis Control | 884 | C |
| 175 | Boundary Change Assignment to Load Cases/Analyses | 885 | C |
| 176 | Analysis Options | 891 | C |
| 177 | Time History Analysis | 894 | C |
| 178 | Nonlinear Time History (F4) | 895 | C |
| 179 | Section Optimization | 896 | C |
| 180 | Harmonic Response Analysis | 897 | B |
| 181 | Time History Spectrum (FFT) | 898 | C |
| 182 | Hysteresis Viewer | 899 | C |
| 183 | Auto Load Combinations | 900 | C |
| 184 | Lateral Load Generator | 901 | C |
| 185 | Vehicle Library | 902 | C |
| 186 | Nonlinear (Hinge/Gap/Arc-Length) | 903 | C |
| 187 | Fibre Section (M-φ / P-M) | 904 | C |
| 188 | Hinge Hysteresis (Bilinear/Clough/Takeda) | 905 | C |
| 189 | Load Combination | 927 | C |
| 190 | Reactions | 934 | C |
| 191 | Deformations | 935 | C |
| 192 | Forces | 936 | C |
| 193 | Stresses | 937 | C |
| 194 | Solid Stresses | 938 | C |
| 195 | Diagram | 939 | C |
| 196 | Contour Lines | 944 | C |
| 197 | Extrema Markers | 945 | B |
| 198 | Probe (Along-Line Sampling) | 946 | C |
| 199 | Envelope Governing Source | 948 | C |
| 200 | Influence Line Linkage | 949 | C |
| 201 | Deformation Animation | 950 | C |
| 202 | Capture PNG | 951 | C |
| 203 | Calculation Report | 952 | C |
| 204 | Drawing Atlas | 953 | C |
| 205 | Reinforcement Section DXF | 954 | C |
| 206 | Dual-Model Comparison | 955 | C |
| 207 | External Result Comparison | 956 | C |
| 208 | Result Sanity Checks | 957 | C |
| 209 | Local Direction Force Sum | 963 | A |
| 210 | Reduction Moment at the Inner Pier | 964 | C |
| 211 | Beam Detail Analysis | 965 | C |
| 212 | Element Detail Results | 966 | C |
| 213 | Stage/Step History Graph | 972 | C |
| 214 | Influ. Lines | 979 | C |
| 215 | Influ. Surfaces | 980 | C |
| 216 | Moving Tracer | 981 | C |
| 217 | Modal Damping Ratio based on Group Damping | 994 | C |
| 218 | Nodal Results of RS | 1000 | C |
| 219 | Result Tables | 1007 | C |
| 220 | General Camber Control | 1018 | C |
| 221 | General Camber Graph View | 1019 | C |
| 222 | General Camber Table | 1020 | C |
| 223 | FCM Camber Control | 1026 | C |
| 224 | FCM Camber Graph View | 1027 | C |
| 225 | FCM Camber Table | 1028 | C |
| 226 | Reaction by Position Data | 1034 | C |
| 227 | Reaction by Position Table (Local) | 1035 | C |
| 228 | Reaction by Position Table (Global) | 1036 | C |
| 229 | Unknown Load Factor | 1042 | C |
| 230 | Cable Force Tuning | 1043 | C |
| 231 | Backward Construction Stage Analysis | 1045 | C |
| 232 | Bridge Girder Diagrams | 1051 | C |
| 233 | Tendon Time-dependent Loss Graph | 1052 | C |
| 234 | Inelastic Hinge Result Tables | 1063 | C |
| 235 | Time History Result Tables | 1069 | C |
| 236 | Displ./Velo./Accel. | 1075 | B |
| 237 | Force (Beam/Truss/General Link) | 1076 | C |
| 238 | Force Diagram (Beam/Truss/General Link) | 1077 | C |
| 239 | Time History Text | 1078 | C |
| 240 | Time History Graph | 1084 | B |
| 241 | Analysis Results of Fiber Section | 1090 | C |
| 242 | Pushover Global Control | 1130 | B |
| 243 | Pushover Load Case | 1136 | B |
| 244 | Pushover Increment Functions | 1137 | A |
| 245 | Define Pushover Hinge Properties | 1143 | C |
| 246 | Assign Pushover Hinge Properties | 1144 | C |
| 247 | Perform Pushover Analysis(All) | 1150 | C |
| 248 | Perform Pushover Analysis(Select) | 1151 | C |
| 249 | Pushover Curve | 1157 | B |
| 250 | Pushover Hinge Status Results | 1158 | C |
| 251 | Pushover Graph | 1159 | C |
| 252 | Reactions | 1165 | C |
| 253 | Deformations | 1166 | C |
| 254 | Forces | 1167 | C |
| 255 | Stresses | 1168 | B |
| 256 | Pushover Hinge Result Tables | 1174 | C |
| 257 | Pushover Hinge Properties Table | 1175 | C |
| 258 | Pushover Hinge Table | 1176 | C |
| 259 | Design Position | 1199 | C |
| 260 | PSC Design Material | 1200 | C |
| 261 | PSC Result Diagram | 1201 | C |
| 262 | Perform Design | 1202 | A |
| 263 | General Design Table | 1208 | C |
| 264 | Definition of Frame | 1209 | C |
| 265 | Load Contribution for Non Linear Load Case | 1210 | C |
| 266 | Short/Long Term Load Case | 1211 | C |
| 267 | Unbraced Length (L,Lb) | 1212 | B |
| 268 | Effective Length Factor (K) | 1213 | A |
| 269 | Limiting Slenderness Ratio | 1214 | C |
| 270 | Equivalent Moment correction Factor (Cm) | 1215 | C |
| 271 | Moment Magnifier (B1/Delta_b, B2/Delta_s) | 1216 | C |
| 272 | Modify Member Type | 1217 | C |
| 273 | Steel Design Table | 1223 | C |
| 274 | Design Code | 1224 | C |
| 275 | Strength Reduction/Design Resistance/Partial Safety Factors | 1225 | C |
| 276 | Modify Steel Material | 1226 | C |
| 277 | Serviceability Parameters | 1227 | C |
| 278 | Bending Coefficient /Equivalent Moment Factor | 1228 | C |
| 279 | Shear Coefficient (Cv) | 1229 | C |
| 280 | Specify Allowable Stress | 1230 | C |
| 281 | Residual Stress Type | 1231 | C |
| 282 | Transverse Stiffener of Section | 1232 | C |
| 283 | Steel Code Check | 1233 | A |
| 284 | Steel Design Result | 1234 | C |
| 285 | Steel/SRC Optimal Design | 1235 | C |
| 286 | Concrete Code Design | 1241 | C |
| 287 | Concrete Code Check | 1242 | A |
| 288 | Meshed Design | 1243 | C |
| 289 | Design Code | 1245 | C |
| 290 | Modify Concrete Materials | 1247 | C |
| 291 | Limiting Maximum Rebar Ratio | 1248 | C |
| 292 | Scale Up Factor for Column | 1249 | C |
| 293 | Beam Section Data for Design | 1251 | C |
| 294 | Column Section Data for Design | 1252 | C |
| 295 | Beam Section Data for Checking | 1253 | C |
| 296 | Column Section Data for Checking | 1254 | C |
| 297 | Column General Section Data for Checking | 1255 | C |
| 298 | Plate Beam Data for Design | 1256 | C |
| 299 | Rebar Input for Plate Beam | 1257 | C |
| 300 | Plate Beam Data for Checking | 1258 | C |
| 301 | Plate Column Data for Design | 1259 | C |
| 302 | Rebar Input for Plate Column | 1260 | C |
| 303 | Plate Column Data for Checking | 1261 | C |
| 304 | Timber Design Parameters | 1267 | C |
| 305 | Modify Timber Material | 1268 | C |
| 306 | Timber Member Parameters | 1269 | C |
| 307 | Timber Design Combinations | 1270 | C |
| 308 | Timber Code Check | 1271 | C |
| 309 | Timber Design Result | 1272 | C |
| 310 | Connection Design Parameters | 1278 | C |
| 311 | Connection Definitions | 1279 | C |
| 312 | Connection Design Combinations | 1280 | C |
| 313 | Connection Code Check | 1281 | C |
| 314 | Connection Design Result | 1282 | C |
| 315 | Seismic Design Parameters | 1288 | C |
| 316 | Seismic Member Parameters | 1289 | C |
| 317 | Seismic Design Combinations | 1290 | C |
| 318 | Seismic Code Check | 1291 | A |
| 319 | Isolation / Damping Design | 1292 | A |
| 320 | Seismic Design Result | 1293 | C |
| 321 | SRC Design Tables | 1299 | B |
| 322 | Design Code | 1300 | C |
| 323 | Modify SRC Material | 1301 | C |
| 324 | Modify SRC Section Data | 1302 | C |
| 325 | SRC Code Check | 1303 | A |
| 326 | SRC Optimal Design | 1304 | C |
| 327 | SRC Design Result | 1305 | C |
| 328 | Plate/Wall RC Parameters | 1311 | C |
| 329 | Plate/Wall RC Assignment | 1312 | C |
| 330 | Punching Shear Check | 1313 | C |
| 331 | Plate/Wall RC Result | 1314 | C |
| 332 | Design Parameters | 1320 | C |
| 333 | Design Material | 1321 | C |
| 334 | Load Combination Type | 1322 | C |
| 335 | Longitudinal Reinforcement | 1323 | C |
| 336 | Define Flange & Web | 1324 | C |
| 337 | Longitudinal Stiffener | 1325 | C |
| 338 | Unbraced Length | 1326 | C |
| 339 | Design Position | 1327 | A |
| 340 | Position for Design Output | 1328 | C |
| 341 | Shear Connector | 1329 | C |
| 342 | Transverse Stiffener | 1330 | C |
| 343 | Transverse Stiffener of End Support | 1331 | C |
| 344 | Types of Load Application | 1332 | C |
| 345 | Lateral Torsional Buckling Data | 1333 | C |
| 346 | Damage Equivalence Factor | 1334 | C |
| 347 | Fatigue Parameter | 1335 | C |
| 348 | Deck Overhang Loads | 1337 | C |
| 349 | Print Result/Excel Report | 1338 | C |
| 350 | Design Result Tables | 1339 | B |
| 351 | Bridge Design Parameters | 1345 | C |
| 352 | Fatigue Detail Assignment | 1346 | C |
| 353 | Stiffener Assignment | 1347 | C |
| 354 | Crack Width / Bearing Assignment | 1348 | C |
| 355 | Bridge Code Check | 1349 | C |
| 356 | Perform Batch Design | 1355 | C |
| 357 | Section for Design | 1356 | C |
| 358 | MCT Command Shell | 1409 | C |
| 359 | General Section Designer | 1410 | C |
| 360 | Sectional Property Calculator | 1411 | B |
| 361 | Tendon Profile Generator | 1412 | C |
| 362 | Dynamic Report | 1413 | C |
| 363 | Seismic Data Generator | 1414 | C |
| 364 | Text Editor | 1416 | C |
| 365 | Graphic Editor | 1417 | C |
| 366 | Customize | 1418 | C |
| 367 | API Settings | 1419 | C |
| 368 | Connect | 1420 | C |
| 369 | AI Assistant | 1429 | C |
| 370 | AI Template Library | 1430 | C |
| 371 | AI Screenshot Attachment | 1431 | C |
| 372 | Structural Toolbox | 1432 | C |
| 373 | AI Settings | 1433 | C |
