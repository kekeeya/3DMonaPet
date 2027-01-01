//! The privacy policy, in a window over the settings: numbered sections and a closing
//! note, to be read, selected and copied.
//!
//! Every claim in it is a promise about the code: where what is read, kept or sent
//! changes, so does this. It is not the Mac's: what is heard, and how keys are told of,
//! differ.

use super::{app, scroll};
use super::paint::{Colour, Theme};
use super::sys::{self, APP_ICON, module, wide};
use crate::app::settings::Language;
use std::cell::Cell;
use std::fmt::Write;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::RichEdit::{ES_DISABLENOSCROLL, EM_SETBKGNDCOLOR, EM_SETTEXTEX, MSFTEDIT_CLASS, SETTEXTEX};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VIRTUAL_KEY, VK_CONTROL, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_NEXT, VK_PRIOR, VK_SHIFT, VK_SPACE, VK_UP};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, Result, w};

/// What a section is headed, if it is, and what it says.
type Section = (Option<&'static str>, &'static str);

const ZH: [Section; 6] = [
    (None, "使用本软件（以下称 MonaPet）即表示你理解并同意本隐私政策。"),
    (Some("一、我们收集的信息"), "MonaPet 不会收集或上传你的任何信息。它完全在你的电脑本地运行，运行时不会发起任何网络请求，也不需要管理员权限。"),
    (
        Some("二、音乐识别"),
        "MonaPet 会听这台电脑正在播放的声音，只用来识别音乐和节拍，让桌宠跟着跳舞或摇头。\n\
         1. 听什么：只听这台电脑播放出来的声音（所有应用混在一起，也包括通话中对方的声音），不使用麦克风。\n\
         2. 什么时候听：这项功能默认开启。只要「音乐识别反应」设为跳舞或摇头，并且桌宠显示着，就会听；桌宠隐藏、因全屏应用而回避、电脑锁定或屏幕关闭时不听。设为「不反应」后完全不听。Windows 不会为此请求权限，也不会显示提示。\n\
         3. 怎么处理：声音只在内存中短暂停留（最多约十秒），在本机分析是不是音乐、节拍有多快，用完即弃，不会保存成文件，也不会发送到任何地方。它不知道声音来自哪个应用，也不记录播放了什么。",
    ),
    (
        Some("三、输入与窗口感知"),
        "以下功能只使用 Windows 向应用提供的信息：\n\
         1. 打字反应：你按键时，Windows 会通知 MonaPet，其中包含按了哪个键。MonaPet 只用它区分打字的键和 Shift、音量等不打字的键，随即丢弃，只记下按键的时间，用来判断你是否正在打字；不会记录你按了哪些键、输入了什么内容。\n\
         2. 快捷键：在你按下为 MonaPet 设置的快捷键时得到通知。在设置窗口里录入快捷键时，会读取你当时按下的键，只用来保存这个快捷键。\n\
         3. 鼠标：读取光标当前的位置和按键是否按下，用来判断你是在点击、抚摸还是拖动它，以及让它看向光标；不记录光标的移动轨迹，也不记录你点击了哪里。\n\
         4. 睡眠：只读取你最近一次使用键盘或鼠标是多久以前，一段时间没有操作就睡着，不记录你做了什么。\n\
         5. 窗口：读取屏幕上其他窗口的位置、大小、类型和状态（例如是否最小化、是否全屏），让桌宠可以坐在窗口上并跟着窗口移动，并在有应用全屏时回避；不读取窗口的标题和内容。\n\
         6. 屏幕与系统：读取电脑是否锁定、屏幕是否关闭，用来在你不在时休息；读取屏幕的大小和缩放、系统的语言和深浅色，用来正确显示。\n\
         7. 以上信息只在内存中即时使用，不会发送到任何地方；只有你设置的快捷键会作为设置保存。",
    ),
    (
        Some("四、本地存储"),
        "MonaPet 把你的设置以及它在屏幕上的位置保存在本机的「%APPDATA%\\io.dollpal.monapet」文件夹中，仅用于下次启动时恢复。如果设置文件损坏，会在同一文件夹里留一份备份。这些数据只存在于你自己的电脑上，不会上传；删除本软件后，可以手动删除这个文件夹。\n\
         打开「开机时自动启动」时，会在注册表中你的启动项里添加 MonaPet 及其启用状态，关闭后一并删除；删除本软件前请先关闭它。Windows 也可能自行为 MonaPet 保存少量记录，例如程序出错时按你的系统设置生成的错误报告。桌宠的模型、动作等都打包在程序内部，它不会读取你的文档、照片等其他文件。",
    ),
    (None, "本政策可能随功能更新而调整，如有重大变更会在这里说明。"),
];

const EN: [Section; 6] = [
    (None, "By using this app (\"MonaPet\"), you understand and agree to this privacy policy."),
    (Some("1. Information we collect"), "MonaPet does not collect or upload any of your information. It runs entirely on your computer, makes no network requests, and needs no administrator rights."),
    (
        Some("2. Music"),
        "MonaPet listens to the sound this computer is playing. It does so only to recognize music and its beat, so your pet can dance or sway to it.\n\
         1. What it listens to: only the sound this computer puts out (all apps mixed together, including the other side of a call). It does not use the microphone.\n\
         2. When it listens: this is on by default. It listens whenever Music Reaction is set to Dance or Sway and the pet is shown. It does not listen while the pet is hidden, is keeping out of the way of a full-screen app, or while the computer is locked or its screen is off. Set to Ignore, it never listens. Windows does not ask for permission for this, and shows no indicator.\n\
         3. What happens to the sound: it stays in memory for a moment (about ten seconds at most), is analyzed on this computer to tell whether it is music and how fast the beat is, and is then discarded. It is never saved to a file or sent anywhere. MonaPet does not know which app the sound comes from, and does not record what was played.",
    ),
    (
        Some("3. Input and window awareness"),
        "The following uses only information Windows makes available to apps:\n\
         1. Typing: when you press a key, Windows tells MonaPet, including which key it was. MonaPet uses this only to tell keys that type from those that do not, such as Shift or volume, and discards it at once. It keeps only the time of the key press, to tell whether you are typing. It does not record which keys you press or what you type.\n\
         2. Shortcuts: it is told when you press a shortcut you set for MonaPet. While you record a shortcut in the settings window, it reads the keys you press there, only to save that shortcut.\n\
         3. Mouse: it reads where the pointer is and whether its buttons are down, to tell whether you are clicking, petting or dragging it, and to look toward the pointer. It does not record where the pointer has been or where you clicked.\n\
         4. Sleep: it reads only how long ago you last used the keyboard or mouse, to fall asleep after a while without input. It does not record what you did.\n\
         5. Windows: it reads the position, size, kind and state of other windows on screen (such as whether they are minimized or full screen), so your pet can sit on a window, move along with it, and keep out of the way of full-screen apps. It does not read their titles or contents.\n\
         6. Screen and system: it reads whether the computer is locked or its screen is off, to rest while you are away; and the size and scale of your screens, the system language, and light or dark mode, to display properly.\n\
         7. All of the above is used in memory at that moment. None of it is sent anywhere; only the shortcuts you set are saved, as settings.",
    ),
    (
        Some("4. Local storage"),
        "Your settings and MonaPet's position on screen are kept on your computer, in the folder \"%APPDATA%\\io.dollpal.monapet\", only so they can be restored next time. If the settings file is damaged, a backup of it is kept in the same folder. They stay on your computer and are never uploaded; after deleting the app, you can delete this folder yourself.\n\
         Turning on Launch at Login adds MonaPet, and whether it is enabled, to your startup entries in the registry; turning it off removes both, so please turn it off before deleting the app. Windows itself may also keep a few records about MonaPet, such as an error report if it crashes, as your system settings have it. The pet's model and motions are packaged inside the app; it does not read your documents, photos or other files.",
    ),
    (None, "This policy may change as features are updated. Significant changes will be described here."),
];

const CLASS: PCWSTR = w!("MonaPetPolicy");
/// As big as what is in it, under Windows' title bar; and the margin round the words.
const SIZE: (i32, i32) = (580, 560);
const MARGIN: i32 = 24;
/// How much of the right margin the bar to slide them by has.
const BAR: i32 = 16;

thread_local! {
    /// The window, while it is open, and what is written in it: how it was last filled.
    static OPEN: Cell<Option<(HWND, HWND, Option<Look>)>> = const { Cell::new(None) };
}

/// What how it looks goes by.
#[derive(Clone, Copy, PartialEq)]
struct Look {
    language: Language,
    dark: bool,
}

impl Look {
    fn now() -> Look {
        Look { language: app::language(&app::settings()), dark: sys::apps_are_dark() }
    }
}

/// What it is called.
pub fn name(language: Language) -> &'static str {
    match language {
        Language::Zh => "隐私政策",
        Language::En => "Privacy Policy",
    }
}

/// One colour over another, as one that hides what is under it.
fn over(colour: Colour, under: Colour) -> [u8; 3] {
    [(colour.r, under.r), (colour.g, under.g), (colour.b, under.b)].map(|(a, b)| ((a * colour.a + b * (1.0 - colour.a)) * 255.0).round() as u8)
}

/// Text as it is told in RTF: all but plain letters by their numbers.
fn told(text: &str, into: &mut String) {
    for unit in text.encode_utf16() {
        match u8::try_from(unit) {
            Ok(plain @ (b'\\' | b'{' | b'}')) => into.extend(['\\', plain.into()]),
            Ok(plain @ b' '..=b'~') => into.push(plain.into()),
            _ => write!(into, "\\u{}?", unit as i16).expect("text can be added to"),
        }
    }
}

/// All of it, as RTF, in one colour.
fn written(language: Language, [r, g, b]: [u8; 3]) -> String {
    let (sections, font) = match language {
        Language::Zh => (&ZH, "\\fcharset134 Microsoft YaHei UI"),
        Language::En => (&EN, "\\fcharset0 Segoe UI"),
    };
    let mut all = format!("{{\\rtf1\\ansi\\deff0{{\\fonttbl{{\\f0\\fnil{font};}}}}{{\\colortbl;\\red{r}\\green{g}\\blue{b};}}\\uc1\\f0\\fs20\\cf1");
    let mut paragraph = |text: &str, bold: bool, after: u32| {
        // How far from the bar, and from the next: in twentieths of a point.
        write!(all, "\\pard\\ri{}\\sa{after}\\sl264\\slmult1{} ", (MARGIN - BAR) * 15, if bold { "\\b" } else { "\\b0" }).expect("text can be added to");
        told(text, &mut all);
        all.push_str("\\par\n");
    };
    for (heading, body) in sections {
        if let Some(heading) = heading {
            paragraph(heading, true, 60);
        }
        let mut lines = body.lines().peekable();
        while let Some(line) = lines.next() {
            paragraph(line, false, if lines.peek().is_none() { 200 } else { 60 });
        }
    }
    all.push('}');
    all
}

/// Shows it over a window, or brings it to the front.
pub fn show(over: HWND) {
    if OPEN.get().is_none() && make(over).is_err() {
        return;
    }
    let Some((window, words, _)) = OPEN.get() else { return };
    // SAFETY: the app's own live windows, on their own thread.
    unsafe {
        let _ = ShowWindow(window, SW_SHOW);
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(Some(words));
    }
}

fn make(over: HWND) -> Result<()> {
    // SAFETY: windows of this app's own, on the main thread; the library stays loaded.
    unsafe {
        LoadLibraryExW(w!("msftedit.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32)?;
        let icon = LoadIconW(Some(module()), APP_ICON).unwrap_or_default();
        let arrow = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(procedure), hInstance: module(), hIcon: icon, hCursor: arrow, lpszClassName: CLASS, ..Default::default() });
        // In the middle of the one it is over, and all of it on that one's screen.
        let scale = sys::scale_of(over);
        let to = |v: i32| (f64::from(v) * scale).round() as i32;
        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let mut frame = RECT { left: 0, top: 0, right: to(SIZE.0), bottom: to(SIZE.1) };
        AdjustWindowRectExForDpi(&mut frame, style, false, WINDOW_EX_STYLE(0), (scale * 96.0).round() as u32)?;
        let (width, height) = (frame.right - frame.left, frame.bottom - frame.top);
        let under = sys::rect_of(over).unwrap_or_default();
        let (mut x, mut y) = ((under.left + under.right - width) / 2, (under.top + under.bottom - height) / 2);
        let middle = ((under.left + under.right) / 2, (under.top + under.bottom) / 2);
        if let Some(on) = sys::screens().iter().find(|s| middle.0 >= s.whole.left && middle.0 < s.whole.right && middle.1 >= s.whole.top && middle.1 < s.whole.bottom) {
            x = x.min(on.work.right - width).max(on.work.left);
            y = y.min(on.work.bottom - height).max(on.work.top);
        }
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), CLASS, None, style, x, y, width, height, Some(over), None, Some(module()), None)?;
        let how = WS_CHILD | WS_VISIBLE | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_READONLY) as u32 | ES_DISABLENOSCROLL);
        let words = CreateWindowExW(WINDOW_EX_STYLE(0), MSFTEDIT_CLASS, None, how, 0, 0, 0, 0, Some(window), None, Some(module()), None).inspect_err(|_| {
            let _ = DestroyWindow(window);
        })?;
        scroll::make(window, words).inspect_err(|_| {
            let _ = DestroyWindow(window);
        })?;
        let _ = SetWindowSubclass(words, Some(reading), 1, 0);
        OPEN.set(Some((window, words, None)));
        lay_out();
        as_set();
        Ok(())
    }
}

/// Has the words fill the window, but for its margins, and the bar beside them the right
/// one. The words have a bar of Windows' own, which is cut off: they slide only with one.
fn lay_out() {
    let Some((window, words, _)) = OPEN.get() else { return };
    let scale = sys::scale_of(window);
    let to = |v: i32| (f64::from(v) * scale).round() as i32;
    let (margin, bar) = (to(MARGIN), to(BAR));
    let mut inner = RECT::default();
    // SAFETY: plain calls on the live windows; the region is the window's from then on.
    unsafe {
        let _ = GetClientRect(window, &mut inner);
        let (top, width, height) = (margin * 3 / 4, inner.right - margin - bar, inner.bottom - margin * 3 / 2);
        let theirs = GetSystemMetricsForDpi(SM_CXVSCROLL, (scale * 96.0).round() as u32);
        let _ = SetWindowPos(words, None, margin, top, width + theirs, height, SWP_NOZORDER | SWP_NOACTIVATE);
        SetWindowRgn(words, Some(CreateRectRgn(0, 0, width, height)), true);
        if let Some(beside) = scroll::window() {
            let _ = SetWindowPos(beside, None, inner.right - bar, top, bar, height, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    scroll::follow();
}

/// Has it, if it is open, in the language and the colours there are now.
pub fn as_set() {
    let now = Look::now();
    let Some((window, words, was)) = OPEN.get() else { return };
    if was == Some(now) {
        return;
    }
    OPEN.set(Some((window, words, Some(now))));
    let theme = Theme::of(now.dark);
    let [r, g, b] = over(theme.back, theme.back);
    let mut text = written(now.language, over(theme.text, theme.back));
    text.push('\0');
    // Told in plain letters, it is taken for the RTF it is; in wide ones, for text.
    let how = SETTEXTEX { codepage: 1252, ..Default::default() };
    super::panel::colour_title(window);
    // SAFETY: the app's own live windows; the texts outlive the calls.
    unsafe {
        let _ = SetWindowTextW(window, PCWSTR(wide(name(now.language)).as_ptr()));
        SendMessageW(words, EM_SETBKGNDCOLOR, Some(WPARAM(0)), Some(LPARAM(u32::from_le_bytes([r, g, b, 0]) as isize)));
        SendMessageW(words, EM_SETTEXTEX, Some(WPARAM(&raw const how as usize)), Some(LPARAM(text.as_ptr() as isize)));
        let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(window), None, true);
    }
    scroll::redraw();
    scroll::follow();
}

/// What a key has the words do, there being no mark in them for it to move.
fn scrolled_by(key: VIRTUAL_KEY) -> Option<SCROLLBAR_COMMAND> {
    Some(match key {
        VK_UP => SB_LINEUP,
        VK_DOWN => SB_LINEDOWN,
        VK_PRIOR => SB_PAGEUP,
        VK_NEXT | VK_SPACE => SB_PAGEDOWN,
        VK_HOME => SB_TOP,
        VK_END => SB_BOTTOM,
        _ => return None,
    })
}

/// Takes away the blinking mark where one would type, if it shows.
fn unmarked(words: HWND) {
    let mut now = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    // SAFETY: plain calls, the first into room of its size.
    unsafe {
        if GetGUIThreadInfo(GetCurrentThreadId(), &mut now).is_ok() && now.hwndCaret == words && now.flags.contains(GUI_CARETBLINKING) {
            let _ = HideCaret(Some(words));
        }
    }
}

/// The words, as Windows has them read, but for some keys, and for the mark where one
/// would type: there is nothing to type. It is put there again on many an occasion, and
/// so looked for after each.
unsafe extern "system" fn reading(words: HWND, message: u32, wparam: WPARAM, lparam: LPARAM, _: usize, _: usize) -> LRESULT {
    // SAFETY: called by Windows with what each message comes with.
    unsafe {
        match message {
            WM_KEYDOWN => {
                let key = VIRTUAL_KEY(wparam.0 as u16);
                if key == VK_ESCAPE {
                    if let Ok(window) = GetParent(words) {
                        let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                    return LRESULT(0);
                }
                // With one of these held, a key selects, or goes further.
                let held = [VK_SHIFT, VK_CONTROL].iter().any(|held| GetKeyState(held.0.into()) < 0);
                if let Some(how) = scrolled_by(key).filter(|_| !held) {
                    SendMessageW(words, WM_VSCROLL, Some(WPARAM(how.0 as usize)), Some(LPARAM(0)));
                    return LRESULT(0);
                }
            }
            _ => {}
        }
        let done = DefSubclassProc(words, message, wparam, lparam);
        unmarked(words);
        scroll::follow();
        done
    }
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: called by Windows with what each message comes with.
    unsafe {
        match message {
            WM_ERASEBKGND => {
                use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, FillRect, HDC};
                let back = Theme::of(sys::apps_are_dark()).back;
                let [r, g, b] = over(back, back);
                let mut inner = RECT::default();
                let _ = GetClientRect(hwnd, &mut inner);
                let brush = CreateSolidBrush(COLORREF(u32::from_le_bytes([r, g, b, 0])));
                FillRect(HDC(wparam.0 as *mut _), &inner, brush);
                let _ = DeleteObject(brush.into());
                return LRESULT(1);
            }
            WM_SETFOCUS => {
                if let Some((_, words, _)) = OPEN.get() {
                    let _ = SetFocus(Some(words));
                }
            }
            WM_DPICHANGED => {
                let to = *(lparam.0 as *const RECT);
                let _ = SetWindowPos(hwnd, None, to.left, to.top, to.right - to.left, to.bottom - to.top, SWP_NOZORDER | SWP_NOACTIVATE);
                lay_out();
            }
            WM_NCDESTROY => {
                OPEN.set(None);
                return DefWindowProcW(hwnd, message, wparam, lparam);
            }
            _ => return DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::words::words;

    #[test]
    fn it_says_as_much_in_both_languages() {
        for ((zh, said), (en, says)) in ZH.iter().zip(&EN) {
            assert_eq!((zh.is_some(), said.lines().count()), (en.is_some(), says.lines().count()));
            assert!(said.lines().chain(says.lines()).all(|line| !line.is_empty() && line.trim() == line));
        }
    }

    #[test]
    fn it_calls_the_settings_what_they_are_called() {
        for (language, sections) in [(Language::Zh, &ZH), (Language::En, &EN)] {
            let w = words(language);
            for named in [w.music, w.login].iter().chain(&w.to_music) {
                assert!(sections.iter().any(|(_, body)| body.contains(named)), "{named}");
            }
        }
    }

    #[test]
    fn what_rtf_has_a_use_for_is_told_as_text() {
        let mut all = String::new();
        told("a\\b{隐}", &mut all);
        assert_eq!(all, "a\\\\b\\{\\u-26992?\\}");
        for language in [Language::Zh, Language::En] {
            let all = written(language, [1, 2, 3]);
            assert!(all.is_ascii());
            let plain = all.replace("\\\\", "").replace("\\{", "").replace("\\}", "");
            assert_eq!(plain.matches('{').count(), plain.matches('}').count());
        }
    }
}
