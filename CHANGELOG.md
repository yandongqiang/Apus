# 更新日志 Changelog

本项目遵循 [语义化版本](https://semver.org/lang/zh-CN/)。0.x 阶段功能面仍在
快速补齐，标注为 **partial（部分实现）** 的系数与功能请勿在未经复核的情况下
用于正式工程设计——界面与报告中均有标注，系数均可在 GUI 中修改
（例外：GB50010 表 6.2.15 φ 为 verified-secondary 常量；材料设计值表体
为常量，生效值经逐材料 override 修改）。

This project follows [Semantic Versioning](https://semver.org/). During 0.x
the feature surface is still growing; anything labelled **partial** must be
independently checked before use in real design work. Partial coefficients
are labelled in the UI/reports and are all GUI-editable.

## [Unreleased]

## [0.21.0] - 2026-12-30

### JTG 规范页核销（2026-12-30，交通运输部官方 PDF）

- **JTG 3362-2018**：§5.5 扭转全套核实（0.35βa/1.2√ζ/ζ 0.6–1.7/
  0.51√fcu,k/βt 公式与原默认一致）；口径修复：预应力项仅
  ep0≤h/6 且 ζ≥1.7 计入且 σpc≤0.3fcd、箱形 βa 计入、
  剪扭截面限值改线性叠加（原 SRSS）、§9.3.13 最小配箍
  0.24ftd/fsv→[(2βt−1)(0.055fcd/fsv−c)+c]、最小纵筋
  0.6√(T/Vb)ftd/fsd→0.08(2βt−1)fcd/fsd；§5.3.9 η 分母
  1400→1300、ζ1 改 0.2+2.7e0/h0（原 GB 式 0.5fcdA/N）、
  e0 下限 max(20,h/30)；轴压 φ 拟合式→表 5.3.1 插值
  （φ 拟合 3 系数删除，GUI 可编辑 740→738 项）；双向偏压
  指数 1.5→1.0（§5.3.11 为倒数式，幂式近似仍 partial）；
  裂缝 ρte 上限补 0.1（§6.4.3），桥面板裂缝 11 系数核实
  （表 6.4.2/式 6.4.3）。
- **JTG D60-2015**：§4.1 组合系数（γG 1.2/γCS 1.0/γQ1 车道
  1.4/ψf 0.7/ψq 0.4）与 §4.3.1 车道荷载、横向/纵向折减表、
  §4.3.2 冲击系数、550 kN 标准车全部核实升 verified；
  γP 默认 1.0 为表 4.1.5-2 有利值（不利 1.2，provenance
  明示可编辑）。
- **JTG/T D64-01-2015**：组合梁 12 系数核实；口径修复：
  栓钉混凝土项 √(Ec·fck)→√(Ec·fcd)（式 9.3.4-1）、栓钉
  最大间距 800→300 mm（§9.2.2）、桥面板纵向抗剪
  1.0/1.0→0.7/0.8 并补 0.25bf·fcd 上限（式 6.3.4）、
  栓钉疲劳 80 MPa/m=3→90 MPa/m=8（§7.4.2）、徐变因子
  χ 0.8→ψL 1.1 永久作用（§7.1.3）；有效宽度 L/6 核实
  （§5.3.2，12tc 项为 EC4 类比仍 partial）。
- **仍 partial**：Q370/Q420 设计值、钢桥疲劳细节类别、
  加劲肋限值在 JTG D64-2015 本体（D64-01 明确转引），
  本批 PDF 未含，待 D64 原文；GB 50917 未提供未动。
- 每组留对照基准测试（D60 表值、扭转预应力门/最小配筋/
  βa、η/φ 手算、栓钉/抗剪/疲劳手算更新）。


### 0.21 partial 普查 + 第一档硬化 + 0.21.0 折叠

- **普查**：374 个 partial 逐项三档分类（`docs/partial-census.md`
  全表 + 注册表测试断言覆盖与档位计数）：A 静默算错风险 28、
  B 标注误导 22、C 诚实缺失/近似 324。口径：近似仅在备注/
  对话框标注、结果/报告层无具名警告且影响数值者计 A；系数
  未核实但标注+可编辑+改值标记计 C。
- **A 档硬化（28）**：具名双语警告进结果/报告/CSV——阶段另存
  保留项、PSC 悬臂束合龙张拉、绘梁中点未分割、绘板凹多边形
  扇形三角化、组阻尼 RS 谱纵坐标未修正、板端释放弱形式、
  自重索 -Z 分量与阶段首向量、压力/平面/楼面荷载集总与
  屈服线估计、节点温度均值/未定义=0、钢束 σpc 模式行、
  RS 派生应力上限口径、截面合力 CSV 实体排除计数、推覆
  增量函数后台忽略、PSC 体外索 ULS 按有粘结、RC frame-K
  封顶/回退、钢 GB 逐构件警告进报告+变截面 i 端、混凝土/
  抗震/SRC 包络矩形、隔震三项方法简化命名、组合仅两端
  无跨中。口径修复一处：土弹簧 tributary 区间地面截断
  （手算基准 trib 4→3 m）。
- **B 档标注修正（22）**：过期文案（边界组连杆切换、塑性
  P-M 耦合、FRAME-RLS 导出、约束标签方向、抗震隔震
  Notes）、裸 "(partial)" 补限定、极值标记注明节点、
  应力 CSV 表头标 extreme-fibre estimate、设计结果表
  对话框补 PSC 入口等；zh 同步。
- 注册表 160/374/41、命令 442、表格 119 不变。
- partial：C 档 324 项口径不变（系数待规范页、导出 Civil
  实开未验证）；A 档近似本身未消除，警告到达结果层；
  Windows/GPU/HiDPI/IME/真实 AI 待真机。

## [0.20.0] - 2026-12-30

### 0.20b 非线性历史硬化 + 0.20.0 折叠

- **卸载刚度退化**：双线性铰、塑性轴向、纤维钢筋（双线性）
  与装置连接新增卸载退化指数 αun∈[0,2]（GUI 可编辑、默认
  0 = 弹性卸载与旧口径逐位一致、generic partial；命名库/
  纤维/隔震对话框同步，AI `set_analysis` 同步）。卸载斜率
  k·(xy/|xrev|)^αun 封顶 k，弹性域 2fy 保持，再加载沿退化
  线回溯（无内环耗散，partial）；非法指数具名双语拒绝。
  基准：αun=0.5、幅值 4θy 对称循环耗能 = 手算
  8·My·θy（弹性卸载 12·My·θy 口径对照）、纤维钢筋
  2·fy·A、塑性轴向跨阶段接力 2·Ny·A，均与求解器逐位一致。
  Clough/Takeda 既有 α 不变；骨架模型仍无滞回并警告；
  Menegotto-Pinto a2..a4 退化未模拟（partial 明示）。
- **P-M 轴弯耦合**：椭圆相关面 sqrt((N/Nref)²+(M/My)²)，
  Nref = 参考 fy·A（默认 355 MPa generic partial，塑性
  构件用其材料 fy）。三模式 GUI 可编辑：耦合（默认，铰
  My/Mu/θy 按 sqrt(1-(N/Nref)²) 折减、下限系数默认
  0.05）、验算 + 警告（利用率超阈值具名警告）、关闭
  （每次运行警告，不再静默未耦合）。逐铰轴力/利用率/折减
  系数进结果表/CSV/报告，最大利用率进摘要；推覆骨架路径
  不施加折减并警告。基准：P=0.6·Nref 时耦合倒塌
  λ = 0.8·My/L 与手算一致，利用率 1.0000；验算模式
  利用率 √1.36≈1.1662 与手算一致。partial：椭圆面与参考
  fy 通用、dM/dN 切线省略（残差精确）、轴向伸长仅平动
  （刚性偏置除外）、非线性时程 P-M 仅末样本。
- **纤维连续性★**：状态仅在收敛步提交、试算纯函数口径
  复核；阶段接力形状不匹配（子单元/积分点/每点纤维数）
  改具名警告（此前静默重置为 virgin）；Menegotto-Pinto
  零增量重估不再翻分支（接力自愈修复）。基准：钢筋
  加载-卸载-再加载应力路径与手算双线性逐点一致、混凝土
  割线卸载/再加载手算一致、单阶段 vs 两阶段接力 λ 与
  屈服纤维数一致。
- **能量平衡残差警告**：非线性静力/阶段/时程报告外力功、
  存储能变化、耗散与残差比，阈值 GUI 可编辑默认 1%，
  超限具名双语警告进结果/报告/CSV。基准：弹性保守算例
  残差比 0 无警告；粗步（1 步）铰算例残差比 0.4558 触发
  警告、细步 400 步 <1% 不触发。partial：梯形功、骨架势
  积分、间隙摩擦与 MP/混凝土耗散近似口径明示。
- **携带口径**：装置 αun 经 `*APUS-SEISMIC-DEVICE` 扩展段
  可选第 15 参数携带（旧文件可读）；P-M/能量/退化设置
  MGT/JSON 不携带具名计数警告。
- 注册表 160/374/41（575）、命令 442、表格 119 不变；
  全量 release workspace **3429/0/11**（0.20a 3421 + 新增
  8，skip warping_domain_regression），fmt 干净；0.20.0 折叠
  （Cargo 版本 0.20.0，README ZH/EN 与 partial 清单同步）。

### 0.20a 设计系数代码硬化（普查注册表 + 改值标记 + 非法拒绝）

- **系数普查注册表**（`design_codes::coefficient_registry`）：设计路径
  全部规范派生系数逐项处置——GUI 可编辑 740 项（28 集，含 JTG D60
  移动荷载 26 项新补 provenance、松弛时间比逐格 5 项）或显式具名
  常量例外（GB 50010 表 6.2.15 φ、α1/β1/βc、材料/等级表体、
  预设/表轴、数值常数等，逐项带 provenance 与理由；材料表生效值
  仍经逐材料 override 编辑）。主基准★机械对账：系数结构字段 =
  provenance 键 = GUI 镜像字段（差集为空）、新系数结构/新顶层常量
  表/新模块未登记即测试失败；公式内部字面量（指数、0.38√ 等公式
  结构）不在普查内，口径明示。
- **111 项此前内嵌表值 GUI 化**（默认值不变、partial 标注不变）：
  GB 50011 Tg 表 15 + λv 锚点 16 + 柱/梁箍筋限值 24；GB 50017
  E + 翼缘/箱形/圆管 S1–S4 限值 12 + 屈曲曲线 α 表 12；EC5
  kmod 10 + kdef 3；GB 50005 缺口比 1；桥梁支座选型阈值 2；
  隔震单装置阻尼上限 1；工具箱实心矩形扭转 α/β 14。全部带
  默认值/provenance/Reset、additive 持久化、ZH/EN 标签。
- **改值透传标记**：系数改离规范默认值时，钢/混凝土/钢国际/木/
  抗震/组合/建筑/桥梁深化/连接/PSC（含 D60 组合系数）/隔震/
  工具箱/优化建议 13 类报告顶部具名标记当前值 + 规范默认值 +
  出处，不冒充规范值；全默认无标记（负基准）。
- **非法系数具名拒绝**：此前仅钢/混凝土校验系数，现全部设计类
  在运行前校验——非有限或越界（正默认值须为正，合法零值逐项
  登记如 phi_form=0、creep_phi=0）双语具名拒绝，不钳制（既有
  GB 50010 φ 钳制警告保留）；AI set_design 同走校验。
- 注册表 160/374/41（575）、命令 442、表格 119 不变；全量
  release workspace **3421/0/11**（0.19b 3416 + 新增 5，skip
  warping_domain_regression），fmt 干净；不折叠、不 bump
  （0.20b 折叠）。

## [0.19.0] - 2026-12-29

### 0.19b Misc 占位普查 + 导出警告硬化 + 0.19.0 折叠

- **占位普查（41 项全量）**：剩余 41 个占位逐项复核后
  全部落在既定排除类——水化 13、Rating 10、铁路 6、
  US 规范 3、Meta 2、Cascade / Multiple Support
  Excitation / Set-Back / Wave / Import Analysis Result /
  Curved Bridge Info. / Plug-in 各 1——无可诚实新做的
  小项，不凑数、不把 Rating 重复项冒充实现：Definition
  of Frame / Unbraced Length / Effective Length Factor
  (K) / Limiting Slenderness Ratio 在 Building/Steel
  Design 下已有 partial 参数（框架有无侧移、l1/l0x/l0y
  与 Lb、Kx/Ky 含框架 K、GB 50017 容许长细比），但无
  Rating 消费方，注册表备注补交叉引用、状态保持占位；
  Plug-in 备注改为须先做独立安全评估（进程内原生代码
  加载是信任边界变更），扩展仍走模板与 MCT/AI 命令
  schema。注册表 160/374/41（575）、命令 442、表格
  119 不变。
- **导出警告硬化（MGT/JSON）**：逐类审计模型数据类与
  未携带警告覆盖（向导所有权、优化设置、Panel Zone、
  NL 三库、CS/PS、IF/Load Contribution、动力类均已
  计数确认），补齐静默丢失：MGT 材料 standard/grade
  与截面 profile 几何（VALUE 刚度）此前仅 JSON 计数、
  MGT 静默，现双路计数（仅被引用库项；VALUE 型截面
  本无几何可丢、不再误报，JSON 同口径收紧）；MGT 变截面组
  警告补计数；退化方向/参考向量与轴平行的构件 beta
  角写 0 前计数警告（截面方位不携带明示）；非默认
  显示设置（单位/UCS/坐标模式）不携带计数警告（坐标
  恒按全局 SI 导出）；Panel Zone 仅改模式/系数无指定
  时不再报误导性的「0 指定」，且 JSON 边界警告不再
  声称 MGT 携带 Panel Zone（两子集均不携带）。
- **基准**：`export_audit_019b_counted_warnings`——
  被引用 Q355 材料 + 截面、退化构件、UCS 设置、
  Panel Zone 系数-only 五类警告双路逐项断言，JSON
  不含「MGT carries panel-zone」误导文案，干净模型
  五类警告均不触发（负基准）。
- **partial**：导出子集口径不变（MGT 文本子集 +
  *APUS-* 扩展、JSON 14 键仅 Apus 往返验证、Civil
  实开未验证）；41 占位处置不变，重启条件见注册表
  备注。

### 0.19a Prestressed Composite 预应力组合梁桥向导（partial）

- **Prestressed Composite Bridge Wizard**（向导地基第三个
  消费方，桥梁向导收官）：预制预应力 T/I 主梁（数量/间距/
  截面尺寸）+ 现浇桥面板 + 横隔梁；每片梁下弯抛物线束以
  入门级预应力梁荷载逐单元计入（恒定有效力 P、无摩擦/
  损失/锚具回缩）；四施工阶段：架设+预应力（主梁单独）→
  桥面板浇筑 → 组合生效（CSb 组合截面定义、换算截面）+
  SIDL → 长期。桥面板纵向刚度以组合截面部分 2（受荷宽度
  条带）计入一次——不叠加桥面梁格以免纵向刚度双计，横向
  分配靠横隔梁；湿重以显式工况只计一次，承担方开关决定
  其在浇筑阶段由主梁单独承担（默认）或在组合生效阶段由
  组合截面承担，组合定义湿混凝土系数为 0 防 CS 湿重包
  双计。车道 + JTG 车辆、ULS/FRQ/QP 组合（gamma_G/Q、
  psi_f、gamma_P GUI 可编辑带 Reset）。AI
  `generate_prestressed_composite`（预览确认）。
- **向导地基扩展**：所有权记录 additive 增加阶段/结构组/
  边界组/荷载组/TD 材料/组合截面定义/预应力条目（按名
  记录，与模型数据同口径，无新 id 引用槽）；指纹覆盖上述
  类（坐标/工况名渲染，renumber 不误报），非所有阶段/CS-PS
  数据引用所有对象同样具名拒绝；重生成零残留（改名条目
  按所有对象关联清理）。生成报告对账含阶段/组合/预应力
  计数，湿重承担方与换算截面明示，默认值带 provenance。
- **基准**：两阶段简支手算（L=20 m 单 T 梁，A=0.648 m²、
  Iy=0.20295 m⁴、形心距顶 0.54 m、P=3000 kN、e 端/中
  0.10/0.65 m）：等效向上荷载 w=8P(e_mid−e_end)/L²=
  33.0 kN/m；CS1 跨中弯矩自重−P·e_mid、底/顶应力
  −11.81/−1.55 MPa、反拱与反力（预应力自平衡净反力 0）；
  CS2 湿重增量走主梁截面（Δσ底 +5.33 MPa）；CS3 SIDL
  增量走换算截面（Δσ底 +6.14 MPa、挠度增量按 Iy_comp）；
  承担方切换湿重只计一次（两口径终反力相同、CS2 无湿重
  增量）；默认模型 DL/WetDeck/SIDL 反力与手算重量一致、
  PS 净反力 0；零残留重生成 + 四类手工修改具名拒绝 +
  节点/构件 renumber 不误报。
- 注册表 Prestressed Composite Bridge Wizard 占位→partial，
  160/374/41（575），命令 442（+1），表格 119。
- **partial**：直桥无斜交；主梁内支点连续（无简支+连续
  桥面构造、无连续束）；放张与架设合并 CS1；横隔梁自
  架设生效；点支座；预应力恒定力无损失模型（钢束线形
  路径未用，Tendon Location 不适用）；桥面板横向弯曲
  未模拟；换算截面共轴（中性轴偏移未模拟，CSb 口径）；
  徐变收缩仅主梁材料；静力工况不含组合作用（阶段结果
  含）；组合系数与默认值未核实向导默认值；MGT/JSON 不
  携带所有权记录与 CS/PS 定义（既有计数警告覆盖）。

## [0.18.0] - 2026-12-29

### 0.18c Steel/SRC Optimal Design 建议级 + 0.18.0 折叠（partial）

- **Steel/SRC Optimal Design**（建议级，锁定处置：只报告、
  不写回、无一键应用）：逐钢构件利用率（GB 50017 验算
  控制比）、建议面积倍率（面积幂律预测
  ratio ∝ (Aold/Anew)^exponent）、线性承载力系数
  ±δ 敏感性（ratio ∝ 1/coefficient，partial 系数算错的
  影响可见而非静默）；SRC 构件报告需配筋 As 底/顶与
  Av/s + 同口径敏感性。partial 系数在报告中逐项透传
  标注（GB 50017 provenance 表 + SRC 全 partial 明示）。
  设置目标应力比/敏感性 δ/面积指数 GUI 可编辑带默认值
  与 Reset（复用 OptimizeSettings，δ 为 additive 字段）；
  非法设置具名拒绝不钳制。后台 job 运行，报告可导出
  Markdown；AI `query_optimal_design`（只读自动运行，
  参数覆盖仅本次报告不落模型）。
- **基准**：手算 ratio 1.20/目标 0.90/指数 1 → 面积倍率
  4/3、δ=0.10 → 1.20/1.1 与 1.20/0.9；报告利用率与
  GB 50017 验算控制比逐构件一致；负基准——报告运行后
  模型指纹逐字不变（无写回入口）。
- 注册表 Steel/SRC Optimal Design 占位→partial，
  160/373/42（575），命令 441（+1），表格 119。
- **partial**：无截面/形状优化搜索（建议倍率非离散截面
  选择；既有 F4 Section Optimization 建议+确认应用为
  独立功能，本报告不调用）；面积幂律与线性系数敏感性
  为近似（稳定/挠度控制构件敏感性口径未区分）；SRC
  系数全 partial；MGT/JSON 不携带优化设置（既有
  section optimisation 计数警告覆盖）；Civil NX 原生
  Optimal Design 语义未核实。

### 0.18b R.C. Frame/Box 框架/箱涵向导 + Deck Overhang 悬臂板荷载（partial）

- **R.C. Frame/Box Wizard**（向导地基第二个消费方）：跨径
  布置、脊梁 + 每条支承线墩/墙、墩梁固结或铰接、墩底
  土弹簧可选（kx = kz）、DL/SIDL/悬臂三工况分开计账、
  交通车道 + JTG 车辆、ULS/FRQ/QP 组合。所有权标记
  重生成全量替换零残留；地基指纹补齐所有构件均布荷载/
  节点荷载/点弹簧与交通车道，手工改荷载/弹簧未确认
  同样具名拒绝。AI `generate_rc_frame_box`（预览确认）。
- **Deck Overhang Loads**：只计模板 + 施工活载 + 偏心
  扭矩增量，桥面板湿重在 DL/SIDL 中不重复计（生成
  报告 `wet_deck_included=false` 明示）；独立工况默认
  不进组合，显式开关计入；两侧加载竖向加倍、扭矩抵消。
- **基准**：悬臂线荷载/扭矩手算（1.5+2.5=4.0 kN/m、
  4.0 kN·m/m）、墩抗侧刚度 12EI/h³ 手算、DL/SIDL/悬臂
  反力与手算平衡、悬臂扭矩 Mx 反力平衡、组合开关差值
  = γG×悬臂总量、重生成零残留（含车道/弹簧）、手工
  改所有荷载拒绝、重编号不误报。
- 注册表 R.C. Frame/Box + Deck Overhang 占位→partial，
  160/372/43（575），命令 440（+2），表格 119。
- **partial**：单脊梁（无横向格栅/箱室）；土弹簧仅对角
  刚度（无埋深/群桩）；无施工阶段；模板/施工活载/
  偏心/组合系数为未核实向导默认值（provenance 标注）；
  扭矩集中于脊梁节点；MGT/JSON 不携带所有权记录
  （计数警告）。


### 0.18a 向导地基 + R.C. Slab 板桥向导（partial）

- **向导地基**（Frame/Box 与 Prestressed Composite 后续复用）：
  所有权标记（节点/构件/板/材料/截面/工况/组合/面车道/
  车辆/移动工况全量记录并随项目保存）、重生成全量替换
  所有对象零残留且不触碰非所有数据、手工修改或非所有
  对象引用所有对象时未确认具名拒绝、生成报告全清单
  对账（计数与所有权记录一致、自重/SIDL/车辆分开计账
  防双计、默认值带 provenance）。指纹与 id 无关，重编号
  不误报手工修改；所有权节点/构件槽进 id 登记。
- **R.C. Slab Bridge Wizard**：跨径布置、板网格（支座线/
  车道边/边部加厚线并入横向网格，支座落在网格节点）、
  支点加腋与边部加厚、DL 自重 + SIDL 压力、面车道 +
  JTG 550 kN 车辆移动工况、ULS/FRQ/QP 组合（γG/γQ/ψf
  GUI 可编辑）。基准：DL/SIDL 反力与手算体积×密度×g /
  压力×面积平衡 1% 内、重生成零残留、手工修改拒绝、
  重编号不误报。AI `generate_rc_slab`（预览确认）。
  注册表 R.C. Slab 占位→partial，160/370/45（575），
  命令 438（+1），表格 119。
- **deferred note**：Wave Loads（无场景/系数未核实）、
  Import Analysis Result（异源映射语义未核实）、Curved
  Bridge Info.（无消费方）补后置理由与重启条件，状态不变。
- **partial**：直桥无斜交；点支座（无刚度/转动/脱空）；
  JTG 车道荷载（qk+Pk）未换算到面车道（仅车辆）；无
  施工阶段（满堂支架现浇假定）；组合系数为未核实向导
  默认值；MGT/JSON 不携带所有权记录（计数警告）。

## [0.17.0] - 2026-12-29

### PZ Panel Zone 节点域（0.17.0 第二轮，partial）

- **Panel Zone Effects**：齐德龙草案审核定版集成（SI 主接口
  N/m/Pa、显式校验具名 Result、空串联/越界端封静默路径）。
  模式三选一：剪切弹簧（默认，串联附加柔度、结构变柔明示）、
  刚性偏置（变刚，不加弹簧）、叠加（具名警告可能重复计入）。
  按构件端（i/j/两端）+轴（ry/rz）指定，几何 mm/G·Fy MPa
  录入，Kθ/My/θy 预览；四系数（ca/cr/cy/alpha）GUI 可编辑
  带 provenance+Reset，全部 partial 未核实。求解与半刚性端
  串联合成有效杆端弹簧，铰端跳过具名警告；手算基准
  Kθ=184.07 MN·m/rad、My=494.84 kN·m、θy=0.002688 rad，
  门式框架侧移变柔对照、刚性偏置模式逐值不变对照。
- **同步面**：additive serde 旧文件兼容、id 登记（改号/合并/
  复制/分割/删除级联）、MGT/JSON 不携带具名计数警告、AI
  `set_panel_zone`（预览确认、悬空拒绝）、zh 词条齐全。
  注册表 Panel Zone Effects 占位→partial，160/369/46（575），
  命令 437（+1），表格 119。
- **partial**：系数未对照规范/文献原文核实；柱轴力、翼缘/
  加劲肋屈服后贡献、双向弯矩、楼板组合未包含；屈服骨架
  仅报告/预览，未进非线性求解；Civil 刚性偏置语义未核实。


### NL 非弹性/塑性命名库 + 无质量 DOF 凝聚（0.17.0 第一轮，partial）

- **直接时程无质量 DOF DAE 凝聚正解**：替换 X4c 零口径。
  有质量 DOF 走 Newmark，无质量 DOF 为代数行
  K·u+C·v=f 逐步强制，速度梯形关系
  v_new=2Δu/dt−v_old、加速度梯形递推；初值由约束及
  其导数（激励序列差分 ḟ/f̈）定——无刚度比例阻尼时
  初始位移投影到约束（具名警告），有刚度比例阻尼时
  保留位移、速度由约束定（具名警告）。无外力矩时
  u_a=−Kaa⁻¹Kad·u_d、v_a/a_a 为凝聚导数解析对照，
  有力矩准静态对照，Rayleigh 约束残差逐步校验；
  警告改凝聚口径说明（不再 partial 零值）。非线性
  时程无质量 DOF 仍零口径 partial（未在本轮范围）。
- **Inelastic Hinge 属性库**：NonlinearSettings 命名铰
  特性库（name/My/Mu/θy/θu/残余比），铰指定增 property
  名引用（空=全局骨架旧行为，My 覆盖优先且 Mu 按比
  缩放）；悬空/重名/非法具名拒绝；Nonlinear 对话框
  属性库编辑区 + 指定行属性下拉（中英，GUI 可编辑，
  Reset 清库）；推覆铰指定同步走属性骨架。注册表
  Inelastic Hinge 占位→partial。
- **Inelastic Material 材料库**：命名纤维材料集（混凝
  土+钢筋参数集，复用 FibreSettings 参数字段），纤维
  截面可选引用材料集（空=内嵌参数旧行为，几何不变）；
  悬空/重名/非法具名拒绝；Nonlinear 对话框编辑区 +
  纤维截面对话框材料集选择；M-φ 预览/纤维推覆同步。
  注册表 Inelastic Material 占位→partial。
- **Plastic Material**：命名塑性材料库（name/fy MPa/
  硬化比/双线性模型）+ 构件指定；非线性求解器增构件
  轴向双线性塑性（Ny=fy·A、硬化切线、卸载弹性带残余
  塑性伸长、随动硬化回映，状态进 NonlinearState 跨
  阶段/非线性时程接力，杆端力恢复走真实塑性轴力）；
  与纤维同构件具名拒绝，与铰同构件允许但警告无
  P-M 耦合 partial；GUI 编辑区 + 结果行/CSV/报告。
  单杆拉伸屈服平台/硬化斜率/卸载残余/反向屈服手算
  闭式基准。注册表 Plastic Material 占位→partial。
- **同步面**：新数据 additive serde 旧文件兼容；MGT/
  JSON 不携带三库具名计数警告；塑性 member_ids 进
  id 登记（重编号/合并去重/复制加入同材料/分割展开/
  删除级联）；AI `set_analysis` nonlinear 增三库字段
  （替换表、预览确认、悬空拒绝）；zh 词条齐全。
  注册表 160/368/47（575），命令 436 不变，表格 119。
  Panel Zone 本轮未动（PZ 节见上）。


### GUI 图标补全 + 选项卡间距（G-a/G-b/G-c，齐德龙 patch 咚咚锵审核集成）

- **图标覆盖**：存量图标分配 + 新增 24 个 Lucide SVG
  （lucide-static 0.469.0，同版 ISC），注册表命令图标
  覆盖率测试门槛 ≥95%（Front/Top/Right 方向标签明示
  纯文字）；精确短标签前置防子串劫持，拆 anchor/route
  语义撞车（spring→waves、release→unlink、link→link、
  railway→train-track、vehicle→car、foundation→brick-wall）。
- **槽宽对齐**：无图标命令保留 18px 图标槽，Ribbon 命令
  文字同列左对齐。
- **选项卡间距**：TAB_H 24→26、tab 间距 2→4、tab 局部
  padding 10→11.5（不动全局 spacing）；1200×800 中英
  量测不溢出（截图验收）。

## [0.16.0] - 2026-12-28

### CSb Composite 求解 + 钢束/预组合 + Boundary 收口（0.16.0 第二轮，partial）

- **Composite Section for Construction Stage 生效**：生效前
  增量走部分 1、生效阶段起走换算截面（部分 2 按 E2/E1
  缩放 A/Iy/Iz、J 按 G2/G1、剪切面积按 E2/E1），历史
  内力冻结不重算（冻结不变性基准：生效前与无定义模型
  逐值一致）；湿混凝土自重只施加一次（承担方默认钢梁
  在激活阶段、组合截面在生效阶段，系数 GUI 可编辑默认
  1.0）；定义不完整、部分 1 与单元自身材料/截面不一致、
  生效阶段构件未激活、变截面/索单元具名拒绝；同轴假定
  具名警告（形心偏移/中性轴移动未建模），静力/PostCS
  不含组合作用具名警告，倒拆含组合截面具名拒绝
  （partial）。两阶段简支梁手算闭式基准锁定。
- **Prestress Beam Loads**：逐工况/构件抛物线束等效荷载
  {P, e_end, e_mid}（偏心向下为正），共用 tendon-packet
  路径（向上均布 8P(e_mid−e_end)/L²、端弯矩、轴向力对）；
  已被钢束线形覆盖的构件具名拒绝防双计；闭式基准
  （反力零、跨中 −P·e_mid）。
- **Tendon Location for Composite Section**：逐钢束/构件
  位置记录（part1/part2/composite 偏心参照），构件须有
  组合/预组合定义且在钢束链内（否则具名拒绝）；组合
  生效后张拉具名警告参照口径、等效荷载不按中性轴
  偏移重算（partial，不假装重算）。
- **Pre-Composite Section**：自构件激活阶段起组合（转
  生效=激活阶段的组合定义，湿重由组合截面承担）；与
  组合定义同构件冲突、永不激活具名拒绝。
- **Boundary Change 延后 4 类收口**：刚度折减（多集
  系数取乘积、克隆材料不污染库、仅构件）、梁/板端
  释放逐端/逐边、梁端偏置逐端清零，与核心类同一
  交集语义（工况边界集=阶段激活集∩指派组合（切换
  类型）∪非切换类型全集；指派未激活组不生效+具名
  警告；PostCS 同一公式；弹簧双算负基准反力=k·δ、
  钝化组与无该组模型逐值对照）。分析钩子扩至屈曲/
  P-Delta/时程/推覆/非线性（屈曲不再静默共用 eigen
  指派）；施工阶段/沉降指派具名未接原因。土弹簧/
  地震装置/节点轴/间隙钩 4 类仍具名不切换（partial：
  Civil NX 16 类清单未核实）。
- **CS 关闭门槛补齐**：Time Loads 单一龄期函数
  （`age_at` 共用徐变/收缩/弹模/报告龄期，双计负
  基准 1+Δφ 非 1+2Δφ、同阶段激活负基准）；External
  贡献恒等（组合中杆力=P+其他工况增量、平衡残差零）
  与 P-Δ/屈曲/Gap-Hook 报错矩阵含组合引用路径。
- 注册表 160/365/50（575，Tendon Location/Prestress
  Beam Loads/Pre-Composite 占位转 partial）、命令 436、
  表格 119。同步面：三新数据类 validate/导出具名丢失/
  删除级联/id 登记/copy-carry/divide 展开/AI
  `set_cs_ps` 三表/GUI 三入口。


### CSa CS/PS 数据与求解（0.16.0 首轮，partial）

单一数据源：四类数据只存于 additive `CsPsData` 块
（`LoadsData::cs_ps`，serde 默认、旧文件兼容、`.aps` 指纹
覆盖）；校验一处（`CsPsData::validate` + 阶段激活顺序，
编辑时与分析前具名拒绝悬空 stage/组/工况引用）。同步面：
id 登记（改号/合并 survivor-wins/删除级联/copy-carry）、
MGT/MIDAS JSON 不携带具名警告 + GUI 导出显式确认、AI
`set_cs_ps`（预览确认）/`query_cs_ps` + 模型摘要、GUI 四
入口（Ribbon + 命令面板）。注册表 Composite/Time Loads/
Boundary Change/External Type 占位转 partial
（160/362/53，命令 433）；Set-Back 挂 deferred 绑定未来
saddle 轮、Steel/SRC Optimal Design 挂 deferred（占位
保留，不计 0.16.0 完成数）。

- **Composite Section for Construction Stage**：定义形态
  冻结进格式（构件、两部分材料/截面引用、生效阶段名、
  湿混凝土承担方开关默认钢梁单独承担、湿混凝土系数
  GUI 可编辑默认 1.0）；**仅记录、求解未生效**，界面/AI/
  摘要/分析警告明示，CSb 应用（partial：Civil NX 原生
  字段未核实）。
- **Time Loads for Construction Stage**：具名条目
  `{name, 结构组, 激活阶段, age_offset_days}`（GUI 可编辑、
  默认 0，provenance 为用户施工/养护记录），阶段求解器
  直接读 `cs_ps.time_loads`；激活阶段须在构件激活阶段
  之后（同阶段/未激活具名拒绝），一次性进徐变/收缩/
  弹模龄期时钟，阶段 duration 为流逝时间单一数据源
  （改时长经编辑路径失效全部阶段结果），双时钟不双计，
  激活瞬间无徐变/收缩跳变。双组覆盖、与 Creep 来源
  （徐变系数覆盖）重叠具名拒绝（每构件一条徐变路径，
  数据层+求解层双检）。增量计入 Creep/Shrinkage 来源，
  Summation (CS) 与设计默认包含（Creep/Erection/Tendon
  来源映射定版）；阶段末结果新增构件龄期。基准
  `csa3_time_load_age_offset_creep_hand_calc`、
  `csa3_time_load_age_offset_shrinkage_hand_calc`、
  `csa3_time_load_same_stage_activation_refused_by_name`、
  `csa3_time_load_creep_source_mutual_exclusion_refused_by_name`、
  `csa3_time_loads_validation_glue_and_mapping`、
  `csa3_stage_duration_edit_invalidates_stage_results`
  （partial：原生 Time Loads 语义未核实）。
- **Boundary Change Assignment to Load Cases/Analyses**：
  变更集（边界组集 + 16 类勾选位，勾选只在变更集一处；
  刚度折减系数 GUI 可编辑默认 1.0）+ 按工况/分析指派表
  （启用开关；同一目标多个启用变更集取并集；未勾选任何
  类型的变更集不切换并具名警告）。核心 8 类（支座、点/
  一般/面弹簧、弹性/刚性/一般连接、线性约束）在 PostCS
  最终阶段基线上切换（最终阶段停用的组不参与、变更集
  不能重新激活；无阶段无指派时全部边界照旧）；刚度
  折减/梁板端释放/梁端偏置 CSb 收口、土弹簧/地震装置/
  节点轴/间隙钩其余 4 类不在 CSa，勾选非核心类具名
  警告不静默忽略。特征值/反应谱（共用模态算子，指派
  不同具名拒绝）/移动荷载求解钩子已接通，其余分析指派
  存储并具名警告。被切换工况跳过单向迭代与弹簧/连接力
  报告并具名警告（单向弹簧/连接按双向近似，partial）；
  阶段内连接随边界组开关（原静默忽略已修，刚性连接
  阶段内移除求解层具名拒绝）。基准
  `temporary_pier_removal_releases_its_reaction`、
  `late_support_fits_stress_free`、
  `postcs_uses_final_stage_boundaries_only`、
  `boundary_change_assignment_switches_core_types`、
  `boundary_change_kind_selection_and_deferred_warning`、
  `boundary_change_filters_springs_links_and_constraints`、
  `one_way_neighbour_of_switched_node_warns_bidirectional`
  （partial：Civil NX 16 类清单未核实，为 Apus 边界类映射）。
- **External Type Loadcase for Pretension**：工况标记只存
  `cs_ps.external_cases` 一处（单字段开关，GUI 对话框/
  Inspector/AI 同步）；预张力按外力对施加、杆件力保持
  指定值不进刚度重分布；与 P-Delta/屈曲/Gap-Hook 同用
  具名拒绝（新版 NX 手册口径，旧版曾允许 P-Delta，界面
  注明），无预张力荷载的标记工况具名拒绝；同工况其他
  荷载的轴力增量未分离具名警告（partial）。基准
  `external_pretension_pair_equilibrates_and_holds_force`、
  `external_pretension_refuses_pdelta_buckling_gap`、
  `external_flag_without_pretension_is_refused`。

### X4c 求解语义与接力收口（静默错误关闭；数值变化逐条列明）

处置判据：输入非法/歧义→拒绝运行具名报错；合法但近似/
信息损失→具名警告进结果/报告层；代码与既定语义不符→
修口径并以独立真值基准锁定（手算闭式/平衡恒等式/
连续性，自洽往返不算证明）。静默错平衡/内力不给警告
过渡期。以下数值变化全是纠错：

- **未激活荷载组/tendon 拒绝运行**（原具名警告+partial）：
  loads_on/tendons_on 初次施加时荷载落在未激活单元/无
  激活单元节点、loads_off 扣除时单元已拆（幻影扣除），
  具名拒绝（阶段+组/tendon 名+单元/节点+修复提示），
  无结果产出；同阶段激活+施加、定义未激活、零荷载、
  自重组先开后激活补施保持合法。tendon 时变损失增量
  落已拆单元、拆后重装 stale 保留具名警告+partial
  （无 tendons-off 语义）。基准
  `x4d_inactive_refusal_triplet_member_nodal_tendon`、
  `same_stage_activation_and_load_is_legal_and_unchanged`、
  `loads_off_after_member_removal_is_refused_by_name`。
- **阶段强迫位移具名拒绝**：阶段组装此前丢弃支座强迫
  位移值与荷载组工况指定位移/沉降（静默缺失沉降内力），
  现检出非零值具名拒绝（节点/DOF/值，partial，提示
  静力工况核对）；零值与从未激活定义合法。真携带另开轮。
  基准 `prescribed_displacement_in_stages_refused_by_name`、
  `x4d_single_stage_all_active_matches_static_case`。
- **非线性 pattern/gravity 悬空拒绝**：删工况后悬空 id
  此前静默替换为第一工况/无预载，pushover gravity 同型；
  现区分哨兵与悬空，悬空具名拒绝（id+角色）。基准
  `dangling_pattern_and_gravity_cases_refused_by_name`、
  `pushover_dangling_gravity_case_refused_by_name`。
- **多阶段 mechanism 总标志**：中间阶段成机构不再被
  末阶段收敛掩盖，总标志取 any 并警告点名首个机构
  阶段；后续阶段仍从止步状态接力产出（语义明示，
  阶段行标记）。基准
  `x4d_mechanism_stage_marks_run_and_names_stage`。
- **mass_summary 含壳/实体**：改由质量矩阵方向行和，
  纯板/纯实体模型不再显示为节点质量部分。基准
  `mass_summary_counts_shell_and_solid`。
- **直接/非线性时程无质量 DOF 口径**（partial，真修留
  0.17.0 NL）：无质量 DOF 初始加速度此前被正则化放大
  至 1e12 量级污染加速度序列，现零口径+速度步平均
  重构并具名警告；位移求解路径不变（集中质量）。
  基准 `direct_th_massless_dof_initial_acceleration_is_zero`、
  `nonlinear_th_massless_dof_initial_acceleration_is_zero`。
- **已保留求解项收口核对**（X4b 分支落地、本轮补基准
  与标注）：推覆强迫位移平衡项+铰随动卸载（基准
  `pushover_hinge_offset_prescribed_rotation_hand_anchor`
  第0步闭式+平衡残差零、
  `x4d_pushover_settlement_yield_order_hand_anchor`
  屈服顺序手核、`pushover_hinge_unloading_keeps_residual_rotation`
  滞回环面积=手算耗能、
  `x4d_pushover_no_pdelta_warning_in_result_and_report`
  无 P-Δ 警告结果/报告两处透传）；弹簧/连接拆除释放
  与自重只扣一次（基准
  `x4d_indeterminate_spring_removal_matches_one_shot_and_balance`
  超静定拆除=一次成型+每阶段平衡、
  `self_weight_remove_reinstall_then_off_subtracts_once`
  自重计数恒为1）；索不收敛具名警告进 Problems
  （基准 `x4c_nonlinear_cable_not_converged_warns_by_name`、
  `x4d_converged_cable_force_elongation_matches_displacement`
  索力反算伸长与位移同状态）；非线性接力内部节点
  （基准 `x4d_fibre_relay_subdivision_and_first_step_strain`
  细分对照+首步应变无跳变，时程旧状态回退补警告）；
  多线车道逐线方向（基准
  `x4c_per_lane_direction_and_shear_reaction_caliber`
  双车道反向手算影响线）。
- **系数可编辑反例处置**：GB50017 腹板分类拟合 12 系数
  GUI 化（provenance 标注 S3 verified-secondary、其余
  partial 拟合，单调校验，默认逐位不变）；GB50010
  φ 表（表 6.2.15）明示为 verified-secondary 常量例外、
  不可编辑，l0/i>174 钳制具名警告；材料设计值表体
  常量、生效值逐材料 override（补钢 fu/εk、钢筋
  fy/fy′/fyv/Es、板墙肢走混凝土 override），报告回显
  牌号状态与非默认系数/override，系数有限为正校验。

### X4b 校验拒绝与结果层修复（静默错误关闭；X4 拆分说明）

X4 静默错清仓拆为 X4b/X4c：本批只做校验拒绝与结果层
（输入非法/歧义→具名拒绝，类+号+修复提示；合法但近似/
信息损失→具名警告进结果层），不改求解本体。求解本体项
（推覆平衡项、未激活荷载组/tendon、弹簧拆除释放、索
不收敛、非线性接力、多线车道方向）属 X4c 下一轮；其中
已在本分支完成并验证的部分保留、代码与本节均标注 X4c，
不冒充 X4b 范围。

- **MGT 导入引用/重复号整文件拒绝**：悬空引用（约束/支座
  值/节点荷载/梁荷载/板压/端释放/板节点与材料/板释放等）
  与重复材料/截面/单元号、负号回绕，整文件拒绝并给出
  具名清单（类+号+行号）；shell-append 后者胜语义保留但
  计数警告+coverage partial；未声明工况自动建空工况改
  具名警告+partial，不再静默生成幽灵工况。
- **名称换行注入关闭**：导出清洗 `,`/`;`/控制字符并计数
  警告（替换为 `_`）；工况/组合/材料/截面入口（新增与
  改名）拒绝含控制字符的名称并具名提示改名。
- **JSON coverage 与必填字段**：内层 MGT coverage 按映射
  合并回 JSON 键、转写层 partial 收集计数，不再把 partial
  洗白为 Imported；必填字段缺失/非数字整文件拒绝并具名
  键/id/字段，系数字段缺失不取 0 也不取 1；真实 Civil
  JSON 可选字段变体降为可选+partial 明示。
- **导出脱钩成员以成员值合成**：成员自带值与链接库材料
  （E/G/密度）/截面（area/iy/iz/j）不一致时，不再静默
  导出库值，改以成员值合成 MAT-AUTO/SEC-AUTO 并计数
  具名警告；已同步模型不误报。
- **多方向反应谱壳/实体组合**：方向组合（SRSS/100-30）
  不再静默 clear 壳/实体结果，壳/实体分量按同一组合
  口径合成保留。
- **重复 cable 具名拒绝**：同一单元重复 cable 定义在校验
  入口拒绝（类+单元号+修复提示），不再双算刚度/初张力。
- **移动负 scale 拒绝、1.2Pk 同口径**：负移动 scale 具名
  拒绝（此前 max/min 静默互换）；1.2Pk 的 tracer 与包络
  改同一口径，临界布置与包络值一致。
- **刚性偏心结果轴与车辆类壳结果**：刚性偏心构件结果轴
  跟随柔性段口径；车辆类壳/实体结果按变体加权同步，
  不再残留第一变体结果。
- **已保留的 X4c 求解本体项（标注）**：推覆强迫位移平衡
  项与铰卸载残余转角、未激活构件荷载/tendon 具名警告、
  弹簧/弹性连接拆除释放力（刚性连接拆除拒绝）、拆装
  自重只扣一次、索不收敛不再报 converged、非线性接力
  保留纤维内部节点位移、多线车道逐线方向——均已随本
  分支落地并有回归测试，X4c 轮做收口核对而非重做。

### X4a 求解器门槛修复（静默错误关闭）

- **负特征值具名拒绝**：特征值分析入口以负主元计数分类刚度
  不定性，ω² < 0（失稳/超临界，如应力刚化下初始力超过临界）
  直接报错并具名个数，不再钳零伪装成零频振型；刚体模态
  （free-free）不受影响，`ModalResult` 新增 `lambda`（原始
  ω²）与刚体模态计数，ω = 0 只来自刚体模态。
- **未收敛门**：`DynamicResults` 新增通用 `warnings` 并上
  特征值/参与质量/屈曲结果面；特征值未收敛或 Sturm 遗漏时
  反应谱被拒绝（具名警告、模态表保留、无反应谱结果）；
  屈曲未收敛/Sturm 遗漏具名警告；Lanczos 完整性跳出条件
  改为 Sturm 严格通过；P-Δ 未收敛在完整分析中具名报错、
  不再静默用最后一轮轴力求解（此前仅初始力路径有警告）。
- **刚体模态反应谱除零关闭**：逐振型校验 ω 相对阈值与
  Sa 有限性，违反按振型号报错；CQC 系数对 ω ≤ 0 守卫；
  组合结果有限性断言——SRSS/CQC 均不再产出 inf 或静默 0。
- **地震参与系数双口径**：新增激励参与系数
  Γ_exc = φᵀCᵀM·r_full，反应谱、模态时程、谐响应改用此
  口径（约束/一致质量下与表内 Γ 不同）；表内
  Γ = φᵀM_r·r_free 与有效质量口径保留并在参与质量表
  标注。集中质量无约束时两口径逐位一致，结果不变。
- **模态截断参与率警告**：反应谱与模态时程在激励方向累计
  有效质量低于阈值（默认 90%，特征值分析控制中 GUI 可
  编辑、带 Reset，分母为可动员/自由度口径质量并标注）时
  按方向/百分比警告并建议增加振型；0 关闭。
- **模型编辑批修复（同轮）**：
  - 关徐变等效模量：施工阶段时间步的等效柔度中 φ 项改受
    徐变开关门控——此前只关徐变、保留收缩时步模量仍被 φ
    软化；现在与 φ≡0 材料律逐位一致，徐变开启路径不变。
  - 体力空表误删：节点体力空节点表是全局作用域，删无关
    节点或合并节点不再误删该记录；原本有节点、删至空的
    记录仍删除（不静默扩大为全局）。
  - 改号 0 哨兵：节点重新编号/紧凑编号起始号下限 1（模型
    层钳制、GUI 节点起始号范围 1..、消息显示实际起始号；
    单元仍可从 0 起）。0 仍是“最高节点/自动”哨兵，哨兵
    `Option` 化根治未做，**partial 保留**。
  - 删组合设计选择悬空：删除组合不修剪设计选择（空=全部
    组合，修剪会翻转语义），悬空 id 保留作无效标记；钢/
    混凝土/木/连接/地震/建筑/国际钢/PSC/组合梁/桥梁十个
    设计入口统一校验全部 26 张选择表（含 SLS/准永久/挠度
    等次角色），所选 id 不在分析结果中时具名报错（设计/
    角色/id），PSC/组合梁原警告升级为错误、桥梁补校验；
    GUI 删除组合时提示被设计选择引用数。正确选择路径
    数值不变。
- **IO/报告/计数批修复（同轮）**：
  - `.apm` 保存非有限拦截：序列化收口改 checking-serializer
    （转发 JSON 树、字段顺序与 pretty 布局不变），
    `serialize_f32/f64` 非有限即按字段路径具名拒绝，合法
    `Option` 的 `null` 不受影响；拒绝发生在原子写之前，
    原文件字节不变。此前支座 `Some(∞)`/无穷系数会被
    serde_json 静默写成 `null`、重开变自由/默认值。
  - 导出悬空引用普查（MGT 与 MIDAS JSON 共用
    `prepare_export`）：核心连接类（杆件/板节点、支座节点、
    节点/梁荷载的节点/构件/工况引用）悬空具名拒绝导出；
    扩展类（Load Contribution、动力节点荷载、时变静力、
    结果函数、并发组、边界弹簧/连接/线性约束/端偏心/
    隔震装置、初始力等）悬空丢弃并逐类计数警告。删除
    Load Contribution 伪造 `CASE{id}` 与组合 `#id` 兜底
    （`case_name` 改 `Option`，悬空不可达）；线性约束
    DOF 索引界检，越界丢弃计数、不再 panic。
  - `delete_material` 补查板引用：材料被板使用时与杆件
    一样拒绝删除，不再留下悬空板材料链接（导出时被
    MAT-AUTO-PLATE 静默替代）。
  - PSC 设计报告 partial 透传：新增 Notes 节，由
    provenance 表过滤 `status != Verified` 自动生成
    （JTG D60 系数与 `gamma_p2` unverified、§5.5 扭转/
    §5.3 偏压系数 partial、材料插值 partial），并补
    挠度口径与初始力设计说明；结果表新增 Detail 列，
    `extra_ng` 并入 Result（NG 行必说明原因）。
  - zup 转换 fixture 的 `rs[RS].*` 三行按 X4a 激励参与口径
    重生成（与旧版 golden 预期差 2.3e-3）；其余条目仍为旧版
    输出，1e-7 容差不变。
  - 计数对齐：README 中英补表格 119 种，partial 清单首行
    补命令 429 条/表格 119 种，注册表陈旧注释 312 改
    429；新增防漂移测试，README/partial 清单计数与注册表
    三元组（160/358/57）、命令数、表格数由代码派生断言。

## [0.15.0] - 2026-12-27

### EXT1 模型扩展名 .apm 与结果文件 .aps（partial）

- **模型文件扩展名统一为 `.apm`，不兼容旧扩展名**：打开/保存
  对话框与过滤器、命令行项目参数、自动保存
  （`<名>.autosave.apm` / `untitled.autosave.apm`）与崩溃恢复、
  开始页最近文件、Merge data file、双模型对比参考模型、AI、
  中英文界面、文档/手册、测试与安装包文件关联全部改 `.apm`；
  其他扩展名在各入口显式拒绝（不再按内容嗅探打开），保存时
  无扩展名自动补 `.apm`、其他扩展名拒绝写入。文件格式本身
  不变，旧文件改名为 `.apm` 即可打开。设置中旧扩展名的最近
  文件/上次项目记录会被清理，不再提供打开入口。
- **结果文件 `.aps`**（File ▸ 保存结果（.aps）/ 加载结果
  （.aps），命令面板与 AI `save_results`/`load_results` 预览
  确认同步）：当前分析结果（逐工况/组合、动力、移动荷载、
  施工阶段、索、弹簧/连接/刚性约束报告）与当前分析槽位
  （时程/非线性时程/谐响应/推覆/非线性/截面优化）写入模型旁
  同名 `.aps`，带 SHA-256 模型指纹（模型工程内容，显示设置
  不计）与求解器后端记录；加载仅在指纹匹配时套用，不匹配
  显式拒绝、绝不静默套用，加载后遵循通常过期规则（改模型
  即过期隐藏）。过期结果不保存，被排除的过期槽位在消息中
  具名并记录在文件 `not_stored`；非有限数值拒绝写入。
  partial：移动荷载面重求解基模型与设计验算结果不存入
  （文件中记录；设计验算由加载的分析结果重算，面并发重求解
  需重跑分析）。注册表 160/350/63→160/352/63（575），
  命令 420→422。
- **EXT1 落地前审计修复**（同轮）：模型有未保存修改时拒绝
  保存结果并提示先存 `.apm`（不再写出与磁盘模型指纹不匹配、
  永远加载不了的孤儿 `.aps`；指纹拒绝文案同步说明含名称/
  设计输入等非结果因素）；加载 `.aps` 先清除主分析、全部
  分析槽位与设计验算结果再装入，文件中未包含的既有当前
  结果具名提示，不再拼凑混合当前结果；当前设计验算结果在
  保存时具名记入 `not_stored`（`design_results`）；启动发现
  旧版崩溃恢复文件（`.autosave.saproject`）时给出改名提示
  （不自动打开）；`Option<f64>` 结果字段的非有限值保存前
  拒绝（不再静默变 `null`）；指纹剔除 `next_*` id 计数器
  （加删实体不再使 `.aps` 失效；指纹值随之变化，EXT1 未
  发布前保存的 `.aps` 需重存）；加载时校验结果向量节点/
  单元数与模型一致；保存结果入口加任务锁拒绝；合并源旧
  扩展名拒绝文案补改名提示；AI 批次内 `save/load_results`
  顺序被遵守（排在 `run_analysis` 后时延迟到后台分析完成
  执行，分析失败则明示未执行），预览预检模型路径/结果
  当前性/未保存模型/覆盖已有 `.aps`/`.aps` 缺失/本批改
  模型的影响。

### EXT2 MIDAS JSON 导出（partial）

- **MIDAS Civil JSON（DBG）导出**（File ▸ Export ▸ MIDAS JSON
  File，命令面板与 AI `export_midas_json` 自动摘要查询同步）：
  与 JSON 导入器相同的 14 个键（UNIT/NODE/ELEM/MATL/SECT/THIK/
  CONS/FRLS/STLD/BODF/CNLD/BMLD/PRES/LCOM-GEN）加 PJCF/STYP
  基本项，KN/M 单位（力/力矩/压力/弹性模量按 kN 换算，DEN 为
  重度 kN/m³、MASS 为质量密度 t/m³），字段形状按 Civil NX
  9.6.5 样例记录与 MIDAS 官方 API 手册（SECT VALUE 刚度记录
  STIFF、MATL 各向同性 P_TYPE 2、BMLD 的 D/P 数组等）。截面
  几何/偏心/翘曲、材料标准/牌号/强度/非导出剪切模量、边界
  弹簧/连接/线性约束/端偏心/节点局部轴/隔震装置/板边释放/
  指定支座位移、动力荷载、实体单元与既有未携带数据类
  （阶段/钢束/设计设置等）逐类计数警告，绝不静默丢失；
  半刚性端弹簧走 FRLS bVALUE 值（语义未校准，partial）。
  导入器同步学会读 SECT VALUE 与 MATL 的 MASS 质量密度
  （轻质材料密度精确往返）。**partial：仅经 Apus 重新导入
  往返验证（合成模型与合成 DBG 样例二次往返核心数据逐项
  一致），Civil NX 能否打开未验证**，对话框/AI 回答/文档
  均有标注。注册表 160/352/63 不变（Export 下拉项），
  命令 422→423。
- **EXT2 落地前审计修复**（同轮，MGT 导出同源问题一并修）：
  板单元编号改在成员编号之后续编（成员 id+1、板续编），
  JSON `ELEM`/`PRES` 与 MGT `*ELEMENT`/`*PRESSURE`/
  `*APUS-SURFACE-SPRING`/`*APUS-PLATE-RELEASE` 引用同步，
  成员与板 id 相同不再互相覆盖静默消失；截面 ASY/ASZ 按
  求解口径导出（剪切模式 Off→0、User→用户值、Auto→计算/
  估计值，全局剪切变形关→0），JSON `USE_SHEAR_DEFORM`
  按截面/模型实际值写（不再恒 true）；无可用材料链接的板
  合成 `MAT-AUTO-PLATE` 用求解默认值（E=200 GPa、ν=0.25、
  ρ=7850）并计数提示，不再静默借用材料库首项，成员材料/
  截面悬空链接同理合成并计数；名称清洗后重名（工况/组合/
  材料/截面，如 `DL,1` 与 `DL;1`）自动加后缀去重并计数，
  组合引用不存在工况（`#id`）计数警告；材料/截面未携带
  计数只算被引用项，实体面压力荷载单独计数；导入时
  MASS 缺失且 DEN 为小值（轻质材料重度可能被误读约
  100 倍）给出覆盖提示（partial）。Civil NX 实开仍未
  验证，partial 标注不变。
- **EXT2 交叉复核补强**（同轮）：MIDAS JSON 与 MGT 导出前
  扫描非有限数值，NaN/∞ 拒绝导出并具名报错（JSON 不再
  静默写 `null`，MGT 不再写非法数字；与 `.aps` 拒绝口径
  一致）；组合/时变静力引用不存在工况的项导出时剔除并
  计数警告，不再写 `#id` 坏引用进文件；手册 08 页拆分
  MGT/MCT/JSON 导入（9.6.5 样例校准）与 JSON 导出
  （Civil 实开未验证、partial）状态，写明 g=9.80665 与
  MASS 缺失时 DEN 小值阈值，补 AI `export_midas_json`
  不写文件说明。

### IFa 初始力几何刚度型（partial）

- **几何刚度初始力**（Loads ▸ Misc. ▸ Initial Forces ▸
  Initial Forces for Geometric Stiffness / Initial Forces
  Control Data，命令面板与 AI `set_initial_forces` 预览确认 +
  `query_initial_forces` 自动查询同步）：逐构件轴向初始力
  N0（拉 +）仅进入几何刚度 K_G(N0)——屈曲常数项（默认不随
  λ 缩放，可选可变项/忽略）、P-Delta 耦合（叠加
  N_total = N0 + N_组合(u) 迭代 / 固定 N0 / 忽略）、可选
  模态/反应谱应力刚化（默认关）。全局/P-Delta/屈曲/模态
  系数 GUI 可编辑带重置；覆盖率（已列/总构件、未列按 0、
  拉压计数、最大实际生效 N0）与生效路径报告，无生效路径
  显式警告；索条目在初拉力刚化已同路径计入时拒绝、未计入
  时警告放行；模式互斥，非当前表冻结保留不静默激活/删除
  （平衡本征应力模式 IFb）。Misc. Load Tables 子表
  Initial Forces Geometric Stiffness Table 真表化（构件/
  表 N0/实际生效 N0/拉压/模式，CSV 导出），表格 117→118。
  MGT 以 `*APUS-INITIAL-FORCE-GEOM/-ELEMENT/-CONTROL`
  真携带往返（含冻结表），JSON 导出计数警告未携带，合并
  真携带；id 注册表/删除级联/复制携带/分割同步。时程/
  移动荷载/施工阶段/材料非线性/谐响应不跟随应力刚化，
  结果面警告标注；特征值/屈曲结果表标注初始力口径。
  **partial：N0 未计入设计轴力/反力（对话框/设计报告/
  AI 均标注，真实预载须另行核对设计内力）；Civil NX 原生
  字段未核实；弯/扭/剪几何刚度与轴力沿构件变化未包含；
  板/实体初始应力不支持；初始力不是初始几何缺陷。**
  注册表 160/352/63→160/354/61（575），命令 423→425。

### IFb 初始力平衡型 + CS + Load Contribution（partial，折叠 0.15.0）

- **Initial Element Forces 平衡（本征应力）型**（Loads ▸
  Misc. ▸ Initial Forces，命令面板与 AI
  `set_initial_forces` 扩展 element/CS + 查询同步）：逐构件
  初始端力 f0（局部 12 分量单字段编辑、N/My/Mz 常值填充
  助手，符号基准锁定拉力杆 f = [−N, …, +N]），
  f = k·u + f0 与右端项 −Aᵀf0 成对出现，变形释放/重分布
  f0。单元平衡残差校验（力/力矩容差分别归一化、力矩引入
  特征长度，容差 GUI 可编辑带重置），不平衡 f0 默认拒绝
  并点名来源口径（无构件荷载本征端力，提取结果须先扣
  固端力）；铰释放端 f0 拒绝，索条件拒绝沿 IFa。全局基准
  状态在每个工况计一次、任意系数组合/包络/反力/设计只计
  一次（基准 + 工况增量）；P-Delta 轴力含基准一次、屈曲
  基准轴力为常数项、模态/反应谱基准应力刚化默认开
  （可关并警告），时程/移动/材料非线性/索非线性为增量
  并警告标注。设计报告标注含/不含初始力。
- **Equilibrium Element Nodal Forces**：−Aᵀf0 等效节点力
  只读导出表（全局系，表格窗口 + CSV），不自动施加；
  转节点荷载改变语义（维持型预载）须显式操作并警告。
- **Initial Element Forces (CS)**：带阶段名 f0 在指定
  施工阶段以增量施加（校验当时构件已激活未拆除，阶段
  改名/删除报错），新 Initial 来源类，Summation (CS) 与
  设计默认包含，后续阶段重分布/徐变松弛；无阶段名 f0
  不进阶段且运行时警告。CS 工况追加 Initial Force (CS)
  （Summation 序号不变，旧组合引用自动含新来源）。
- **Load Contribution for Non Linear Load Case**（Design ▸
  Common Parameter）：入口级 partial——逐工况贡献系数
  记录/校验/携带（项目文件 + MGT
  `*APUS-LOAD-CONTRIBUTION`），不应用于设计组合，
  不发明算法冒充。
- **同步面**：id 注册表 element 表 member 引用（IFa 已
  登记）、MGT `*APUS-INITIAL-FORCE-ELEMENT/-CONTROL`
  真携带往返（含平衡容差/平衡模态开关，冻结表不静默
  激活；阶段定义本身未携带时 CS 条目保留并警告、运行
  报错），JSON 导出计数警告，合并真携带；复制携带、
  删除级联、模式互斥冻结、构件分割不自动分配 f0 并
  警告重填。基准单测锁定静定释放三对照、超静定重分布
  手算、组合只计一次、不平衡/释放端拒绝、CS 与等效
  张拉轴力一致、符号基准、i-j 反转/拆分不变性、阶段
  未激活报错。**partial：Civil NX 原生语义未核实；板/
  实体初始应力、铰/纤维耦合未包含。** 注册表
  160/354/61→160/358/57（575），命令 425→429，
  表格 118→119。0.15.0 折叠 EXT1/EXT2/IFa/IFb，
  版本 0.14.0→0.15.0。

## [0.14.0] - 2026-12-27

### MVa 面车道影响面（partial）

- **面车道与选定通道**（Traffic Surface Lanes / Plate Elements
  for Influence Surface / Influ. Surfaces 占位转 partial）：
  板集面车道（走向/偏移/宽度/方向/轮载分布宽度，GUI 可
  编辑 + Reset）+ 选定响应通道（位移/反力/梁端内力/板形心
  Nx Ny Nxy Mx My Mxy Qx Qy，上限默认 200 GUI 可编辑、超限
  求解前拒绝），伴随法逐通道求影响面（释放/偏心/刚性连接
  转置经真实恢复算子探测，直接法逐点基准锁定）。包络仅
  选定通道，未选分量以可用性掩码贯穿组合/表格/CSV/AI，
  明确不可用、绝不填零；并发结果由临界布置真求解复算。
- **面工况荷载**：用户面荷载 q（N/m²）+ P 与车辆（轮距默认
  1.8 m GUI 可编辑，轮载经板形函数分配）；JTG 车道荷载仍
  走线车道（无宽度换算），线/面混布与面车道横向重叠拒绝。
  视口影响面云图 + 竖排图例、临界布置节点荷载；新表 3 张
  （面车道/影响面纵标/面车道包络，表格 109→112），命令
  412→414，注册表 160/337/76→160/340/73。
- **线车道影响表内存警告**：阈值默认 64 MiB（GUI 可编辑），
  超限计数警告、只警告不拒绝；荷载点间距警告阈值默认 2 m。
- **AI/MGT**：`surface_lane`/`surface_channels`/
  `user_surface_load` 预览确认，`query_results`
  `influence_surface` 自动查询（纵标范围/包络/不可用计数）；
  MGT 未携带面车道与通道并具名计数警告。
- partial：离散布载扫描、峰值纵标网格相关、分布宽度扩散
  约定、板形心符号（Mx>0 顶面受拉）、组合板形心不进板
  组合结果、面工况动画未做、Civil 原生字段未核实。

### MVb 车辆类 / 车道支承 / 按位置反力 / 优化入口（partial）

- **车辆类**（Vehicle Classes 占位转 partial）：多车型按
  条目系数（GUI 可编辑 + Reset）包络（控制车辆具名报告，
  追踪器复追控制车辆并发真值）或加权和（比例共同作用）
  组合进移动工况，线/面车道均可；面工况可用性掩码贯穿
  （未选分量不可用、绝不填零）。Civil 原生语义未核实。
- **车道支承 ×3 + 中间墩折减弯矩**（Lane Supports All
  Forces/Moments、Negative Moments、Reactions 与
  Reduction Moment at the Inner Pier 占位转 partial）：
  内支点支承宽度折减 f = clamp(1 − k·b/L, min, 1)，宽度/
  参考跨径（0 = 相邻车道单元均长）/系数 k（默认 0.5）/
  最小系数（默认 0.75）GUI 可编辑 + Reset，系数 partial、
  非核实规范值；三作用域分别折减负弯矩包络/全部端内力/
  支座反力包络，可仅报告不改包络；未选面分量跳过并计数
  警告。折减前后弯矩/反力对话框 + 表 + CSV，不可用显式
  标注（非零）。
- **按位置反力 ×3**（Reaction by Position Data / Table
  Local / Global 占位转 partial）：反力节点 + 车道定义
  （局部系随车道走向或用户角度，GUI 可编辑 + Reset），
  逐计算点单位下行荷载反力纵标局部（纵/横/竖）与全局
  Fx Fy Fz Mx My Mz 两表 + CSV；Civil 原生布局未核实。
- **移动荷载优化 ×2**（Line / Surface 占位转 partial，
  入口级）：既有临界布置搜索按加载车道数（工况 min..max）
  扫描选定分量/选定通道临界值与控制布置，不发明优化
  算法，Civil 原生优化语义未核实；面扫描未选分量不可用。
- 新表 5 张（车辆类/车道支承/按位置反力局部/全局/中间墩
  折减弯矩，表格 112→117），命令 414→420，注册表
  160/340/73→160/350/63（10 条占位转 partial；深核估算
  347/66 少算 3 条，落地以断言为准）。
- **AI/MGT**：`vehicle_class`/`lane_support`/
  `reaction_position` 预览确认，`query_moving_optimization`
  自动查询（加载车道数扫描，partial 标注随行）；模型摘要
  具名三类定义；MGT 未携带三类定义并具名计数警告。
  id 登记（车道支承/按位置反力节点）、删除级联、复制
  携带警告同步。

## [0.13.0] - 2026-12-26

### W1 廉价入口与结果面

- **推覆结果面 5 项**（Reactions/Forces/Stresses/Pushover
  Hinge Table 占位转 partial + Perform Pushover
  Analysis(Select)）：集中铰推覆运行时逐收敛步记录
  单元端内力（局部）、支座反力与铰状态（增广状态
  真值，屈服铰弯矩封顶骨架、与端弯矩相等、基底
  反力与基底剪力平衡，手算基准锁定），步滑杆 +
  表格 + 全步 CSV；应力为记录内力的边缘纤维估算
  （与结果梁应力表同公式，partial）；初始步为重力
  预载前并标注；纤维推覆不记录并明示。推覆（选定）
  仅在选定单元端部设铰（双弯曲轴、非线性骨架、
  不改存储设置，Civil 语义未核实 partial），后台
  任务运行、结果按 revision 过滤。
- **打印 3 项**（Print/Print Preview/Print Setup 占位
  转 partial）：计算书 HTML 写出并在浏览器打开打印/
  预览（Ctrl+P 输出纸质/PDF，无原生打印机 API
  partial）；打印设置纸张 A4/A3/Letter、边距
  5–50 mm、纵/横向（`@page` 规则，additive
  `landscape` 字段随项目存）。Print Meta Files 标注
  不做（无样本、语义未核实）。
- **Save Current Stage As**（占位转 partial）：所选
  施工阶段（阶段末）另存独立 `.apm`——未激活
  单元与未激活边界组支座/点/通用弹簧经删除级联
  裁剪、阶段表清空、当前模型不动，预览计数；
  partial：荷载工况/组合整体保留（不按阶段裁剪）、
  钢束/龄期不固化、板/实体保留。
- **设计/属性入口**：Section Manager（截面库+使用
  计数+A/Iy/Iz/J/高/宽+CSV+跳截面表；刚度系数/
  配筋/应力点未建模 partial）；Effective Width Scale
  Factor（逐组合截面系数默认 1.0 GUI 可编辑+Reset，
  乘最终 b_eff——输入或估算——用于组合设计）；
  Define Constraint Label Direction（逐线性约束
  标签+方向仅标注不影响求解，MGT 新增
  `*APUS-CONSTRAINT-LABEL` 携带、复制携带方向随
  轴置换变换、旧文件兼容；Civil 语义未核实）；
  Moment Magnifier(B1|Delta_b,B2|Delta_s)（AISC 360
  附录 8 风格 B1/B2 计算器，Cm/α/Pr/Pe1/Pstory/
  Pe,story/Mnt/Mlt GUI 可编辑+Reset，α·P/Pe≥1
  拒绝；二手来源、Pe 用户输入 partial；GB 50010
  Cm·ηns 已在混凝土验算内）；Scale Up Factor for
  Column（乘混凝土 ULS 设计弯矩双轴，模型默认
  1.0+逐杆覆盖，生效系数写入构件警告；轴力/剪力/
  正常使用不动；Civil 仅柱语义未核实 partial）。
- **Misc. Load Tables / Diagram / Inelastic Hinge
  Result Tables**（占位转 partial）：逐荷载类别记录
  计数表+CSV（初始力几何刚度子表属 IF 簇未含）；
  内力图定义/绘制（N/V/M 分量、幅值系数 GUI 可
  编辑+Reset、全部/选定范围，与内力图开关同一
  状态；无命名定义 partial）；非弹性铰最终状态表
  （θ/弯矩/状态/延性 θ/θy/耗散+CSV；事件时刻未
  存储、桁架/一般连接/变形子表未记录 partial）。
- **AI V2 面同步**：新增 `set_group_alpha`（逐结构组
  构件透明度，组须存在、alpha 0.1–1.0、clear 清除；
  仅构件 partial）、`set_isosurface`（启用/等值/
  清除等值回图例中点/透明度）、`named_plane`
  （命名平面定义/更新/删除，轴退化拒绝）——均预览
  确认、视图/项目视图状态不进撤销栈（标注）；
  `query_results` 新增 `spring_forces`/`link_forces`/
  `rigid_forces`（V2a/V2b 力表，自动运行只读，
  过期不查）；结果 digest 的 NG 与最高比值行逐行
  带 partial 标记。注册表 160/334/79，命令 409。

### GD 组阻尼

- **Group Damping 两式 + Modal Damping Ratio**（3 项
  占位转 partial）：逐结构组阻尼定义（属性 ▸ 阻尼，
  GUI 可编辑带默认值/Reset、一步撤销、组改名同一步
  迁移条目）——应变能比例（逐组 ζ 按振型应变能份额
  加权）与单元质量/刚度比例（逐组 α/β，
  C_g = α·M_g + β·K_g）；未分组单元与板/实体/弹簧/
  节点质量份额取基础值；同属多组的单元以第一个
  条目为准并警告（不重复计量），条目组不存在明确
  报错。振型阻尼比表（周期/频率/ζ+CSV，警告显示、
  过期隐藏）。
- **与统一 ζ/Rayleigh 互斥**（不叠加、不重复计量，
  结果摘要明示阻尼来源）：启用后反应谱 CQC 用逐
  振型 ζ（谱值不变、无阻尼修正 partial）、振型叠加
  时程逐振型 ζ、谐响应逐振型 ζ（零值钳制 1e-6 并
  明示）、直接/非线性时程用等效 Rayleigh 对锚定
  振型 1–2 的组阻尼 ζ1/ζ2（partial 近似）。
  基准：全组同 ζ 时逐振型精确等于该 ζ；β-only
  同值时 ζ_i = β·ω_i/2 精确；等效 Rayleigh 回代
  精确。partial：Civil 原生字段未核实；单元应变能
  由节点振型+端内力估算（释放/偏心近似），单元
  质量两端均分。AI 新增 `set_group_damping`
  （预览确认，模型摘要明示启用状态）；MGT 不携带
  组阻尼并计数警告。注册表 160/337/76，命令 412。

## [0.12.0] - 2026-12-26

### V2a 逐组透明 + 按组隐藏 + 弹簧/连接力表

- **逐组透明**（Transparency/Display partial 注记缩短）：
  Inspector 显示组新增按结构组构件透明度滑杆（全局构件
  alpha × 组 alpha、多组取最小、下限 0.1、无条目=1.0
  不存、Reset 清全部），每视口按组名存 settings 布局
  `SavedView.group_alphas`（additive，旧布局空表、旧版
  读新忽略）；解析函数单处共用 GPU 网格/软件渲染器，
  group_alphas 与组归属进 mesh_key；阶段 grey 吃逐组
  alpha，变形/高亮保持不透明（标注）。**单视口 alpha
  落盘修复**：布局键恒写（单视口也写 `multiview` 一叶
  一视口，settings 文件形态变化，旧版可读），滑杆松手
  即持久化。改名迁移、删组 prune、孤儿条目 Inspector
  明示可清；同名组跨项目继承明示。partial：结构组只含
  构件，板/实体维持全局 alpha；不做深度排序；透明
  构件仍可拾取（alpha=0 不引入）。
- **按组隐藏**（Hidden partial 注记缩短）：Inspector
  显示组每组「隐藏组/显示组」批量按钮（仅构件，板/
  实体不受影响，标注）。
- **弹簧/连接力表**（Result Tables 子条目 Elastic/
  General Link Result Table 变真）：点/通用弹簧
  （F=-K·u 作用于节点、节点轴）、弹性连接/一般连接
  弹簧三类与隔震装置（F=k·δ 连接局部轴、Fx>0 受拉，
  δ 复用 TH2a 运动学；隔震等效线性 partial）逐静力
  工况 + Add 组合恢复，表格窗口新增弹簧力/连接力
  两表（106→108）+ 结果 CSV 开关。全量身份登记表
  （含面/土生成弹簧、Rigid 与刚性楼板）+ release 路径正式校验：
  装配顺序漂移报错，绝不张冠李戴；报告行内含类/id/
  节点身份。失活分量精确报 0（残余 slack 力忽略）+
  状态列 active/released/partially released/mixed/
  bidirectional (partial)，未收敛工况带标记；土弹簧
  组合状态同修 mixed（原 `|=` 误标 released）。partial：
  包络/Abs/SRSS 组合清空留说明行；阶段/反应谱/移动/
  Rigid 约束力不含（Rigid 在 V2b）；面/土维持既有表；
  支座反力为总量、力表为分量勿相加。
- 注册表 160/316/97（573）计数不变（注记缩短）、命令
  392 不变、表格 108、测试 3165/0/10；版本不 bump（0.12.0 在 V2b
  折叠），[0.11.0] 及更早节不动。partial：Civil NX
  原生逐组透明/连接力表字段未核实；Windows/GPU/IME
  待真机验收。

### V2b 等值面 + Rigid 约束力表 + Named Plane（折叠 0.12.0）

- **实体等值面**（Contour Lines partial 注记更新，Probe
  设置区）：当前实体云图 11 个应力分量（含 von Mises/
  主应力，标量后平均 partial 与云图同口径）的单层
  marching tetrahedra 等值面。剖分对角线按全局节点序
  确定性规则（共享四边形面两侧一致，含 Hex–Wedge
  界面；水密性有基准锁定），Tet10 仅角点线性。等值
  GUI 可编辑（默认图例量程中点、自动/手动切换）、
  不透明度默认 0.6（0.1..=1.0）、三角面帽默认
  100,000（10,000..=1,000,000，超帽计数 + 明示截断，
  存 `PostVizSettings`，带 Reset）；全部设置（开关/
  分量/等值/透明/帽）进 mesh_key，进 GeomCache 网格
  非逐帧 overlay。跟随隐藏实体、无 Shrink、变形位置
  与实体同侧；实体不透明仅提示绝不自动改
  solid_alpha；包络/无实体结果/自定义场（差异/土）
  明示无等值面；不可拾取；竖排图例沿用。partial：
  节点平均场、Tet10 角点、非凸/翘曲实体剖分近似、
  自定义场不含。
- **Rigid 约束力表**（General Link/Rigid Link/Linear
  Constraints/Result Tables 注记更新）：刚性连接、
  一般连接 Rigid 型、刚性楼板与线性约束乘子逐静力
  工况 + Add 组合恢复，表格窗口新增 Rigid 约束力
  表（108→109）+ 结果 CSV。求解器由完整残差
  r=K·u−f 按直接约束行链式回代乘子（单链/链式/
  部分掩码/局部轴手算基准锁定），身份经 V2a 登记表
  + 线性约束表 release 路径正式校验，漂移报错绝不
  张冠李戴。力作用于从节点、全局轴（从节点局部轴
  旋转回全局；线性约束乘子为从节点坐标系、方程
  行内明示）；未耦合自由度显示 — 非 0；**主节点
  支座反力已包含约束力，勿与反力表相加**（表头/
  CSV 标题/求解日志三处警告）。partial：包络/Abs/
  SRSS 组合清空留说明行；阶段/反应谱/移动/模态/
  非线性/时程不含。
- **Named Plane 最小版**（todo→partial，Define UCS
  注记缩短）：Define UCS 对话框内命名 UCS 列表
  （保存当前 UCS/同名替换/激活/删除），存项目文件
  `ProjectViews.named_planes`（additive，旧文件可读、
  空表不写）；激活设项目 UCS + 相机转平面法向。
  partial：绘图仍为轴对齐工作平面（无任意平面
  绘图、无 UCS 网格）。
- **发版折叠**：Unreleased（V2a/V2b）折叠为
  [0.12.0] - 2026-12-26（合并时日期可能需调整），
  版本 0.11.0→0.12.0（Cargo.toml/lock 工作区包 +
  README 中英同步），[0.11.0] 及更早节不动。注册表
  160/317/96（573）、命令 392 不变、表格 109、测试
  3182/0/10。partial：Civil NX 原生等值面/
  约束力表/Named Plane 字段未核实；Windows/GPU/IME
  待真机验收。

## [0.11.0] - 2026-12-26

### TH2b 到达时间 / 谐响应相位 / 时程表 / Force Diagram（折叠 0.11.0）

- **到达时间**：动力节点荷载与时变静力荷载新增到达时间
  （s，默认 0，GUI 可编辑带 Reset、校验有限且 ≥0）：到达前
  **严格为零**（绝不取区间外 HOLD 值）、函数按到达时间
  平移 f(t−arrival)；仅时程参与，谐响应 summary 明示警告
  不参与。基准：HOLD 首值 1 的函数到达前响应恒零。
- **谐响应相位**：动力节点荷载新增相位（度，默认 0，GUI
  可编辑带 Reset），复因子 e^{iφ}、地面参考相位 0、正值
  荷载超前；幅值仍系数×分量、时间函数不参与（标注）。
  基准锁定符号约定：两等幅荷载 180° 精确抵消、+90° 单
  荷载低频响应滞后 −90°（超前）。
- **时程表**：表格窗口新增时变静力荷载表、结果函数表、
  并发结果组表（103→106 张）；动力节点荷载表加到达/相位
  列。AI `dynamic_nodal_load`/`time_varying_static_load`
  扩 arrival/phase_deg（预览确认）；MGT 扩展节尾加字段
  （旧文件缺字段默认 0，合并随克隆携带）。
- **Force Diagram**（占位转 partial）：结果函数对话框内
  已记录构件内力通道在主控通道峰值时刻的端值图（分量/
  主控可选、XZ 投影、竖排颜色图例）+ 逐端最小/最大包络；
  仅运行前定义通道被记录，沿杆分布未记录（partial 明示），
  不插值冒充。
- **发版折叠**：Unreleased（X3a/X3b/TH2a/TH2b）折叠为
  [0.11.0] - 2026-12-26（合并时日期可能需调整），版本
  0.10.0→0.11.0（Cargo.toml/lock workspace 包/README 中英
  同步）；[0.10.0]/[0.9.0] 节不动。
- 注册表 160/316/97（573）、命令 392、表格 106。partial：
  Civil NX 原生 arrival/phase/Force Diagram 字段未核实；
  Windows/GPU/IME/真实 AI provider 待真机验收。

### TH2a 内力/反力时程通道（Force 入口，运行期记录）

- **力通道**：结果函数新增构件端力（局部 N/Vy/Vz/T/My/Mz，
  i/j 端，与静力杆端力同符号约定）、支座反力（整体 Fx..Mz）
  与一般连接弹簧力（连接局部轴）三类通道，Force
  (Beam/Truss/General Link) 占位转 partial。**仅对运行前
  已定义的通道在运行期逐存储样本记录**（直接 Newmark /
  振型叠加 / 非线性三路径）；运行后新增或改指的通道显式
  提示「未在上次运行记录，请重跑」，绝不拿位移历史现算
  冒充。通道上限默认 200（时程设置 GUI 可编辑带 Reset，
  超限运行前拒绝并提示，不静默截断），内存估算警告阈值
  默认 64 MiB（同设置区）。
- **反力口径**：动力平衡定义 R = K·u + C·v + M·a_abs − f_ext
  （含阻尼力、支座惯性与地面等效项），写进 summary 与 CSV
  头；平动反力之和与基底剪力对账（地面激励 ΣR = 基底
  剪力 + 阻尼项；力激励再减外力直接平衡分量），基准测试
  锁定。静力公式 K·u − f 在动力下不完整，不再误用。
- **固端项真恢复**：时变静力工况的梁荷载等效分解随 pattern
  携带，构件通道逐样本扣除 f_eq(t)，跨中弯矩不再系统性
  偏小；斜坡保持末时刻与静力解一致（基准锁定）。非线性
  通道从求解器真内力状态记录（屈服铰端弯矩封顶于骨架、
  纤维合力进端力），拿不到的类别显式不可用：刚性一般
  连接约束力、非线性一般连接（连接不在非线性切线内）、
  板/实体内力时程（partial 明示）。
- **并发/CSV/AI/MGT**：并发组可混位移与力通道，同瞬时
  读值不拼峰值，CSV 逐行单位（力 N / 力矩 N·m）与不可用
  原因；AI `result_function` 扩 member_force/reaction/
  general_link_force（预览确认）；MGT `*APUS-RESULT-FUNCTION`
  扩 member/end 字段（旧文件缺字段默认 0），合并时构件/
  一般连接引用随偏移重映射。构件引用进 X3 id 登记表
  （改号/紧凑/合并/删除级联跟随，回归测试覆盖）。
- 注册表 160/315/98（573）、命令 392 不变。partial：Civil
  NX 原生 Force 字段未核实；非线性重力预载的梁荷载固端项
  未携带、支座阻尼 β 项为弹性刚度行近似；Windows/GPU/IME
  待真机验收。

### X3b 复制携带补齐 + Merge data file 独立入口（静默坑 4 收口）

- **复制携带全覆盖**：阵列/镜像/变换复制（M2 选择集与经典
  平移/旋转/镜像「同时复制支承、荷载与属性」，镜像新增该
  选项）按 id 引用登记逐类携带。此前仅支承/节点荷载/节点
  温度/单元均布·集中·弯矩荷载（及 M2 的板/实体压力、板温、
  面/土弹簧）跟随，动力节点荷载、质量、沉降、弹簧、连接、
  组、设计参数等静默不跟随且无提示。现按复制选项分工：
  边界（支承、点/通用弹簧、弹性/一般/隔震/刚性连接、线性
  约束、节点轴、边界组、土弹簧、间隙）、荷载（节点/杆件/
  动力荷载、温度、沉降、质量、体力、初拉力、温度/沉降组、
  索力调整）、属性（端部偏心、结构组、PSC、索定义、钢/
  混凝土/国际钢/木/连接/抗震/组合/SRC/疲劳/加劲肋/裂缝
  设计参数、冲切/支座参数、铰/纤维指定）。新记录取新 id、
  引用重映射到复制实体，时间函数/一般连接属性/设计截面
  引用共享；组类为复制实体加入原组。向量随变换（弯矩为
  赝矢量，通用弹簧矩阵正交变换精确，节点轴重导欧拉角，
  梯形/梯度/截面温度镜像变号）。
- **不携带必警告**：两端类（弹性/一般/隔震连接、间隙）与
  刚性连接、线性约束仅当全部引用节点同批复制时携带，
  否则逐类警告（不再把复制体静默系回原实体）；变截面组、
  预应力筋线形、车道、楼层归属为路径/标高派生，不携带并
  警告；对角弹簧/质量在一般旋转下按原值携带并警告，沉降/
  线性约束在一般旋转下不携带并警告，复制节点复用已有
  节点时不覆盖并警告。警告进 GUI 结果消息与 AI 阵列/镜像
  预览行；复制选项关掉的类别不携带也不警告（复选框明示）。
- **Merge data file 独立入口**：File 菜单 + 命令面板新命令，
  将 Apus 项目（.apm）或 Civil MGT/MCT/JSON 合并进
  当前模型。干运行预览列出新增计数与全部未携带块警告
  （阶段/预应力/设计设置/变截面组/实体计数，导入合并的
  未携带警告此前被 GUI 丢弃，现一并显示），勾选确认后
  一步撤销提交预览模型。AI 侧以既有 import_mgt 合并模式
  等价（预览确认，警告可见）。
- **标注修正**：partial 清单计数刷新（160/314/99）与复制/
  合并 partial 说明；Linear/Polar Array 注册表注记按 X3b
  全携带更新；AI 时程运行预览文案补时变静力荷载。
- 注册表 160/314/99（573，Merge data file 占位转 partial）、
  命令 392。partial：Merge 不缝合两模型重合节点、源文件
  未携带块不合并（计数警告）；复制的一般旋转近似见上；
  Windows/GPU/IME 待真机验收。


### X3a 改号/合并 id 引用登记全覆盖（静默坑 1–3 收口）

- **id 引用登记表**（`edit_model::id_refs`）：单处枚举全部持久化
  的节点 id 引用（34 类）与单元 id 引用（35 类）——连接/支座/
  节点与单元荷载、点/通用弹簧、弹性/刚性/一般连接、地震
  装置、线性约束、节点轴、端部偏心、土弹簧、梯形/温度/梯度/
  截面温度/梁弯矩荷载、沉降、节点质量、动力节点荷载、结果
  函数、结构/边界组、预应力筋、索与初拉力、车道与并发组、
  楼层归属、温度/沉降组、主梁线与预拱度、输出/控制节点、
  铰与间隙、变截面组及钢/混凝土/国际钢/木/连接/抗震/组合/
  SRC/疲劳/加劲肋/裂缝等设计参数。新增数据类须登记 + 全数据
  类回归测试同步，漏登记即测试失败。
- **改号/紧凑编号**（节点与单元）：全部登记引用跟随重指向。
  此前仅连接/支座/节点荷载/线性约束（节点）与均布/集中荷载/
  土弹簧（单元）跟随，其余静默指向继承旧号的实体且校验
  通过——四条改号命令的 done 标注自此名副其实（注记已更新）。
  基底剪力结果函数的哨兵节点号不重映射；GUI 改号同步清空
  选择与各视口隐藏/阶段样式集。
- **合并节点**：全部引用重指向存活节点，不再悬空。合并策略
  逐类登记：弹簧（点/通用）与节点质量、节点荷载叠加；支座/
  节点温度/沉降/节点轴/楼层归属/预拱度/冲切/支座参数存活者
  优先、无则继承；两端合并的弹性/一般连接、地震装置、间隙
  删除；刚性连接从节点去重、线性约束自引用删除；塌陷的
  单元/板/实体连同其引用（板温/面弹簧/平面荷载/板墙设计
  参数等）一并清理；重复单元的荷载类引用删除（不双计）、
  属性/设计/组引用转移到存活单元（存活者优先）。
- **删除级联补全**：删节点/单元同步清理全部登记引用（此前
  设计参数、组、预应力、铰、车道等残留悬空，改号复用 id 时
  会静默重新挂上）；哨兵输出/控制节点回落 0。
- **同类路径审计修复**：合并单元时共享节点带弹簧/动力荷载/
  质量等引用则拒绝（不再悬空），被合并单元的梯形/弯矩荷载
  重参数化、温度/设计/组引用转移，冲突温度/初拉力/索定义/
  内端连接行拒绝合并；分割单元时梯形荷载逐段裁剪、温度与
  设计参数复制到各段、id 列表展开、j 端连接/铰/偏心移到
  末段。导入合并（`merge_models`）未携带的数据块已有计数
  警告、表格 id 列不可编辑、AI 无改号 op，审计确认无静默
  错指（证据见功能对照表 §100）。
- 注册表 160/313/100（573）、命令 391 不变（四条改号 + 合并
  节点注记更新）。partial：输出/控制节点 `0` 为哨兵，改号到
  0 无法表示（起始号建议 ≥1）；复制属性携带（动力荷载/
  质量/沉降/弹簧跟随阵列/镜像/变换）为 X3b；Windows/GPU/
  IME 待真机验收（清单见功能对照表 §100）。

## [0.10.0] - 2026-12-26

### TH1b 时变静力荷载与结果函数（partial）

- **时变静力荷载**（Time Varying Static Loads，partial）：
  整个静力工况 × 系数 × 无量纲时间函数，经多 pattern 通道
  与地面激励、动力节点荷载叠加（直接/振型/非线性三路径）；
  入口在时程对话框（开关 + 编辑段，不新增命令）。**函数为
  从零初值出发的总荷载历程**，不是平衡静力态上的增量——
  首值非零突加、零荷载工况、工况支座强制位移不进入
  pattern、非线性重力预载同工况重复计量均运行警告；
  pattern 含节点荷载、梁荷载等效节点力、板/实体面荷载及
  工况自重（开启时），summary/CSV 明示口径。谐响应不参与
  并在 summary 明示。Civil NX 原生字段未核实。
- **结果函数 / 并发结果组**（Define Result Functions /
  Concurrent Result Groups，partial）：命名位移/速度/
  加速度（相对/绝对）/基底剪力通道（节点 + DX..RZ 方向）
  读最近一次时程运行，峰值/峰值时刻/曲线/CSV（峰值表 +
  并发表 + 宽表时程）；并发组在主控函数峰值时刻读全部
  成员（同一瞬时，不拼接各自峰值），与移动荷载并发组
  不同域。**内力/反力时程未存储，无此类通道**（标注
  partial）；转动绝对加速度 = 相对（地面转动未存储）。
  定义编辑 bump revision 使旧结果失效，应用后重跑。
- **AI**：`time_varying_static_load` / `result_function` /
  `concurrent_result_group` 预览确认（一步撤销、引用删除
  拒绝、未知字段拒绝）；模型摘要显形三类定义与时程开关。
- **MGT**：`*APUS-TIME-VARYING-STATIC`（工况按名）/
  `*APUS-RESULT-FUNCTION` / `*APUS-CONCURRENT-RESULT-GROUP`
  扩展节真携带真合并（重编号、节点 offset、工况映射、
  重名改名，未映射工况跳过计数警告）；`*APUS-DYNAMIC-NEXT`
  扩至五字段，TH1a 两字段旧文件兼容导入；未知工况名硬
  错误不静默建工况。时程设置块仍不由 MGT 携带并警告。
- 注册表 160/313/100（573）、命令 391、表格 103。多点
  激励（761）后置、列车荷载（764）待铁路边界确认，注记
  明示不假装。
- partial：见上；Windows/GPU/IME/真实 AI provider 待真机
  验收（清单见功能对照表 §99）。

### TH1a 动力荷载入口（时间函数库 + 动力节点荷载，partial）

- **时间函数库**：内嵌点列（随工程保存，不依赖外部文件），
  每函数带单位字段（无量纲=荷载比例 / g / m/s²=地面加速度，
  采样时换算，拒绝无量纲作地面、加速度函数作荷载比例，防
  单位双重计量）与区间外字段（默认取零 / 保持端值，预览
  曲线显形尾部）；点列时刻严格递增硬校验，不静默排序；
  地面记录可导入函数库保留非均匀原始点列（解析警告：假设
  dt、跳过行、首时刻平移、非均匀间距），旧 record_path
  兼容保留且单位显式可选。
- **动力节点荷载**（Dynamic Nodal Loads，partial）：节点+
  无量纲函数+系数+六分量幅值（全局轴）+启用开关；多荷载
  多函数与地面激励可同时叠加（求解器多 pattern 激励，
  direct/modal/nonlinear 三路径求和；非线性时程从节点力
  改 Cᵀp 传递，修静默截断丢失，约束行不进切线/质量仍
  partial 并警告）；真表格（时程函数表+动力节点荷载表）。
  无 arrival/phase 字段（相位靠函数本身），Civil NX 原生
  字段布局未核实，板/实体节点未充分验证——均标注 partial。
- **时程对话框**：地面/动力双开关、地面来源（合成/函数库/
  文件）、质量来源摘要、小质量警告阈值与函数 dt 警告比
  GUI 可编辑（默认 1 kg / 2.0，带 Reset）、Rayleigh α/β
  只读显示（锚定振型 1–2，改 ζ）；结果 summary 明示激励
  构成、零初值、静力工况不参与、不进荷载组合、不在施工
  阶段内运行、Force 激励下绝对=相对与基底剪力口径，CSV
  头同步。定义编辑 bump revision，旧结果失效。
- **谐响应**：激励可选地面幅值 / 动力节点荷载幅值 / 两者
  同相（partial）；稳态幅值扫频，时间函数不参与，对话框/
  summary/CSV 明示。
- **AI**：`time_function` / `dynamic_nodal_load` 预览确认
  （一步撤销、引用删除拒绝、未知字段拒绝），
  `run_analysis kind=time_history` 自动运行已保存设置；
  模型摘要显形函数/动力荷载/时程设置。
- **MGT**：`*APUS-TIME-FUNCTION` / `-POINT` /
  `*APUS-DYNAMIC-NODAL-LOAD` / `*APUS-DYNAMIC-NEXT` 扩展节
  真携带真合并（id 重编号、节点 offset、重名改名、引用
  remap，校验失败整块保留+警告）；时程设置块仍不由 MGT
  携带并警告；Civil 原生动力节未校准不猜测。
- 注册表 160/310/103（573）、命令 390、表格 103。
- partial：见上；Windows/GPU/IME/真实 AI provider 待真机
  验收（清单见功能对照表 §98）。

### P3b 浮动窗口联动与持久化（Window 面板）

- **Next / Previous 真做**：Next 并入既有 Next Viewport
  循环并扩域到树内叶子+浮动窗口（一个 Next 命令，不重复），
  Previous 为同族新命令反向循环；目标在浮动窗口时
  Focus 抬升。Tile Horizontally / Vertically 降级映射
  partial 到树内平铺（双视口左右 / Split Down 上下），
  真 OS 窗口平铺不做；Cascade 保留 todo 不做（OS 窗口
  管理取代 MDI 层叠，egui 无显示器枚举无法钳制偏移）。
- **联动含浮动**：相机联动、图例联动（并集色标）、结果
  消失回退的遍历域从分裂树叶子扩到树内+浮动
  （`all_view_indices`）；浮动视口所选结果被重算消除时
  回退活动选择，不静默空白（回归测试覆盖）。单树叶+
  浮动窗口时联动同样生效。
- **布局持久化含浮动**：设置文件新增 additive
  `floating_views` 键（每窗口位置/尺寸/活动标记，视口
  状态存既有 `multiview` 键的 views，`multiview` 语义
  不变），开机自动重开浮动窗口并恢复活动窗口；每窗口
  离屏救援（G4 启发式，拔副屏后移回+提示）；保存数超
  GUI 可编辑上限 `max_viewports` 时截断+提示，不静默
  丢；旧设置无此键行为不变，无浮动窗口时不写键；非法
  数据拒绝恢复+提示，不猜测。Reset Layout 同时关闭
  全部浮动窗口。
- partial：对话框/命令面板/表格仍在主窗口打开；
  quick-edit/boundary 弹窗浮动内禁用+提示；immediate
  重绘与主窗口耦合；主窗口最小化时子窗口行为、跨屏
  DPI、IME、glow 子窗口、多窗口 orbit 帧率待 Windows
  真机实测（清单已补）；Civil NX MDI 语义未核实。
- 注册表 157/308/108 → 159/310/104（573），命令
  387 → 388。

### P3a 浮动窗口宿主骨架（Window 面板）

- **New Window / Close / Close All 真做**：复制活动视口
  （相机/显示/结果选择）到独立 OS 窗口（egui immediate
  子视口）并激活；浮动与树内视口共用 GUI 可编辑上限
  （视图选项默认 8），达上限拒绝+提示。Close 只关活动
  浮动窗口（树内仍用 Close Viewport），Close All 关全部
  浮动窗口，活动回退树内第一视口；OS 关闭（标题栏 × /
  Alt+F4）同路回收（GPU evict）。子窗口原生边框
  （partial：与主窗口自绘标题栏外观不一致），只含视口+
  竖排图例；标题中英随 UI 语言。旧 Window 8 条
  「not planned（2026-12-21）」注记作废改写；Next/
  Previous/Tile/Cascade 注记写明 P3b 处置（状态未变）。
- **守卫**：快捷键与 Ctrl+K/Ctrl+Shift+S 在浮动窗口聚焦
  时可用（防同帧双触发）；首击激活拾取抑制在子回调内
  消费（含跨窗口释放）；quick-edit/boundary 弹窗浮动内
  禁用+提示（partial）；Exit/Fullscreen/Close 等根窗口
  命令一律发 ROOT，不关错窗口；截图（含 AI 附件与
  Capture 作业）按活动视口所在窗口截整窗+裁剪，绝不
  静默错图；render id 单调永不复用，回收索引不读旧
  GPU 目标。非活动浮动视口降质与树内一致。
- partial：相机/图例联动、结果消失回退、Next/Previous
  循环、布局保存/恢复含浮动窗口、Reset Layout 关浮动
  均 P3b；对话框/命令面板/表格仍在主窗口打开；重绘与
  主窗口耦合（浮动 orbit 连带主 UI 重绘）；主窗口最小化
  时子窗口行为、跨屏 DPI、IME、glow 子窗口待 Windows
  真机实测；Civil NX MDI 语义未核实。
- 注册表 154/308/111 → 157/308/108（573），命令
  384 → 387。

## [0.9.0] - 2026-12-25

### V1a 显示/选择/组（Shrink / Select Volume / Change Group）

- **Shrink（收缩，partial）**：构件、板、实体向形心/中心线
  收缩，选择高亮同系数；系数默认 0.85、Inspector 显示组
  0.5–1.0 可调带 Reset，每视口独立并随布局保存；每端内缩
  钳制 ≤40% 构件长度防短构件塌陷；变形形状、内力图、
  荷载箭头与拾取中心线不收缩。partial：云图颜色仍按原
  节点值但位置移动，节点标记/支座符号不收缩，自由边按
  段收缩。
- **Select Volume（体积选择）**：轴对齐盒选择，min/max 各
  一个 x,y,z 单框（min>max 逐轴自动交换并回填），
  window/crossing 开关默认 crossing，容差可调带 Reset；
  隐藏/类型过滤/剖切过滤与框选共用同一过滤路径，替换/
  添加/移除与既有选择一致。
- **Change Boundary/Load Group（修改边界/荷载组）**：在既有
  组对话框内批量把选中节点/勾选荷载工况移入目标组，
  应用前预览引用受影响组的施工阶段与移动后各组计数；
  默认独占移动（先移出所有同类组），仅添加为显式选项；
  对话框 Apply 整批一步撤销。AI 新增 `change_group`
  （预览确认/一步撤销，预览含阶段引用与计数）；
  Shrink/Transparency/Select Volume 不进 AI 指令面。
- 注册表 149/280/144 → 152/281/140（573），命令
  363 → 365。Transparency 为 V1b，未做。

### V1b 透明（Transparency）

- **Transparency（透明，partial）**：Inspector 显示组新增构件/
  板/实体三类全局透明度滑杆（默认 1.0，0.1–1.0 可调带
  Reset），每视口独立并随布局保存/工作区预设（旧布局 serde
  默认为不透明）。透明度 1.0 走原不透明路径（逐字节不变）；
  <1 的类别进入新的透明批：单面发射（板/实体面不再发反面
  孪生）、不剔除、按朝向面光照，在全部不透明几何（含剖切
  封口）之后以混合开/深度测试开/深度写关绘制；wgpu 新增
  透明管线，glow 同口径（blend + depth_mask(false)）。
- 静默出错防法：①不排序——缓存与相机无关，重叠透明面
  可能叠加顺序错误，明示 partial；②双面自混合——透明批
  单面，单板 alpha 0.5 正反面一致；③SSAO/边缘/封口——
  透明批不进预通道与封口；④拾取——透明仍可拾取（可见即
  可选），不做穿透开关。
- partial：按组透明未做（延后，须另拍板）；变形形状保持
  不透明；选择高亮不透明；软件渲染器只把构件线变淡
  （板/实体本就不画）。Transparency 不进 AI 指令面。
- 注册表 152/281/140 → 152/282/139（573），命令 365 不变
  （透明入口复用 Display，打开 Inspector 显示组）。

### X2 可信度收口 + 便宜入口（Credibility close-out + cheap entries）

- **静默出错修复**：
  - 反应谱组合：板（8 个内力分量，形心+各节点）与实体应力/应变
    现按与位移相同的 SRSS/CQC 规则跨振型组合，von Mises/主应力由
    组合后（绝对值）分量重算（偏保守口径，partial）；此前停留在
    第一振型且无警告。
  - 分析轮结果过期校验+分槽：时程/非线性时程/谐响应/pushover/
    非线性/截面优化各自一槽并带模型 revision；改模型后旧曲线隐藏、
    对话框双语提示「结果已过期」，CSV/报告导出、截面优化建议应用、
    动画均拒绝过期结果；跑时程不再覆盖 pushover。
  - Pushover 读取非线性对话框的铰指定（选定构件模式：骨架 My/θy/θu
    + 单铰 My 覆盖，Pushover 对话框开关默认开）；关闭开关、纤维
    pushover、铰接端/重复/找不到构件均给出明确警告。残余比与滞回
    pushover 不读（partial）。
  - 能力谱系数 Γ·φ_roof / α 由硬编码改为 GUI 可编辑（默认 1.3 / 0.8，
    ATC-40 典型值 partial，带 Reset），在对话框、摘要与 CSV 表头显示。
  - Rayleigh 阻尼锚定失败（无振型/特征值失败）明确警告「零阻尼」，
    单振型也警告；线性直接积分与非线性时程均覆盖，摘要与 CSV 表头可见。
  - 体外孔道（μ/κ 表 ≥5 行）在钢束特性界面与施工阶段警告中明示「按
    体内束计算」（粘结 μ、σcon 限值 0.75、无转向块，partial）。
  - 材料对话框删除从未被求解器读取的「时间依存材料」占位标志；旧
    项目仍可读入但不再保存。
- **MGT 导出**：`*PRESSURE` 板面压力按导入同格式写出，往返测试；
  `LZ` 局部方向写法未经 Civil 样本核实（partial）。X2 新增的
  并发组、徐变系数覆盖与 pushover 增量函数无 MGT 记录，导出/
  合并时逐类计数警告，不静默丢失。
- **便宜入口（19 条新命令，Ribbon + 命令面板）**：梁详细分析、单元
  详细结果、反应谱节点结果（逐振型带符号+组合全绝对值，标注）、
  桥梁主梁图、时程文本、纤维截面结果、Pushover 变形/铰特性表/
  文本/增量函数、分析主控数据总览、通用设计表、设计截面、批量
  设计（逐模块保留 partial、无总体「通过」结论）、修改钢束线形
  （批量变换，语义未核实）、施工阶段徐变系数（按结构组覆盖）、
  并发反力/节点力组（仅移动荷载，重追临界布置、不拼包络分量）、
  重绘。非弹性控制数据/弯矩-曲率曲线归位到既有对话框。AI
  `run_analysis` 新增 `pushover`（不改模型，自动运行）。
- **注册表标注**：Apps 7 条映射到已有对应物（partial），Apps 2 条
  （Convert Meta Files / Plug-in）与 Design 美式 3 条（R / RC 强度
  折减 / Special Provision 2.35.2(e)）标不做；水化热/铁路/Rating
  维持不做。
- 注册表 152/282/139 → 154/308/111（573），命令 365 → 384。

### GUI 修复（yan 提供的补丁）

- 激活非活动视口的首击不再顺带拾取；关闭视口时回收其 GPU 目标
  （wgpu + glow）；分屏与对话框尺寸/位置钳制。

## [0.8.0] - 2026-12-24

### U4c2 多视口交互（P2：结果对比 / 相机联动 / 布局保存 / 自由拆分）

- **每视口独立结果选择（结果对比）**：每个视口可显示不同
  工况/组合/模态/施工阶段（如左位移云图、右变形+内力），
  Inspector 结果选择器与显示控制作用于活动视口（多视口时
  显示「视口 n/m（活动）」提示与联动开关）。活动视口的
  选择即工程当前结果，状态栏/表格/截图/AI 读到的始终是
  活动视口结果；结果过期时所有视口一并隐藏（不会一个
  当前一个过期静默并存）；某视口所选结果在重算后消失时
  自动回退到活动视口的选择。阶段滑杆只在活动视口，
  两视口可各显示一个施工阶段步。
- **图例联动（默认开）**：显示同一物理量（位移幅值/板云图/
  实体云图同一分量）的视口共享并集色标范围，竖排图例各
  视口一份；用户锁定的手动范围仍优先。工具栏/视图选项/
  Inspector 可关。PP4a 对比云图与 B1a 土压力云图仍跟随
  活动视口结果（partial，同 U4c1）。
- **相机联动（默认关）**：开启后非活动视口跟随活动相机
  （轨道/平移/缩放/标准视图/Fit/命名视图召回一并跟随），
  工具栏/视图选项/Inspector 开关。命名视图（视点预设）
  沿用既有功能，保存/召回作用于活动视口。
- **自由拆分**：向右/向下拆分活动视口、关闭视口、下一
  视口命令（命令面板）；新视口复制活动视口相机/显示/
  结果并成为活动视口。视口上限 GUI 可调（视图选项，
  默认 8，范围 1–8）。1/2/4 预设保留，自由布局时预设
  按钮不高亮。
- **布局保存/恢复**：多视口布局（拆分树+分隔比例+每视口
  相机/显示模式/结果选择）存入设置文件 `multiview` 键
  （additive，旧设置文件照常加载为单视口），启动恢复；
  回到单视口后该键清除。隐藏集与剖切不持久化（实体编号
  属单个工程，避免误隐下一工程）。恢复的相机属上一工程，
  打开新模型只 refit 活动视口（partial）。
- **工作区预设**：建模/分析/设计/结果四条命令，一键设定
  模块+面板+停靠布局+视口布局+结果模式（结果预设为双
  视口位移|变形+相机/图例联动）。应用预设覆盖当前布局。
  **行为变化**：重置布局（Reset Layout）同时回到单视口。
- 种子视口改紧凑框选（frame_tight），修 U4c1 顶/前视图
  模型偏小偏置。
- 注册表 149/280/144（573，新增十条 extra）、命令 363、
  表格 101。
- partial：浮动窗口/独立窗口/多显示器/多文档延后另立项
  （P3）；对比/土压力云图跟随活动结果；恢复相机不随
  模型自动 refit 非活动视口。

### U4c1 多视口地基（P1：1/2/4 预设布局）

- **单主窗口多视口**：视图工具栏 / 命令面板 / Ribbon View 页
  新增单视口 / 双视口 / 四视口预设布局（双视口左右并排、
  四视口 2×2，分隔条可拖）。每视口独立相机与显示状态
  （结果模式、隐藏集、剖切、板/实体显示），初始方向
  等轴测 | 顶 / 前 | 右；模型与选择集全局共享、各视口
  同步高亮。绘制/拾取/框选/相机手势只在活动视口（强调色
  边框），点击其他视口即激活（该次点击不拾取）；命令、
  工具栏、阶段滑杆、截图作用于活动视口。每视口保留左下
  三轴与竖排图例，视口内无标题/计数。
- **渲染资源按视口键控**：wgpu 共享 Device/Queue/管线，
  离屏目标、uniform/顶点缓冲、网格上传按 view id 分键；
  glow 每视口一份 FBO 程序集；几何缓存改键控多条目，
  不同显示模式的视口不再每帧互相重建。非活动视口默认
  降质（无 MSAA/SSAO，偏好设置›视图可关，默认开）。
- 注册表 139/280/144（563，新增三条 extra）、命令 353、
  表格 101。
- partial：每视口结果对比、相机联动、布局保存/恢复属
  U4c2；自由拆分超出预设属 U4c2；浮动窗口/多显示器
  延后另立项；布局不持久化（重启回单视口）。

### U4b 上下文 Inspector（对象驱动）+ Display/Project 并入

- **Inspector 改对象上下文驱动**：第一层永远是所选对象
  （节点/构件/板/实体/多选），无选择时为工程概要，
  不再被工作模块门控；模块只决定第二层工作组默认展开
  （截面构建/荷载工况/分析/显示）。属性按组折叠
  （几何/赋予/自定义值/杆端释放/偏心/荷载/结果等）。
- **构件赋予下拉为主路径**：材料/截面库下拉即时赋予
  （同对话框校验、一步撤销），可解除关联回自定义值；
  E/G/A/Iy/Iz/J 数值暂存降为「自定义值」组，应用会解除
  库关联并明示。节点坐标单框 `x, y, z`/支承/局部轴
  摘要+深链/节点荷载；板厚度/材料/类型暂存+边释放
  摘要+深链/网格深链/压力荷载；实体材料/积分下拉
  即时编辑（原只读）+网格/面压力深链。多选批量面板
  不变，删重复的「赋予截面」快捷按钮。
- **暂存缓冲 revision 戳（硬门槛）**：构件与板暂存缓冲
  带模型 revision + 读取快照。表格/AI/撤销在别处改了
  同一对象时：缓冲未脏自动刷新；缓冲已脏且对象被改
  → 冲突警告、Apply 阻断，须 Reset/Revert 重载，绝不
  静默覆盖新值；无关编辑不阻断。单测覆盖三路。
- **Display / Display Option / Project Information /
  Project Status 四项 todo→partial**：Display 设置只住
  Inspector 显示组（结果选择/视图模式/变形放大/局部轴
  /网格/节点+单元标签/板+实体显示云图自由边/内力图），
  Display Option 为偏好设置›视图（组内链接，不重复）；
  工程信息/状态为无选择概要同一本体（有选择时第二层
  工程组），名称+描述可编辑并随项目文件保存（additive
  字段，旧文件回退文件名），改名标脏但不使结果失效。
  新增命令 Display / Project Information（Ribbon+
  命令面板，深链展开对应组）。
- **行为变化**：Inspector 的 Add 节点/构件表单移除
  （建模走绘制模式与 Create Nodes/Elements 对话框）；
  荷载编辑随对象走，不再要求切到荷载模块；结果组随
  构件走。自动保存包含工程信息，改名也会自动保存。
- 注册表 **136/280/144（560）**、命令 350、表格 101。
- partial：偏心/节点局部轴/板边释放/网格为摘要+深链
  对话框（非组内全编辑）；Display/Project 的 Civil NX
  对话框字段未核实（公司/工程师/日期等未建模）；
  Windows/GPU/HiDPI/IME/鼠标真机未验证。

### U4a 布局与面板优化 + V1 XS 搭车

- **默认面板尺寸像素分档**：1200px 档左 220 / 右 300 /
  底 180（中央保 ~680），宽屏档 240 / 320 / 200；只对新装
  与「重置布局」生效，已保存的用户布局原样恢复、绝不
  强行重置。重开的面板按同档尺寸回来。
- **左侧模型浏览器**：工程名为树根（只读，编辑入口在
  U4b），概况按模型 / 特性 / 荷载 / 结果分组（新增荷载
  组合计数、分析状态行），顶部类别搜索按类别、材料、
  截面、组名过滤（中英 + 拼音首字母）；仍只显计数与
  类别，不列逐节点/逐构件，右键开中央表格不变。
- **底部输出区重组为过滤视图**：消息（级别芯片）/ 分析
  日志（同一消息流的信息级切片）/ 诊断（模型检查快照，
  点行选中）/ 历史 / 表格快捷入口（开中央表格，不嵌第二
  份表格）/ AI 记录（AI 面板历史只读视图）；后台任务
  运行时出现进度页签（与状态栏同一取消）。宽度仍只跟
  中央列，不横跨左右栏。
- **全局命令搜索**：`Ctrl+K` 别名（保留 `Ctrl+Shift+P`）
  + 标题栏「搜索命令…」入口（窄窗只显图标），打开同一
  命令面板。Ribbon 治理规则成文：新命令先进面板/右键，
  Ribbon 只加流程级入口，维持 3 行小按钮。
- **V1 XS 搭车**：隐藏所选 / 隐藏其他进 Ribbon Display
  组 + 命令面板，状态栏已隐藏计数（点击全部显示）；
  Hidden 注册表 todo→partial（无按组隐藏），Select
  Intersect todo→partial（右向左拖拽 crossing 规则，
  无独立武装模式），RSI 两条补 deferred 注记。修既有
  不一致：显示选项关掉的板不再可拾取（与实体同规则）。
- 注册表 **136/276/148（560）**、命令 348、表格 101。
- partial：多视口分屏（U4c）、上下文 Inspector（U4b）、
  多文档（另立项）不在本轮；效果图大按钮/浅色视口/
  彩虹默认/视口内标题不照搬。Windows/GPU/IME 真机
  未验证。

### X1b MGT 边界携带第二批 + merge 真合并 + AI import/export_mgt

- 线性约束、板端释放+板类型（薄/厚）、强迫位移、梁端
  偏心、隔震/阻尼装置以 *APUS-* 扩展段无损往返（自创
  格式标注、非 Civil 方言；畸形记录硬错误带行号；
  KN/MM 单位缩放含约束系数混合量纲、装置 c_damp
  F/L^α、rot_factor L²）。半刚性杆端弹簧改走真实
  FRAME-RLS 两行记录值（bVALUE=YES + 转动值）导出，
  导入标旗正值读为弹簧刚度——**partial：样例值全零、
  值语义未校准**，导入导出均警告标注；负值降级铰、
  未标旗值忽略、平动/翘曲释放警告忽略。JSON FRLS 的
  bVALUE/VALUE_I/VALUE_J 不再静默丢弃（此前硬编码
  NO/零），转录进同一导入路径。
- 模型合并源边界真合并：节点/单元/板引用与定义编号
  重编号、一般连接属性引用跟随、同名定义改 -IMP 后缀、
  单向控制目标为默认时采用源、计数器跟随；合并后整体
  校验，失败保留目标边界并警告（不半合并）。仍未携带
  类（阶段/预应力/设计设置/未携带荷载类、锥形组、实体）
  逐类计数警告不变。
- AI 新增 `import_mgt`（文本导入，默认 merge、replace
  显式，预览含计数+覆盖/警告，确认后一步撤销，不收
  路径）与 `export_mgt`（自动运行查询，只回段/记录
  计数、字节数与未携带警告，不回文本、不写文件）。
- partial：FRAME-RLS 值语义未校准（需带半刚性值的
  Civil 实样）；Civil 打开含 *APUS-* 扩展段文件行为
  未验证；真实 Civil 弹簧/连接/约束段无样本、覆盖
  警告跳过不猜；名称含逗号/分号导出清洗为下划线。

### X1a MGT 边界携带止损 + T2 系数规范页核实

- MGT/MCT 导出不再静默丢数据：点/面/土弹簧、一般弹簧、
  弹性/刚性/一般连接（含属性层）、节点局部轴、单向迭代
  控制以 *APUS-* 扩展段无损往返（明确标注自创格式、非
  Civil 方言；真实 Civil 弹簧/连接段无样本校准，导入时
  覆盖警告跳过、绝不猜测段名）。未携带类（线性约束、
  端偏心、隔震装置、板端释放、厚板、强迫位移、半刚性
  弹簧值、阶段/预应力/设计设置等）导出逐类计数警告；
  MCT 命令壳执行前列明将丢失数据并需勾选确认（原先警告
  被丢弃、边界数据被静默销毁）；模型合并时源边界未合并
  明示警告（真合并 X1b）。扩展段畸形记录硬错误带行号；
  KN/MM 单位缩放（刚度 F/L、转动 F·L、ks F/L³、m F/L⁴）。
- T2 系数用 yan 提供的规范页逐条核实（GB 50010 §6.4–
  §6.6 书页 64–80、GB 50017 §6.1.4/§6.1.5 书页 38–39），
  核过的摘 partial 改 verified 并修正四处：拉扭混凝土项
  改 (0.35ft−0.2N/A)Wt 且 N≤1.75ftA（原式少乘约 2.9 倍
  折减）；集中荷载/框架柱剪扭 βt 分母改 0.2(λ+1) 且
  剪力轴力项进 (1.5−βt) 括号（§6.4.8-5/§6.4.14/§6.4.17）；
  冲切 βs 按条文钳 2–4、截面限制改 1.2ftηumh0、配箍
  混凝土项去 βh 并补 0.25σpc,m 项（σpc,m 新增输入）、
  去掉自创的配箍承载力下限；钢腹板局压 lz 默认改条文
  推荐立方根式 3.25∛((IR+If)/tw)（IR/If 输入，If 默认
  b·tf³/12，简化式可选）、折算应力 σ 按上翼缘受载符号
  （正弯矩上边缘受压与 σc 同号 β1=1.1）。局压 α 按
  §6.2.16 口径 C50/C80 两端插值（该页未提供，仍 partial）。
- partial：Civil 打开含 *APUS-* 扩展段文件的行为未验证；
  名称含逗号/分号导出清洗为下划线；钢弹性扭转与 α/β 表、
  T/I 翼缘扭矩分担、冲切不平衡弯矩（附录 F）仍 partial。
  注册表 135/274/150、命令 346、表格 101 不变。


### 结构工具箱 T2 扭转/冲切/局压（含弯剪扭复合）

- 工具箱 11 行全点亮：新增扭转、冲切、局压三行，复合行含
  弯剪扭。RC（GB 50010）：纯扭 §6.4.4 + 剪扭相关 βt §6.4.8
  （混凝土项按 βt/(1.5−βt) 折减、钢项不折减）+ 箍筋叠加
  分配 §6.4.13 + 轴压增益 §6.4.7（0.07·N·Wt/A，N 上限
  0.3fcA）/轴拉折减 §6.4.11，设计模块同步受益；冲切复用
  板冲切 §6.5 形式（中/边/角柱、配箍混凝土项修正为
  0.5·βh·ft·η·um·h0 且不低于无箍承载力）；局压 §6.6.1
  截面限制 1.35βcβl fc Aln + §6.6.3 间接钢筋
  0.9(βcβl fc+2αρvβcor fy)Aln。钢（GB 50017）：弹性扭转
  剪应力（闭口 Bredt / 开口 St Venant / 实心矩形 αβ 表，
  τ≤k·fv）、弯剪扭 von Mises 折算应力、腹板局压 §6.1.4
  σc=ψF/(tw·lz)（lz 简化式）+ §6.1.5 折算应力；钢冲切
  不适用明示。全部新系数 GUI 可编辑、带重置与 partial
  验证状态（二手来源，待规范页核实，见 partial 清单）。
- AI `toolbox_check` 扩展扭矩/冲切/局压字段（自动运行
  查询不变）。注册表 135/274/150、命令 346、表格 101
  不变（工具箱仍 partial）。手算基准：箱形 Bredt τ、工字
  St Venant J/τ、圆管 J/τ、腹板 σc=390.625 MPa、剪扭 βt
  与箍筋分配、轴压增益/轴拉折减、冲切配箍承载力、局压
  βl/βcor/截面限制对照。
- partial：钢约束扭转未建模；RC T/I 扭转仅腹板矩形
  （翼缘扭矩未分担，偏保守）；圆形截面扭转未验算（警告）；
  冲切不平衡弯矩仅经可编辑系数（默认 0 不建模并警告，
  附录 F 等效集中反力未实现）；局压 ρv 直接输入（方格网/
  螺旋几何未输入）、Ab 按 §6.6.2 同心规则由用户给出；
  工具箱输入与系数不随工程保存。

### 结构工具箱首批 T1（工具 ▸ 结构工具箱）

- 独立截面验算（与模型无关，mm/kN/kN·m/MPa，界面明示与模型 SI
  的区别）：轴拉/轴压/弯曲/剪切/压弯组合/稳定/裂缝/挠度 8 行
  点亮，钢 GB 50017 与 RC GB 50010 双体系，复用设计模块
  `check_member` 公式，结果按行汇总控制比 + 全部验算项表，
  可复制带条文引用的 Markdown 报告；系数全部 GUI 可编辑、
  带重置与验证状态（与设计模块同一镜像），材料表值状态明示。
- 钢截面三种来源：型钢库填入（表列值）、手填形状（解析特性，
  忽略圆角）、手填特性值；RC 矩形/T/I/圆形、给定配筋验算模式，
  箍筋直径/肢数/间距辅助填 Av/s。
- AI：`toolbox_check` 查询（自动运行，条文报告）、
  `create_section` / `create_material` 建定义（预览确认、
  一步撤销、重名拒绝）——补此前 AI 不能建截面/材料定义的缺口。
- partial：扭转/冲切/局压仍为 T2 占位（禁用、明示不计算，
  局压 §6.6 公式未写）；钢截面分类/限值表体、RC 裂缝 ψ/αcr
  与挠度刚度系数沿用设计模块 partial 标注；RC 弯矩不做
  Cm·ηns 放大（输入即设计弯矩）；无所需 As 反算模式；不接
  模型内力自动导入；工具箱输入与系数不随工程保存。
- 注册表 135/274/150、命令 346、表格 101 不变（工具箱仍
  partial）。手算基准：H300×200×8×12 解析特性、Q235 拉/弯/
  剪/压弯/挠度比值、C30/HRB400 300×600 弯/剪/拉/压承载力
  比值 1.0 对照。

## [0.7.0] - 2026-12-23

### 边界 B3c 板端释放 + 自重转质量系数 Boundary B3c plate end release + self-weight-to-mass factor

- **Plate End Release 板端约束释放（弱形式近似，partial）**
  （yan 2026-12-23 锁定 B3 拆 B3a/B3b/B3c，B3b 合并后
  接 B3c）：所选板单元的指定边绕其切线铰接。边 i 为单元
  节点顺序的节点 i → 节点 i+1（三角形边 1–3）。实现为
  广义凝聚：以边两端角点绕边切线的转角为内自由度对单元
  刚度与等效荷载（温度荷载含）作静力凝聚，内力恢复重构
  内转角。角点法向弯矩（广义弯矩）严格为零；**边中点
  法向弯矩粗网格下一般不为零**，随加密按 O(h²) 减小
  （基准：简支板边界释放残余边中弯矩 n=4/8/16 为
  0.710/0.0985/0.0128）；共享角点处相邻边部分软化；
  厚板（MITC）还软化沿边剪切，薄板（DKQ）无此耦合。
  基准：固支方板 8×8 边界边全释放后中心挠度与离散简支
  值逐位一致（薄板 2.2168e-4，闭式简支 0.00406qa⁴/D
  同值；固支闭式 6.8796e-5）；反力平衡 ΣRz=q 保持；
  温度曲率全约束时释放边角点热弯矩为零、形心弯矩
  由闭式 −Et³·曲率/(12(1−ν)) 降为 0；无释放时刚度
  逐位不变。
- **机构提示**：已释放边若无梁/墙/转动支座约束其转角，
  该转角刚度严格为零（机构、求解奇异）。模型检查新增
  「板端释放转动机构（提示）」类别标记此类节点；对话框
  内亦有警告。复制/镜像（镜像按边置换）/楼层复制/自由
  网格加密子单元（子边两端落在已释放父边上则继承）均
  携带释放；持久化 additive（`edge_releases`，全刚接
  不写出），旧文件无损，旧版程序读新文件按刚接边处理。
- **GUI/AI**：边界 ▸ 板端约束释放对话框（按选择集批量
  赋予/删除，边 1–4 勾选并标注节点起止）；板端约束
  释放表（只读，仅列有释放的板）；AI 新增
  `set_plate_release`（plates + edges[4] true/false/null，
  预览确认+一步撤销），model_summary 列有释放的板与
  边号。命令 **346**（+1），表格 **101**（+1），注册表
  **135/274/150（559）**（Plate End Release todo→
  partial；此前注释/CHANGELOG/README 的 134/273/151
  少计 1 项已实现，本轮按源码重数并加精确计数断言）。
- **自重转质量系数**（yan 2026-12-23「自重转质量也加
  系数，并入 B3c」）：结构类型对话框「自重转质量」开关
  后新增系数（默认 1.0，GUI 可改 0–100、带重置），
  缩放构件 ρ·A、板 ρ·t、实体 ρ·V 转换的质量，作用于
  模态/反应谱/时程/谐响应等一切经质量组装的分析；
  与按工况的「荷载转质量」系数相互独立。持久化
  additive（`self_weight_mass_factor`），旧文件读 1.0、
  结果不变。**行为变化**：板/实体密度质量此前无条件
  组装，现与构件一致受同一开关+系数控制——关闭
  「自重转质量」同时去掉板/实体密度质量。
- **partial**：无板边弹簧（仅铰）；质量矩阵不凝聚
  （同梁端释放现状）；MGT 导出按刚接边写出并计数
  警告，导入板全刚接；施工阶段/非线性路径的板释放
  随壳单元刚度凝聚生效（阶段求解器仍拒绝壳单元，
  同现状）。Windows/GPU/IME 未测，AI 真实服务商未测。


### 边界 B3b 线性约束 Boundary B3b linear constraints

- **Linear Constraints 子集**（yan 2026-12-23 锁定 B3 拆
  B3a/B3b/B3c，B3a 合并后接 B3b）：一个从自由度表达为
  其余自由度的线性组合 **u_从 = Σ 系数·u_项**（无常数
  项），系数在**节点局部坐标系**（无局部坐标时为整体
  坐标系，与支座/弹簧同口径）。精确消元（CᵀKC，无罚
  刚度），与刚性连接合并为一张直接约束表：跨两种约束
  的链（项是刚性从节点 / 刚性从节点跟随线性约束从
  节点）双向解析，环、从自由度重复约束（两种约束
  之间亦然）、从自由度被支座约束均拒绝并说明。手算
  基准：u_s=2u_m 双弹簧闭式解、系数 1 与刚性连接等价、
  混合链双向、指定项自由度驱动从节点、模态参与
  Γ=φᵀM_r r_free 任意系数（u_s=2u_m、等质量 m：
  Γ=√(5m)、有效质量 5m=总质量，有效质量比合计
  100%；初版误用地面荷载向量 CᵀMr 使一致质量有效
  质量比合计 101.7%，CI 检出后已修正）、
  时程从节点位移/速度/加速度按约束输出（此前从自由度
  恒报 0）、从节点力与地面荷载经 Cᵀ 传递、谐响应负
  系数相位翻转 π、单向弹簧在从节点上迭代失活。
- **GUI**：边界 ▸ 线性约束对话框（已有约束下拉编辑/
  新建、从节点+从自由度、变长项列表系数×节点自由度
  增删、方程实时预览 `u2.DZ = 2×u1.DZ − 0.5×u3.RY`；
  打开时按选择集预填；删除删所选约束、新建状态删
  从节点被选中的约束）；线性约束表（只读，方程列）。
  命令 **345**（+1），表格 **100**（+1），注册表
  **135/273/151（559）**（Linear Constraints todo→
  partial；计数口径修正见 B3c 条目）。删从节点或任一项节点删整个约束（方程
  不静默丢项）；节点重编号/合并跟随引用（合并致
  自引用/重复的约束删除）；模型检查中仅由约束连接
  的节点不报孤立；Y-up 旧文件旋转按分量映射带符号
  换算系数（有局部坐标节点分量不变）。
- **AI**：新增 `linear_constraint`（slave_node +
  slave_dof dx/dy/dz/rx/ry/rz + terms[{node,dof,coeff}]，
  id 替换已有、delete 按 id 或从自由度删除），预览
  确认+一步撤销；model_summary 列约束方程。
- **partial**：施工阶段/非线性/Pushover 忽略线性约束
  并警告（阶段警告显示在结果列表旁）；MGT 导出不
  携带（计数警告），导入段名未校准（未知段警告，
  需 Civil 实样）；Define Constraint Label Direction
  未实现（仍占位）；复制/阵列/镜像不携带线性约束
  （同点弹簧/连接现状）；持久化 additive
  （`linear_constraints`），旧文件无损，旧版程序读
  新文件忽略约束、再保存丢失。Windows/GPU/IME 未测。

### 边界 B3a 半刚性杆端 Boundary B3a semi-rigid beam ends

- **梁端约束释放 Beam End Release 半刚性**（yan 2026-12-23
  锁定 B3 拆 B3a/B3b/B3c，L2 合并后接 B3a）：每杆端转动
  自由度（rx/ry/rz × i/j）三态 **刚接 / 铰接 / 弹簧
  Ks（N·m/rad）**，内部枚举表示（编译器强制每个消费方
  明示铰/弹簧行为，防静默错误），静力凝聚推广
  A=Krr+Ks（Ks→0 退化铰、Ks→∞ 退化刚接，手算基准：
  悬臂墙端弹簧 δ=PL³/3EI+PL²/Ks、双端弹簧均布
  M=(qL²/12)·Ks/(Ks+2EI/L)、单端弹簧、扭转弹簧、
  屈曲/P-Δ/移动荷载/施工阶段徐变回归）。弹簧端弯矩
  正常恢复（不掩零）；建筑框架 K 半刚性端按
  ρ=Ks/(Ks+4EI/L) 缩放（partial，不按刚接——不安全）；
  非线性/Pushover 弹簧端铰与弹簧串联并警告（partial），
  纤维单元任一非刚接整杆跳过并警告；合理性检查仅铰接
  抑制弯矩突变、弹簧不抑制。
- **GUI**：边界 ▸ 梁端约束释放批量对话框（选择集，
  绝对 k 或预设比值模式 k=比值×EI/L 逐单元换算，
  rx 用 GJ/L；档位 0.5/2/10 **partial/二手**待规范页
  复核，全部 GUI 可编辑带重置）+ 检查器三态编辑 +
  批量修改/改单元参数三态；梁端释放表显示铰/弹簧 k。
  命令 **344**（+1），注册表 **134/272/152（558）**
  不变（Beam End Release 仍 partial，权重 4→2）。
- **AI**：新增 `set_end_release`（elements + fixity
  [rx_i..rz_j] rigid/pin/spring/null + stiffness_kn_m_rad
  kN·m/rad），预览确认+一步撤销；model_summary 列铰/
  半刚性弹簧自由度计数与明细。
- **持久化 additive**：`release_springs` 新字段，旧文件
  无损读（铰掩码不变）；**旧版程序读新文件会把弹簧读
  成刚接、再保存即丢失**（additive 降级明示）。MGT：
  弹簧值记录未校准（分量顺序/单位无实样），导入弹簧值
  警告并降级为铰（I/J 两端都查），导出弹簧自由度写
  刚接并计数警告，不静默。partial：平动/翘曲释放不
  支持、弹簧转角不在结果显示、质量矩阵转动项未凝聚
  （同铰现状）、DXF/表格/IFC 不携带半刚性、Windows/
  GPU/IME 未测。


### 荷载 L2 组合固化+温度 Loads L2 combination solidification + temperatures

- **由荷载组合生成荷载工况**（Create Load Cases Using Load
  Combinations，yan 2026-12-21 锁定 L2）：仅 Add 组合——
  子组合递归展开后，把组合项的全部带工况荷载（节点/均布/
  集中/梯形/弯矩/温度/沉降/预张力/平面/楼面/温度组/
  沉降组/板压/实体面压/体力）复制并按系数缩放进新工况，
  自重按系数×方向向量求和折叠，系统温度按 ΔT 合并，
  楼面荷载合并为新类型（分布不变）；求解新工况与原组合
  逐分量一致（回归测试断言位移/反力/杆端力/板内力）。
  包络/ABS/SRSS 与反应谱/移动/施工阶段项拒绝并说明
  原因，不静默丢项。partial：分析引用（荷载转质量/
  屈曲/P-Δ）、施工阶段归属、设计输入工况引用不复制；
  新工况不进施工阶段。
- **板厚温度**（Plate Thickness Temperatures）：所选板
  顶/底面温度，平均温度产生膜膨胀、顶底温差产生自由
  曲率 α·ΔT/t，α 取板材料（无材料默认 1.2e-5）；壳
  温度等效荷载 ∫BᵀDε₀ + 恢复扣初始应变/曲率，全约束
  板 N=−Et·αΔT/(1−ν)、M=−Et²·αΔT梯度/(12(1−ν))
  手算基准（薄/厚、四边形/三角形）。**行为变化**：系统
  温度与节点温度现在也作用于板（膜），此前系统温度
  只作用于杆件——含板+系统温度的旧模型结果会变。
- **节点温度**（Nodal Temperatures，partial）：按节点+
  工况；杆件取两端平均、未定义端按 0 计（沿杆均匀、无沿长梯度），
  板取角点平均、未定义角点按 0 计（仅膜、无沿厚梯度）。
- **节点体力**（Nodal Body Force，partial 子集）：均匀
  加速度向量单框输入「ax, ay, az」（m/s²，全局，中文
  逗号容忍、行内报错）×平动节点质量，全部有质量节点
  或所选节点；对话框显示范围内质量、无质量时警告
  不产生力。partial：不含单元质量、转动质量/角加速度。
- **梁弯矩荷载**（Element Beam Loads 弯矩）：集中/分布
  （梯形、部分跨）弯矩绕局部或全局轴，精确等效节点
  荷载（含变截面/剪切柔性路径，棱柱等价测试）；内力图
  采样跟随（集中弯矩阶跃、分布弯矩积分）；复制/镜像/
  分割/楼层复制携带（镜像局部 x/y 分量变号、全局方向
  partial）。手算基准：悬臂端弯矩、均布分布弯矩力偶、
  简支均布分布弯矩内力为零、扭矩中点两端各半。
- **AI**：新增 `combo_to_case`（组合 id 或名生成工况）
  与 `nodal_temperature`（节点 ΔT/删除），预览确认+
  一步撤销；`scale_loads` 扩展到全部带工况荷载
  （温度/弯矩/体力/平面/组/板压/实体面压，楼面荷载
  因类型共享不缩放、partial 明示）；model_summary
  增加板温/节点温/体力/弯矩计数。
- **表格** +4：板厚温度、节点温度、节点体力（含范围
  内质量）、梁弯矩荷载表（只读，中心表格页签）。
  MGT 导出对温度/梯形/弯矩/体力/沉降荷载计数警告
  （子集无记录，不静默丢弃）。
- 注册表 **134/272/152（558）**（组合生成工况/节点
  体力/节点温度 todo→partial，板厚温度 todo→done），
  命令 **343**（+5），表格 **99**（+4）。partial：
  节点温度均值口径、体力子集、组合固化不复制分析
  引用/阶段归属、弯矩全局方向镜像、MGT 不携带上述
  荷载、Windows/GPU/IME 未测。

### 界面 U3b 深链真定位 UI U3b deep-link true positioning

- **头部 10 个对话框真定位**（yan 锁定 U3 拆 U3a/U3b）：
  时程、Pushover、非线性、板墙配筋、钢构件参数、混凝土
  构件参数、加劲肋、建筑设计执行/结果、组合截面、建筑
  设计参数——共 58 个 Ribbon 标签中 55 个锚定到对话框内
  语义块（锚点插在对应表单区首行，不按标题文字匹配），
  点击标签即滚动到该分节（只滚一次，不与用户滚动打架）
  并以 accent 底色高亮约 1.6 秒后淡出，横幅不再出现；
  分节标题显示所点标签。注册表防漏测试：头部命令每个
  标签必须登记为锚点或显式 partial，新增标签未登记
  测试即红（多标签普查 51 个命令 / 98 个冗余不同标签）。
- **3 个结果表标签显式 partial，不假装定位**：Dynamic
  Nodal Loads Table、Time History Result Tables、
  Pushover Hinge Result Tables——对话框内无对应分节
  （只有 CSV 导出），保留可关闭的「定位分节」横幅并
  在 partial 清单点名。其余 41 个多标签命令同样保留
  横幅（Capture、Plate Results 不进头部：标签无可
  区分分节）。
- **不开对话框的多标签命令不再串横幅**：Local Axes、
  Delete Selection、模块切换等点击后，hint 按帧戳
  过期（无论横幅是否画过）；横幅只绑定本次点击打开
  的对话框，已打开的无关对话框不再继承。代价：非
  头部命令的对话框已打开时再点其标签不弹横幅（头部
  锚点在已打开时仍可定位）。空模型等分节缺席时锚点
  hint 回退为横幅，不假装成功；停靠模式下未选中的
  对话框不消费 hint，选中后才定位，横向不漂移。
- **结构工具箱占位**（yan 2026-12-23 新增，并入本轮）：
  Ribbon（工具 ▸ 本应用）+ 命令面板入口，工具箱对话框
  列出拉、压、弯、剪、扭、压弯、冲切、局压、稳定、
  裂缝、挠度 11 项规划验算，每项标 partial 徽标、
  计算按钮禁用、明示「尚无任何验算实现，此处不进行
  任何计算」；本轮不实现任何验算公式，后续逐项补充
  （截面库/手输截面 + 内力输入 + 条文引用报告，系数
  GUI 可改）。注册表 partial +1、命令 +1。
- 注册表 **133/269/156（558）**（工具箱占位 partial
  +1），命令 **338**，表格 **95** 不变。partial：其余
  多标签横幅、3 个结果表标签、工具箱全部验算、
  Windows/GPU/IME 未测。

### 界面 U3a 分界面排版 + 模型浏览器概况 UI U3a per-surface layout + model-browser summary

- **深链横幅噪声修**（U3a 首项）：「定位分节」横幅只在
  多标签同对话框命令（注册表 ≥2 个标签）或条目显式
  `.section()` 时出现；单标签命令不再弹一条要关的横幅。
  逐对话框滚动到分节仍 partial（U3b 头部对话框真定位）。
- **Ribbon**：阶段标签与首个页签同名时不再重复显示
  （荷载 荷载/分析 分析/设计 设计/结果 结果）；选中页签
  改品牌橙下划线 + 加粗（不再蓝块，文件按钮 accent
  保留）；分组 caption 改左对齐弱色。**不做大按钮**
  （yan 锁定推荐：折叠逻辑与 1200px 宽度代价不值）。
- **面板头**：左栏删「树形菜单」重复标题行（dock 页签
  已表达），「模型浏览器」降为分节头；各面板分节头统一
  `theme::section_head`（加粗弱色）。§2.6c 对表：右栏
  结果快捷控制与对话框无重复开关可删（图例/等值线只
  在对话框、快捷控制只在右栏），不预先删。
- **模型浏览器只显示概况**（yan 2026-12-23）：节点个数、
  单元个数（构件+板+实体，板/实体另行）、支承、工况、
  材料编号+种类、截面编号+种类、变截面组数；不再列
  具体节点/单元数据。**右键（或双击）打开对应中心表格
  标签页**看详细数据；材料/截面行双击进编辑对话框。
  行为变化：树内拖拽赋予材料/截面随详细行一并移除
  （赋予走对话框/表格/特性面板）。
- **开始页卡片化**：新建/打开、示例模型、向导、帮助与
  AI 改卡片网格（图标+标题+说明、hover 提亮）；最近
  文件行 hover 底、移除改 × 图标。动作枚举不动。
- **AI 页签**：历史改气泡（用户右对齐 accent 浅底、AI
  左 faint 底、系统/结果居中小字），提议修改卡片化、
  确认按钮 accent 实心，计划步骤卡片 + 状态色点。
  **只换渲染**：预览/确认/一步撤销、上下文预览、key
  本地存储一概不动，确认不绑 Enter。
- **命令面板**行内图标（按英文标签匹配，中文界面同样
  显示）；**表格**删除改 trash 图标、工具栏图标+tooltip
  （筛选/列/分组/格式/导出/复制，计数徽标保留）、表头
  faint 底色、数值列右对齐等宽数字（可编辑表单元格
  不动）。
- **表单助手收敛**：`theme::grid_row`（标签|控件|重置|
  来源）+ `theme::icon_button` + `theme::section_head`
  为一套；bridge/general 向导行助手改走 grid_row，
  其余对话框随后续轮次自然迁移（partial）。
- 注册表 **133/268/156（557）不变**，命令 **337** 不变，
  表格 **95** 不变。partial：深链真定位（U3b）、表单
  助手未全量迁移、Windows/GPU/IME 未测。

### 边界 B2b 一般连接 General Link 子集 Boundary B2b general-link subset

- **命名属性层**（边界 ▸ 一般连接，Ribbon + 命令面板）：
  属性（名称唯一、编号不复用）+ 节点对赋予，批量按所选
  节点顺序两两配对（奇数报错明示），一步撤销；改属性
  全部赋予同步，删被引用属性硬拒绝并报引用数，同名硬
  拒绝，删节点级联清理。现有弹性/刚性连接不迁移。
- **四类型真生效**：General 六弹簧双向（连接轴系、中点
  作用，参考向量单框 `x, y, z` 中文逗号容忍、错误就地
  红字，刚度六分量拆分）；Rigid 精确主从约束（i 主
  j 从、自由度掩码）；仅受压/仅受拉**进 B2a 单向注册表**
  逐分量迭代（下标与展开顺序对齐、报告来源单列属性名，
  模型里只有仅受压一般连接时迭代照常启动——不静默按
  线性）。**Hook/Cable 不进枚举**（间隙仿射项线性迭代
  表达不了，非线性间隙对话框可手工表达）。
- 表格 +2（一般连接特性值表/一般连接表，只读，进中心
  标签页表格窗）；AI 新增 `general_link`（按名定义或
  复用 + 节点对赋予，预览确认/一步撤销，模型摘要补
  属性/赋予清单）。MGT 导出不携带（注记明示）。
- 注册表 133/267/157（557）→ **133/268/156（557）**
  （General Link 占位转 partial），命令 336→**337**，
  表格 93→**95**。
- partial：动力/反应谱/移动/阶段/非线性中单向类型按
  双向（同 B2a，报告标注）；一般连接内力结果表未做。

### 界面 U2 去重 + 坐标单框 + 表格/工作区标签页 UI U2 de-duplication, single-field coordinates, table/workspace tabs

- 删重复界面：特性面板死占位 Agent 与 Outline 摘要、右栏
  模式条（旧 `right_panel_mode` 任意值映射 Inspector）；
  经典菜单外壳（菜单栏+模块条+中心分析/结果页，撤销/重做
  在标题栏快捷行）；左栏「菜单/表格」页签（只剩工作/组）；
  底部问题+求解日志合并为「消息」带级别过滤芯片（全部/
  问题/警告/错误/信息）+ 历史；面板内隐藏按钮、状态栏
  模块显示。中心区恒为视口，**表格与工作区并列为中心
  标签页切换**（停靠布局版本升 2，旧自定义布局重置一次）。
- Todo 占位条目默认隐藏（空分组整组隐藏、全占位页签如
  Rating 消失），偏好设置 ▸ 常规可开「显示未实现命令」
  （additive 设置字段，默认关；注册表计数不变）。
- 设置合并为一个**偏好设置**对话框（常规/视图与选择/
  渲染/捕捉/单位（项目）/AI 助手/更新，左导航）：视图
  选项、渲染质量、捕捉设置、单位体系独立对话框删除，
  关于页与 AI 面板的重复设置段删除（只留入口按钮）；
  旧命令 id 全部保留并深链到对应分区（收藏不失效）。
  常规分区含主题/语言/显示未实现/开始页/图形后端
  （下次启动生效）。AI key 仍只存本地 settings、掩码。
- 多标签同对话框命令深链：注册表条目带分节（默认标签
  本身），打开对话框顶部显示「定位分节」横幅可关闭；
  逐对话框滚动到分节为 partial。
- **坐标单框**（yan 2026-12-22）：节点坐标一律一个
  `x, y, z` 框——特性面板添加节点（回车添加、错误就地
  红字）、创建节点/单元/平移等模型操作、UCS、通用向导
  与实体向导几何三元组、双击快速编辑（预填当前坐标）、
  节点表新建行；中文逗号/分号容忍，分隔符可混排，错误
  指出第几个数。已有行逐单元格编辑保留例外；荷载/刚度
  六分量（异单位）保留拆分。数值语义（显示单位/UCS
  换算）不变。
- 注册表 133/267/158（558）→ **133/267/157（557）**
  （删 Classic Menu 一条、Preferences 占位转已实现），
  命令 336（删经典外壳开关、加 Preferences）。

### 界面 U1 主题令牌 + Lucide 图标 + 模型窗口简化 UI U1 theme tokens, Lucide icons, model-window simplification

- 藏青灰分层令牌（深/浅两套）：面板/窗口/输入框/分组底色、
  描边、无边框控件底、控件圆角 6/菜单 8/窗口 10、大阴影、
  条纹表格、间距 8×6 与按钮内边距 10×5 全部进
  `ui/theme.rs` 一处生效；视口底色与面板拉开一档，竖排颜色
  图例底板换半透明窗口色（竖排不变）。品牌橙仅点缀
  （运行按钮等），accent 深色 #2C6CDA（规格 #3884FF 白字
  对比 3.55:1，压暗保 >4:1）。
- 字体：字号阶梯 14.5/13/11.5/12.5；Noto Sans SC 提为
  Proportional 首选（中西文同字族同字重），新增 Bold 子集
  （同覆盖、OFL）作标题真粗体（egui `.strong()` 仅加深
  颜色）。二进制含粗体子集约 +1.6 MB。
- Lucide 图标（ISC，lucide-static 0.469.0，102 个 SVG 文本
  内嵌，egui_extras svg 光栅化）：Ribbon 条目按语义映射
  图标+文字（无映射只文字），标题栏快捷行
  （新建/打开/保存/撤销/重做/运行/AI），开始页动作行；
  图标按主题/状态着色（深浅各一份缓存），HiDPI 按显示
  尺寸光栅化（Windows 真机待验）。
- 模型窗口简化（参照 MIDAS）：删除视图立方体（绘制/拾取/
  设置字段/命令/菜单与对话框勾选/主题令牌全清）、原点
  三轴（软件+GPU 两路）与视口常驻说明行；只保留左下角
  三轴。七个标准视图 + Fit + 缩放至选择 + 透视移到
  Ribbon 下细工具栏（两外壳都在，当前视图高亮，视图按钮
  只转方向与快捷键 1–7 一致，Fit 独立）；建模/捕捉/
  多边形模式提示移底部状态栏。45° 双轴视图无入口
  （预设保留）。旧 settings.json 的 view_cube/view_tabs/
  origin_axes 字段自动忽略，其他设置不丢（有测试）。
- 注册表删 Global Axes / View Cube / View Tabs 三条 extra：
  133/267/158（558），命令 339→336。U2 去重（Agent 占位、
  经典外壳、坐标单框）未在本轮。
- 窄窗口溢出修复（默认 1200 px）：右栏模式条窄时图标化
  （标签进 tooltip），添加节点/构件行显式分行不再裁 z 框，
  右栏默认占比 22%→27%；状态栏按宽度分级隐藏低优先段
  （模块/选择→求解器/分析/模式→计数）、长模型/工况名
  截断、操作提示限宽，捕捉芯片不再与文字重叠。浅色主题
  输入框加描边（白底无边框看不见）。
- Navy-grey layered tokens (dark/light), type scale
  14.5/13/11.5/12.5, Noto Sans SC first + Bold subset for true
  bold headings, 102 Lucide icons (ISC) in the Ribbon, title-bar
  quick access and start page. Model window simplified: view
  cube, origin axes and the permanent help line removed (corner
  triad stays); seven standard views + Fit + zoom-to-selection +
  perspective on a thin toolbar under the Ribbon (rotate-only,
  Fit separate); operation hints in the status bar. Registry
  133/267/158 (558), commands 336.


### 边界 B2a 通用单向迭代 Boundary B2a generic one-way iteration

- 点弹簧、通用弹簧、土弹簧、弹性连接的仅受压/仅受拉在线性
  静力工况**逐分量真生效**（此前存标志按线性）：与面弹簧、
  索仅受拉同一 active-set 迭代、共用同一控制（默认开；
  最大迭代 20/容差 1e-6/slack 系数 1e-6/容差带 1e-9 全部
  GUI 可编辑带重置，五个边界对话框共用控制段；无单向标志
  模型结果逐位不变，旧项目显式关过的开关尊重原值）。
  符号口径 q>0 = 受拉/脱开（点/通用弹簧节点轴系位移、土
  弹簧全局 ux/uy 分别失活、弹性连接局部变形 δ；地在正侧
  改选仅受拉、连接交换 i/j 翻转符号，对话框明示）；通用
  弹簧失活按 D·K·D 缩放；k=0 分量不失活。支座不加单向
  标志，脱空用仅受压 SDz 点弹簧。
- 报告：明示迭代已运行，逐工况列失活分量（来源/编号/节点/
  分量/q）/迭代/收敛；振荡与迭代上限标未收敛、全失活警告、
  脱开致机构可读报错；土弹簧失活分量力/土压力为 0 并在
  结果表 Status 列标注。partial：动力/反应谱/移动/阶段/
  非线性双向，组合按逐工况状态叠加非精确，P-Δ 轴力迭代
  前固定；弹簧/连接内力表未做，General Link 命名层为 B2b。
- AI 新增 `set_spring`（点弹簧含 kind）与 `elastic_link`
  （含 kind）指令（预览确认、一步撤销），模型摘要列手工
  弹簧/连接。注册表仅深化四条注记，计数不变
  （136/267/158，命令 339）。
- One-way (compression/tension-only) point / general / soil
  springs and elastic links now iterate per component in the
  linear static cases (q > 0 = tension / separation, D·K·D for
  general springs), sharing the surface-spring control (default
  on); per-case released-component report; AI `set_spring` /
  `elastic_link`.

### 高清品牌资源 High-res brand assets

- 应用图标、窗口图标、exe/安装包图标与开始页/关于横版 logo 改由 yan
  提供的高清源图重新生成（Lanczos 降采样 + 256 色量化，带 tRNS 透明
  通道，圆角外真透明）；≤32 px 改用独立图形标放大的简化小尺寸版本，
  避免 16/24 px 糊成一团。窗口图标升至 512×512，exe 图标各尺寸改 PNG 压缩。
- 安装向导新增品牌图片：左侧竖版 logo 深蓝面板、右上角图形标，
  100/150/200% DPI 三档（需 Inno Setup ≥ 6.5.2）。
- 高清源图改 ASCII 文件名移入 `apps/apus/assets/brand/`（附来源说明），
  删除 `installer/` 下 4 个重复的 Gemini 原图；新增
  `scripts/brand/gen_brand_assets.py` 可一键重新生成全部派生图。
- Icons, logo lockup and installer wizard images regenerated from the
  high-resolution brand sources; simplified small-size icon for ≤ 32 px.

## [0.6.0] - 2026-12-20

### 应用包重命名 + 安装器语言文件修复 Rename + installer language fix

- GUI 应用包 `apps/viewport-poc` 重命名为 `apps/apus`（package/lib
  名 `apus`，`use apus::`）；产物名、设置目录与工程文件格式不变。
  历史 PHASE 报告保留旧名。
- Release 流水线：`ChineseSimplified.isl` 为非官方翻译、Inno Setup
  安装包不自带，缺失时从官方 `jrsoftware/issrc` 仓库下载；同时检查
  Chocolatey 退出码、去掉 `ISCC /?` 探针。

自 0.5.0 以来的主要更新。标注 partial 的功能与系数见各条目与
[partial 清单](docs/partial-清单.md)，未经复核请勿用于正式工程设计。

### 拆仓解耦（section-properties 去 nx-i18n + 链接改指 apus 仓）Repo-split decouple

- `crates/section-properties` 不再依赖 `nx-i18n`：civil 层校验失败改返回
  `CivilError`（英文消息模板 key + 预格式化参数 + 英文渲染），apus 侧
  （structural-model `translate_civil_error`）按当前 UI 语言翻译，中/英
  用户可见文案与拆前一致；原英文-only 消息仍为英文。
- 更新检查 API/回退链接、起始页手册链接、安装器 AppURL、README
  Releases 链接与 apus 侧 crate `repository` 改指
  `yandongqiang/apus`；section-properties 的 repository/docs.rs、
  CHANGELOG 历史链接与设置目录 `%APPDATA%\section-properties` 不变。

### 边界 B1b（土弹簧 m 法）Boundary B1b

- **Soil Spring**（partial）：桩土弹簧 m 法定义
  （m N/m⁴ + 预设档位 partial/secondary 选档填入、
  计算宽度 b0x/b0y + b0 系数 GUI 可编辑、截面包围盒
  宽/深一键填入、地面标高默认链顶、线性双向默认），
  一定义可含多根桩链、一个单元一个定义（重叠硬拒绝，
  分支/闭合链报错）。展开 kh=m·z、K=kh·b0·L（从属
  长度相邻杆长平均/端点半杆），地面处/以上不生成；
  全局 X/Y 方向，节点局部轴旋转变换保证真全局。
- **生成预览/维护**：对话框预览逐节点 z/kh/L/Kx/Ky，
  应用一步撤销、改参数重应用即重新生成（定义式）；
  删单元/删节点清理、分割继承、合并转移、复制随
  边界选项（地面标高随平移/水平镜像）、改号跟随。
- **结果**：弹簧力 F=−K·u、位移、土压力 p=−kh·u
  （分方向+合力）结果表 + CSV，合力土压力云图
  （竖排图例，无面弹簧时显示）；Add 组合叠加，
  包络清场。基准：kh 分布手算（Kx=4.8/9.6/7.2e7
  N/m）、10 m 悬臂桩 ΣFx 平衡、1.0/0.5 m 网格桩顶
  位移 1.657/1.650 mm 收敛。
- 土弹簧定义表 + 结果表（表格 91→93）；AI
  `soil_spring` 命令 + 模型摘要清单。
- partial：斜桩全局方向（标注）；桩端/桩侧竖向手工；
  单向类型按线性（B2）；从属长度不在地面截断；
  m 预设 partial/secondary，b0 无内置规范换算。
- 命令 338 → 339，注册表 136/266/159（561）→
  136/267/158（561）。

### 边界 B1a（面弹簧 + 仅受压迭代 + 土压力）Boundary B1a

- **Surface Spring Supports**（partial）：板面弹簧定义
  （ks N/m³ + 预设档位 partial/secondary 选档填入、全局 Z/
  板法向+flip、仅受压默认/线性/仅受拉），集总面积展开
  k_i=ks·A_i，倾斜板 k·n·nᵀ + 节点局部轴变换；一块板
  一个定义（重叠硬拒绝），删板/删节点清理、refine 继承、
  复制/镜像随边界选项。GeneralSpring 新增 kind 字段
  （旧文件默认 Linear）+ 对话框类型/警告。
- **仅受压 active-set 迭代**（逐工况，默认开，参数 GUI
  可编辑）：n·u 符号判据、整矩阵 slack 缩放、滞回带、
  振荡检测、与索迭代合并；逐工况脱开节点/迭代/收敛
  报告，未收敛明示。基准：偏心筏板脱开重分布与离散
  刚体手算一致（p=0/200/1600 kPa），挡土墙向土/离土
  两工况。
- **土压力** p=−ks·(n·u) 受压为正：云图（竖排图例、
  lo=min(0,lo)、负值标注、无弹簧节点灰色）、结果表、
  CSV 导出；Add 组合叠加（非精确标注），包络清场。
- 面弹簧定义表 + 土压力结果表（表格 89→91）；AI
  `surface_spring` 命令 + 模型摘要清单。
- partial：无切向摩擦；手工单向弹簧线性（B2）；动力/
  反应谱/移动/阶段/非线性双向；土弹簧 m 法 B1b。
- 命令 337 → 338，注册表 136/265/160（561）→
  136/266/159（561）。

### 荷载快赢 L1（线/标准梁荷载 + 自重系数方向 + 投影 + 自动保存）Load quick wins L1

- **Line Beam Loads**（partial）：均布/梯形参数一次填，施加到
  选择集/规则选择的梁链，整批一步撤销，可选投影；施加后
  不保留命名定义。
- **Typical Beam Loads**（partial）：模板库存应用设置
  （跨项目，additive serde），相对位置均布/梯形/集中项展开
  为普通梁荷载（无新求解器类型）；展开后无绑定，改模板不
  回改已施加荷载。
- **自重系数+方向**：逐工况 factor（默认 1.0）+方向向量
  （默认 −Z）GUI 可编辑可重置，杆件/板/实体三通路统一乘
  系数，项目文件 additive 向后兼容；MGT `SELFWEIGHT`
  gx/gy/gz 按系数×方向导入导出（−1.1 不再读作 −1）。
  partial：索自重仅 −Z 分量，施工阶段共用首个自重工况向量。
- **投影荷载**（partial，Global 子集）：Element/Line/Typical
  梯形与均布可勾选投影，q 按投影长度计、逐单元乘
  √(1−(axis·n)²)（照壳 ProjectedGlobalZ 先例）；弯矩荷载
  移 L2，load-case type 不做。
- **自动保存+崩溃恢复**：默认开、间隔默认 5 分钟（均 GUI
  可编辑可重置），脏模型写项目旁 `.autosave.apm`
  （未命名写配置目录）；启动发现更新的自动保存提示
  恢复/丢弃/稍后，绝不自动覆盖。
- **deferred 注记**：水化热簇（13 条）、轨道簇（3 条）、
  多窗口组（8 条）标 deferred（yan 2026-12-21）；Panel Zone
  维持占位，Rating 不变。
- AI `line_load`（多单元）+ `set_self_weight`，预览确认、
  原子一步撤销。
- 命令 335 → 337，注册表 136/263/162（561）→
  136/265/160（561）。

### 后处理对比校核 PP4b（外部对比 + 合理性检查 + Civil 校准）Post-processing PP4b

- **外部结果对比**（partial）：CSV/TSV/文本表导入
  （UTF-8/GBK/UTF-16 自动探测，标题+表头+单位行、
  空白分隔、千分位/括号负数/占位符容错），列按
  表头名自动映射+逐列可改（预设按表头名存项目），
  外部力/长度/转角单位换算 SI（表头单位提示优先），
  节点位移/反力 + 单元杆端力按编号差异（绝对 +
  相对 %、下限与编号偏移 GUI 可编辑），未匹配/缺失
  清单与 CSV 导出。partial：板/实体外部对比延期，
  符号/局部轴按导出原样，无 xlsx。
- **结果合理性检查**：求解器暴露施加荷载合力
  （力 + 对原点力矩），平衡校核对约束反力（工况 +
  Add 组合，包络/SRSS 明示未校，容差 GUI 可编辑）；
  量级异常（中位数倍数）与邻接杆端力突变清单
  （支座/释放/截面变化抑制可关），点击定位，仅提示。
- **Civil NX 校准**：以真实 Civil NX 9.6.5 样例
  （同一模型 MCT + JSON，样例不入库）校准导入——
  GBK MCT 39 段与 DBG JSON 211 键逐段/逐键覆盖
  报告，两格式导入计数一致（34 节点/56 杆件/
  15 板/2 材料/3 截面/3 工况/2 组合）；材料 DATA1、
  DBUSER 截面名解析（HW/C 查 GB 库、P 圆管）、
  约束节点表、两行式释放、BEAMLOAD/PRESSURE/
  LOADCOMB 真实格式修复。partial：自重系数 -1.1
  读作 -1、全局向梁荷载映射同号局部轴、组/设计
  覆盖/平面荷载定义未导入（覆盖报告明示）。
- AI `query_sanity` 只读查询（自动运行，不收路径）。
- 命令 333 → 335，注册表 136/261/162（559）→
  136/263/162（561）。引入 `encoding_rs`（GBK 码表，
  rlib 约 1.95 MB）。

### 后处理对比校核 PP4a（双模型对比）Post-processing dual-model comparison PP4a

- **双模型对比**（partial）：参考 `.apm` 只读加载、
  内存现算（串行复用 job 槽、运行期锁编辑；项目文件
  不存结果，故只持久化参考路径 + 工况映射 + 容差）。
  实体按（类型，编号）匹配，各自建编号→下标映射，
  未匹配逐项列出、同号节点坐标差超容差（默认 1 mm，
  GUI 可编辑）警告。工况/组合按名称再编号自动匹配，
  手动覆盖按名称保存；包络组合 max 对 max、min 对
  min。节点位移/反力 + 单元杆端力差异表（绝对差 +
  相对 %，分母下限位移/力分别 GUI 可编辑防近零爆炸）
  与 CSV 导出（未匹配/坐标警告入注释行）。
- **差值云图**：场源注入（`GeomInputs.custom_field`，
  PP4b 外部对比复用）——节点位移/反力分量、板/实体
  节点平均场、杆件控制杆端力彩色段；图例默认右侧
  竖排、对称 ±、超限品红（per-key 默认，范围/分段
  GUI 可编辑），等值线/极值复用 PP1。partial：反应
  谱/移动荷载/施工阶段与设计利用率对比延期；无坐标
  /拓扑兜底匹配；板/实体场仅工况与 Add 组合。
- 命令 332 → 333，注册表 136/260/162（558）→
  136/261/162（559）。

### 品牌图标 Brand icon/logo

- **新品牌图标与 logo**：采用 APUS logo 素材包（橙色雨燕 +
  青色几何 A + 深海军蓝底）替换原程序化绘制图标——窗口/
  任务栏图标、Windows exe 资源图标（build.rs 生成 .ico，
  安装包图标随之更新）、开始页与关于对话框横版 logo、
  README 顶部 logo。素材经调色板量化后 base64 内嵌源码
  （文本形式，仓库无需二进制文件即可推送）；原程序化
  图标保留为解码失败回退。源图约 390 px，256 px 以上
  为放大，矢量重绘/高清源图待后续。

### 后处理报告出图 PP3b（配筋剖面 DXF）Post-processing rebar DXF PP3b

- **配筋剖面 DXF**（partial）：由 GB 50010 设计面积 As
  推导建议选筋——首选直径 GUI 可编辑（梁 20 / 柱 22），
  根数向上取整实配 ≥ 所需，净距校核（默认 ≥25 mm），
  不足自动双排/多排（上限可编辑）或加大直径，逐面
  显示利用率；柱对称配筋含侧筋。梁/柱矩形截面一构件
  一剖面网格排版一张 DXF（mm，CIRCLE/TEXT 扩写，
  OUTLINE/REBAR/STIRRUP/TEXT/DIM/LEGEND 图层，英文
  代码 + 图例避 R12 中文 SHX 乱码），附中文 Markdown
  清单；非矩形/非混凝土构件跳过并计数报告。对话框
  带剖面预览（与 DXF 同几何）。partial：建议选筋未含
  锚固/搭接/构造复核，T 形/圆形/板/平面配筋图延期。
- 命令 331 → 332，注册表 136/259/162（557）→
  136/260/162（558）。

### 后处理报告出图 PP3a（计算书 + 图纸图集）Post-processing report/atlas PP3a

- **计算书生成器**（partial）：统一模板封面/目录/模型
  概要/荷载与组合/分析概要/设计验算汇总，自动汇编
  11 个设计 `report_markdown` 模块；只纳入已配置模块
  并在生成时重算（逐模块耗时入汇总表），未配置/失败
  明示跳过清单。Markdown + 自包含 HTML（A4 打印 CSS，
  纸张/边距 GUI 可编辑，浏览器打印 PDF，无 docx）；
  视口插图自动截取（截图作业回调，失败不阻塞文本）
  或嵌入已有 PNG 文件夹，HTML base64 嵌入、Markdown
  引用同目录图片文件夹。partial：自写 MD 子集转换器。
- **图纸图集**（partial）：工况/组合 × 视图矩阵批量
  出图（capture Step 扩展结果选择 + 显示模式，结束
  恢复原选择，消失结果逐图跳过报告），HTML/Markdown
  图册索引含图框/标题栏/目录（PNG 不烧图框）；矩阵
  上限 GUI 可编辑默认 48，超限明示截断清单。
- 配筋剖面 DXF 延期 PP3b。命令 329 → 331，注册表
  136/257/162（555）→ 136/259/162（557）。


### 后处理数据深化 PP2b（滞回查看器 + 表格分组/条件格式）Post-processing data PP2b

- **滞回查看器**（partial）：非线性时程补存铰 θ-M / 装置
  d-F（粘滞力提交时捕获）/ 纤维杆端 κ-M 双轴三元组
  （变形/力/累计耗能），记录上限 GUI 可编辑默认 10 000
  点（0 = 关，超限等步距抽样 + 警告，峰值/耗能全分辨率）；
  新命令 `Hysteresis Viewer` 选环 + 骨干叠加 + 耗能曲线
  + CSV，时程 CSV 附滞回段，纤维终态随结果给出。
  partial：采样点记录、纤维耗能梯形近似、静态往复/间隙
  环未做。
- **表格分组统计 + 条件格式**（partial）：按列或截面/
  楼层/结构组元数据分组（多组重复计数标注），计数 +
  合计/平均/最小/最大；条件规则文字着色（NG 恒红），
  按表存项目文件。partial：背景色/可编辑表着色未做，
  聚合默认显示舍入值。
- 命令 328 → 329，注册表 136/256/162（554）→
  136/257/162（555）。

### 后处理数据深化 PP2a（包络控制来源 + FFT/峰值/楼层谱 + 影响线联动）Post-processing data PP2a

- **包络控制来源**（partial）：包络组合（Envelope
  max/min/absmax）逐分量控制项按需重算——悬停提示、结果表
  「控制来源」列、专用对话框（选中节点位移/反力、杆件 I/J
  杆端力逐分量：包络值/来源/系数/原始值，点击跳转源工况/
  组合，子组合跳自身）；跨组合包络表（组合池含区间两侧）。
  区间组合两侧语义、RS ±|R|、移动 [min,max]、施工阶段项、
  负系数界交换均按求解口径。partial：移动站位/板/实体/杆内
  ξ 控制来源未显示。
- **时程频谱**（partial）：自写 radix-2 FFT 零新依赖，幅值谱
  （Hann 窗 + 去均值默认开可关、补零到 2 的幂并标注
  partial）、逐通道峰值统计（max/min/RMS/峰值因子/峰值
  时刻）、SDOF 楼层反应谱扫描（Newmark，ζ/T 范围/点数可调）。
  激励序列补存：绝对加速度通道可用，CSV 加速度列改
  `accel_rel/accel_abs/ground_accel` 口径。按结果版本缓存。
- **影响线联动**（partial）：移动荷载动画帧携带结构化位置
  元数据（车头 s/方向/车道/轴重/q）；动画对话框内选工况/
  车道/分量，2D 影响线图轴位标记 + 当前量值（含 q·∫ηds
  分解）、悬停读数，视口轴重箭头 + 当前量值文本；剪力跳跃
  处取行车方向单侧极限。partial：量值仅所选车道，车道 q
  动画满布全车道约定。
- 命令 325 → 328，注册表 136/253/162（551）→
  136/256/162（554）；表格 88 → 89 种。

### 后处理可视化 PP1（竖排图例 + 等值线 + 极值 + 探针 + 剖切合力）Post-processing visualisation PP1

- **色标图例竖排**：位移/板/实体图例默认右侧竖排（最大值
  在上、刻度在色条左侧），多图例堆叠不重叠；图例对话框可
  切横排并调色条长度/偏移，按结果类型存项目文件（旧文件
  加载默认竖排）。分段色带/锁定/对称/超限色不变。
- **等值线 + 极值标记**（partial）：板/实体表面 marching-
  triangle 等值线带数值标注（条数默认 8、标注/线宽可调），
  最大/最小节点标记 + 数值；等值面延期未做。
- **探针**（partial）：沿所选杆件截面内力（同悬停采样器）或
  沿任意折线云图场采样，曲线 + 最小/最大 + CSV（SI），
  采样点数可调；折线点手输，无点击拾取。
- **剖切合力**（partial）：剖切面穿过杆件/板积分 N/V/T/M
  （板为沿交线牵引积分，节点内力插值；实体不计），沿剖切
  线分布曲线 + CSV。Local Direction Force Sum 由此接通。
- 命令 321 → 325，注册表 136/249/163（548）→
  136/253/162（551）。


### 分析深化 F4（非线性时程 + 沿程损失 + 截面优化）Analysis deepening F4

- **非线性时程**（partial）：时程对话框新增「非线性直积」方法——
  Newmark-β + Newton，铰滞回 / 纤维单元 / 间隙连接 / 隔震减震
  装置连接（铅芯橡胶·金属双线性、摩擦摆 k2=W/R·Qd=μW、黏滞
  速度幂律封顶）进入动力方程，重力预载、初始切线 Rayleigh
  阻尼、自适应子步、耗能/基底剪力/装置峰值报告与 CSV。
  关闭 F2「时程仍线性」与 F3「骨干未进非线性求解器」partial；
  残留 partial：仅框架、小位移、装置仅水平连接。
- **钢束沿程时变损失**（partial）：σpc/龄期/松弛按分段沿程
  计算，每段独立剩余力曲线进入施工阶段求解（均匀模式保留
  为钢束属性选项）；永久荷载 σpc 分量仍为均值。
- **截面优化**（partial）：新命令 `Section Optimization`
  （仅 Ribbon + 命令面板）——钢构件按截面分组，从截面库迭代
  分析 + GB 50017 验算至目标应力比，建议预览、一步撤销应用；
  目标/迭代/预测指数可编辑。仅钢构件、面积幂律预测。
- **基准**：弹性非线性时程与线性直积一致；双线性装置自由
  振动衰减且力封顶、耗能为正；黏滞阻尼衰减快于无阻尼；
  分段剩余力轴力按段比例（0.5/0.9 段 → 1000/1800）；
  优化器演示框架达目标或不劣于初始。命令 320 → 321，
  注册表 136/247/163（546）→ 136/249/163（548）。

### 设计深化 F3（隔震减震）Design deepening F3 (isolation / damping)

- **隔震减震验算**（partial）：Design › Seismic Design ›
  `Isolation / Damping Design` 新命令（仅 Ribbon + 命令面板）；
  铅芯橡胶支座 / 摩擦摆支座 / 黏滞阻尼器 / 金属阻尼器双线性
  参数（k1/k2/Qd/dy、半径/摩擦系数、C/α/力上限）GUI 可编辑，
  等效线性化周期与等效阻尼、减震系数 β、支座位移 / 橡胶
  剪应变 / 竖向压应力 / 拉应力验算，性能水准（小震/中震/大震
  层间位移角）与桥梁支座 E1/E2 位移与力验算；20 个系数全部
  partial（二手来源，GB 50011 / JGJ 297 风格，无条文编号），
  可编辑带重置与状态，Markdown 报告导出。
- **减隔震装置单元**（partial）：Civil NX Seismic Device 接通——
  装置布置于两节点间（最低节点一键布置），以设计位移处等效
  刚度进入线性求解器（竖向刚度与转动系数可编辑）；双线性
  骨干尚未进入非线性求解器，时程仍线性。
- **基准**：LRB D=0.2 m 等效刚度 1.5e6 N/m、等效阻尼约
  0.202、单圈耗能 76 kJ 与手算一致；摩擦摆周期
  2π√(R/g)≈2.84 s；黏滞力 C·v^α 与封顶手算一致。
  命令 319 → 320，注册表 136/245/164（545）→
  136/247/163（546）。

### 非线性深化 F2（纤维 + 滞回）Nonlinear deepening F2 (fibre + hysteresis)

- **纤维截面**（partial）：钢筋混凝土矩形/圆形、钢 I 形/箱形/
  圆管纤维网格 + 钢筋点纤维，网格密度可调；混凝土 Kent-Park
  抛物线 + 下降段（fck/Ec/εc0/εcu/ft/约束系数 K/残余比/受拉
  软化可编辑，约束为 Mander-lite 系数 partial），钢材双线性
  随动强化或 Menegotto-Pinto（fy/Es/硬化比/R0/a1 可编辑）。
  新命令 `Fibre Section (M-φ / P-M)`（仅 Ribbon + 命令面板）：
  弯矩-曲率（屈服/峰值/εcu 极限）、P-M 相关（界限点）、滞回环
  预览随参数实时更新。
- **纤维单元**：位移型梁柱单元（Gauss-Lobatto 积分点数 +
  内部子单元数可调）接入非线性求解器（荷载/位移/弧长控制、
  施工阶段状态携带）与 Pushover（勾选纤维单元）；轴力-弯矩
  耦合，剪切/扭转弹性，无粘结滑移（partial）。指定全部/选定
  单元，纤维单元上的铰自动移除并警告；结果含最大曲率/弯矩/
  轴力/屈服纤维数（CSV + 报告）。
- **铰滞回**（partial）：双线性随动强化 / Clough 刚度退化 /
  Takeda 捏拢，退化指数 α、捏拢比可编辑；耗能报告，状态跨
  施工阶段携带（默认仍为骨架无滞回，旧行为不变）。无内环
  记忆与循环强度退化。
- **基准验证**：RC 300×600 截面 My 200.2 vs 手算积分
  200.2 kN·m、Mu 199.7 vs 200.6（0.5%）；P-M 纯压 -6154 kN
  与手算一致；钢纤维悬臂屈服荷载 630.7 vs 手算 631.1 kN；
  双线性滞回单圈耗能 5800 J 与解析式一致。
- **限制**：时程分析仍线性（无纤维/滞回动力）；共转几何
  非线性与接触深化留后。命令 318 → 319，注册表
  136/243/164（543）→ 136/245/164（545）。

### AI 助手 AI assistant

- AI 助手第 3 轮（partial）：多步计划**反馈闭环**——每步完成
  后把执行日志与结果摘要回传模型，模型可修订剩余步骤，修订
  计划严格再校验并须用户重新批准才继续；最大反馈轮数可调
  （默认 3，0 关闭），停止条件为无修订/达上限/用户停止/步骤
  失败，修订记录入计划修订日志（partial：摘要在步骤结束时
  生成，分析任务仍在运行时可能缺失新结果）。新命令：
  `create_structure_group` / `create_boundary_group` /
  `create_load_group` / `create_stage` / `delete_stage`
  （施工阶段/组创建，未知组整批拒绝）、`set_mesh` /
  `generate_mesh`（area/free/box 网格配置与生成，set_mesh 存
  项目视图不进撤销栈）、`set_design` / `run_design` /
  `query_design`（十类设计验算组合/系数配置、运行、按类查询
  比值与 NG）、`create_template`。**截图输入**：合成整窗 PNG
  按可调上限（默认 1024 KiB / 1600 px）缩小压缩，缩略图预览
  与披露后以 `image_url` 发往配置端点供多模态模型，模型拒绝
  图片时明确报错（partial：整窗含面板，非裁剪视口）。
  **模板库**：框架/连续梁桥/桁架/排架参数化模板，AI 命令与
  GUI 选择器（AI Template Library）同一路径，参数可调可重置
  并持久化、范围校验、预览确认、一步撤销（partial：桥单梁线
  加墩柱、排架屋面梁铰接简化）。新命令 AI Template Library /
  AI Screenshot Attachment 仅 Ribbon + 命令面板。安全规则
  不变：密钥仅本地设置、修改必确认、查询自动、上下文可预览、
  图片只发往配置端点。命令 316 → 318，注册表
  136/241/164（541）→ 136/243/164（543）。

### 建模 Modeling

- MODELING M4b 导入与协同下（表格+IFC+AI）：**CSV/TSV 表格
  批量导入**——粘贴或读文件，五张模板（节点/单元/截面/
  材料/节点荷载，模板可保存 CSV/复制到剪贴板），分隔符
  （逗号/制表符/分号）与表头自动识别、列映射预览可改，
  长度单位比例（mm/cm/m 预置+自定义）与重合节点合并容差
  （默认 1 mm）GUI 可编辑可重置并持久化，错误行报告
  （行号+原因）可选跳过或中止整批，预览为模型副本试运行
  计数，整批一步撤销；编号即模型编号（已有编号更新），
  截面/材料按名称解析（未知名称为错误行，不静默默认）；
  不引 xlsx 依赖（Excel 另存 CSV 或粘贴）。**IFC 导入
  划界版**——STEP 文本解析 IfcBeam/IfcColumn/IfcMember
  轴线放置（IfcLocalPlacement 链/IfcAxis2Placement3D 组合、
  拉伸方向/长度或轴线折线）+ 矩形/圆形/I 形/空心型材
  生成截面，IfcPlate/IfcSlab/IfcWall 转板，长度单位取自
  IfcSIUnit 前缀/换算单位，材料名取自关联（弹性值为按
  名称的默认值，导入后可编辑），跳过/不支持报告明示
  计数，预览后替换/合并、一步撤销；自家 IFC 导出可
  往返（并修正导出放置 X 轴为局部 y，型材宽/高方向
  与导入约定一致）。**AI 新增 import_table 指令**
  （nodes/elements 表格文本走同一校验预览确认路径，
  严格字段，默认错误整批拒绝；DXF/IFC 文件导入不开放
  给 AI）。命令 314 → 316，注册表 136/239/164 →
  136/241/164（541）。partial：无真实 PKPM/YJK/Excel/
  Revit 样本校准，IFC 属性集/开洞/曲线轴线/分析视图
  实体不导入，Windows/HiDPI/IME 真机未测。

- MODELING M4a 导入与协同上（DXF）：DXF 图纸导入扩实体——
  LWPOLYLINE/POLYLINE（含 bulge 弧段离散）/ARC/CIRCLE 离散
  成折线（整圆默认 36 段、GUI 可编辑可重置）、INSERT 块
  展开一层（嵌套块跳过并在报告明示，partial）；导入前
  预览报告（实体/图层计数、跳过清单明示，文字/标注/
  填充等不再静默跳过）；$INSUNITS 自动换算、无单位时
  对话框选毫米（默认）/米；端点合并容差 GUI 可编辑
  （默认 1 mm，替代原写死 1e-6 m）；图层映射表
  （图层→梁/柱/桁架/忽略 + 默认截面/材料名称，存本机
  设置跨项目复用、不进项目文件，解析不到保留钢默认
  并报告）。DXF 底图描图——只读参考层（不进模型、
  不进撤销栈），开关/不透明度/偏移/缩放/旋转可编辑，
  直接建模捕捉接入底图端点/中点/交点（捕捉设置可关，
  交点上限可编辑）；项目文件仅存路径+变换（additive
  向后兼容），文件缺失明示失效不报错。DWG 不读取
  （对话框明示另存 DXF）。命令 313 → 314，注册表
  136/238/164 → 136/239/164（539）。partial：无真实
  PKPM/YJK/AutoCAD 样本校准，底图大图纸帧率与
  Windows/HiDPI/IME 真机未测。

- MODELING M3 参数化（轻量版）：轴距驱动——Define Grid 改轴线
  位置时预览「容差内 N 个节点将平移 Δ」（容差默认 0.001 m、
  GUI 可编辑可重置并持久化），可勾选不带动节点，Apply 一步
  撤销；无持久节点-轴线绑定，放射轴线不驱动（partial）。
  层高/标高驱动——改楼层高度/标高预览受影响节点数，默认
  「本层及以上整体平移」（归层口径保持），可切换「仅本层」
  （楼面/层带节点），楼面荷载面板标高随动，一步撤销。楼层
  批量复制——源层 + 层高列表文本（如 `3.6 3.6 4.2`，层数
  由列表长度决定）链式复制并汇总报告，整批一步撤销。通用
  向导参数持久化——梁/柱/拱/框架/桁架/板/壳七个向导输入
  与落位选项以 additive 字段存项目文件（旧文件兼容），重开
  回填；重生成合并/替换明示，生成实体不追踪（partial）。
  规则选择器——按楼层/轴线（容差内）/朝向（柱/梁/斜杆，
  角度容差可调）/长度范围 AND 组合生成选择集（选择菜单 +
  命令面板 + Ribbon），喂批量修改与 M2 编辑操作。AI 新增
  move_grid / set_storey_height / copy_storeys 指令（严格
  校验 + 预览确认不变，模型摘要含轴线/楼层）。命令
  312 → 313，注册表 135/238/164 → 136/238/164（538）。
  Windows/HiDPI/IME 真机未测。

- MODELING M2 编辑操作：Ribbon Node/Element › Edit 对混合选择集
  （节点 + 杆件 + 板 + 实体）统一操作——线性阵列（Ctrl+D）、
  极坐标阵列（步距角/总角度）、镜像选择集（Shift+M，XY/XZ/YZ
  平面 + 偏移，保留/删除原实体，板绕向与实体连接修正、杆件
  局部 qz 变号）、变换选择集（移动/旋转/缩放，可复制）、
  按比例/距 i 端距离分割单元、延伸/修剪单元（距离/平面/
  投影点/另一单元轴，原端节点不拖动）、合并单元共线容差
  （°，默认 0 严格）。对话框虚线幽灵预览 + 干运行预览计数，
  Apply 一步撤销；复制选项属性/边界/荷载分别开关、重合容差
  可调、默认值可重置（partial）。AI 新增 linear_array /
  polar_array / mirror_selection 指令（预览确认不变）。命令
  306 → 312，注册表 131/236/164 → 135/238/164（537）。
  partial：斜平面镜像支承模式与全局压力方向、延伸至单元取
  轴线最近点不分割对方。Windows/HiDPI/IME 真机未测。

- MODELING M1 视口直接建模：建模/选择模式切换（M + Ribbon
  Node/Element › Direct Modeling + 命令面板，状态栏模式按钮、
  十字光标、底部帮助行；经典菜单冻结）；绘制节点（N）、绘制梁
  （B，两次点击连续链）、绘制板（P，多边形点击首点/Enter/右键
  闭合），橡皮筋预览带长度/角度/Δ 读数，Esc 取消、Backspace
  撤销顶点，每实体一步撤销且不移动相机；捕捉扩端点/工作平面
  轴线（既有节点/中点/点网格/楼层轴网线，状态栏开关、F9、捕获
  半径可调）；工作平面 XY/XZ/YZ + 偏移（标高）GUI 可编辑可重置
  并持久化；坐标框精确输入（x,y,z / @dx,dy,dz / 长度）；默认
  截面/材料/板厚创建时赋给新梁/板。partial：中点捕捉不分割
  构件、板 >4 点扇形三角化（凹轮廓未耳切）、无分段/偏心/索
  类型。命令 302 → 306，注册表 129/234/164 → 131/236/164
  （531）。Windows/HiDPI/IME 真机未测。

### AI 助手 AI assistant

- AI 助手第 2 轮（partial）：分析配置命令 `set_analysis`
  （linear/P-Δ/屈曲/模态/非线性控制/施工阶段时变开关，与类型
  无关字段拒绝）、荷载组合创建/修改/删除、`run_analysis`
  kind（static/nonlinear）；结构化结果摘要（最大位移/层间位移/
  反力合计/内力包络/NG 清单带位置）预览后发送解读，提议修改
  仍预览确认；多步计划（批准后逐步确认，暂停/停止/跳步/撤销
  上一步，最大步数可调，步间不再次询问模型为 partial）；SSE
  流式回复（不支持时回退整段，流式取消中止连接）。安全规则
  不变：密钥仅本地设置、修改必确认、查询自动、上下文可预览。
  注册表与命令计数不变（129/234/164，302 条命令）。

- AI 助手（第 1 轮，partial）：OpenAI 兼容 API（OpenAI / DeepSeek /
  通义千问 / Kimi / Ollama 预设），模型摘要上下文可预览，类型化命令
  批次预览确认后原子应用（一步撤销），查询自动执行；密钥仅存本地
  设置（明文，见手册第 11 章）。无流式输出、无多步规划。

### 界面 GUI

- GUI 优化 G4（真机适配，代码侧准备）：窗口位置/最大化状态持久化
  （还原几何单独保存，明显屏外位置自动移回）；修复界面字号
  125% 下窗口逐次重启变小（几何按原生点存取）；View Options
  显示缩放读数（系统缩放 × 界面字号）；中文输入法组字时
  Enter/Esc 不触发命令面板/对话框/开始页动作；文件对话框起始
  目录回退到现存上级目录；设置文件损坏时保留 `.bak` 备份并可
  恢复，窗口/面板几何手改极端值钳制。注册表与命令计数不变
  （129/234/164，302 条命令）。Windows 真机项见合并验收脚本。

- GUI 优化 G3（视口交互）：建模态悬停预选高亮（淡色描边）+ 一行
  实体提示（类型/ID/坐标/截面/材料/板厚，结果悬停值优先）；
  拾取半径可调（默认 12 px，4–24，持久化，节点绝对优先不变）；
  选择类型过滤（节点/构件/板/实体，作用于点击与框选/多边形，
  视口指示、重启恢复全开）；视口光标反馈（手型/十字/抓取）；
  框选实时模式标签与将选计数（节流，大模型降级）；缩放至选择集
  （Shift+F + Ribbon/命令面板/右键菜单，无选择禁用，命令
  301 → 302）；快捷键单一绑定表生成视口帮助行与手册第 9 章
  核对（冲突/元数据单测），对话框 Enter 确认主按钮（无文本
  编辑焦点时）。注册表计数不变（129/234/164）。

- GUI 优化 G2（统一设计语言）：核实状态徽标（部分/未核实/已核实/
  已核实（次级），语义色 + 悬停来源，Ribbon 圆点同色）；对话框
  footer 统一（左对齐、应用→关闭 / 确定→应用→取消、主按钮强调色、
  Esc 关闭，修正移动荷载对话框按钮顺序）；界面字号四档
  （90%/100%/110%/125%，显示选项中切换、持久化）与字号阶梯装入
  样式；对话框宽度三档定版（460/620/680，640 并入 620）、NG 红
  随主题、重置/数值行/系数表等共享组件收编。命令与注册表计数
  不变（301 条命令、129/234/164）。

- GUI 优化 G1（导航与首页）：启动开始页（新建/打开/最近文件/示例模型/
  向导/AI/手册，可关闭、Ribbon 首页重开，最近文件上限可调）；命令面板
  拼音首字母搜索、收藏（★）与最近使用、Ribbon 位置与实现状态徽标；
  Ribbon 页签按建模→荷载→分析→设计→结果→工具工作流分组（命令不增减）；
  状态栏补未保存标记与求解器后端。301 条命令全部可达。

### 分析 Analysis

- 非线性深化：集中塑性铰（骨架可编辑）、荷载/位移/弧长三控制、
  间隙/接触迭代、非线性施工阶段状态传递。

### 网格 Mesh

- 网格深化：自由三角形网格（多边形+孔洞、尺寸场、加密区）、
  光顺/质量优化、ZZ 指标自适应加密。

### 手册 Documentation

- 用户手册：docs/ 中文手册与 partial 用户版清单。

### 发布工程 Release engineering

- 更新提示（仅提示、不自动下载）：启动时每天至多一次向 GitHub 查询最新
  版本号，发现新版在 Ribbon 下方显示横幅（打开下载页 / 稍后提醒 / 跳过
  此版本）；About 对话框与命令面板可手动检查、可关闭自动检查。仅发送
  一次 GitHub API 请求，无遥测。

- Windows 安装包（Inno Setup，当前用户安装、无需管理员权限）：开始菜单/
  可选桌面快捷方式、`.apm` 文件关联、标准卸载；Release 同时提供
  安装包与便携 zip，均附 SHA256。

## [0.5.0] - 2026-12-15

首个公开发布版。产品定名**雨燕 Apus**（可执行文件 `apus.exe`），此前开发
代号为 section-properties / viewport-poc，仓库名暂不更改。

First public release, named **雨燕 Apus** (`apus.exe`); previously developed
as section-properties / viewport-poc. The repository keeps its old name
for now.

### 发布工程 Release engineering

- 版本号全 workspace 统一为 0.5.0（单一来源 `workspace.package.version`），
  About 对话框显示产品名、版本、git 提交与构建日期。
- 可执行文件改名 `apus.exe`，窗口标题「雨燕 Apus」，嵌入程序化绘制的
  雨燕图标（多尺寸 .ico + 窗口图标）。
- 命令行：`apus [项目.apm]` 启动即打开项目（拖到 exe 上同理），
  `--version` / `--help` 打印后退出，未知参数忽略。
- Windows 构建静态链接 VC++ 运行时（crt-static），便携包在干净机器上
  无需安装运行时。
- 新增 README、MIT LICENSE、本更新日志；tag `vX.Y.Z` 触发发布流水线，
  产出便携 zip + SHA256 并创建 GitHub Release。
- 项目文件扩展名保持 `.apm`（与旧文件兼容）；文件关联注册随
  安装包（D2）提供。

### 功能概览 Feature overview（截至 0.5.0 累计）

一款面向桥梁与建筑的结构分析与设计桌面软件，工作流与命令组织参考
MIDAS Civil NX（复刻方向，非官方产品）。命令注册表共 521 项：
128 已实现 / 225 部分实现 / 168 占位。

- **建模**：节点/单元（梁、桁架、板壳、实体）、截面库与 PSC/变截面、
  材料库、楼层/轴网与刚性楼板、桥梁向导（PSC 箱梁、钢-混组合梁）、
  预拱度、边界与刚性连接、荷载工况与组合、移动荷载、施工阶段、
  预应力钢束与损失、徐变收缩。
- **分析**：静力、模态、反应谱、屈曲、P-Δ、时程、Pushover、谐响应、
  几何非线性索单元、自动荷载组合、侧向荷载生成（风/地震）、
  车辆荷载（HL-93 / EN LM1 / AS 5100 等）。
- **设计**：钢结构 GB 50017 / AISC 360 / EC3、混凝土 GB 50010、
  木结构 GB 50005 / EN 1995、钢连接、抗震 GB 50011、PSC 验算
  JTG 3362、钢-混组合桥、SRC 型钢混凝土、板/墙配筋（Wood-Armer、
  冲切）、框架柱计算长度、钢疲劳、加劲肋与局部稳定、裂缝宽度、
  支座/伸缩缝选型。
- **结果与出图**：内力/应力/位移图、变形动画、表格筛选排序与
  CSV/TSV 导出、设计报告（Markdown）、截图与图框、工程量统计。
- **导入导出**：MGT/MCT（方言兼容为 partial，校准暂停中）、DXF、
  IFC4、结果 CSV。
- **界面**：中文默认、中英实时切换；Ribbon + 命令面板；wgpu 渲染
  （DX12/Vulkan/Metal）与 OpenGL 回退；深/浅主题。

### 已知限制 Known limitations

- 大量规范系数为二手来源核对、标注 partial 并可 GUI 修改，待规范
  原文逐项核实；请勿直接用于正式设计出图。
- 挠度验算为逐单元口径（报告中显著标注），非整体挠度。
- MGT/MCT 导入导出未用真实 Civil 样本校准（partial）。
- Windows 真机（真实 GPU、HiDPI、中文输入法）验收进行中。
- Rating（荷载等级评定）明确不做，注册表中标记为延期。

[0.7.0]: https://github.com/yandongqiang/apus/releases/tag/v0.7.0
[0.6.0]: https://github.com/yandongqiang/apus/releases/tag/v0.6.0
[0.5.0]: https://github.com/yandongqiang/section-properties/releases/tag/v0.5.0
