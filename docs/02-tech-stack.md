# 02 · 技术选型

> 结论先行：**Tauri 2（stable）+ WebView2 + React/TS**。Rust 负责窗口、层级、材质、系统数据、配置与打包；界面用 Web 技术实现，因为它能把「苹果味」的视觉成本压到最低。

## 1. 候选方案横向对比

评分 1–5，主观加权（视觉 35%、内存 20%、开发效率 20%、Rust 纯度 10%、Windows 底层可控 15%）。

| 方案 | 视觉上限 | 内存 | 开发效率 | Rust 纯度 | 底层可控 | 生态 | 包体积 | 加权 |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| **Tauri 2 + WebView2** | 5 | 2 | 5 | 3 | 5 | 5 | 3 | **4.35** |
| egui / eframe | 3 | 5 | 4 | 5 | 4 | 4 | 5 | 3.85 |
| Slint | 4 | 5 | 3 | 5 | 3 | 3 | 5 | 3.85 |
| iced | 4 | 5 | 3 | 5 | 3 | 3 | 5 | 3.85 |
| gpui | 3 | 5 | 2 | 5 | 4 | 2 | 5 | 3.30 |
| Electron | 5 | 1 | 5 | 1 | 4 | 5 | 1 | 3.65 |
| Flutter Desktop | 4 | 3 | 4 | 1 | 2 | 4 | 2 | 3.05 |
| 直接 Win32 + Direct2D | 3 | 5 | 1 | 5 | 5 | 2 | 5 | 3.20 |

### 为什么不是原生 Rust UI

- 玻璃拟态在 CSS 里是几行属性，在 egui/Slint 里要自己实现背景模糊、阴影、渐变、圆角裁剪；一旦做「苹果味」的细节（亚克力噪点、边缘高光、弹簧动效），原生成本是 Web 的 3–5 倍。
- 文本排版：中文断行、`tabular-nums`、字重级联，Web 引擎现成；egui 需要自己接 `cosmic-text` 且字形细节弱。
- 代价是内存。6 个 WebView2 窗口约 250–350MB，对现代 16GB 机器可接受；如果超标，架构上留了「单画布」退路（见 03 文档 3.1），这条退路不用重写 UI。

### 为什么不是 Electron

同样的视觉下限，但常驻 6 个窗口时 Electron 空载就在 400MB+、启动 3s+，而且 Rust 只作为可选插件存在。用 Tauri 的意义就是「同样的 WebView 体验，换一个 5MB 的 Rust 外壳」。

### 为什么不是 Tauri 3

`cargo search tauri` 会返回 `3.0.0-alpha.6`，那是预发布线。**版本钉在 2.12**（npm `@tauri-apps/cli` 2.12.6 / `@tauri-apps/api` 2.12.5），生态插件（tray / autostart / single-instance / updater）全部只保证 2.x 兼容。

## 2. 前端栈

| 依赖 | 版本（实测） | 用途 | 备注 |
| --- | --- | --- | --- |
| vite | 8.3.8 | 构建 | 多入口：`index.html`（组件）+ `settings.html`（设置页） |
| react | 19.3.1 | UI | 严格模式关掉，避免双击 effect |
| typescript | latest 5.x | 类型 | `strict: true` |
| tailwindcss | 4.3.5 | 样式 | 用 `@theme` 定义设计令牌，避免散落魔法数 |
| motion | 14.14.0 | 动效 | 进入/退出/抖动；`useReducedMotion` 兜底 |
| zustand | 5.x | 状态 | 每个窗口一个 store，按 `id` 订阅 |
| @tauri-apps/api | 2.12.5 | IPC/窗口 | 只用 `core`，不用 `withGlobalTauri` |
| lucide-react | latest | 图标 | 树摇友好，风格接近 SF Symbols |
| date-fns | latest | 日期 | 只引 `format/startOfMonth` 等具名函数 |

**不用** React Router（组件窗口用 URL query 区分，设置页单页）、不用 Redux、不用 UI 组件库（视觉要自己控）。

## 3. Rust 依赖

| crate | 版本 | 用途 | 关键点 |
| --- | --- | --- | --- |
| tauri | 2.12 | 外壳 | features: `tray-icon`, `image-png` |
| tauri-build | 2.x | 构建脚本 | — |
| tauri-plugin-single-instance | 2.x | 单实例 | 第二实例唤起设置页 |
| tauri-plugin-autostart | 2.x | 开机自启 | 写 `HKCU\...\Run`，`--minimized` 参数 |
| tauri-plugin-global-shortcut | 2.x | `Ctrl+Alt+E` | 编辑模式开关 |
| tauri-plugin-updater | 2.x | 自动更新（P2 启用） | 需签名 |
| serde / serde_json | 1 | 配置序列化 | `#[serde(default)]` 保证向后兼容 |
| sysinfo | 0.40 | CPU/内存/磁盘/网络 | `Networks` 需保存上次采样算速率 |
| windows | 0.62 | Win32 API | features 见下方 |
| window-vibrancy | 0.8 | 磨砂/亚克力 | Win10/11 封装，失败要能降级 |
| tokio | 1 | 异步运行时 | Tauri 已内置，直接用 |
| reqwest | 0.12 | 天气 HTTP | `rustls-tls` + `json`，禁默认 native-tls |
| chrono | 0.4 | 时间/日期 | `Local` + 农历自行实现（P1） |
| image / fast_image_resize | 0.25 / 5.x | 壁纸采样模糊 | 可用 `stackblur` 替代，体积更小 |
| tracing + tracing-subscriber + tracing-appender | 0.1 / 0.3 / 0.2 | 日志 | 按天轮转，保留 7 天 |
| anyhow / thiserror | 1 / 2 | 错误 | 命令层用 `anyhow`，库层用 `thiserror` |

`windows` 需要的 features（写进 `Cargo.toml`，否则编译报找不到符号）：

```toml
windows = { version = "0.62", features = [
  "Win32_Foundation",
  "Win32_UI_WindowsAndMessaging",
  "Win32_UI_Shell",              # SHQueryUserNotificationState
  "Win32_UI_HiDpi",              # GetDpiForWindow
  "Win32_Graphics_Dwm",          # 圆角/backdrop/模糊
  "Win32_Graphics_Gdi",          # 屏幕/壁纸
  "Win32_System_Com",
  "Win32_System_Registry",
  "Win32_Media",                 # SMTC（P1）
]}
```

## 4. 版本与供应链策略

1. `Cargo.toml` 用 `2.12` 这种「minor 锁」写法，`Cargo.lock` 入库；前端用 `pnpm-lock.yaml` 入库。
2. CI 跑 `cargo clippy -- -D warnings` + `cargo fmt --check` + `cargo audit`（每周一次定时）。
3. 升级 Tauri 前先在 `spikes/` 分支验证三条：透明窗口、材质、`HWND_BOTTOM` 行为没变。
4. 不引入带 build script 的不明 crate；`windows` / `tauri` 这类必须的除外。

## 5. 什么情况下换路线

| 触发信号 | 应对 |
| --- | --- |
| 6 组件常驻 > 500MB，且用户抱怨 | 切「单画布」模型（03 文档 3.1），Window 数从 6 → 1 |
| 需要 60fps 高频自绘（音频可视化等） | 该组件单独用 `wgpu` 子窗口，其余保持 WebView |
| 某台机器 WebView2 不可用/被策略禁用 | 安装包内置 Evergreen Bootstrapper；极端情况降级为「托盘 + 原生 egui 面板」 |
| Tauri 3 正式版发布且插件齐备 | 单独立项迁移，不混在功能迭代里 |
