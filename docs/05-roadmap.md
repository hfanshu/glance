# 05 · 路线图、任务拆解与风险

## 1. 里程碑总览

| 里程碑 | 目标 | 产出 | 验收 | 预估 |
| --- | --- | --- | --- | --- |
| **M0** 技术验证 | 证明「置底 + 透明 + 磨砂 + 不抢焦点」可行 | `spikes/` 可运行 demo + 实测报告 | 04 文档 §13 的 5 条全绿 | 2–3 天 |
| **M1** 外壳与配置 | 能增删组件、记住位置、托盘控制 | 可日常自用的空壳 | 重启后布局 100% 还原 | 5–7 天 |
| **M2** 首批组件 | Clock / Calendar / SysMon / Weather / Notes | 5 个组件可交互 | 每个组件有独立验收项 | 7–10 天 |
| **M3** 视觉打磨 | 「像苹果」的关键 20% | 主题系统 + 材质切换 + 动效 | 截图对比 macOS，主观评分 ≥ 8/10 | 4–6 天 |
| **M4** 稳定性与性能 | 长时间运行不出事 | 全屏隐藏、Win+D、热插拔、日志 | 连续 8h 无崩溃，指标达标 | 4–5 天 |
| **M5** 分发 | 可安装给别人用 | NSIS 安装包 + 文档 + CI | 干净机器一次装成 | 2–3 天 |

合计 **24–34 个工作日**（单人，业余节奏约 6–8 周）。

## 2. M0 · 技术验证 Spike（2–3 天）

> 目标不是「做产品」，是**把不确定性打死**。允许代码丑陋、允许硬编码，结论写回 04 文档。

### 验收清单（逐条勾）

> 2026-11-26 实测结论见 [spikes/m0/REPORT.md](../spikes/m0/REPORT.md)。

- [x] **A. 窗口底子**：`transparent(true) + decorations(false) + skip_taskbar(true) + resizable(false)` 建窗成功，页面 `background: transparent` 后四角真透明（截图验证 alpha）。→ 通过；透明靠 tao 的 sheet-of-glass（空区域 blur-behind），不是 `WS_EX_LAYERED`。
- [x] **B. 置底**：窗口压到桌面底层，打开记事本不会盖住组件；点组件覆盖区域下方的桌面图标能否点到（记录「能/不能」及规避成本）。→ 通过；z-order 594–597/599。**桌面图标点击未测**（需空桌面），随 24px 留白的命中问题一起进 M1。
- [x] **C. 不抢焦点**：点组件时当前前台窗口标题不变（用 `GetForegroundWindow` 打印验证）；开始菜单、任务栏正常。→ 通过；真实点击后前台标题不变。坑：`show()` 会重置 tao 扩展样式，必须在 `show()` 之后断言。
- [x] **D. 材质四选一**：`apply_acrylic` / `DwmEnableBlurBehindWindow` / `DWMWA_SYSTEMBACKDROP_TYPE` / 壁纸采样模糊，各出一张截图；记录哪个「像 macOS」且 CPU 开销可接受。→ **通过（结论不是四选一，而是没得选）**：三条原生路都没有「真实模糊 + 逐像素透明」，只有 sheet-of-glass 保住透明但不模糊。于是按方案 4 用**壁纸采样**合成磨砂，观感达标；截图见 `spikes/m0/shots/`。
- [x] **E. 拖动与持久化**：编辑态拖动 → 8px 吸附 → `Moved` 事件回写 JSON → 重启还原；125% 缩放下不偏移。→ 通过（程序化移动验证吸附与原子写回）；真实鼠标拖拽与 125% 缩放待人工验收。


### 交付物

```
spikes/m0/
├─ demo/                 # 最小 Tauri 工程（可丢弃）
├─ shots/                # 4 张材质截图 + 置底对比图
└─ REPORT.md             # 每条验收的结论、参数、坑
```

### 退出条件

5 条全绿 → 进入 M1；若有 1 条不绿，先评估是否有 Plan B（例如材质只能走壁纸采样），**带着已知限制往下走**，不要卡死。

## 3. 任务拆解

### M1 · 外壳与配置（T-101 ~ T-112）

> 进度（2026-11-26）：T-101/T-102/T-103/T-104/T-105/T-108/T-109/T-111/T-208 已完成并有实测证据；
> 剩余 T-106（托盘）、T-107（设置页）、T-110（单实例已接、自启待验）、T-112（空壳联调）。

| ID | 任务 | 产出 | 依赖 | 估时 |
| --- | --- | --- | --- | --- |
| T-101 | 目录脚手架 + workspace 约定 | `src-tauri/`、`src/`、脚本 | — | 0.5d |
| T-102 | 配置 schema + 原子读写 | `config/{schema,store}.rs` | T-101 | 1d |
| T-103 | 窗口工厂（按配置建窗/销毁/复用） | `widgets/window.rs` | T-102 | 1d |
| T-104 | 置底/不抢焦点/材质封装 | `platform/win/{shell,backdrop}.rs` | M0 结论 | 1d |
| T-105 | 显示器枚举 + 指纹 + 锚点换算 | `platform/win/monitor.rs` | T-102 | 1d |
| T-106 | 托盘图标 + 菜单（显示/隐藏/编辑/设置/退出） | `tray.rs` | T-103 | 0.5d |
| T-107 | 设置窗口（普通窗口，独立路由） | `src/settings/` | T-103 | 1d |
| T-108 | 编辑模式全局态 + 热键 `Ctrl+Alt+E` | `ipc/commands.rs` | T-106 | 0.5d |
| T-109 | 网格吸附 + 位置防抖写回 | 前端 `snap.ts` | T-108 | 0.5d |
| T-110 | 单实例 + 开机自启 | 插件接入 | T-101 | 0.5d |
| T-111 | 日志 + panic hook + 诊断页骨架 | `logging.rs` | T-101 | 0.5d |
| T-112 | 空壳联调：4 个占位卡片的增删改查 | — | 全部 | 1d |

**M1 验收**：装完首次启动出现 4 张占位卡；拖到任意位置重启后原位还原；托盘能一键隐藏全部；`Ctrl+Alt+E` 正常进出编辑态。

### M2 · 首批组件（T-201 ~ T-210）

| ID | 任务 | 产出 | 依赖 | 估时 |
| --- | --- | --- | --- | --- |
| T-201 | `WidgetFrame` 统一容器（圆角/材质/阴影/主题变量） | `shell/WidgetFrame.tsx` | M1 | 1d |
| T-202 | 组件注册表（kind → 组件 + 默认尺寸/选项） | `widgets/registry.ts` | T-201 | 0.5d |
| T-203 | Clock：时:分、日期、星期、秒开关 | `widgets/Clock` | T-202 | 0.5d |
| T-204 | Calendar：月视图、今天高亮、周起始配置 | `widgets/Calendar` | T-202 | 1d |
| T-205 | SysMon：sysinfo 采集 + 环形缓冲 + 迷你曲线 | `services/sysmon.rs` + 前端 | T-202 | 1.5d |
| T-206 | Weather：Open-Meteo 接入 + 城市选择 + 缓存/退避 | `services/weather.rs` | T-202 | 1.5d |
| T-207 | Notes：文件存储 + 自动保存 + Markdown 预览 | `widgets/Notes` | T-202 | 1d |
| T-208 | 组件级选项面板（`⋯` 菜单） | `shell/WidgetMenu.tsx` | T-202 | 0.5d |
| T-209 | 首帧性能打点 + IPC 体积检查 | — | T-205 | 0.5d |
| T-210 | 5 个组件走查 + 边界尺寸适配 | — | 全部 | 1d |

**M2 验收**：5 个组件同时开，空载 CPU < 1.5%，内存 < 380MB，曲线不抖、时钟秒不跳版。

### M3 · 视觉打磨（T-301 ~ T-308）

| ID | 任务 | 产出 | 估时 |
| --- | --- | --- | --- |
| T-301 | 设计令牌（颜色/圆角/间距/字阶）落 Tailwind `@theme` | `styles/tokens.css` | 0.5d |
| T-302 | 深浅色自动跟随（注册表监听 + 系统广播） | `theme` service | 1d |
| T-303 | 强调色读取 `ColorizationColor` 并派生色板 | `theme/accent.ts` | 0.5d |
| T-304 | 壁纸采样材质（裁切 + 模糊 + 暗色叠加） | `platform/win/wallpaper.rs` | 1.5d |
| T-305 | 动效系统：进入/退出/编辑态抖动/数字过渡 | `lib/motion.ts` | 1d |
| T-306 | 字体与图标统一（tabular-nums、SF 风格图标映射） | — | 0.5d |
| T-307 | 减少动效 / 高对比度适配 | — | 0.5d |
| T-308 | 截图对比 macOS，逐项调视觉参数 | `docs/shots/` | 1d |

### M4 · 稳定性与性能（T-401 ~ T-408）

| ID | 任务 | 产出 | 估时 |
| --- | --- | --- | --- |
| T-401 | 全屏检测 + 自动隐藏/恢复 | `platform/win/fullscreen.rs` | 1d |
| T-402 | Win+D / 显示桌面 兜底恢复 | `platform/win/shell.rs` | 1d |
| T-403 | 显示器热插拔、休眠唤醒恢复 | `monitor.rs` | 1d |
| T-404 | 电源感知降级（电池模式） | `platform/win/power.rs` | 0.5d |
| T-405 | 内存压测：8 组件 × 8 小时 | 报告 | 1d |
| T-406 | 崩溃日志 + 诊断导出 | `logging.rs` | 0.5d |
| T-407 | 配置损坏/版本升级的容错演练 | 测试 | 0.5d |
| T-408 | 边界场景回归清单（13 条坑位逐条过） | `docs/qa.md` | 1d |

### M5 · 分发（T-501 ~ T-505）

| ID | 任务 | 产出 | 估时 |
| --- | --- | --- | --- |
| T-501 | NSIS 配置 + 图标 + 安装/卸载钩子 | `tauri.conf.json` | 1d |
| T-502 | GitHub Actions：fmt / clippy / build / 产物上传 | `.github/workflows/build.yml` | 0.5d |
| T-503 | 版本号与 CHANGELOG 规范 | `CHANGELOG.md` | 0.5d |
| T-504 | 干净虚拟机安装验证（无 WebView2 场景） | 记录 | 0.5d |
| T-505 | README 补截图/GIF/常见问题 | — | 0.5d |

## 4. 迭代与工程规范

- **分支**：`main` 可发布；功能 `feat/<id>-<slug>`；spike 用 `spike/m0`，合并前删。
- **提交**：Conventional Commits（`feat: `、`fix: `、`chore: `、`docs: `），一个任务一个 PR/合并。
- **CI**（windows-latest）：
  ```yaml
  - cargo fmt --check
  - cargo clippy --all-targets -- -D warnings
  - cargo test
  - pnpm tsc --noEmit && pnpm build
  - pnpm tauri build（仅 tag 触发）
  ```
- **每完成一个里程碑**：更新本文档勾选状态、补 `docs/shots/` 截图、在当前版本号 +0.1。

## 5. 风险登记册

| # | 风险 | 概率 | 影响 | 缓解 / 触发信号 |
| --- | --- | --- | --- | --- |
| R1 | DWM 磨砂在 24H2/25H2 失效 | 中 | 高（核心卖点） | 壁纸采样兜底；M0 就验证 4 种方案 |
| R2 | 6 个 WebView2 内存超 500MB | 中 | 中 | 单画布预案（03 §9）；限制组件数；隐藏即停 |
| R3 | 置底窗口被某些全屏工具顶起 | 中 | 中 | 前台窗口监听重新压底 + 全屏主动隐藏 |
| R4 | Win+D 后不恢复 | 中 | 中 | 吞 `SC_MINIMIZE` + 2s 兜底恢复 |
| R5 | 拖拽在 `NOACTIVATE` 下失效 | 高 | 低 | 编辑态临时去掉该样式（已设计） |
| R6 | 未签名安装包被 SmartScreen 拦 | 高 | 低 | README 说明；正式版再考虑证书 |
| R7 | 高 DPI 位置漂移 | 中 | 中 | 逻辑坐标 + 锚点 + 多缩放实测 |
| R8 | WebView2 被组策略禁用 | 低 | 高 | 安装时检测并提示；文档给离线安装包方案 |
| R9 | 托盘/自启被杀软误报 | 低 | 中 | currentUser 安装；不写敏感位置；提供绿色版 |
| R10 | 天气 API 限流/变更 | 低 | 低 | 30min 缓存 + 退避 + 可换 provider 的 trait |

**每周复查**：新增风险入表，关闭的标 ✅ 并写结论。

## 6. 第一周日程（可直接照做）

| Day | 上午 | 下午 | 产出 |
| --- | --- | --- | --- |
| D1 | 脚手架 + 跑通 `tauri dev` | 写 spike A（透明无边框） | demo 能显示透明卡片 |
| D2 | spike B（置底）+ C（不抢焦点） | 修坑，记录结论 | 截图 + 结论 |
| D3 | spike D（4 种材质各来一版） | 选型定案，写 `REPORT.md` | 材质决策 |
| D4 | spike E（拖动/吸附/持久化/125% 缩放） | 收尾，清理 spike 代码 | M0 验收全绿 |
| D5 | M1：T-102 配置 schema + store | T-101 目录整理、CI 骨架 | 配置能读写 |

## 7. 之后可以做什么（不进 v1）

1. **智能堆叠**：同位置多卡片，滚轮/箭头切换，数据结构已留 `stackId`。
2. **组件市场**：受限 JS 沙箱（`QuickJS`）+ 声明式 API，避免第三方代码碰系统能力。
3. **多用户/多桌面**：每虚拟桌面一套布局（`IVirtualDesktopManager`）。
4. **移动端联动**：手机推便签到桌面（局域网 mDNS + 二维码配对）。
