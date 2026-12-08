use std::{cell::RefCell, path::PathBuf, ptr};

use windows_sys::Win32::{
    Foundation::*,
    UI::{Controls::*, Input::KeyboardAndMouse::SetFocus, WindowsAndMessaging::*},
};

use crate::{
    fonts,
    library_ui::win,
    services_preferences::{self as prefs, Settings},
    services_tools::{default_download_folder, pick_folder_at},
};

const TABS: i32 = 6460;
const SHELL: i32 = 6461;
const SHOW_RECENT: i32 = 6462;
const REMEMBER_RECENT: i32 = 6463;
const CONFIRM_CLOSE: i32 = 6464;
const FONT_SIZE: i32 = 6465;
const COLORS: i32 = 6466;
const CONTRAST: i32 = 6467;
const CTRL_V: i32 = 6468;
const RIGHT_PASTE: i32 = 6469;
const ALTERNATE_SCROLL: i32 = 6470;
const SSH_PORT: i32 = 6471;
const MONITOR: i32 = 6472;
const DOWNLOAD_FOLDER: i32 = 6473;
const BROWSE: i32 = 6474;
const RESET_FOLDER: i32 = 6475;
const FOLLOW: i32 = 6476;
const CONFLICT: i32 = 6477;
const STATUS: i32 = 6478;
const GPU_RENDERING: i32 = 6479;
const GPU_STATUS: i32 = 6480;
const PAGES: [&str; 4] = ["일반", "터미널", "SSH", "SFTP"];

struct Dialog {
    original: Settings,
    gpu_status: Option<&'static str>,
    folder: RefCell<Option<PathBuf>>,
    pages: RefCell<[Vec<HWND>; PAGES.len()]>,
}

struct Page<'a> {
    hwnd: HWND,
    controls: &'a mut Vec<HWND>,
}

impl Page<'_> {
    unsafe fn item(
        &mut self,
        id: i32,
        class: &str,
        text: &str,
        style: u32,
        rect: [i32; 4],
    ) -> HWND {
        let control = win::item(self.hwnd, id, class, text, style, rect);
        self.controls.push(control);
        control
    }

    unsafe fn label(&mut self, text: &str, x: i32, y: i32, width: i32) {
        self.item(-1, "STATIC", text, 0, [x, y, width, 14]);
    }

    unsafe fn title(&mut self, text: &str) {
        let title = self.item(-1, "STATIC", text, 0, [22, 52, 310, 19]);
        SendMessageW(title, WM_SETFONT, fonts::preset_font(true) as usize, 0);
    }

    unsafe fn check(&mut self, id: i32, text: &str, checked: bool, y: i32) {
        let control = self.item(
            id,
            "BUTTON",
            text,
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            [22, y, 310, 18],
        );
        SendMessageW(control, BM_SETCHECK, usize::from(checked), 0);
    }

    unsafe fn combo(&mut self, id: i32, x: i32, y: i32, labels: &[&str], selected: bool) {
        let control = self.item(
            id,
            "COMBOBOX",
            "",
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            [x, y, 127, 60],
        );
        for label in labels {
            SendMessageW(control, CB_ADDSTRING, 0, win::wide(label).as_ptr() as isize);
        }
        SendMessageW(control, CB_SETCURSEL, usize::from(selected), 0);
    }

    unsafe fn number(&mut self, id: i32, value: impl ToString, limit: usize, x: i32, y: i32) {
        let control = self.item(
            id,
            "EDIT",
            &value.to_string(),
            WS_TABSTOP | ES_NUMBER as u32,
            [x, y, 50, 18],
        );
        SendMessageW(control, EM_SETLIMITTEXT, limit, 0);
    }
}

unsafe fn show_page(hwnd: HWND, state: &Dialog, active: usize) {
    for (index, controls) in state.pages.borrow().iter().enumerate() {
        for &control in controls {
            ShowWindow(control, if index == active { SW_SHOWNA } else { SW_HIDE });
        }
    }
    SendMessageW(GetDlgItem(hwnd, TABS), TCM_SETCURSEL, active, 0);
}

unsafe fn show_folder(hwnd: HWND, state: &Dialog) {
    let path = state
        .folder
        .borrow()
        .clone()
        .unwrap_or_else(default_download_folder);
    win::set_text(GetDlgItem(hwnd, DOWNLOAD_FOLDER), &path.to_string_lossy());
}

unsafe fn init(hwnd: HWND, state: &Dialog) {
    crate::theme::window(hwnd);
    win::set_text(hwnd, "Harbor SSH 설정");
    let tabs = win::item(
        hwnd,
        TABS,
        "SysTabControl32",
        "",
        WS_TABSTOP | TCS_FIXEDWIDTH | TCS_HOTTRACK,
        [14, 12, 332, 29],
    );
    crate::theme::tabs(tabs, false);
    let mut header = RECT {
        right: 82,
        bottom: 25,
        ..Default::default()
    };
    MapDialogRect(hwnd, &mut header);
    SendMessageW(
        tabs,
        TCM_SETITEMSIZE,
        0,
        (header.bottom << 16 | header.right) as LPARAM,
    );
    for (index, title) in PAGES.into_iter().enumerate() {
        let mut title = win::wide(title);
        let mut item = TCITEMW {
            mask: TCIF_TEXT,
            pszText: title.as_mut_ptr(),
            ..Default::default()
        };
        SendMessageW(tabs, TCM_INSERTITEMW, index, &mut item as *mut _ as LPARAM);
    }

    let initial = &state.original;
    let mut pages = state.pages.borrow_mut();
    let mut page = Page {
        hwnd,
        controls: &mut pages[0],
    };
    page.title("작업공간");
    page.label("기본 로컬 셸", 22, 80, 80);
    page.combo(
        SHELL,
        106,
        78,
        &["명령 프롬프트 (CMD)", "PowerShell"],
        initial.powershell,
    );
    page.label("새로 여는 로컬 터미널에 적용됩니다.", 22, 104, 310);
    page.check(
        SHOW_RECENT,
        "시작 화면에 최근 세션과 프리셋 표시",
        initial.show_recent,
        125,
    );
    page.check(
        REMEMBER_RECENT,
        "열었던 세션과 프리셋을 최근 기록에 추가",
        initial.remember_recent,
        148,
    );
    page.check(
        CONFIRM_CLOSE,
        "SSH 연결이 있는 창을 닫기 전에 확인",
        initial.confirm_close,
        171,
    );

    let mut page = Page {
        hwnd,
        controls: &mut pages[1],
    };
    page.title("표시 및 입력");
    page.label("글자 크기", 22, 80, 60);
    page.number(FONT_SIZE, initial.font_size, 2, 89, 78);
    page.label("px", 144, 80, 22);
    page.item(
        COLORS,
        "BUTTON",
        "터미널 색상 편집…",
        WS_TABSTOP,
        [187, 78, 126, 19],
    );
    page.label(
        "다크·라이트 테마와 ANSI 색상은 색상 편집 창에서 저장합니다.",
        22,
        103,
        310,
    );
    page.check(CONTRAST, "고대비 터미널 글자색", initial.contrast, 125);
    page.check(CTRL_V, "Ctrl+V 붙여넣기", initial.ctrl_v_paste, 146);
    page.check(
        RIGHT_PASTE,
        "터미널 우클릭으로 붙여넣기",
        initial.right_click_paste,
        167,
    );
    page.check(
        ALTERNATE_SCROLL,
        "Vim 같은 전체 화면 앱에서 휠로 커서 이동",
        initial.alternate_scroll,
        188,
    );
    page.check(GPU_RENDERING, "GPU 가속 렌더링", initial.gpu_rendering, 209);
    page.label(
        "가속을 사용할 수 없으면 기본 렌더러로 전환합니다.",
        31,
        231,
        300,
    );

    let current = if initial.gpu_rendering {
        state.gpu_status.unwrap_or("표시 중인 터미널 없음")
    } else {
        "GDI 사용 중"
    };
    page.item(
        GPU_STATUS,
        "STATIC",
        &format!("현재 렌더러 · {current}"),
        0,
        [31, 245, 300, 14],
    );

    let mut page = Page {
        hwnd,
        controls: &mut pages[2],
    };
    page.title("새 SSH 세션");
    page.label("기본 포트", 22, 80, 60);
    page.number(SSH_PORT, initial.ssh_port, 5, 101, 78);
    page.check(MONITOR, "서버 상태 표시", initial.monitor_new_sessions, 105);
    page.label("새 세션을 만들 때 초기값으로 사용합니다.", 22, 131, 310);

    let mut page = Page {
        hwnd,
        controls: &mut pages[3],
    };
    page.title("파일 전송");
    page.label("기본 다운로드 폴더", 22, 78, 280);
    page.item(
        DOWNLOAD_FOLDER,
        "EDIT",
        "",
        WS_TABSTOP | (ES_READONLY | ES_AUTOHSCROLL) as u32,
        [22, 94, 310, 18],
    );
    page.item(
        BROWSE,
        "BUTTON",
        "폴더 선택…",
        WS_TABSTOP,
        [22, 119, 73, 19],
    );
    page.item(
        RESET_FOLDER,
        "BUTTON",
        "기본값 복원",
        WS_TABSTOP,
        [100, 119, 73, 19],
    );
    page.label("이름이 같은 파일", 22, 155, 100);
    page.combo(
        CONFLICT,
        125,
        153,
        &["전송할 때 확인", "자동으로 번호 붙이기"],
        initial.auto_number_downloads,
    );
    page.check(
        FOLLOW,
        "새 SSH 탭에서 터미널 경로 따라가기",
        initial.follow_directory,
        182,
    );
    drop(pages);
    show_folder(hwnd, state);
    show_page(hwnd, state, 0);

    win::item(hwnd, STATUS, "STATIC", "", 0, [22, 264, 310, 18]);
    win::item(
        hwnd,
        IDOK,
        "BUTTON",
        "저장",
        WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
        [214, 287, 55, 21],
    );
    win::item(
        hwnd,
        IDCANCEL,
        "BUTTON",
        "취소",
        WS_TABSTOP,
        [277, 287, 55, 21],
    );
    SetFocus(tabs);
}

unsafe fn read(hwnd: HWND, state: &Dialog) -> Result<Settings, (usize, i32, &'static str)> {
    let checked =
        |id| SendMessageW(GetDlgItem(hwnd, id), BM_GETCHECK, 0, 0) == BST_CHECKED as isize;
    let second = |id| SendMessageW(GetDlgItem(hwnd, id), CB_GETCURSEL, 0, 0) == 1;
    let font = win::text(GetDlgItem(hwnd, FONT_SIZE))
        .trim()
        .parse::<i32>()
        .ok()
        .filter(|value| prefs::FONT_SIZE_RANGE.contains(value))
        .ok_or((1, FONT_SIZE, "글자 크기는 10~32 px 사이로 입력하세요."))?;
    let port = win::text(GetDlgItem(hwnd, SSH_PORT))
        .trim()
        .parse::<u16>()
        .ok()
        .filter(|&value| value != 0)
        .ok_or((2, SSH_PORT, "SSH 포트는 1~65535 사이로 입력하세요."))?;
    let folder = state.folder.borrow().clone();
    let download_folder = if folder == state.original.download_folder {
        prefs::saved_download_folder()
    } else {
        folder
    };
    Ok(Settings {
        powershell: second(SHELL),
        show_recent: checked(SHOW_RECENT),
        remember_recent: checked(REMEMBER_RECENT),
        confirm_close: checked(CONFIRM_CLOSE),
        font_size: font,
        contrast: checked(CONTRAST),
        gpu_rendering: checked(GPU_RENDERING),
        ctrl_v_paste: checked(CTRL_V),
        right_click_paste: checked(RIGHT_PASTE),
        alternate_scroll: checked(ALTERNATE_SCROLL),
        ssh_port: port,
        monitor_new_sessions: checked(MONITOR),
        download_folder,
        follow_directory: checked(FOLLOW),
        auto_number_downloads: second(CONFLICT),
    })
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if message == WM_INITDIALOG {
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, lp);
        init(hwnd, &*(lp as *const Dialog));
        return 0;
    }
    let Some(state) = (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const Dialog).as_ref() else {
        return 0;
    };
    match message {
        WM_NOTIFY if lp != 0 => {
            let event = &*(lp as *const NMHDR);
            if event.idFrom != TABS as usize || event.code != TCN_SELCHANGE {
                return 0;
            }
            let index = SendMessageW(event.hwndFrom, TCM_GETCURSEL, 0, 0);
            if (0..PAGES.len() as isize).contains(&index) {
                show_page(hwnd, state, index as usize);
                win::set_text(GetDlgItem(hwnd, STATUS), "");
            }
        }
        WM_CLOSE => {
            EndDialog(hwnd, 0);
        }
        WM_COMMAND => match wp as u16 as i32 {
            IDOK if wp >> 16 == 0 => {
                let status = GetDlgItem(hwnd, STATUS);
                match read(hwnd, state) {
                    Ok(value) => match prefs::save_settings(value) {
                        Ok(()) => {
                            EndDialog(hwnd, 1);
                        }
                        Err(error) => {
                            win::set_text(status, &format!("설정을 저장하지 못했습니다. {error}"))
                        }
                    },
                    Err((index, id, message)) => {
                        show_page(hwnd, state, index);
                        win::set_text(status, message);
                        SetFocus(GetDlgItem(hwnd, id));
                    }
                }
            }
            IDCANCEL => {
                EndDialog(hwnd, 0);
            }
            COLORS if wp >> 16 == 0 => crate::terminal_color_dialog::show(hwnd),
            BROWSE if wp >> 16 == 0 => {
                let start = state
                    .folder
                    .borrow()
                    .clone()
                    .unwrap_or_else(default_download_folder);
                if let Some(path) = pick_folder_at(hwnd, Some(&start)) {
                    state.folder.replace(Some(path));
                    show_folder(hwnd, state);
                }
            }
            RESET_FOLDER if wp >> 16 == 0 => {
                state.folder.replace(None);
                show_folder(hwnd, state);
            }
            FONT_SIZE | SSH_PORT if wp >> 16 == EN_CHANGE as usize => {
                win::set_text(GetDlgItem(hwnd, STATUS), "");
            }
            _ => return 0,
        },
        _ => return 0,
    }
    1
}

pub(super) unsafe fn show(owner: HWND, gpu_status: Option<&'static str>) -> bool {
    let original = prefs::settings(Clone::clone);
    let state = Dialog {
        folder: RefCell::new(original.download_folder.clone()),
        original,
        gpu_status,
        pages: RefCell::default(),
    };
    if win::modal(
        owner,
        360,
        320,
        Some(procedure),
        ptr::addr_of!(state) as LPARAM,
    ) != 1
    {
        return false;
    }
    let current = prefs::settings(Clone::clone);
    if current.font_size != state.original.font_size {
        crate::apply_terminal_appearance(current.font_size);
    } else if current.contrast != state.original.contrast {
        crate::redraw_terminal_colors();
    }
    if current.gpu_rendering != state.original.gpu_rendering {
        crate::reset_terminal_gpu();
    }
    if current.download_folder != state.original.download_folder {
        crate::services_ui::refresh_download_folders();
    }
    true
}
