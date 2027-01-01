use serde::{Deserialize, Serialize};

/// 检测结果状态
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Status {
    Installed,
    Missing,
    Unknown,
    Outdated,
}

impl Status {
    pub fn label(&self) -> &'static str {
        match self {
            Status::Installed => "已安装",
            Status::Missing => "缺失",
            Status::Unknown => "未知",
            Status::Outdated => "可更新",
        }
    }
    /// 界面色调：0 已安装（浅灰）、1 缺失（黑底白字）、2 未知（灰）、3 可更新（白底黑框）
    pub fn tone(&self) -> i32 {
        match self {
            Status::Installed => 0,
            Status::Missing => 1,
            Status::Unknown => 2,
            Status::Outdated => 3,
        }
    }
}

/// 处置级别
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Level {
    /// A 级：可确认后自动安装（官方静默参数 + 可校验）
    A,
    /// B 级：引导安装（只给官方页面 / 官方安装器）
    B,
    /// C 级：只读检测（不提供安装入口）
    C,
}

impl Level {
    pub fn label(&self) -> &'static str {
        match self {
            Level::A => "A 级",
            Level::B => "B 级",
            Level::C => "C 级",
        }
    }
    pub fn tone(&self) -> i32 {
        match self {
            Level::A => 0,
            Level::B => 1,
            Level::C => 2,
        }
    }
    pub fn risk(&self) -> &'static str {
        match self {
            Level::A => "低（官方来源，可校验，可复验）",
            Level::B => "中（只给官方入口，由用户自行安装）",
            Level::C => "高（只读检测，不提供安装）",
        }
    }
}

/// 一个检测条目
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    pub category: i32,
    pub name: String,
    pub arch: String,
    pub version: String,
    pub status: Status,
    /// 检测依据（注册表键 / 文件路径 / 设备信息）
    pub basis: String,
    pub path: String,
    pub level: Level,
    pub action: String,
    /// 官方最新版本号（实时检测或规则库静态兜底）
    #[serde(default)]
    pub latest: String,
    /// 最新版来源：live = 官方实时，fallback = 规则库兜底，空 = 未配置
    #[serde(default)]
    pub latest_source: String,
    /// 用户是否已忽略该组件的版本更新（持久化在 settings.json 的 pinned_ids）
    #[serde(default)]
    pub pinned: bool,
}

pub struct CatDef {
    pub id: i32,
    pub code: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
}

pub const CATS: [CatDef; 7] = [
    CatDef { id: 1, code: "01", name: "C/C++ 运行库", desc: "VC++ 2005–2022 各代 x86/x64、VB6 与旧 OCX 组件" },
    CatDef { id: 2, code: "02", name: "语言与框架运行时", desc: ".NET Framework、.NET Desktop/ASP.NET、Java、Python、Node.js" },
    CatDef { id: 3, code: "03", name: "界面框架与浏览器内核", desc: "WebView2、Windows App SDK、Qt / Electron 等随软件自带项" },
    CatDef { id: 4, code: "04", name: "图形、多媒体与 AI", desc: "DirectX 9/12、XNA、OpenAL、显卡驱动、CUDA / cuDNN、编解码" },
    CatDef { id: 5, code: "05", name: "数据库与办公", desc: "SQL Server / LocalDB、Access 引擎、Office / WPS、客户端库" },
    CatDef { id: 6, code: "06", name: "驱动与硬件接口", desc: "串口、抓包、虚拟设备、蓝牙、打印机 —— 永久只读，绝不自动装驱动" },
    CatDef { id: 7, code: "07", name: "外部工具与服务依赖", desc: "Git、7-Zip、FFmpeg、ImageMagick、curl 与后台服务只读查看" },
];

pub fn cat_def(id: i32) -> &'static CatDef {
    CATS.iter().find(|c| c.id == id).unwrap_or(&CATS[0])
}