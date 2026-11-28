//! Category buckets for the "all programmes" picker.
//!
//! Windows shortcuts carry no category metadata, so this is a keyword map over the
//! shortcut name and its install path. The order below is the order the picker
//! shows the sections in; `CATEGORY_ORDER` must stay in sync with the front-end.

/// Section order as rendered by `AppPicker.tsx`.
pub const CATEGORY_ORDER: [&str; 17] = [
    "AI 工具",
    "编辑器 / IDE",
    "终端 / Shell",
    "数据库",
    "接口调试",
    "容器 / 虚拟化",
    "开发工具",
    "办公文档",
    "设计",
    "媒体影音",
    "沟通社交",
    "浏览器",
    "游戏",
    "网络工具",
    "系统工具",
    "云存储",
    "其他",
];

/// Shortcuts that are documentation, samples or marketing rather than apps.
const NOISE: &[&str] = &[
    "documentation",
    "document",
    "manual",
    "release notes",
    "faq",
    "website",
    "web site",
    "support",
    "help",
    "readme",
    "changelog",
    "docs",
    "sample ",
    "tools for ",
    "发布网址",
    "官网",
    "用户手册",
    "在线文档",
    "帮助",
    "卸载",
    "uninstall",
    "app下载",
    "www.",
];

/// Keyword buckets, matched against the shortcut name *and* its path so both the
/// localized name ("网易云音乐") and the install folder ("Netease") hit.
const CATEGORY_KEYWORDS: &[(&str, &[&str])] = &[
    (
        "AI 工具",
        &[
            "ollama", "deepseek", "opencode", "openchamber", "chamber", "reasonix", "qoder",
            "trae", "codebuddy", "orca", "lithe", "determinflow", "hermes", "ego",
            "千问", "workbuddy", "copilot", "agent", "智能体",
        ],
    ),
    (
        "数据库",
        &[
            "navicat", "dbeaver", "dbx", "redis", "heidisql", "tableplus", "datagrip",
            "数据库", "sql",
        ],
    ),
    (
        "容器 / 虚拟化",
        &[
            "docker", "vmware", "virtualbox", "rancher", "vctl", "podman", "starwind",
            "虚拟机", "容器",
        ],
    ),
    (
        "接口调试",
        &[
            "postman", "apifox", "burp", "insomnia", "charles", "fiddler", "wireshark",
            "抓包", "接口",
        ],
    ),
    // Shells come before IDEs: "Developer Command Prompt for VS 2022" lives in the
    // Visual Studio folder, and it is a shell first.
    (
        "终端 / Shell",
        &[
            "command prompt", "powershell", "terminal", "xterminal", "novaterm", "cmder",
            "wsl", "git bash", "git cmd", "tabby", "命令行", "命令提示符", "终端",
        ],
    ),
    (
        "编辑器 / IDE",
        &[
            "visual studio", "jetbrains", "intellij", "pycharm", "webstorm", "clion",
            "goland", "android studio", "vs code", "vscode", "sublime", "notepad++", "zed",
            "hbuilder", "unity", "unreal", "xampp", "cursor", "微信开发者", "开发者",
        ],
    ),
    (
        "开发工具",
        &[
            "git gui", "sourcetree", "github desktop", "tortoisegit", "fork", "node.js",
            "nodejs", "nvm", "npm", "python", "idle", "cmake", "apkstart", "openidea",
            "zcode", "sdk", "开发",
        ],
    ),
    (
        "办公文档",
        &[
            "office", "word", "excel", "powerpoint", "outlook", "wps", "acrobat", "foxit",
            "onenote", "notion", "obsidian", "typora", "xmind", "processon", "evernote",
            "clipper", "印象笔记", "有道云笔记", "石墨", "腾讯文档", "语雀", "readest", "文档",
            "笔记", "pdf", "表格", "演示", "阅读",
        ],
    ),
    (
        "设计",
        &[
            "photoshop", "illustrator", "indesign", "figma", "sketch", "blender", "3ds",
            "maya", "autocad", "coreldraw", "gimp", "inkscape", "canva", "snipaste",
            "pixpin", "screenpresso", "maycad", "设计", "绘图", "画图", "截图", "建模",
        ],
    ),
    (
        "媒体影音",
        &[
            "potplayer", "vlc", "mpv", "foobar", "spotify", "netease", "网易云", "qq音乐",
            "酷狗", "剪映", "capcut", "premiere", "obs", "audacity", "格式工厂", "handbrake",
            "media player", "bilibili", "抖音", "哔哩", "云玩", "音乐", "视频", "播放器",
            "剪辑", "录屏",
        ],
    ),
    (
        "沟通社交",
        &[
            "wechat", "weixin", "微信", "qq", "tim", "dingtalk", "钉钉", "feishu", "lark",
            "飞书", "wxwork", "企业微信", "telegram", "slack", "discord", "zoom", "teams",
            "skype", "whatsapp", "聊天", "会议",
        ],
    ),
    (
        "浏览器",
        &["chrome", "edge", "firefox", "opera", "brave", "browser", "浏览器"],
    ),
    (
        "游戏",
        &[
            "steam", "epic", "origin", "battle.net", "wegame", "米哈游", "mihoyo", "game",
            "游戏", "启动器", "模拟器",
        ],
    ),
    (
        "网络工具",
        &[
            "clash", "v2ray", "dev-sidecar", "easytier", "easyconnect", "wireguard", "openvpn",
            "tailscale", "zerotier", "motrix", "aria2", "qbittorrent", "迅雷", "idm", "watt",
            "vnc", "remote desktop", "todesk", "anydesk", "sunshine", "远程", "网络", "代理",
            "vpn", "加速",
        ],
    ),
    (
        "系统工具",
        &[
            "7-zip", "winrar", "bandizip", "ccleaner", "cpu-z", "gpu-z", "hwinfo",
            "crystaldisk", "everything", "geek", "taskmgr", "task manager", "utools",
            "分区", "启动项", "壁纸", "桌面整理", "鲁大师", "瘦身", "工具箱", "voiceaccess",
            "app cert", "application verifier", "administrative tools", "character map",
            "component services", "computer management", "control panel", "dfs", "dfrgui",
            "disk cleanup", "driver", "event viewer", "file explorer", "global flags",
            "gpuview", "hyper-v", "iscsi", "livecaptions", "magnify", "memory diagnostics",
            "narrator", "odbc", "on-screen keyboard", "partition", "performance analyzer",
            "performance recorder", "registry", "rufus", "services", "steps recorder",
            "task scheduler", "ventoy", "驱动", "火绒", "defender", "磁盘", "压缩", "清理",
            "控制面板", "电源", "设置", "系统工具", "管理工具", "事件查看器", "组件服务",
            "磁盘清理", "字符映射", "放大镜", "讲述人", "屏幕键盘", "计算机管理",
            "资源管理器", "计划任务", "注册表",
        ],
    ),
    (
        "云存储",
        &[
            "onedrive", "dropbox", "baidu", "百度网盘", "quark", "夸克", "aliyun", "阿里云",
            "微云", "坚果云", "megasync", "google drive", "网盘", "云盘",
        ],
    ),
];

/// Documentation links and uninstallers are not things you launch from a dock.
pub fn is_noise(name: &str, path: &str) -> bool {
    let haystack = format!("{} {}", name.to_lowercase(), path.to_lowercase());
    NOISE.iter().any(|needle| haystack.contains(needle))
}

pub fn categorize(name: &str, path: &str) -> &'static str {
    let haystack = format!("{} {}", name.to_lowercase(), path.to_lowercase());
    for (category, keywords) in CATEGORY_KEYWORDS {
        if keywords.iter().any(|keyword| haystack.contains(keyword)) {
            return category;
        }
    }
    "其他"
}
