# Glance · Windows 桌面小组件（Rust）

> 把 macOS Sonoma 那种「桌面级小组件」体验搬到 Windows 11：常驻桌面底层、半透明磨砂、圆角、不抢焦点、可拖拽吸附、编辑模式抖动。
> 技术路线：**Rust（Tauri 2）作外壳与系统能力层 + WebView2 渲染界面**，所有 Windows 底层行为在 Rust 侧实现。

---

## 1. 现状

| 项 | 状态 |
| --- | --- |
| 阶段 | 规划完成，等待 M0 脚手架 |
| 代码 | 尚未初始化（`src-tauri/`、`src/` 在 M0 生成） |
| 本目录内容 | 文档与规划（见下） |
| 规划日期 | 2026-11-26 |

已核对的本机环境：

```
Windows 11 专业版 10.0.26300   x86_64-pc-windows-msvc
rustc / cargo 1.96.0           node 24.9.0 / pnpm 11.9.0
WebView2 Runtime 158.0.4370.33 显示器 1920×1080（工作区高 1032，任务栏 48px）
```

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

## 6. 下一步（M0，约 2–3 天）

在**已存在文档**的本目录里初始化脚手架（create-tauri-app 会提示目录非空，选 **Ignore files and continue**）：

```powershell
cd E:\project\rust-desktop-widget
pnpm create tauri-app@latest . --template react-ts --manager pnpm
pnpm install
pnpm tauri dev
```

然后按 [05-roadmap.md](docs/05-roadmap.md#m0--技术验证-spike-23-天) 的 5 条验收逐项打通：

1. 无边框透明窗口 + 圆角卡片能显示
2. 窗口沉到桌面底层（不遮挡后续打开的窗口）
3. 点击卡片以外区域不抢焦点
4. 两种磨砂材质中至少一种可用（否则走壁纸采样兜底）
5. 拖拽 + 网格吸附跨显示器位置正确，重启后还原

**先做 spike，再写业务。** M0 的技术结论会直接决定 M1 的窗口管理实现，尤其是材质方案（见 04 文档 4.3）。

---

## 7. 关键决策（ADR 摘要）

| # | 决策 | 理由 | 备注 |
| --- | --- | --- | --- |
| 1 | Tauri 2 而非原生 egui/Slint | 视觉还原度是产品核心，CSS 做玻璃拟态成本最低 | 内存超标时 P3 切单画布或 wgpu |
| 2 | MVP 一组件一窗 | 独立拖拽/定位/层级，实现简单 | 6 窗以内内存可接受 |
| 3 | 置底用 `HWND_BOTTOM` 轮询，不用 WorkerW 挂载 | WorkerW 方案随 Windows 版本易碎 | WorkerW 仅作实验分支 |
| 4 | 磨砂「双轨」：DWM 实时模糊 + 壁纸采样静态模糊 | 前者真实、后者 100% 可用且可调到好看 | 运行时切换，默认自动降级 |
| 5 | 尺寸只给 小/中/大 三档，不做自由缩放 | 贴近 Apple 手感，省掉大量布局适配 | 网格吸附 8px |
