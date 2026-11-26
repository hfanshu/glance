# 03 · 架构设计

## 1. 窗口模型：一组件一窗（MVP）

三个候选，决策依据是「独立拖拽/定位」与「内存」的权衡。

| 模型 | 窗口数 | 优点 | 缺点 | 结论 |
| --- | --- | --- | --- | --- |
| A. 每组件一个 Tauri 窗口 | N（6–10） | 系统级独立拖动/定位/层级；单组件崩溃不连坐；实现最直接 | 每窗一个 WebView2 renderer，内存随 N 线性涨 | **MVP 采用** |
| B. 每显示器一个全屏透明画布 | 1–3 | 内存最省；组件间动画/堆叠容易；设置统一 | 要自己实现「区域内可点击、区域外穿透」（子类化 `WM_NCHITTEST`）；全屏窗口易干扰图标/右键菜单 | P3 优化项 |
| C. 混合（画布 + 独立浮层） | 1–3 + k | 兼顾 | 复杂度最高 | 不采用 |

模型 A 的关键实现点：

- 窗口创建用 `WebviewWindowBuilder`（运行时建，不写死在 `tauri.conf.json`），因为组件数量与位置来自配置。
- 每个窗口 URL 形如 `index.html?kind=clock&id=clock-1`，前端据此挂载对应组件。
- 拖动用 `getCurrentWindow().startDragging()`（由 WebView 转发给系统拖拽，比 JS 算位移顺滑）。
- `WindowEvent::Moved` + 300ms 防抖写回配置。

> 迁移到模型 B 的条件与步骤写在 §9，届时 UI 组件不用改，只换外层壳。

## 2. 进程 / 线程模型

```mermaid
flowchart TB
  subgraph P["glance.exe（唯一进程）"]
    MT["主线程<br/>Tauri 事件循环 / 窗口消息"]
    RT["tokio 多线程运行时"]
    TR["Tray + 全局热键"]
    subgraph S["采集调度（1Hz）"]
      SY["SysMon"]
      WE["Weather（30min）"]
      MD["Media（事件驱动）"]
    end
    CFG["Config Store<br/>Arc&lt;RwLock&lt;AppConfig&gt;&gt;"]
    PLAT["platform::win<br/>置底/材质/DPI/全屏监听"]
  end
  subgraph WV["WebView2（每组件一个 renderer）"]
    R1["clock"]
    R2["sysmon"]
    R3["weather"]
  end
  SY -->|"批量事件 telemetry"| R1 & R2 & R3
  WE -->|"weather"| R3
  CFG -->|"config-changed"| R1 & R2 & R3
  MT <--> PLAT
  RT --> SY
  R1 -->|"invoke 命令"| MT
```

要点：

- **主线程只做窗口操作**。`windows` crate 的窗口 API 必须在主线程调用，统一包成 `run_on_main_thread` 的 `platform::win::*` 函数。
- 采集跑在 tokio 上，**1 个调度任务**按 tick 分发给各 service，避免每个组件自己开定时器。
- 事件批量发送：每 tick 只 `emit("telemetry", 聚合体)` 一次，前端按需取字段。不要给每个指标发一条事件。
- 长耗时（壁纸模糊、天气请求）走 `spawn_blocking` / 独立 task，绝不阻塞主线程。

## 3. Rust 模块划分

```
src-tauri/src/
├─ main.rs            # #[cfg_attr(mobile, ...)] 入口，调用 lib::run()
├─ lib.rs             # 组装：插件、状态、invoke_handler、setup
├─ app.rs             # AppState 定义、启动流程编排
├─ config/
│  ├─ schema.rs       # AppConfig / WidgetConfig / ThemeConfig（serde）
│  ├─ store.rs        # 原子写（tmp+rename）、.bak、watch 变更
│  └─ migrate.rs      # schemaVersion 升级链
├─ platform/win/
│  ├─ mod.rs
│  ├─ shell.rs        # 置底、不抢焦点、点击穿透、圆角
│  ├─ backdrop.rs     # 材质策略选择与降级
│  ├─ wallpaper.rs    # 壁纸读取 + 区域模糊（兜底材质）
│  ├─ monitor.rs      # 显示器枚举、指纹、工作区、DPI
│  ├─ fullscreen.rs   # SHQueryUserNotificationState + 前台窗口检测
│  └─ power.rs        # 电源状态、电池降级
├─ services/
│  ├─ mod.rs          # Service trait：tick() / snapshot()
│  ├─ clock.rs        # 纯前端也可算，这里只提供时区/农历（P1）
│  ├─ sysmon.rs       # sysinfo 采样 + 环形缓冲（60 点）
│  ├─ weather.rs      # reqwest + 30min 缓存 + 失败退避
│  └─ media.rs        # SMTC（P1）
├─ widgets/
│  ├─ mod.rs          # WidgetKind 枚举、默认尺寸/选项
│  └─ window.rs       # 创建/销毁/重定位/应用材质
├─ ipc/
│  ├─ commands.rs     # #[tauri::command]
│  └─ events.rs       # 事件名常量 + payload 结构
└─ logging.rs         # tracing 初始化、panic hook
```

## 4. 数据流

```mermaid
sequenceDiagram
  participant T as 调度器(1Hz)
  participant S as services
  participant A as AppState
  participant W as WebView(组件)
  T->>S: tick()
  S->>A: 更新快照(Arc 交换)
  A->>W: emit("telemetry", 聚合快照)
  W->>W: zustand selector 取本组件关心的字段
  Note over W: 只有变化的值触发重渲染
```

- 快照用 `Arc<Telemetry>`，每 tick 生成新的一份（不可变），避免前端拿到半更新状态。
- 前端用 selector 精确订阅：Clock 只订阅 `now`，SysMon 只订阅 `cpu/mem/net`。避免整棵树重渲染。
- 曲线数据在 Rust 侧维护 60 点环形缓冲，前端只画，不攒历史。

## 5. IPC 契约

### 5.1 命令（JS → Rust）

| 命令 | 入参 | 返回 | 说明 |
| --- | --- | --- | --- |
| `get_bootstrap` | — | `{ config, monitors, theme, capabilities }` | 首帧一次性拿全 |
| `update_widget` | `{ id, patch }` | `WidgetConfig` | 位置/尺寸/选项，防抖 300ms |
| `add_widget` | `{ kind, monitor, anchor? }` | `WidgetConfig` | 返回新窗口信息 |
| `remove_widget` | `{ id }` | `()` | 先关窗再删配置 |
| `set_mode` | `"edit" \| "lock"` | `()` | 广播 `shell-state` |
| `open_settings` | `{ tab? }` | `()` | 单例窗口 |
| `quit` | — | `()` | 托盘退出 |

### 5.2 事件（Rust → JS）

| 事件 | 频率 | payload |
| --- | --- | --- |
| `telemetry` | 1Hz | `{ ts, cpu: {total, cores[]}, mem: {used, total}, disks: [{mount, used, total}], net: {rxBps, txBps, rxSeries[], txSeries[]} }` |
| `weather` | 30min / 手动 | `{ temp, code, hi, lo, hourly: [{t, temp, code}], updatedAt, stale }` |
| `theme` | 系统变化时 | `{ mode: "light"\|"dark", accent: "#RRGGBB", material: "acrylic"\|"wallpaper"\|"solid", reducedMotion }` |
| `shell-state` | 状态切换 | `{ mode, hidden, monitors }` |
| `config-changed` | 配置写入后 | `{ id?, config }` |

TS 类型放在 `src/lib/ipc.ts`，**手写**（不引代码生成，规模太小不值得）。

## 6. 配置 schema

`%APPDATA%\Glance\config.json`，原子写入（写 `config.json.tmp` → `fsync` → `rename`），旧文件留 `config.json.bak`。

```json
{
  "schemaVersion": 1,
  "general": {
    "autostart": true,
    "hideInFullscreen": true,
    "gridSize": 8,
    "language": "zh-CN",
    "reducedMotion": "system"
  },
  "theme": {
    "mode": "auto",
    "material": "auto",
    "accent": "system",
    "cornerRadius": 22
  },
  "providers": {
    "weather": { "lat": 31.2304, "lon": 121.4737, "city": "上海", "unit": "c", "cacheMinutes": 30 }
  },
  "widgets": [
    {
      "id": "sysmon-1",
      "kind": "sysmon",
      "monitor": "\\\\.\\DISPLAY6|1920x1080",
      "anchor": "top-right",
      "rect": { "x": 24, "y": 24, "w": 360, "h": 180 },
      "size": "md",
      "opacity": 0.88,
      "visible": true,
      "locked": true,
      "options": { "metrics": ["cpu", "mem", "net"], "showSeries": true }
    }
  ]
}
```

规则：

- 所有字段 `#[serde(default)]`，**未知字段忽略**，保证降级不炸。
- `schemaVersion` 变化时按 `migrate.rs` 的链式函数逐版本升级，升级前自动备份。
- `monitor` 是「设备名 + 分辨率」组成的指纹，不是索引（索引在插拔后会变）。
- `rect` 是**逻辑像素**（DIP），相对该显示器工作区左上角。

## 7. 坐标与显示器模型

```
物理像素  ──(/ scale)──▶  逻辑像素(DIP)  ──(锚点修正)──▶  存储坐标
```

1. 存储一律逻辑像素；应用位置时 `x_phys = round(x_dip * scale)`。
2. 每台显示器记录：`device_name`、`bounds`、`work_area`、`scale_factor`、`is_primary`。
3. 锚点：`top-left | top-right | bottom-left | bottom-right | center`。分辨率变化时按锚点重算位置，避免「换显示器后组件飘到屏幕外」。
4. 显示器拔掉的容错：该显示器上的组件暂存到配置里（`visible=false` 且标记 `orphaned`），插回来自动恢复；不自动迁移到主屏，避免布局被搅乱。
5. 热插拔监听：`WM_DISPLAYCHANGE` + 1s 防抖，重新枚举并广播 `shell-state`。

## 8. 窗口生命周期

```mermaid
stateDiagram-v2
  [*] --> Creating: 读配置/新增
  Creating --> Placed: 建窗 + 应用材质 + 定位
  Placed --> EditMode: Ctrl+Alt+E / 托盘
  EditMode --> Placed: Esc / 点空白
  Placed --> Hidden: 全屏应用 / 手动隐藏
  Hidden --> Placed: 退出全屏 / 恢复
  Placed --> [*]: 移除组件
  Hidden --> [*]: 移除组件
```

- 进入 `Hidden` 时**不销毁窗口**，只 `hide()` 并停掉该组件的动画定时器（省电）。
- 材质应用失败（`apply_acrylic` 返回 Err）→ 记一条 warn → 自动降级到 `wallpaper` 模式，不弹窗。

## 9. 迁移到「单画布」的预案

当满足任一条件时启动：6 组件内存 > 500MB；或需要组件间拖拽交换/智能堆叠。

步骤（前端 UI 不改）：

1. `platform/win/canvas.rs`：每个显示器建一个 `WS_EX_LAYERED` 全屏窗口，`HWND_BOTTOM`。
2. 子类化窗口过程：`WM_NCHITTEST` 时查询「当前光标是否落在任一卡片矩形内」，否则返回 `HTTRANSPARENT`（穿透）。
3. 卡片矩形由前端通过 `hit-regions` 事件上报（拖动/动画时更新，节流 50ms）。
4. `widgets/window.rs` 退化为「渲染某个 kind 的 React 组件 + 上报矩形」，不再建窗。
5. 保留 feature flag `canvas_mode`，灰度验证后再删旧路径。

## 10. 可观测性与错误处理

- `tracing`：`glance.log` 按天轮转，`%LOCALAPPDATA%\Glance\logs`，保留 7 天；release 默认 `info`，`GLANCE_LOG=debug` 可调。
- `panic` hook：写 `crash-<ts>.log`（含 backtrace），并尝试恢复托盘（避免进程死得静悄悄）。
- 所有 `#[tauri::command]` 返回 `Result<T, String>`，错误在 Rust 侧记日志，前端只展示「暂时不可用」。
- 天气请求失败：指数退避（30s → 5min → 30min），UI 显示上次成功数据 + `stale` 角标，不弹错误。
- 诊断页（设置 → 关于 → 诊断）：显示 WebView2 版本、材质模式、显示器信息、日志路径、一键复制。

## 11. 安全边界

| 项 | 做法 |
| --- | --- |
| CSP | `default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; connect-src 'self' https://api.open-meteo.com` |
| capabilities | 只开窗口必需的 6 个权限，不做 `core:default` 全量 |
| 远程内容 | 不回显远程 HTML；天气只取 JSON，字段白名单 |
| 网络 | 仅 `api.open-meteo.com`（及 geocoding），不做任意 URL 请求 |
| 本地文件 | 便签写入 `%APPDATA%\Glance\notes\`，文件名由 ID 生成，不接受用户路径 |
| 更新 | updater 公钥内置，只能拉取签名包（P2 开启时） |
