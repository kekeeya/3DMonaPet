//! The privacy policy, over the settings window: a title, numbered sections and a
//! closing note, to be read, selected and copied.
//!
//! Every claim in it is a promise about the code: where what is read, kept or sent
//! changes, so does this.

use super::paint::{Colour, Theme};
use super::sys;
use crate::app::settings::Language;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::*;
use objc2_foundation::*;

/// What a section is headed, if it is, and what it says.
type Section = (Option<&'static str>, &'static str);

const ZH: [Section; 6] = [
    (None, "使用本软件（以下称 MonaPet）即表示你理解并同意本隐私政策。"),
    (Some("一、我们收集的信息"), "MonaPet 不会收集或上传你的任何信息。它完全在你的电脑本地运行，运行时不会发起任何网络请求。"),
    (
        Some("二、系统录音权限与音乐识别"),
        "MonaPet 只会用到一项系统权限：「系统录音」。它只用来识别音乐和节拍，让桌宠跟着跳舞或摇头。\n\
         1. 听什么：只听这台 Mac 正在播放的声音，不使用麦克风。\n\
         2. 什么时候听：只有「音乐识别反应」设为跳舞或摇头、桌宠显示着、并且有应用正在播放声音时才听；播放停止约 10 秒后不再听，锁屏或屏幕关闭时也不听。设为「不反应」后完全不听。听的时候，macOS 会在菜单栏显示录音提示。\n\
         3. 怎么处理：声音只在内存中短暂停留，在本机分析是不是音乐、节拍有多快，用完即弃，不会保存成文件，也不会发送到任何地方。为了知道有没有声音在播放，它会查看各应用是否正在输出声音，但不记录是哪个应用、播放了什么。\n\
         4. 你可以拒绝这项权限，也可以随时在「系统设置 → 隐私与安全性 → 录屏与系统录音」中关闭；除了不会对音乐做出反应，其他功能不受影响。",
    ),
    (
        Some("三、输入与窗口感知"),
        "以下功能不需要任何系统权限（包括辅助功能、输入监控等），只使用 macOS 向应用提供的信息：\n\
         1. 打字反应：只读取「距离上一次按键过去了多久」，用来判断你是否正在打字。它无法得知你按了哪个键、输入了什么内容。\n\
         2. 快捷键：只在你按下为 MonaPet 设置的快捷键时得到通知。在设置窗口里录入快捷键时，会读取你当时按下的键，只用来保存这个快捷键。\n\
         3. 鼠标：读取光标当前的位置和左键是否按下，用来判断你是在点击、抚摸还是拖动它，以及让它看向光标；不记录光标的移动轨迹，也不记录你点击了哪里。\n\
         4. 睡眠：只读取你最近一次使用键盘或鼠标是多久以前，一段时间没有操作就睡着，不记录你做了什么。\n\
         5. 窗口：读取屏幕上其他窗口的位置和大小，让桌宠可以坐在窗口上并跟着窗口移动；不读取窗口的标题和内容。\n\
         6. 屏幕：读取屏幕是否锁定或关闭，用来在你不在时停止听声音。\n\
         7. 以上信息只在内存中即时使用，用完即弃，不会发送到任何地方；只有你设置的快捷键会作为设置保存。",
    ),
    (
        Some("四、本地存储"),
        "MonaPet 把你的设置以及它在屏幕上的位置保存在本机中，仅用于下次启动时恢复。如果设置文件损坏，会在同一文件夹里留一份备份。这些数据只存在于你自己的电脑上，不会上传。\n\
         打开「开机时自动启动」时，会在「~/Library/LaunchAgents」中添加 MonaPet.plist，关闭后即删除；删除本软件前请先关闭它。macOS 也可能自行为 MonaPet 保存少量系统偏好和缓存。桌宠的模型、动作等都打包在 App 内部，它不会读取你的文档、照片等其他文件。",
    ),
    (None, "本政策可能随功能更新而调整，如有重大变更会在这里说明。"),
];

const EN: [Section; 6] = [
    (None, "By using this app (\"MonaPet\"), you understand and agree to this privacy policy."),
    (Some("1. Information we collect"), "MonaPet does not collect or upload any of your information. It runs entirely on your computer and makes no network requests."),
    (
        Some("2. System audio permission and music"),
        "MonaPet uses only one system permission: system audio recording. It is used only to recognize music and its beat, so your pet can dance or sway to it.\n\
         1. What it listens to: only the sound this Mac is playing. It does not use the microphone.\n\
         2. When it listens: only while Music Reaction is set to Dance or Sway, the pet is shown, and an app is playing sound. It stops about 10 seconds after playback stops, and does not listen while the Mac is locked or its screen is off. Set to Ignore, it never listens. While it listens, macOS shows a recording indicator in the menu bar.\n\
         3. What happens to the sound: it stays in memory for a moment, is analyzed on this Mac to tell whether it is music and how fast the beat is, and is then discarded. It is never saved to a file or sent anywhere. To know whether anything is playing, MonaPet checks whether apps are putting out sound; it does not record which app or what was played.\n\
         4. You can decline this permission, or turn it off at any time in System Settings › Privacy & Security › Screen & System Audio Recording. Your pet will not react to music; everything else works as usual.",
    ),
    (
        Some("3. Input and window awareness"),
        "The following needs no system permissions (no Accessibility or Input Monitoring) and uses only information macOS makes available to apps:\n\
         1. Typing: it reads only \"how long since the last key press\" to tell whether you are typing. It cannot see which keys you press or what you type.\n\
         2. Shortcuts: it is told only when you press a shortcut you set for MonaPet. While you record a shortcut in the settings window, it reads the keys you press there, only to save that shortcut.\n\
         3. Mouse: it reads where the pointer is and whether the left button is down, to tell whether you are clicking, petting or dragging it, and to look toward the pointer. It does not record where the pointer has been or where you clicked.\n\
         4. Sleep: it reads only how long ago you last used the keyboard or mouse, to fall asleep after a while without input. It does not record what you did.\n\
         5. Windows: it reads the position and size of other windows on screen, so your pet can sit on a window and move along with it. It does not read their titles or contents.\n\
         6. Screen: it reads whether the screen is locked or off, to stop listening while you are away.\n\
         7. All of the above is used in memory at that moment and then discarded. None of it is sent anywhere; only the shortcuts you set are saved, as settings.",
    ),
    (
        Some("4. Local storage"),
        "Your settings and MonaPet's position on screen are kept on your Mac, only so they can be restored next time. If the settings file is damaged, a backup of it is kept in the same folder. They stay on your computer and are never uploaded.\n\
         Turning on Launch at Login adds MonaPet.plist to \"~/Library/LaunchAgents\"; turning it off removes it, so please turn it off before deleting the app. macOS itself may also keep a few system preferences and caches for MonaPet. The pet's model and motions are packaged inside the app; it does not read your documents, photos or other files.",
    ),
    (None, "This policy may change as features are updated. Significant changes will be described here."),
];

/// The sheet, its margin all round, and what its title takes.
const SIZE: (f64, f64) = (520.0, 500.0);
const MARGIN: f64 = 24.0;
const TITLE: f64 = 22.0;

define_class!(
    // SAFETY: a window may be made a class of, and this one has nothing to be dropped.
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "MonaPetPolicy"]
    struct Sheet;

    impl Sheet {
        /// Esc, or its cross: whatever in it has the keyboard.
        #[unsafe(method(cancelOperation:))]
        fn cancelled(&self, _from: Option<&AnyObject>) {
            if let Some(over) = self.sheetParent() {
                over.endSheet(self);
            }
            self.orderOut(None);
        }
    }
);

/// What it is called.
pub fn name(language: Language) -> &'static str {
    match language {
        Language::Zh => "隐私政策",
        Language::En => "Privacy Policy",
    }
}

fn colour(of: Colour) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(of.r, of.g, of.b, of.a)
}

/// All of it, to be selected and copied in one go.
fn written(sections: &[Section], ink: &NSColor) -> Retained<NSMutableAttributedString> {
    let all = NSMutableAttributedString::new();
    let add = |text: &str, bold: bool, after: f64| {
        let font = if bold { NSFont::boldSystemFontOfSize(13.0) } else { NSFont::systemFontOfSize(13.0) };
        let set = NSMutableParagraphStyle::new();
        set.setLineSpacing(4.0);
        set.setParagraphSpacing(after);
        // SAFETY: names the system has, each with what it asks for.
        let how = unsafe { NSDictionary::from_slices(&[NSFontAttributeName, NSForegroundColorAttributeName, NSParagraphStyleAttributeName], &[&*font as &AnyObject, ink, &set]) };
        // SAFETY: the same.
        all.appendAttributedString(&*unsafe { NSAttributedString::new_with_attributes(&sys::text(text), &how) });
    };
    for (i, (heading, body)) in sections.iter().enumerate() {
        let last = i + 1 == sections.len();
        if last {
            add("\n", false, 0.0);
        }
        if let Some(heading) = heading {
            add(&format!("{heading}\n"), true, 2.0);
        }
        let mut lines = body.lines().peekable();
        while let Some(line) = lines.next() {
            let ends = lines.peek().is_none();
            add(&if ends && last { line.to_string() } else { format!("{line}\n") }, false, if ends { 10.0 } else { 2.0 });
        }
    }
    all
}

/// Shows it over a window, till it is closed.
pub fn show(over: &NSWindow, language: Language) {
    if over.attachedSheet().is_some() {
        return;
    }
    let main = sys::main_thread();
    let theme = Theme::of(sys::apps_are_dark());
    let (close, sections) = match language {
        Language::Zh => ("关闭", &ZH),
        Language::En => ("Close", &EN),
    };
    let place = |x: f64, y: f64, width: f64, height: f64| NSRect::new(NSPoint::new(x, y), NSSize::new(width, height));
    let whole = place(0.0, 0.0, SIZE.0, SIZE.1);
    // SAFETY: a window made as its class asks, not let go of by closing; its cross tells
    // it, and is there no longer than it.
    unsafe {
        let sheet: Retained<Sheet> = msg_send![super(Sheet::alloc(main).set_ivars(())), initWithContentRect: whole, styleMask: NSWindowStyleMask::Titled, backing: NSBackingStoreType::Buffered, defer: true];
        sheet.setReleasedWhenClosed(false);
        sheet.setBackgroundColor(Some(&colour(theme.back)));
        let page = NSView::initWithFrame(NSView::alloc(main), whole);

        let top = SIZE.1 - MARGIN - TITLE;
        let title = NSTextField::labelWithString(&sys::text(name(language)), main);
        title.setFont(Some(&NSFont::boldSystemFontOfSize(16.0)));
        title.setTextColor(Some(&colour(theme.text)));
        title.setFrame(place(MARGIN - 2.0, top, SIZE.0 - 3.0 * MARGIN - TITLE, TITLE));
        page.addSubview(&title);

        let cross = NSImage::imageWithSystemSymbolName_accessibilityDescription(ns_string!("xmark"), Some(&sys::text(close))).unwrap_or_default();
        let cross = NSButton::buttonWithImage_target_action(&cross, Some(&sheet), Some(sel!(cancelOperation:)), main);
        cross.setBordered(false);
        cross.setContentTintColor(Some(&colour(theme.text_soft)));
        cross.setFrame(place(SIZE.0 - MARGIN - TITLE + 4.0, top, TITLE, TITLE));
        page.addSubview(&cross);

        let scroll = NSTextView::scrollableTextView(main);
        scroll.setDrawsBackground(false);
        scroll.setAutohidesScrollers(true);
        scroll.setFrame(place(0.0, 20.0, SIZE.0, top - 12.0 - 20.0));
        if let Some(text) = scroll.documentView().and_then(|text| text.downcast::<NSTextView>().ok()) {
            text.setEditable(false);
            text.setDrawsBackground(false);
            // The words themselves begin five points in.
            text.setTextContainerInset(NSSize::new(MARGIN - 5.0, 0.0));
            if let Some(all) = text.textStorage() {
                all.setAttributedString(&written(sections, &colour(theme.text)));
            }
            sheet.setInitialFirstResponder(Some(&text));
        }
        page.addSubview(&scroll);
        sheet.setContentView(Some(&page));
        over.beginSheet_completionHandler(&sheet, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_as_much_in_both_languages() {
        for ((zh, said), (en, says)) in ZH.iter().zip(&EN) {
            assert_eq!((zh.is_some(), said.lines().count()), (en.is_some(), says.lines().count()));
            assert!(said.lines().chain(says.lines()).all(|line| !line.is_empty() && line.trim() == line));
        }
    }

    #[test]
    fn it_is_written_out_whole() {
        let all = written(&EN, &NSColor::blackColor()).string().to_string();
        assert!(EN.iter().all(|(heading, body)| all.contains(body) && heading.is_none_or(|heading| all.contains(heading))));
    }
}
