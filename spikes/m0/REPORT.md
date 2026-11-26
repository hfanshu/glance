# M0 · 技术验证报告

> 目标（docs/05 §2）：把不确定性打死，允许代码丑陋，但结论必须可信。
> 本报告的代码没有丢弃，而是直接落在 `src-tauri/src/platform/win/`，M1 起继续使用。

- 日期：2026-11-26
- 机器：Windows 11 专业版 10.0.26300 · x86_64-pc-windows-msvc · 单显示器 1920×1080（工作区 1920×1032，缩放 100%）
- 工具链：rustc/cargo 1.100.0 · node 24.9.0 · pnpm 11.9.0 · WebView2 Runtime 158.0.4370.33
- 版本：tauri 2.12.7 / tao 0.35.3 / wry 0.57.4 / window-vibrancy 0.8.1 / windows 0.62.2 / image 0.25.10

## 结论速览

| # | 验收项 | 结果 | 关键证据 |
| --- | --- | --- | --- |
| A | 透明无边框圆角窗口 | ✅ 通过 | 24px 留白真透明、圆角 24px、`PrintWindow` 可读到 alpha 内容 |
| B | 沉到桌面底部 | ✅ 通过 | z-order 575–578 / 580（最底 4 个），`topmost=false` |
| C | 点击不抢焦点 | ✅ 通过 | 真实点击卡片中心，前台窗口标题不变；`WS_EX_NOACTIVATE` 生效 |
| D | 磨砂材质 | ✅ 通过 | 原生三条路都与透明互斥 → 改用**壁纸采样**，观感达标（§4） |
| E | 拖动吸附 + 持久化 | ✅ 通过 | 非网格位置 → 吸附到 8px 网格 → 原子写回 config.json |

**一句话结论**：外壳（透明 + 置底 + 不抢焦点 + 吸附持久化）全部做通；
材质这条最不确定的路也已经落地——**原生模糊与逐像素透明在 Windows 上互斥**，
所以磨砂改为「壁纸采样」合成，效果与真模糊在真机上无法区分（因为卡片始终坐在壁纸上）。

## 1. 复现方式

```powershell
.\scripts\dev.ps1 restart                    # 正常形态：沉底
.\scripts\dev.ps1 restart -Top               # 置顶形态：别的窗口全屏时也能截图
.\scripts\dev.ps1 restart -Top -Material wallpaper
.\scripts\dev.ps1 status                     # 读诊断快照：z-order / noActivate / 材质
.\scripts\shot.ps1 -Out out.png              # 截整屏
.\scripts\shot.ps1 -Out card.png -X 0 -Y 804 -W 408 -H 228 -Scale 2
.\scripts\window-shot.ps1 -Hwnd <hwnd> -Out w.png   # 只截某个窗口自身内容（忽略遮挡）
```

诊断快照由 `GLANCE_DIAG=1` 开启，每 4s 写到 `%LOCALAPPDATA%\Glance\diag.json`（ticker T-111 的种子）。

## 2. A · 窗口底子

```
tauri: transparent(true) + decorations(false) + shadow(false) + resizable(false) + skip_taskbar(true)
```

- **透明不是靠 `WS_EX_LAYERED`**。实测扩展样式 `0x08000198` 里没有 `0x00080000`。
- tao 0.35.3 的做法是「sheet of glass」：`DwmEnableBlurBehindWindow` +
  `DWM_BB_ENABLE|DWM_BB_BLURREGION`，并把 `hRgnBlur` 设成**空区域** `CreateRectRgn(0,0,-1,-1)`。
  空区域 = 不做模糊，但让 DWM 按窗口自身 alpha 通道合成 → 得到逐像素透明。
  源码位置：`tao-0.35.3/src/platform_impl/windows/window.rs` 第 1283 行附近。
  对应实现：`platform/win/shell.rs::enable_per_pixel_alpha`。
- 圆角与阴影由 CSS 画：窗口内留 24px 透明边距，卡片 `border-radius: 24px` + `box-shadow`。
- **偏差**：docs/01 §5.3 写「小卡片窗口 204×204（=180+24）」，但 docs/04 §4 说「留 24px 边距」。
  两者矛盾（204 对应每边 12px）。实测取**每边 24px**（窗口 = 卡片 + 48），
  因为 `0 8px 24px` 的阴影需要 24px 才不被窗口边界裁掉。常量在
  `config/schema.rs::SHADOW_PAD` 与 `src/lib/constants.ts`，两处必须同步。

## 3. B/C · 置底与不抢焦点

置底：`SetWindowPos(hwnd, HWND_BOTTOM, …, SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOOWNERZORDER)`。
实测 z-order 索引 575–578（总数 580），即紧贴桌面之上、所有普通窗口之下。

不抢焦点：`WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`（并清掉 `WS_EX_APPWINDOW`），
实测扩展样式 `0x08000198`。

**真实点击验证**（不是看样式，而是真的点）：

```
foreground before click: 拐点已至！2TB SSD跌破千元 - 小红书 - Google Chrome
foreground after  click: 拐点已至！2TB SSD跌破千元 - 小红书 - Google Chrome
focus stolen = False
```

### ⚠️ 踩坑 1：`show()` 会重置 tao 的扩展样式

第一版在 `show()` 之前设置 `WS_EX_NOACTIVATE`，实测被抹掉（`noActivate=false`）。
`window.show()` 会让 tao 按自身 flags 重算一次扩展样式。
**必须在 `show()` 之后再断言样式与 z-order**（`widgets/window.rs`）。
另外单窗口设置还不够：窗口创建顺序 ≠ 激活顺序，所以有一轮
`finalize_windows()` 在全部窗口建完后统一再断言一次（曾出现 calendar 掉到 Chrome 之下）。

## 4. D · 材质：为什么最后是「壁纸采样」

### 4.1 四选一的实测结果

截图见 `spikes/m0/shots/material-*.png`（裁剪到卡片 + 边距，2x）。

| 方案 | 调用 | 真实模糊 | 保留逐像素透明 | 观感 | 结论 |
| --- | --- | --- | --- | --- | --- |
| sheet of glass | `DwmEnableBlurBehindWindow` + **空区域** | ❌ 无 | ✅ **是** | 半透明卡片，背后内容清晰透出 | ✅ 可作为底层 |
| accent blur | `SetWindowCompositionAttribute(ACCENT_ENABLE_BLURBEHIND)` | ❌ | ❌ | 整窗不透明表面，24px 边距变黑 | ❌ |
| accent acrylic | `ACCENT_ENABLE_ACRYLICBLURBEHIND` | ❌ | ❌ | 整窗不透明灰面，边距变灰块 | ❌ |
| system backdrop (Mica) | `DWMWA_SYSTEMBACKDROP_TYPE` | ❌ | ❌ | 同上，且对分层窗口不渲染 | ❌ |
| **壁纸采样** | 读壁纸 → 裁切卡片区域 → 降采样 → 高斯模糊 → 着色 → `background-image` | ✅ **合成模糊** | ✅ 是（native 仍走 sheet of glass） | **与 macOS 观感一致** | ✅ **采用** |

两条实测现象值得记下来：

1. **调用顺序决定生死**。材质在 `show()` 之前调用时，tao 的 sheet-of-glass 会把它覆盖回去，
   于是 accent blur 静默失效（截图与 sheet of glass 几乎一致，100KB vs 113KB）；
   在 `show()` **之后**调用，则窗口变成不透明表面、24px 边距变黑（第一版就是这样，见 git 历史）。
2. 三条原生模糊路在本机 build 26300 上**都没有拿到真实模糊**，只有「不透明色面」。
   这与 docs/04 §3 的预判一致：layered/透明窗口与 DWM backdrop 互斥。

### 4.2 壁纸采样怎么做的

`platform/win/wallpaper.rs`：

1. 取壁纸路径：先读 `HKCU\Control Panel\Desktop\WallPaper`，回落到
   `%APPDATA%\Microsoft\Windows\Themes\TranscodedWallpaper`
   （Windows 的转码缓存，**没有扩展名**，所以必须按魔数嗅探，不能用 `image::open`）。
2. 按 Windows 默认「填充」规则映射坐标：`cover = max(img/monitor)`，居中后换算裁切矩形。
3. 裁切卡片区域 → 降到卡片 1/2 尺寸（`Nearest`，模糊会掩盖降采样）→ `blur(sigma=6)`
   → 亮色叠 14% 白 / 暗色叠 40% 黑 → 快速 PNG → base64。
4. 解码结果按「路径 + mtime」缓存，拖动只重新裁切，不重新解码 1MB 壁纸。
5. 前端把它设成 `--wallpaper-image`，卡片用
   `background-image: linear-gradient(tint, tint), var(--wallpaper-image)` 叠加。
   采样失败就只剩 tint，自动降级，不报错。
6. 拖动 settle 后 Rust 发 `wallpaper-refresh` 事件，前端重取（裁切区域随位置变化）。

关键点：卡片始终坐在壁纸上，所以「模糊的壁纸裁切」与「真的模糊」在真机上位置严格对应，
肉眼无法区分——这是这条路成立的根本原因。

![壁纸采样材质](../spikes/m0/shots/material-wallpaper.png)

## 5. E · 拖动吸附与持久化

程序化移动到非网格位置 `(137, 811)`（物理像素）：

```
after move, window rect = 136,808   ← 吸附后（卡片 160,832，8px 网格）
persisted rect = {"x":160,"y":832,"w":360,"h":180}   monitor=\\.\DISPLAY6|1920x1080
```

- 吸附规则：8px 网格四舍五入 + 边缘 ≤16px 吸到边（`app::snap`）。
- 拖动事件做 280ms 防抖，settle 后才回写，避免拖动过程中频繁写盘。
- 落盘：`config.json.tmp` → `fsync` → `rename`，并留 `config.json.bak`；
  损坏文件会被改名隔离成 `config.corrupt-<ts>.json`，不静默覆盖。
- 落盘间隔 2s（仅 dirty 时写）。最初设 12s，实测「拖完立刻崩溃」会丢位置，收紧。

**未覆盖**：真实鼠标拖拽（需要先进编辑模式 + 人手动）只验证到 `startDragging()` 能调用、
`WM_WINDOWPOSCHANGED` → 吸附链路；编辑态抖动与拖拽手柄已实现，留待人工验收。

## 6. 资源占用（release 与 debug 对照）

release 用 `pnpm tauri build --no-bundle` 产出（`cargo build --release` 直接编会用 dev 模式的 URL，
WebView 里显示「无法访问此页面」——必须走 Tauri CLI，见 §9 坑 4）。

| 指标 | release | debug | 目标（docs/01 §7） | 判定 |
| --- | --- | --- | --- | --- |
| 进程树工作集（4 窗口） | **682 MB** / 10 进程 | 796 MB | < 350 MB（6 窗口） | ❌ 见下 |
| 进程树私有内存（4 窗口） | **341 MB** | — | < 350 MB（6 窗口） | ⚠️ 4 个窗口就快顶到线 |
| 空闲 CPU（4 窗口，15s 均值） | **3.1%** | 0.63%* | < 1%（6 窗口） | ❌ |
| 冷启动到窗口可见 | **2.6 s**（+首帧） | 2.1–2.7 s | < 1.5 s | ❌ |
| 壁纸采样耗时 | **81 ms** 冷 / **8–17 ms** 热 | 4.7 s 冷 / 143–400 ms 热 | < 40 ms | ✅（热路径） |
| 单文件体积 | **4.6 MB** | — | — | ✅ |

\* debug 的 0.63% 是只统计 `glance.exe` 一个进程；release 的 3.1% 是整棵树，两者不可比。
统一口径下 release 整树 3.1% 才是真实值。

**R2（内存）判定：成立，且比预期更早。** 4 个窗口私有内存已到 341 MB，按线性外推 6 个窗口约 500 MB。
这一项必须在 M4 之前处理，三条出路（按性价比）：
1. 先测「隐藏即停 + 不做 1Hz 重渲染」能省多少——当前 4 个 renderer 每秒都在重画（时钟/曲线），这是 CPU 3.1% 的主因，也会拖累内存。
2. 曲线与时钟改「局部 DOM 更新」（只动文本节点，不重渲整棵组件树）。
3. 仍不达标则启用 docs/03 §9 的「单画布」模型（窗口数 6 → 1），UI 不用改。

## 7. 与文档的偏差登记

| 项 | 文档 | 实际 | 原因 |
| --- | --- | --- | --- |
| 窗口边距 | 204×204（+24 总） | +48（每边 24） | 阴影不被裁切，见 §2 |
| 材质默认 | 系统 backdrop 优先 | `wallpaper`（采样） | §4 实测：原生三条路都不保留透明 |
| 天气数据源 | `services/weather.rs`（reqwest） | 前端 `fetch` Open-Meteo（CSP 白名单内） | M0 省掉 reqwest 编译时间；M2 T-206 迁回 Rust 并加缓存/退避 |
| 采集调度 | tokio `interval` + `MissedTickBehavior::Skip` | `std::thread` + `sleep` | 1Hz 单任务，标准库线程等价且少一个依赖；休眠唤醒天然不补发 |

## 8. M1 待办（按优先级）

1. **性能（R2）**：先做「局部更新 + 隐藏即停」，再评估是否提前切「单画布」；当前 4 窗口 3.1% CPU / 341 MB 私有内存不达标。
2. 托盘图标 + 菜单（T-106），以及「编辑小组件」入口。
3. 设置窗口（T-107）与诊断页（T-111 已有 `diagnose` 命令可用）。
4. 真实鼠标拖拽验收 + 编辑态打磨（`Ctrl+Alt+E` 已注册、`Esc` 已能退出）。
5. 壁纸采样增强：`IDesktopWallpaper`（多屏不同壁纸/幻灯片）、壁纸变更监听（`WM_SETTINGCHANGE`）。
6. 多显示器与 125%/150% 缩放回归。

## 9. 踩坑清单（按发现顺序）

1. **`show()` 会重置 tao 的扩展样式** → `WS_EX_NOACTIVATE` 必须在 `show()` 之后设。
2. **窗口创建顺序 ≠ 激活顺序** → 需要 `finalize_windows()` 统一再断言一次 z-order。
3. **材质与 `show()` 的调用顺序决定谁覆盖谁** → 固定为：材质 → show → 样式/z-order。
4. **`cargo build --release` 不等于 Tauri 发布版**：不经过 Tauri CLI 时 `cfg!(dev)` 仍指向
   `localhost:1420`，WebView 显示「无法访问此页面」。正确命令是 `pnpm tauri build --no-bundle`。
5. **`image::open` 只按扩展名判格式**，而 Windows 的 `TranscodedWallpaper` 没有扩展名 →
   必须 `image::load_from_memory` 按魔数嗅探。

