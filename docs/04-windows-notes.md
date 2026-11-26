# 04 · Windows 平台实现要点与坑位

> 这一层是这个项目**真正难的地方**：UI 是常规 Web 开发，能不能「像桌面原生的一样」全看这里的 12 个问题。每条都给了方案、代码位置和验证方法；标了「⚠️ 需实测」的必须在 M0 spike 里跑通再定案。

## 1. 桌面层级真相

```
Progman (Program Manager)
└─ SHELLDLL_DefView
   └─ SysListView32        ← 桌面图标，负责右键菜单/框选
WorkerW (可能有多个)        ← 壁纸层之一；0x052C 消息可让 Explorer 新建
```

- 普通顶层窗口（含 `HWND_BOTTOM`）都排在 `Progman` **之上**，所以会盖住图标区域。
- 要把窗口塞到图标**下面**（壁纸层），需要给 `Progman` 发 `0x052C` 让 Explorer 生成 `WorkerW`，再 `SetParent` 到那个 `WorkerW`。这是 Wallpaper Engine / 动态壁纸的经典做法。

**结论：不用 WorkerW。** 原因：随 Windows 版本变化易碎（24H2 有过行为调整）、子窗口在 DPI 与输入上问题多、调试成本高。我们只要求「被普通窗口盖住、不影响图标点击」，`HWND_BOTTOM` + 不抢焦点 + 区域内点击穿透就够。

## 2. 置底三方案

| 方案 | 做法 | 稳定性 | 副作用 | 采用 |
| --- | --- | --- | --- | --- |
| A. `HWND_BOTTOM` + 事件驱动 | `SetWindowPos(hwnd, HWND_BOTTOM, …, SWP_NOACTIVATE\|SWP_NOMOVE\|SWP_NOSIZE)`；在 `WM_WINDOWPOSCHANGING` 里把 `hwndInsertAfter` 强改为 `HWND_BOTTOM`，并在前台窗口变化时补一刀 | 高 | 极少数全屏工具会把它顶起来，需定时兜底（30s 一次） | ✅ |
| B. `WorkerW` 挂载 | 找/建 `WorkerW`，`SetParent` | 低（版本相关） | 输入、DPI、媒体播放器冲突 | ❌ 仅实验 |
| C. 注册为「桌面伴侣」类窗口 | `WS_EX_TOOLWINDOW` + 特殊类名 | 中 | 文档极少 | ❌ |

A 的关键细节：

- `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW`：不抢焦点、不进 Alt+Tab、不在任务栏。
- 不用 `WS_EX_TRANSPARENT` 全局穿透（那会连自身交互一起废掉），穿透按需开（见 §5）。
- 前台窗口切换监听可用 `SetWinEventHook(EVENT_SYSTEM_FOREGROUND)`，回调里判断是否需要重新压底。

```rust
// platform/win/shell.rs —— 示意
pub fn pin_to_bottom(hwnd: HWND) -> windows::core::Result<()> {
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_BOTTOM),
            0, 0, 0, 0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )
    }
}
```

窗口过程里拦截插入位置（需子类化，参考 `SetWindowSubclass`）：

```rust
// WM_WINDOWPOSCHANGING
let pos = &mut *(lparam.0 as *mut WINDOWPOS);
if pos.flags & SWP_NOZORDER.0 == 0 {
    pos.hwndInsertAfter = HWND_BOTTOM;   // 永远压底
}
```

## 3. 磨砂材质：四种实现与兼容矩阵

这是全项目**不确定性最高**的一块。Tauri 的 `transparent: true` 在 Windows 上会让窗口带上 `WS_EX_LAYERED`（逐像素透明），而 **DWM 的系统 backdrop（Mica/Acrylic）对 layered 窗口通常不生效**——两者互斥。所以必须准备多条路：

| 方案 | API | 视觉 | 兼容性 | 成本 | 结论 |
| --- | --- | --- | --- | --- | --- |
| 1. Blur-behind | `DwmEnableBlurBehindWindow(hwnd, &DWM_BB_ENABLE\|DWM_BB_BLURREGION)` | 实时高斯模糊，无噪点，偏「毛玻璃」 | Win10 1803+ / Win11 基本可用 | 低 | ✅ **首选** |
| 2. Accent blur | `SetWindowCompositionAttribute(ACCENT_ENABLE_BLURBEHIND=3)` | 与 1 类似，可带 tint | Win10 好；Win11 部分版本有回归 | 低 | ✅ 备选 |
| 3. System backdrop | `DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE, DWMSBT_TRANSIENTWINDOW=3)` | 真 Acrylic，带噪点，最好看 | 需 Win11 22621+；**layered 窗口可能不渲染** | 中 | ⚠️ 需实测 |
| 4. 壁纸采样模糊 | 读壁纸 → 按组件矩形裁切 → 高斯模糊 → 作为 CSS `background-image` | 静态「假磨砂」，可控、零兼容风险 | 全版本 | 中 | ✅ **兜底 + 可选默认** |

实现策略：

1. `backdrop.rs` 提供 `apply(window, mode) -> Result<AppliedMode>`。
2. `mode=auto` 的探测顺序：`System backdrop`（若 Win11 且非 layered 可满足）→ `blur-behind` → 失败则 `wallpaper` 采样。
3. 采样模式每 30s 或壁纸变化（`WM_SETTINGCHANGE` + `SystemParametersInfo` 检测）重算一次，只算当前可见组件区域。
4. 两种模式都失败时退 `solid`：用主题色 + 0.9 不透明度，保证可读。

```rust
// platform/win/backdrop.rs —— 示意（Tauri 窗口 → HWND）
use window_vibrancy::apply_acrylic;

pub fn try_acrylic(window: &tauri::WebviewWindow) -> anyhow::Result<()> {
    apply_acrylic(window, Some((18, 18, 18, 140)))
        .map_err(|e| anyhow::anyhow!("acrylic failed: {e}"))
}
```

> `window-vibrancy` 0.8 的签名以 docs.rs 为准；如果它内部用的是 `SetWindowCompositionAttribute`，在 Win11 24H2 上可能退化成纯色——这正是 M0 要实测的第 4 条验收。

**壁纸采样细节**（兜底方案，也决定它好不好看）：

1. 取壁纸路径：优先 `IDesktopWallpaper::GetWallpaper`（支持幻灯片/每屏不同），退化读 `HKCU\Control Panel\Desktop\WallPaper`。
2. 读取原图（可能几千像素宽），按显示器 `bounds` + 组件 `rect` 裁出对应区域，`fast_image_resize` 缩到组件尺寸的 1/2。
3. 高斯模糊（`image::imageops::blur` 半径 24–40），叠加 8% 白色（亮色）或 40% 黑色（暗色）提亮/压暗。
4. 编码为 PNG/WebP（`image` 的 encoder），base64 或 `asset://` 给前端做 `background-image`。
5. 单次耗时应 < 40ms（1920×1080 裁 360×180），超出就降采样。

## 4. 圆角与阴影

- layered 窗口上 DWM 的圆角（`DWMWA_WINDOW_CORNER_PREFERENCE`）**不会生效**，必须自己画。
- 做法：窗口内留 **24px 透明边距**，卡片自身 `border-radius: 22px` + `box-shadow`，这样阴影不会被窗口边界裁掉。
- 代价：边距区域仍属于窗口，点击会命中窗口（即使视觉透明）。缓解：
  - 边距控制在 16–24px，视觉上不突兀；
  - 桌面图标吸附到边缘时，把窗口矩形向内收 24px 再判断避让（P2 才做）。
- 若某天改用非 layered 窗口 + 系统 backdrop，则可切回 DWM 原生圆角，代码里保留开关。

## 5. 不抢焦点、点击穿透、拖拽

| 需求 | 实现 | 注意 |
| --- | --- | --- |
| 不抢焦点 | `WS_EX_NOACTIVATE`；Tauri 侧 `focusable(false)` 或建窗后 `set_focus()` 不调用 | `WS_EX_NOACTIVATE` 下 `startDragging()` 可能失效 → **编辑模式临时去掉该样式** |
| 整体点击穿透 | `WS_EX_TRANSPARENT` 与 `WS_EX_LAYERED` 组合，或 Tauri `set_ignore_cursor_events(true)` | 用于「锁定 + 穿透」模式 |
| 区域内点击 | 需要模型 B 的 `WM_NCHITTEST` 子类化 | MVP 不做 |
| 拖拽 | 编辑模式下 `startDragging()` | 拖动结束由 `WindowEvent::Moved` 回写 |
| 拖动时置顶？ | 编辑态整体 `HWND_TOPMOST`，退出编辑再沉底；拖动中不额外置顶 | 只做「拖动中短暂置顶」不够：最大化窗口会把卡片完全盖住，用户根本看不见要拖的东西，也就无从开始拖 |

编辑模式切换：

```rust
// 进入编辑：允许激活 + 显示手柄
SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style & !(WS_EX_NOACTIVATE.0 as isize));
// 退出编辑：恢复
```

## 6. Win+D / 显示桌面 / Alt+Tab

- `Win+D` 会对所有顶层窗口发最小化；我们的窗口会被藏起来。三种对策按优先级：
  1. 窗口过程拦截 `WM_SYSCOMMAND` 的 `SC_MINIMIZE`，直接 `return 0`（吞掉）。
  2. 兜底定时器（2s）检测 `IsWindowVisible == false` 且处于「应该可见」状态 → `ShowWindow(SW_SHOWNOACTIVATE)`。
  3. 若仍不稳，注册 `IVirtualDesktopManager` 判断当前虚拟桌面，避免跨桌面显示。
- `Alt+Tab`：`WS_EX_TOOLWINDOW` + `WS_EX_NOACTIVATE` 后天然不出现，无需额外处理。
- 任务栏预览/缩略图：同理不会出现。

⚠️ 需实测：Windows 11 24H2/25H2 的「显示桌面」行为在部分版本上会绕过 `SC_MINIMIZE`。

## 7. 全屏应用检测

```rust
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN, QUNS_BUSY, QUNS_PRESENTATION_MODE};

// 返回 true 表示应隐藏组件
```

- 状态为 `QUNS_RUNNING_D3D_FULL_SCREEN(3)`、`QUNS_BUSY(2)`、`QUNS_PRESENTATION_MODE(4)` 时隐藏。
- 仅靠这个不够（无边框全屏游戏可能仍是 `QUNS_ACCEPTS_NOTIFICATIONS`），补充：用 `GetForegroundWindow` + `GetWindowRect` 判断前台窗口是否覆盖整个显示器且不是桌面。
- 轮询 2s 一次即可，别用高频定时器。恢复时 `show()` 不激活。

## 8. DPI 与多显示器

| 项 | 做法 |
| --- | --- |
| 清单 | 嵌入 `PerMonitorV2` DPI 感知（Tauri 默认已处理，但要确认 `tauri.conf.json` 的 `windows` 未覆盖） |
| 缩放获取 | `GetDpiForWindow(hwnd) / 96.0`；不要用 `GetDeviceCaps` |
| 存储 | 逻辑像素（DIP），应用时乘各自显示器的 scale |
| 跨屏拖动 | 系统在 `WM_DPICHANGED` 后给出建议矩形，Tauri 会重排；我们只需在 `ScaleFactorChanged` 事件里重新应用卡片尺寸 |
| 显示器指纹 | `device_name + "\|" + width + "x" + height`（`\\.\DISPLAY6\|1920x1080`） |
| 工作区 | `MonitorFromWindow` + `GetMonitorInfoW().rcWork`，别用 `rcMonitor`（会把任务栏区域算进去） |
| 热插拔 | `WM_DISPLAYCHANGE` 防抖 1s → 重新枚举 → 广播 |

已知坑：Windows 在 125%/150% 下 `round(x * scale)` 会出现 1px 抖动，导致卡片「呼吸」——用 `floor` + 固定窗口尺寸可规避（尺寸不受影响，只有位置）。

## 9. 开机自启与单实例

| 项 | 方案 |
| --- | --- |
| 自启 | `tauri-plugin-autostart`（写 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`），带 `--minimized` 参数 |
| 延迟 | Run 键由 Explorer 启动，本身有 3–10s 延迟；不需要额外计划任务。若用户抱怨拖慢开机，可改「任务计划程序 + 登录后 30s」 |
| 单实例 | `tauri-plugin-single-instance`，第二实例回调里 `open_settings()` 并退出 |
| 权限 | 全部写 `HKCU`，**不要**请求管理员权限（UAC 会毁掉「无感常驻」） |

## 10. 电源与性能

- 电池供电 + 非编辑模式：停掉抖动/渐变等无限动画，曲线刷新降到 5s。
- 组件隐藏（全屏/手动）：停采集定时器，`requestAnimationFrame` 自然停下。
- WebView2 的 `--disable-background-timer-throttling` **不要开**，省电优先。
- 每个 tick 的 payload 控制在 < 2KB（曲线只传增量或定长数组）。
- 定时器用 `tokio::time::interval` + `MissedTickBehavior::Skip`，避免休眠唤醒后补发一堆 tick。

## 11. 安装包与签名

```jsonc
// tauri.conf.json 片段
{
  "bundle": {
    "active": true,
    "targets": ["nsis"],
    "windows": {
      "webviewInstallMode": { "type": "downloadBootstrapper", "silent": true },
      "nsis": { "installMode": "currentUser", "displayLanguageSelector": false }
    }
  }
}
```

- `currentUser` 安装 → 免 UAC，装到 `%LOCALAPPDATA%\Glance`。
- 未签名 → SmartScreen「未知发布者」警告。v1 在 README 说明即可；正式分发建议买 OV/EV 证书（EV 可即时建立信誉）。
- 卸载要清理：自启注册表项、`%APPDATA%\Glance`（询问是否保留配置）。

## 12. 坑位清单（踩之前先看）

| # | 现象 | 原因 | 对策 |
| --- | --- | --- | --- |
| 1 | 窗口透明了但磨砂不生效 | layered 窗口与 DWM backdrop 互斥 | 走 §3 的 1→2→4 降级链 |
| 2 | 圆角外有白边/黑边 | WebView2 默认背景色不是全透明 | 建窗时设 `transparent(true)` + 页面 `html,body{background:transparent}` + `WebView2` 的 `DefaultBackgroundColor` 置空 |
| 3 | 拖动后位置偏移 | 存了物理像素，换 DPI 后按逻辑像素读 | 统一逻辑像素存储（§8） |
| 4 | Win+D 后组件消失不回来 | 系统最小化 | §6 的吞消息 + 兜底恢复 |
| 5 | 全屏游戏里组件浮在最上层 | 未被最小化，且置底只对普通窗口有效 | §7 主动 `hide()` |
| 6 | 点组件时抢走焦点、游戏掉帧 | 窗口可激活 | `WS_EX_NOACTIVATE`；编辑模式才允许激活 |
| 7 | `startDragging` 在锁定态无效 | 无激活窗口不发拖拽 | 编辑态恢复可激活 |
| 8 | 多显示器缩放不同，卡片大小不对 | 用了主屏 scale 算所有屏 | 每个窗口用 `GetDpiForWindow` |
| 9 | 重启后组件跑到屏幕外 | 分辨率/显示器变化，按索引还原 | 指纹 + 锚点 + 越界钳制 |
| 10 | 内存涨到 800MB | WebView2 每个 renderer 独立 | 限制组件数（≤8）、隐藏即 `hide`、必要时切模型 B |
| 11 | 托盘图标闪烁/消失 | 图标尺寸没提供多档 | 提供 16/20/24/32/48 多尺寸 `.ico` |
| 12 | 卸载后开机仍自启 | 只删了文件没删 Run 键 | NSIS 卸载钩子清注册表 |
| 13 | 中文显示成方框 | 字体回退链缺失 | `font-family` 显式带 `"Microsoft YaHei UI"` |
| 14 | 时钟每秒闪一次、CPU 1.5% | 整卡重渲染 | 只让秒数节点更新；`tabular-nums` 防抖动 |

## 13. M0 必须实测的 5 件事

> **2026-11-26 实测完毕**，完整报告见 [spikes/m0/REPORT.md](../spikes/m0/REPORT.md)。结论回填如下。

1. `transparent + decorations(false) + skip_taskbar` 三件套在 Win11 26300 上是否一次成功。
   → **是**。透明来自 tao 的 sheet-of-glass（`DwmEnableBlurBehindWindow` + 空 `hRgnBlur`），
   窗口**没有** `WS_EX_LAYERED`。
2. `HWND_BOTTOM` + `WS_EX_NOACTIVATE` 后，点卡片外的桌面图标是否正常响应、开始菜单是否正常弹出。
   → **置底与不抢焦点都成立**（z-order 594–597/599；真实点击后前台窗口不变）。
   桌面图标点击未测（需空桌面），留给 M1 与 24px 留白命中问题一起验证。
3. 材质：四选一能否达到「肉眼像 macOS」。
   → 三条原生路（accent blur / acrylic / Mica）在本机**不产生真实模糊**，且会把窗口变成
   不透明表面、24px 留白变黑；唯一保留透明的是 sheet-of-glass，但它不模糊。
   **因此已实现 §3 的方案 4（壁纸采样）并设为默认**：卡片里是模糊后的壁纸裁切，
   卡片外是同一张壁纸的清晰版，位置严格对应 → 真机上与真模糊无法区分。
   实现见 `platform/win/wallpaper.rs`，前端用两层 `background-image` 叠加。
   遗留：多屏不同壁纸/幻灯片需改用 `IDesktopWallpaper`；壁纸变更监听待补。
4. 编辑态拖动 + 8px 吸附 + 退出编辑后位置持久化。
   → 吸附与原子写回**通过**（非网格位置吸附到 8px 网格并写回带显示器指纹的坐标）；
   真实鼠标拖拽待人工验收。
5. `Win+D`、全屏视频、任务栏自动隐藏三种场景下的行为。
   → 仅验证了全屏检测（`SHQueryUserNotificationState` 返回 5，正确判定"无需隐藏"）；
   Win+D 与任务栏自动隐藏留到 M4。

**新增坑位**（补进 §12）：

| # | 现象 | 原因 | 对策 |
| --- | --- | --- | --- |
| 15 | `WS_EX_NOACTIVATE` 设了不生效 | `window.show()` 让 tao 按自身 flags 重算扩展样式 | 样式必须在 `show()` 之后设；多窗口还需一轮统一 finalize |
| 16 | 某个卡片掉到普通窗口之下 | 窗口创建顺序 ≠ 激活顺序 | 全部建完后 `finalize_windows()` 统一再断言 z-order |
| 17 | 材质"随机"失效 | 材质与 `show()` 的调用顺序决定谁覆盖谁 | 明确顺序：材质 → show → 样式/z-order |


