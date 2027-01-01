//! All the app says, in both its languages, by the names each system has for its things.

use super::settings::Language;

pub struct Words {
    // The tray's menu.
    pub show: &'static str,
    pub hide: &'static str,
    pub settings: &'static str,
    pub about_app: &'static str,
    pub quit: &'static str,
    // The buttons at the pet's feet.
    pub button_lock: &'static str,
    pub button_stand: &'static str,
    pub button_sit: &'static str,
    /// To music: dances, sways, takes no notice.
    pub button_music: [&'static str; 3],
    pub button_hide: &'static str,
    pub button_settings: &'static str,
    // The settings.
    pub title: &'static str,
    pub display: &'static str,
    pub size: &'static str,
    pub on_top: &'static str,
    pub lock: &'static str,
    pub through: &'static str,
    pub full_screen: &'static str,
    pub behaviour: &'static str,
    pub music: &'static str,
    pub to_music: [&'static str; 3],
    pub sleep: &'static str,
    pub never: &'static str,
    pub shortcuts: &'static str,
    pub visible: &'static str,
    pub sit: &'static str,
    pub next_music: &'static str,
    pub ask: &'static str,
    pub none: &'static str,
    pub invalid: &'static str,
    pub used: &'static str,
    pub taken: &'static str,
    pub general: &'static str,
    pub login: &'static str,
    pub place: &'static str,
    /// In the taskbar or the Dock, in the tray or the menu bar.
    pub places: [&'static str; 2],
    pub language: &'static str,
    pub about: &'static str,
    /// The graphics card, or its driver, will not do.
    pub cannot_draw: &'static str,
}

const MAC: bool = cfg!(target_os = "macos");

static ZH: Words = Words {
    show: "显示桌宠",
    hide: "隐藏桌宠",
    settings: "设置…",
    about_app: "关于 MonaPet",
    quit: "退出 MonaPet",
    button_lock: "锁定位置",
    button_stand: "站立",
    button_sit: "坐下",
    button_music: ["音乐识别反应：跳舞", "音乐识别反应：摇头", "音乐识别反应：不反应"],
    button_hide: "隐藏",
    button_settings: "设置",
    title: "MonaPet 设置",
    display: "显示",
    size: "桌宠大小",
    on_top: "永远置顶",
    lock: "锁定位置",
    through: "鼠标穿透",
    full_screen: "全屏时自动隐藏",
    behaviour: "行为",
    music: "音乐识别反应",
    to_music: ["跳舞", "摇头", "不反应"],
    sleep: "无操作后入睡",
    never: "从不",
    shortcuts: "快捷键",
    visible: "显示 / 隐藏",
    sit: "站立 / 坐下",
    next_music: "切换音乐识别反应",
    ask: "按下快捷键…",
    none: "无",
    invalid: if MAC { "需要带 ⌃、⌥ 或 ⌘" } else { "需要带 Ctrl、Alt 或 Win" },
    used: "已用于别的功能",
    taken: "被其他应用占用",
    general: "通用",
    login: "开机时自动启动",
    place: "图标常驻",
    places: if MAC { ["程序坞", "菜单栏"] } else { ["任务栏", "托盘"] },
    language: "语言",
    about: "关于",
    cannot_draw: if MAC { "MonaPet 无法使用这台电脑的显示功能，不能启动。" } else { "MonaPet 无法使用这台电脑的显示功能，不能启动。\n\n请更新显卡驱动后再试。" },
};

static EN: Words = Words {
    show: "Show Pet",
    hide: "Hide Pet",
    settings: "Settings…",
    about_app: "About MonaPet",
    quit: "Quit MonaPet",
    button_lock: "Lock",
    button_stand: "Stand",
    button_sit: "Sit",
    button_music: ["Music: Dance", "Music: Sway", "Music: Ignore"],
    button_hide: "Hide",
    button_settings: "Settings",
    title: "MonaPet Settings",
    display: "Display",
    size: "Pet Size",
    on_top: "Always on Top",
    lock: "Lock Position",
    through: "Click Through",
    full_screen: "Hide in Full Screen",
    behaviour: "Behavior",
    music: "Music Reaction",
    to_music: ["Dance", "Sway", "Ignore"],
    sleep: "Fall Asleep After",
    never: "Never",
    shortcuts: "Shortcuts",
    visible: "Show / Hide",
    sit: "Stand / Sit",
    next_music: "Switch Music Reaction",
    ask: "Press keys…",
    none: "None",
    invalid: if MAC { "Needs ⌃, ⌥ or ⌘" } else { "Needs Ctrl, Alt or Win" },
    used: "Already used here",
    taken: "Used by another app",
    general: "General",
    login: "Launch at Login",
    place: "Keep Icon In",
    places: if MAC { ["Dock", "Menu Bar"] } else { ["Taskbar", "Tray"] },
    language: "Language",
    about: "About",
    cannot_draw: if MAC { "MonaPet cannot draw on this computer's display, and cannot start." } else { "MonaPet cannot draw on this computer's display, and cannot start.\n\nTry again after updating the graphics driver." },
};

pub fn words(language: Language) -> &'static Words {
    match language {
        Language::Zh => &ZH,
        Language::En => &EN,
    }
}

impl Words {
    pub fn minutes(&self, language: Language, minutes: f64) -> String {
        match language {
            _ if minutes == 0.0 => self.never.into(),
            Language::Zh => format!("{minutes} 分钟"),
            Language::En if minutes == 1.0 => "1 minute".into(),
            Language::En => format!("{minutes} minutes"),
        }
    }
}

/// What the app is, and is made with.
pub const CREDITS: &str = "GPL-3.0\n\nModel (Sketchfab, CC BY 4.0, edited): 雨宮レン\nCharacter: Morgana © ATLUS / SEGA\nDances: AIST++ (Google, CC BY 4.0), AIST Dance Video Database\nBeat: aubio (GPL-3.0)\nMusic or talk: YAMNet (Google, Apache-2.0)";
