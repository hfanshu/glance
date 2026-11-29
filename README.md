# Glance · Windows 桌面小组件（Rust）

> 把 macOS Sonoma 那种「桌面级小组件」体验搬到 Windows 11：常驻桌面底层、半透明磨砂、圆角、不抢焦点、可拖拽吸附、编辑模式抖动。
> 技术路线：**Rust（Tauri 2）作外壳与系统能力层 + WebView2 渲染界面**，所有 Windows 底层行为在 Rust 侧实现。

---

## 1. 现状

| 项 | 状态 |
| --- | --- |
| 阶段 | **M0 技术验证已完成**，进入 M1 外壳与配置 |
| 代码 | 可运行：Tauri 2 外壳 + `platform/win` 底层 + 4 个真实组件 + macOS 风格 Dock |
| M0 结论 | [spikes/m0/REPORT.md](spikes/m0/REPORT.md)（五条验收全绿；材质走「壁纸采样」合成磨砂） |
| M1 已有 | 编辑态（`Ctrl+Alt+E` 进出、`Esc` 退出）、拖拽 + 8px 网格吸附 + 原子持久化、每卡片选项面板（尺寸 / 显示秒数 / 锁定位置）、显示器变化按锚点重排 |
| Dock | 屏幕底部居中的图标栏：真实图标、悬停放大、运行指示点、点击聚焦或启动、右键菜单（打开 / 关闭窗口 / 固定或移除） |
| 截图 | `spikes/m0/shots/`（五种材质） · `docs/shots/`（编辑态、选项面板、Dock） |
| 更新时间 | 2026-11-26 |

已核对的本机环境：

```
Windows 11 专业版 10.0.26300   x86_64-pc-windows-msvc
rustc / cargo 1.100.0          node 24.9.0 / pnpm 11.9.0
WebView2 Runtime 158.0.4370.33 显示器 1920×1080（工作区高 1032，任务栏 48px）
```

跑起来：

```powershell
pnpm install
.\scripts\dev.ps1 restart        # 沉底形态（正常使用）
.\scripts\dev.ps1 status         # 看 z-order / 不抢焦点 / 材质诊断
```

`-Top` 会让组件临时置顶，便于在全屏窗口之上截图；`-Material <wallpaper|dwm|blur|acrylic|mica|solid>` 切换材质。

编辑模式（`Ctrl+Alt+E` 进出，`Esc` 退出）：
| 操作 | 说明 |
| --- | --- |
| 拖拽 | 按住卡片顶部横条移动，松手吸附到 8px 网格并原子写回配置 |
| `⋯` 选项 | 尺寸（小/中/大）、时钟显示秒数、锁定位置 |
| 锁定 | 锁定的卡片不显示拖拽条、拖不动，顶部显示锁图标 |

开发辅助环境变量：`GLANCE_MODE=edit` 直接以编辑态启动、`GLANCE_ON_TOP=1` 置顶（截图用）、
`GLANCE_MATERIAL=<材质>` 覆盖材质、`GLANCE_DIAG=1` 每 4s 写 `%LOCALAPPDATA%\Glance\diag.json`。

---

## 2. 一句话验收

安装后双击图标，**1.5 秒内**桌面出现 4 张半透明圆角卡片；点击卡片以外区域不会夺走焦点、不影响桌面图标；按 `Win+D` 和进入全屏游戏时自动让位；空载 CPU **< 1%**、6 个组件常驻内存 **< 350MB**。

---

## 3. 文档导航

| 文档 | 解决的问题 |
| --- | --- |
| [docs/01-product.md](docs/01-product.md) | 对标 macOS 的哪些特性、做什么不做什么、功能优先级、视觉与交互规格、成功指标 |
| [docs/02-tech-stack.md](docs/02-tech-stack.md) | 6 种技术方案横向打分、为什么是 Tauri 2、依赖清单与版本策略 |
| [docs/03-architecture.md](docs/03-architecture.md) | 窗口模型（一组件一窗 vs 单画布）、线程模型、Rust 模块划分、IPC 契约、配置 schema、坐标系 |
| [docs/04-windows-notes.md](docs/04-windows-notes.md) | 桌面层级、磨砂材质四种实现与兼容矩阵、圆角/阴影、不抢焦点、Win+D、全屏检测、DPI、自启、坑位清单 |
| [docs/05-roadmap.md](docs/05-roadmap.md) | M0–M5 里程碑、37 个可执行任务、验收标准、风险登记册、第一周日程 |

---

## 4. 技术栈速览

**版本为 2026-11-26 实测值，Tauri 走 2.x stable 线**（`cargo search` 会看到 3.0.0-alpha，不要用）。

```
外壳    tauri 2.12 / tauri-build 2.x / Rust 1.96
渲染    WebView2 + Vite 8.3 + React 19.3 + TypeScript + Tailwind CSS 4.3
动效    motion 14.14
系统    windows 0.62（Win32 API）/ window-vibrancy 0.8（材质）/ sysinfo 0.40（监控）
数据    serde / tokio / reqwest（天气）/ chrono / tracing
打包    tauri-bundler → NSIS（currentUser）+ WebView2 bootstrapper
```

---

## 5. 规划中的目录

```
rust-desktop-widget/
├─ src-tauri/
│  ├─ Cargo.toml
│  ├─ tauri.conf.json
│  ├─ capabilities/default.json      # 最小权限
│  └─ src/
│     ├─ main.rs / lib.rs / app.rs   # 启动、插件、事件循环
│     ├─ config/                     # schema、原子读写、版本迁移
│     ├─ platform/win/               # 置底、材质、DPI、全屏、壁纸采样
│     ├─ services/                   # clock / sysmon / weather / media
│     ├─ widgets/                    # 组件注册表与窗口工厂
│     └─ ipc/                        # commands / events
├─ src/                              # 前端
│  ├─ widgets/{Clock,Calendar,SysMon,Weather,Notes}/
│  ├─ shell/                         # WidgetFrame、编辑模式
│  ├─ lib/                           # ipc、theme、motion
│  └─ styles/
├─ docs/                             # 本目录
└─ spikes/                           # M0 技术验证，可丢弃
```

---

## 6. Dock（macOS 底部软件条）

启动后屏幕底部中央会出现一条图标栏：

| 操作 | 效果 |
| --- | --- |
| 鼠标划过 | 图标放大，左右邻居跟着起伏 |
| 单击 | 应用没开就启动它；已开就把窗口切到前台 / 还原最小化 |
| 右键 | 打开 / 关闭窗口 / 固定到 Dock / 从 Dock 移除 |
| 图标下方小点 | 表示该应用正在运行 |
| 点击图标 | 应用不在前台 → 切到前台；已经在前台 → **最小化**（再点一次回来） |
| 通栏 | 条横跨整个工作区（3440 宽）；**图标 + 系统区作为一个整体居中**（系统区紧跟在图标后面）；Dock 两侧不会再露出后面窗口的内容 |
| 系统状态 | 显示输入法（中/英）、网络（无线/有线/离线）、音量、时间日期。**点输入法**切换输入法（Win+Space）、**点网络**弹出自己的 Wi-Fi 面板（贴在图标上方）、**点音量**静音/滚轮调节、**点铃铛**打开通知中心 |
| 独占工作区 | 注册为系统 AppBar（`SHAppBarMessage`），工作区底边让出 72px，**最大化窗口不会再铺到 Dock 底下**（和任务栏同样的机制）。每 2 秒检查工作区，任务栏显示/隐藏后 Dock 自动跟到新位置 |
| 点击穿透 | 用**窗口裁剪区域**（`SetWindowRgn`）把窗口裁成条本身；条上方仍穿透。悬停放大时只对图标组临时开一个口子（否则 68px 的图标会被裁掉），菜单打开时临时恢复整窗 |
| 只显示真正的应用窗口 | 16×16 的单实例助手窗、160×28 的挂起窗、Shell 自身窗口都会被过滤 |
| 托盘最小化的应用 | 仍显示运行小点；点击会把窗口唤回来，而不是再开一个实例 |
| 按住图标左右拖动 | 调整顺序（蓝色竖条是落点）；拖动未固定的应用会顺带把它固定 |
| 程序夹（▦） | 打开「所有程序」：860px 宽的图标网格，分为 17 组：AI 工具 / 编辑器 IDE / 终端 Shell / 数据库 / 接口调试 / 容器虚拟化 / 开发工具 / 办公 / 设计 / 媒体 / 沟通 / 浏览器 / 游戏 / 网络 / 系统 / 云存储 / 其他；点一下即启动，每格右上角 📌 固定到 Dock |
| `+` 按钮 | 同样是「所有程序」面板，但点一下是**加入 Dock**（不启动） |
| 在条上空白处右键 | 开机自启开关、退出 Glance |

图标是从可执行文件里真实提取的（`IShellItemImageFactory`，和资源管理器同一套），
按「路径 + 修改时间」缓存；Dock 只在运行状态变化时才重绘。

### 添加图标

三种方式：

1. **点 Dock 末尾的 `+`** —— 弹出「已安装应用」面板：自动扫描开始菜单与桌面的快捷方式（本机 222 个），
   带搜索框，点一下即加入；列表里找不到的用右上角「浏览…」手动选文件。
2. **右键正在运行的应用图标 → 固定到 Dock** —— 适合把当前开着的程序留下来。
3. **把文件拖到 Dock 上** —— 拖入的 exe/快捷方式会直接固定。

固定列表存在 `%APPDATA%\Glance\config.json` 的 `dock.pinned`（绝对路径数组），也可以手改。
右键「从 Dock 移除」可以把图标移出列表；应用只是在运行、没被固定的话，关掉后会自动消失。

首次启动会探测本机存在的 Chrome / Edge / Windows Terminal / 记事本 / VS Code / 计算器；
不想要 Dock 就把 `dock.enabled` 设为 `false`。

## 7. 下一步（M1）

M0 的 5 条验收已在 [spikes/m0/REPORT.md](spikes/m0/REPORT.md) 里逐条结案。M1 按优先级：

1. **壁纸采样材质**（T-304）——原生模糊与逐像素透明互斥（见 REPORT §4），这条路决定"像不像 macOS"。
2. 托盘图标与菜单（T-106）；设置窗口与诊断页（T-107 / T-111，`diagnose` 命令已可用）。
3. 真实鼠标拖拽验收 + 编辑态打磨（`Ctrl+Alt+E` 已注册、`Esc` 已能退出）。
4. `--release` 复测内存与冷启动，判定风险 R2（debug 下 796MB 不可比）。

**先做壁纸采样，再补功能。** 材质是产品核心卖点，其余都是常规工程。

---

## 8. 关键决策（ADR 摘要）

| # | 决策 | 理由 | 备注 |
| --- | --- | --- | --- |
| 1 | Tauri 2 而非原生 egui/Slint | 视觉还原度是产品核心，CSS 做玻璃拟态成本最低 | 内存超标时 P3 切单画布或 wgpu |
| 2 | MVP 一组件一窗 | 独立拖拽/定位/层级，实现简单 | 6 窗以内内存可接受 |
| 3 | 置底用 `HWND_BOTTOM` 轮询，不用 WorkerW 挂载 | WorkerW 方案随 Windows 版本易碎 | WorkerW 仅作实验分支 |
| 4 | 磨砂「双轨」：DWM 实时模糊 + 壁纸采样静态模糊 | 前者真实、后者 100% 可用且可调到好看 | 运行时切换，默认自动降级 |
| 5 | 尺寸只给 小/中/大 三档，不做自由缩放 | 贴近 Apple 手感，省掉大量布局适配 | 网格吸附 8px |
