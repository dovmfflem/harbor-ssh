use std::{
    cell::RefCell,
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{mpsc, Arc, Mutex},
    time::{Duration, Instant},
};

use harbor_ssh_transport::SessionServices;
use tokio::{runtime::Handle, sync::Semaphore};
use windows_sys::Win32::{
    Foundation::*,
    UI::{
        Controls::{EM_GETFIRSTVISIBLELINE, EM_GETSEL, EM_LINESCROLL, EM_SETSEL},
        Input::KeyboardAndMouse::EnableWindow,
        WindowsAndMessaging::*,
    },
};

use super::{desk, Tab};
use crate::library_ui::win;

const TIMER: usize = 1;
const SUMMARY: i32 = 6150;
const DETAILS: i32 = 6151;
const CONCURRENT_TARGETS: usize = 8;

#[derive(Clone)]
pub(crate) struct UploadSession {
    pub service: SessionServices,
    pub runtime: Handle,
    pub reported_directory: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Checking,
    Review,
    Deploying,
    Finished,
}

enum Status {
    Checking,
    Skipped(String),
    Ready,
    Uploading { file: usize, percent: u64 },
    Finished(Report),
}

#[derive(Default)]
struct Report {
    files_ok: usize,
    files_failed: usize,
    errors: Vec<String>,
}

impl Report {
    fn failed(&mut self, file: &Path, reason: &str) {
        self.files_failed += 1;
        if self.errors.len() < 4 {
            self.errors
                .push(format!("{} · {}", file_name(file), single_line(reason)));
        }
    }
}

struct Target {
    tab: Tab,
    title: String,
    session: Option<UploadSession>,
    directory: Option<String>,
    status: Status,
}

enum Update {
    Directory(usize, Result<String, String>),
    Progress(usize, usize, u64),
    Finished(usize, Report),
}

struct Deployment {
    owner: HWND,
    files: Arc<[PathBuf]>,
    targets: Vec<Target>,
    phase: Phase,
    tx: mpsc::Sender<Update>,
    rx: mpsc::Receiver<Update>,
}

thread_local! {
    static WINDOWS: RefCell<HashMap<usize, Rc<RefCell<Deployment>>>> = RefCell::default();
}

fn state(window: HWND) -> Option<Rc<RefCell<Deployment>>> {
    WINDOWS.with(|all| all.borrow().get(&(window as usize)).cloned())
}

fn for_owner(owner: HWND) -> Option<HWND> {
    WINDOWS.with(|all| {
        all.borrow()
            .iter()
            .find_map(|(&window, state)| (state.borrow().owner == owner).then_some(window as HWND))
    })
}

pub(super) fn has_window(owner: HWND) -> bool {
    for_owner(owner).is_some()
}

fn single_line(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_control() { ' ' } else { ch })
        .take(280)
        .collect()
}

fn file_name(path: &Path) -> String {
    single_line(&path.file_name().unwrap_or_default().to_string_lossy())
}

impl Deployment {
    fn check_paths(&self) {
        let limit = Arc::new(Semaphore::new(CONCURRENT_TARGETS));
        for (index, target) in self.targets.iter().enumerate() {
            let Some(session) = target.session.clone() else {
                continue;
            };
            let tx = self.tx.clone();
            let limit = limit.clone();
            session.runtime.clone().spawn(async move {
                let Ok(_permit) = limit.acquire().await else {
                    return;
                };
                let path = match session.reported_directory {
                    Some(path) => Some(path),
                    None => session.service.terminal_directory().await,
                };
                let result = match path {
                    Some(path) => session
                        .service
                        .upload_directory(&path)
                        .await
                        .map_err(|error| format!("원격 폴더 확인 실패 · {error}")),
                    None => Err("터미널의 현재 경로를 확인할 수 없습니다.".into()),
                };
                let _ = tx.send(Update::Directory(index, result));
            });
        }
    }

    fn start(&mut self, current: &super::Desk) {
        let limit = Arc::new(Semaphore::new(CONCURRENT_TARGETS));
        let mut started = false;
        for (index, target) in self.targets.iter_mut().enumerate() {
            if !matches!(target.status, Status::Ready) {
                continue;
            }
            if !super::workspace_broadcast::included(current).any(|tab| {
                tab.id == target.tab.id
                    && tab.hwnd == target.tab.hwnd
                    && crate::pane_is_connected(tab.hwnd)
            }) {
                target.status = Status::Skipped("탭이 제외되었거나 연결이 종료됐습니다.".into());
                continue;
            }
            let (Some(session), Some(directory)) =
                (target.session.take(), target.directory.clone())
            else {
                continue;
            };
            target.status = Status::Uploading {
                file: 0,
                percent: 0,
            };
            started = true;
            let files = self.files.clone();
            let tx = self.tx.clone();
            let limit = limit.clone();
            session.runtime.spawn(async move {
                let Ok(_permit) = limit.acquire().await else {
                    return;
                };
                let report = upload_files(&session.service, &directory, &files, &tx, index).await;
                let _ = tx.send(Update::Finished(index, report));
            });
        }
        if started {
            self.phase = Phase::Deploying;
        }
    }

    fn advance(&mut self) -> (bool, Vec<(Tab, String)>) {
        let mut changed = false;
        let mut refresh = Vec::new();
        for update in self.rx.try_iter() {
            changed = true;
            match update {
                Update::Directory(index, Ok(path)) => {
                    self.targets[index].directory = Some(path);
                    self.targets[index].status = Status::Ready;
                }
                Update::Directory(index, Err(error)) => {
                    self.targets[index].status = Status::Skipped(single_line(&error));
                }
                Update::Progress(index, file, percent) => {
                    self.targets[index].status = Status::Uploading { file, percent };
                }
                Update::Finished(index, report) => {
                    let target = &mut self.targets[index];
                    if report.files_ok > 0 {
                        if let Some(dir) = &target.directory {
                            refresh.push((target.tab.clone(), dir.clone()));
                        }
                    }
                    target.status = Status::Finished(report);
                }
            }
        }
        let next = match self.phase {
            Phase::Checking
                if self
                    .targets
                    .iter()
                    .all(|t| !matches!(t.status, Status::Checking)) =>
            {
                Some(Phase::Review)
            }
            Phase::Deploying
                if self
                    .targets
                    .iter()
                    .all(|t| !matches!(t.status, Status::Uploading { .. })) =>
            {
                Some(Phase::Finished)
            }
            _ => None,
        };
        if let Some(next) = next {
            self.phase = next;
            changed = true;
        }
        (changed, refresh)
    }

    fn details(&self) -> String {
        let names = self
            .files
            .iter()
            .take(3)
            .map(|file| file_name(file))
            .collect::<Vec<_>>();
        let mut files = format!("파일 · {}", names.join(", "));
        if self.files.len() > names.len() {
            files.push_str(&format!(" 외 {}개", self.files.len() - names.len()));
        }
        let mut lines = vec![files, String::new()];
        for target in &self.targets {
            let label = single_line(&target.title);
            lines.push(match &target.directory {
                Some(dir) => format!("{label}  →  {dir}"),
                None => label,
            });
            lines.push(match &target.status {
                Status::Checking => "  원격 폴더 확인 중…".into(),
                Status::Skipped(reason) => format!("  건너뜀 · {reason}"),
                Status::Ready => "  배포 대기".into(),
                Status::Uploading { file: 0, .. } => "  전송 대기".into(),
                Status::Uploading { file, percent } => {
                    let name = file_name(&self.files[file - 1]);
                    format!(
                        "  전송 중 · {file}/{} · {percent}% · {name}",
                        self.files.len()
                    )
                }
                Status::Finished(report) => {
                    let result = if report.files_failed == 0 {
                        "완료"
                    } else {
                        "오류"
                    };
                    format!(
                        "  {result} · 성공 {}개 · 실패 {}개",
                        report.files_ok, report.files_failed
                    )
                }
            });
            if let Status::Finished(report) = &target.status {
                lines.extend(report.errors.iter().map(|error| format!("    {error}")));
                if report.files_failed > report.errors.len() {
                    lines.push(format!(
                        "    그 외 실패 {}개",
                        report.files_failed - report.errors.len()
                    ));
                }
            }
            lines.push(String::new());
        }
        lines.join("\r\n")
    }
}

async fn upload_files(
    service: &SessionServices,
    directory: &str,
    files: &[PathBuf],
    tx: &mpsc::Sender<Update>,
    index: usize,
) -> Report {
    let mut report = Report::default();
    for (offset, path) in files.iter().enumerate() {
        let file = offset + 1;
        let _ = tx.send(Update::Progress(index, file, 0));
        let tick = Mutex::new(Instant::now());
        let result = service
            .upload(path, directory, |done, total| {
                if let Ok(mut last) = tick.lock() {
                    if last.elapsed() >= Duration::from_millis(150) && total > 0 {
                        let percent = (u128::from(done) * 100 / u128::from(total)).min(100) as u64;
                        let _ = tx.send(Update::Progress(index, file, percent));
                        *last = Instant::now();
                    }
                }
            })
            .await;
        match result {
            Ok(_) => report.files_ok += 1,
            Err(error) => report.failed(path, &error),
        }
    }
    report
}

unsafe fn refresh(window: HWND, data: &Deployment) {
    let count = data
        .targets
        .iter()
        .filter(|t| matches!(t.status, Status::Ready))
        .count();
    let summary = match data.phase {
        Phase::Checking => format!(
            "파일 {}개 · 대상 탭 {}개의 현재 폴더 확인 중",
            data.files.len(),
            data.targets.len()
        ),
        Phase::Review if count > 0 => format!(
            "파일 {}개 · 탭 {count}개에 배포할 수 있습니다. 아래 경로를 확인하세요.",
            data.files.len()
        ),
        Phase::Review => "배포할 수 있는 탭이 없습니다.".into(),
        Phase::Deploying => "파일 배포 중 · 이 창을 숨겨도 계속 전송합니다.".into(),
        Phase::Finished => "파일 배포가 끝났습니다. 탭별 결과를 확인하세요.".into(),
    };
    win::set_text(GetDlgItem(window, SUMMARY), &summary);
    let details = GetDlgItem(window, DETAILS);
    let (mut start, mut end) = (0u32, 0u32);
    SendMessageW(
        details,
        EM_GETSEL,
        std::ptr::from_mut(&mut start) as usize,
        std::ptr::from_mut(&mut end) as isize,
    );
    let top = SendMessageW(details, EM_GETFIRSTVISIBLELINE, 0, 0);
    win::set_text(details, &data.details());
    SendMessageW(details, EM_SETSEL, start as usize, end as isize);
    let now = SendMessageW(details, EM_GETFIRSTVISIBLELINE, 0, 0);
    if top != now {
        SendMessageW(details, EM_LINESCROLL, 0, top - now);
    }
    let apply = GetDlgItem(window, IDOK);
    let close = GetDlgItem(window, IDCANCEL);
    EnableWindow(apply, i32::from(data.phase == Phase::Review && count > 0));
    win::set_text(
        close,
        match data.phase {
            Phase::Deploying => "숨기기",
            Phase::Finished => "닫기",
            Phase::Review if count == 0 => "닫기",
            _ => "취소",
        },
    );
}

unsafe extern "system" fn procedure(window: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> isize {
    if msg == WM_INITDIALOG {
        let data = (&*(lp as *const Rc<RefCell<Deployment>>)).clone();
        WINDOWS.with(|all| all.borrow_mut().insert(window as usize, data.clone()));
        crate::theme::window(window);
        win::set_text(window, "동시 파일 배포");
        win::item(window, SUMMARY, "STATIC", "", 0x0080, [12, 11, 405, 20]);
        win::item(
            window,
            DETAILS,
            "EDIT",
            "",
            WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_READONLY) as u32,
            [12, 34, 405, 152],
        );
        win::item(
            window,
            IDOK,
            "BUTTON",
            "배포",
            WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            [273, 196, 68, 20],
        );
        win::item(
            window,
            IDCANCEL,
            "BUTTON",
            "취소",
            WS_TABSTOP,
            [349, 196, 68, 20],
        );
        refresh(window, &data.borrow());
        SetTimer(window, TIMER, 130, None);
        return 1;
    }
    if msg == WM_NCDESTROY {
        KillTimer(window, TIMER);
        let owner = WINDOWS
            .with(|all| all.borrow_mut().remove(&(window as usize)))
            .map(|data| data.borrow().owner);
        if let Some(owner) = owner {
            super::refresh_deploy_button(owner);
        }
        return 0;
    }
    let Some(data) = state(window) else {
        return 0;
    };
    match msg {
        WM_TIMER if wp == TIMER => {
            let (changed, refresh_list) = data.borrow_mut().advance();
            if changed {
                let data = data.borrow();
                refresh(window, &data);
                if matches!(data.phase, Phase::Review | Phase::Finished) {
                    KillTimer(window, TIMER);
                }
                if let Some(workspace) = desk(data.owner) {
                    for (tab, dir) in refresh_list {
                        if workspace
                            .tabs
                            .iter()
                            .any(|live| live.id == tab.id && live.hwnd == tab.hwnd)
                        {
                            crate::services_ui::refresh_after_deployment(tab.hwnd, &dir);
                        }
                    }
                }
            }
            1
        }
        WM_COMMAND if wp as u16 == IDOK as u16 => {
            let mut data = data.borrow_mut();
            if data.phase == Phase::Review
                && data
                    .targets
                    .iter()
                    .any(|t| matches!(t.status, Status::Ready))
            {
                if let Some(current) =
                    desk(data.owner).filter(|current| current.broadcast.is_some())
                {
                    data.start(&current);
                    refresh(window, &data);
                    if data.phase == Phase::Deploying {
                        SetTimer(window, TIMER, 130, None);
                        SendMessageW(
                            window,
                            WM_NEXTDLGCTL,
                            GetDlgItem(window, IDCANCEL) as usize,
                            1,
                        );
                    }
                } else {
                    win::set_text(
                        GetDlgItem(window, SUMMARY),
                        "배포하려면 동시 명령을 켜세요.",
                    );
                }
            }
            1
        }
        WM_CLOSE | WM_COMMAND if msg == WM_CLOSE || wp as u16 == IDCANCEL as u16 => {
            let hide = data.borrow().phase == Phase::Deploying;
            if hide {
                ShowWindow(window, SW_HIDE);
            } else {
                DestroyWindow(window);
            }
            1
        }
        _ => 0,
    }
}

pub(super) unsafe fn show(owner: HWND) -> Result<(), String> {
    if let Some(window) = for_owner(owner) {
        ShowWindow(window, SW_SHOW);
        SetForegroundWindow(window);
        return Ok(());
    }
    if !desk(owner).is_some_and(|current| {
        super::workspace_broadcast::included(&current).any(|tab| crate::pane_is_connected(tab.hwnd))
    }) {
        return Err("동시 명령에서 연결된 SSH 탭을 한 개 이상 포함하세요.".into());
    }
    let files = crate::services_tools::pick_files(owner);
    if files.is_empty() {
        return Ok(());
    }
    let current = desk(owner).ok_or("작업공간이 닫혔습니다.")?;
    let targets = super::workspace_broadcast::included(&current)
        .map(|tab| {
            let session = crate::pane_deployment(tab.hwnd);
            let status = if session.is_some() {
                Status::Checking
            } else {
                Status::Skipped("SSH에 연결되어 있지 않습니다.".into())
            };
            Target {
                tab: tab.clone(),
                title: tab.title(&current.tabs),
                session,
                directory: None,
                status,
            }
        })
        .collect::<Vec<_>>();
    if !targets.iter().any(|target| target.session.is_some()) {
        return Err("동시 명령에서 연결된 SSH 탭을 한 개 이상 포함하세요.".into());
    }
    let (tx, rx) = mpsc::channel();
    let data = Rc::new(RefCell::new(Deployment {
        owner,
        files: files.into(),
        targets,
        phase: Phase::Checking,
        tx,
        rx,
    }));
    let window = win::modeless(
        owner,
        429,
        229,
        Some(procedure),
        std::ptr::from_ref(&data) as isize,
    );
    if window.is_null() {
        return Err("파일 배포 창을 열 수 없습니다.".into());
    }
    data.borrow().check_paths();
    ShowWindow(window, SW_SHOW);
    Ok(())
}

pub(super) unsafe fn close(owner: HWND) {
    if let Some(window) = for_owner(owner) {
        DestroyWindow(window);
    }
}

pub(super) unsafe fn translate(msg: &MSG) -> bool {
    let root = GetAncestor(msg.hwnd, GA_ROOT);
    state(root).is_some() && IsDialogMessageW(root, msg) != 0
}
