# M0 · 技术验证报告

> 目标（docs/05 §2）：把不确定性打死，允许代码丑陋，但结论必须可信。
> 本报告的代码没有丢弃，而是直接落在 `src-tauri/src/platform/win/`，M1 起继续使用。

- 日期：2026-11-26
- 机器：Windows 11 专业版 10.0.26300 · x86_64-pc-windows-msvc · 单显示器 1920×1080（工作区 1920×1032，缩放 100%）
- 工具链：rustc/cargo 1.100.0 · node 24.9.0 · pnpm 11.9.0 · WebView2 Runtime 158.0.4370.33
- 版本：tauri 2.12.7 / tao 0.35.3 / wry 0.57.4 / window-vibrancy 0.8.1 / windows 0.62.2

## 结论速览

| # | 验收项 | 结果 | 关键证据 |
| --- | --- | --- | --- |
| A | 透明无边框圆角窗口 | ✅ 通过 | 24px 留白真透明、圆角 24px、`PrintWindow` 可读到 alpha 内容 |
| B | 沉到桌面底部 | ✅ 通过 | z-order 594–597 / 599（最底 4 个），`topmost=false` |
| C | 点击不抢焦点 | ✅ 通过 | 真实点击卡片中心，前台窗口标题不变；`WS_EX_NOACTIVATE` 生效 |
| D | 磨砂材质四选一 | ⚠️ 部分通过 | 四条路**都不产生真实模糊且保留透明**；详见 §4，结论是改走壁纸采样 |
| E | 拖动吸附 + 持久化 | ✅ 通过 | 非网格位置 → 吸附到 8px 网格 → 原子写回 config.json |

**一句话结论**：外壳（透明 + 置底 + 不抢焦点 + 吸附持久化）全部可做且已做通；
唯一没打死的钉子不是"能不能透明"，而是"**透明和真实模糊在 Windows 上互斥**"，
因此材质必须走 docs/04 §3 的方案 4（壁纸采样），这是 M1 的第一优先项。

## 1. 复现方式

```powershell
.\scripts\dev.ps1 restart                    # 正常形态：沉底
.\scripts\dev.ps1 restart -Top               # 置顶形态：别的窗口全屏时也能截图
.\scripts\dev.ps1 restart -Top -Material acrylic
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
- 圆角与阴影由 CSS 画：窗口内留 24px 透明边距，卡片 `border-radius: 24px` + `box-shadow`。
- **偏差**：docs/01 §5.3 写「小卡片窗口 204×204（=180+24）」，但 docs/04 §4 说「留 24px 边距」。
  两者矛盾（204 对应每边 12px）。实测取**每边 24px**（窗口 = 卡片 + 48），
  因为 `0 8px 24px` 的阴影需要 24px 才不被窗口边界裁掉。常量在
  `config/schema.rs::SHADOW_PAD` 与 `src/lib/constants.ts`，两处必须同步。

## 3. B/C · 置底与不抢焦点

置底：`SetWindowPos(hwnd, HWND_BOTTOM, …, SWP_NOMOVE|SWP_NOSIZE|SWP_NOACTIVATE|SWP_NOOWNERZORDER)`。
实测 z-order 索引 594–597（总数 599），即紧贴桌面之上、所有普通窗口之下。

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

## 4. D · 材质四选一（本次最重要的结论）

四张截图见 `spikes/m0/shots/material-*.png`（裁剪到卡片 + 边距，2x）。

| 方案 | 调用 | 真实模糊 | 保留逐像素透明 | 观感 | 结论 |
| --- | --- | --- | --- | --- | --- |
| sheet of glass | `DwmEnableBlurBehindWindow` + **空区域** | ❌ 无 | ✅ **是** | 半透明卡片，背后内容清晰透出 | ✅ **唯一可用基线** |
| accent blur | `SetWindowCompositionAttribute(ACCENT_ENABLE_BLURBEHIND)` | ❌ | ❌ | 整窗变成不透明表面，24px 边距变黑 | ❌ |
| accent acrylic | `ACCENT_ENABLE_ACRYLICBLURBEHIND` | ❌ | ❌ | 整窗不透明灰面，边距变灰块 | ❌ |
| system backdrop (Mica) | `DWMWA_SYSTEMBACKDROP_TYPE` | ❌ | ❌ | 同上，且对分层窗口不渲染 | ❌ |

两条实测现象值得记下来：

1. **调用顺序决定生死**。材质在 `show()` 之前调用时，tao 的 sheet-of-glass 会把它覆盖回去，
   于是 accent blur 静默失效（截图与 sheet of glass 几乎一致，100KB vs 113KB）；
   在 `show()` **之后**调用，则窗口变成不透明表面、24px 边距变黑（第一版就是这样，见 git 历史）。
2. 三条原生模糊路在本机 build 26300 上**都没有拿到真实模糊**，只有「不透明色面」。
   这与 docs/04 §3 的预判一致：layered/透明窗口与 DWM backdrop 互斥。

**决策**：`theme.material = auto` 解析为 `dwm`（保证 alpha + 圆角 + 阴影），
磨砂观感改由 **方案 4 壁纸采样** 在前端合成（裁剪壁纸 → 高斯模糊 → 作为卡片 `background-image`）。
这正是 docs/04 §3 认定的「100% 可用且可调到好看」那条路，列为 M1 第一优先。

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
- 落盘间隔 2s（仅 dirty 时写）。最初设 12s，实测「拖完立刻断电/崩溃」会丢位置，收紧。

**未覆盖**：真实鼠标拖拽（需要先进编辑模式 + 人手动）只验证到 `startDragging()` 能调用、
`WM_WINDOWPOSCHANGED` → 吸附链路；编辑态抖动与拖拽手柄已实现，留待人工验收。

## 6. 资源占用（debug 构建，仅作基线）

| 指标 | 实测 | 目标（docs/01 §7） | 说明 |
| --- | --- | --- | --- |
| 空闲 CPU（4 窗口） | **0.63%** | < 1%（6 窗口） | 达标 |
| 进程树工作集 | **796 MB** / 10 进程 | < 350 MB（6 窗口） | ❌ 但这是 debug + Vite HMR + devtools 的读数，不可与发布版比较 |
| 冷启动到窗口可见 | 2.3s（热启动） / 4.3s（首帧） | < 1.5s | debug 构建，release 需复测 |

> 内存必须用 `--release` 复测后才能判断 R2（内存超标）是否成立。这项列进 M4。

## 7. 与文档的偏差登记

| 项 | 文档 | 实际 | 原因 |
| --- | --- | --- | --- |
| 窗口边距 | 204×204（+24 总） | +48（每边 24） | 阴影不被裁切，见 §2 |
| 天气数据源 | `services/weather.rs`（reqwest） | 前端 `fetch` Open-Meteo（CSP 白名单内） | M0 省掉 reqwest 编译时间；M2 T-206 迁回 Rust 并加缓存/退避 |
| 采集调度 | tokio `interval` + `MissedTickBehavior::Skip` | `std::thread` + `sleep` | 1Hz 单任务，标准库线程等价且少一个依赖；休眠唤醒天然不补发 |
| 材质默认 | 系统 backdrop 优先 | `dwm`（sheet of glass） | §4 实测 |

## 8. M1 待办（按优先级）

1. **壁纸采样材质**（T-304）：读壁纸 → 按卡片矩形裁切 → 模糊 → 前端合成。这是"像 macOS"的关键。
2. 托盘图标 + 菜单（T-106），以及「编辑小组件」入口。
3. 设置窗口（T-107）与诊断页（T-111 已有 `diagnose` 命令可用）。
4. 真实鼠标拖拽验收 + 编辑态（`Ctrl+Alt+E` 已注册，`Esc` 已退出）。
5. `--release` 复测内存/启动，判定 R2。
