//! Janela oculta: icone ao lado do relogio, movimento do mouse e fim de sessao.
use crate::device::wide;
use crate::engine::Engine;
use crate::{art, input, Msg};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Instant;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, WaitForSingleObject, INFINITE};
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

#[derive(Default, Clone, PartialEq)]
pub struct Info {
    pub pct: i32,
    pub charging: bool,
    pub profiles: Vec<String>,
    pub active: usize,
}
struct Tray {
    info: Mutex<Info>,
    balloons: Mutex<Vec<(String, String, bool)>>,
    tx: Mutex<Sender<Msg>>,
    engine: Arc<Mutex<Engine>>,
}
static TRAY: OnceLock<Tray> = OnceLock::new();
/// Janela oculta e janela principal.
static HIDDEN: AtomicIsize = AtomicIsize::new(0);
pub static MAIN: AtomicIsize = AtomicIsize::new(0);
const ICON_MSG: u32 = WM_APP + 1;
const UPDATE: u32 = WM_APP + 2;
const QUIT: u32 = WM_APP + 3;
pub const SHOW_EVENT: &str = "M800Control.Mostrar";

pub fn hidden() -> isize {
    HIDDEN.load(SeqCst)
}
fn post(m: u32) {
    // SAFETY: mensagem sem ponteiros para a nossa propria janela.
    unsafe { PostMessageW(hidden() as HWND, m, 0, 0) };
}
pub fn update(i: Info) {
    if let Some(t) = TRAY.get() {
        let mut cur = t.info.lock().unwrap();
        if *cur != i {
            *cur = i;
            post(UPDATE);
        }
    }
}
pub fn balloon(title: &str, text: &str, warn: bool) {
    if let Some(t) = TRAY.get() {
        t.balloons.lock().unwrap().push((title.into(), text.into(), warn));
        post(UPDATE);
    }
}
pub fn close() {
    // SAFETY: SendMessage espera o icone sair antes de encerrar.
    unsafe { SendMessageTimeoutW(hidden() as HWND, QUIT, 0, 0, SMTO_ABORTIFHUNG, 1000, null_mut()) };
}

static OPEN: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());
/// Espera alguem pedir para abrir a janela.
pub fn wait_open() {
    *OPEN.1.wait_while(OPEN.0.lock().unwrap(), |o| !*o).unwrap() = false;
}
pub fn show_window() {
    let h = MAIN.load(SeqCst) as HWND;
    if h.is_null() {
        *OPEN.0.lock().unwrap() = true;
        return OPEN.1.notify_all();
    }
    // SAFETY: a janela principal vive ate o fim do processo.
    unsafe {
        ShowWindow(h, if IsIconic(h) != 0 { SW_RESTORE } else { SW_SHOW });
        SetForegroundWindow(h);
    }
    if let Some(t) = TRAY.get() {
        let _ = t.tx.lock().unwrap().send(Msg::Shown);
    }
}
/// Pede para a copia ja aberta se mostrar.
pub fn signal_other() {
    // SAFETY: evento nomeado criado pela primeira copia.
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide(SHOW_EVENT).as_ptr());
        if !h.is_null() {
            AllowSetForegroundWindow(u32::MAX);
            SetEvent(h);
            CloseHandle(h);
        }
    }
}
const EVENT_MODIFY_STATE: u32 = 2;

fn text<const N: usize>(dst: &mut [u16; N], s: &str) {
    *dst = [0; N];
    for (d, c) in dst[..N - 1].iter_mut().zip(s.encode_utf16()) {
        *d = c;
    }
}
fn base() -> NOTIFYICONDATAW {
    // SAFETY: a estrutura aceita zeros em todos os campos.
    let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    n.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = hidden() as HWND;
    n.uID = 1;
    n
}
fn draw(add: bool) {
    let Some(t) = TRAY.get() else { return };
    let i = t.info.lock().unwrap().clone();
    let png = art::tray_png(i.pct, i.charging);
    let mut n = base();
    n.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE;
    n.uCallbackMessage = ICON_MSG;
    let tip = if i.pct == 0 { "sem leitura".into() } else { format!("{}%{}", i.pct, if i.charging { ", carregando" } else { "" }) };
    text(&mut n.szTip, &format!("M800 Control: {tip}"));
    // SAFETY: PNG valido em memoria; o icone e destruido depois que a barra o copia.
    unsafe {
        let ico = CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x30000, 32, 32, 0);
        n.hIcon = ico;
        if add || Shell_NotifyIconW(NIM_MODIFY, &n) == 0 {
            Shell_NotifyIconW(NIM_ADD, &n);
        }
        DestroyIcon(ico);
    }
    for (title, msg, warn) in t.balloons.lock().unwrap().drain(..) {
        let mut n = base();
        n.uFlags = NIF_INFO;
        text(&mut n.szInfoTitle, &title);
        text(&mut n.szInfo, &msg);
        n.dwInfoFlags = if warn { NIIF_WARNING } else { NIIF_INFO };
        // SAFETY: estrutura completa.
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &n) };
    }
}
fn menu(h: HWND) {
    let Some(t) = TRAY.get() else { return };
    let i = t.info.lock().unwrap().clone();
    // SAFETY: menu criado e destruido aqui; textos vivos durante cada chamada.
    let pick = unsafe {
        let m = CreatePopupMenu();
        let add = |id: usize, s: &str, on: bool| {
            AppendMenuW(m, if on { MF_CHECKED } else { 0 }, id, wide(&s.replace('&', "&&")).as_ptr());
        };
        let line = || AppendMenuW(m, MF_SEPARATOR, 0, std::ptr::null());
        add(1, "Abrir", false);
        line();
        for (k, p) in i.profiles.iter().enumerate() {
            add(10 + k, p, k == i.active);
        }
        line();
        add(2, "Encerrar", false);
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        SetForegroundWindow(h);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, p.x, p.y, 0, h, std::ptr::null());
        DestroyMenu(m);
        r
    };
    let send = |m| drop(t.tx.lock().unwrap().send(m));
    match pick {
        1 => show_window(),
        2 => send(Msg::Exit),
        k if k >= 10 => send(Msg::Switch(k as usize - 10)),
        _ => {}
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static RESTARTED: OnceLock<u32> = OnceLock::new();
    match m {
        WM_INPUT => {
            let t = Instant::now();
            if let (Some(r), Some(tr)) = (input::read_raw(l), TRAY.get()) {
                tr.engine.lock().unwrap().on_raw(&r, t);
            }
        }
        ICON_MSG => match l as u32 {
            WM_LBUTTONUP | NIN_BALLOONUSERCLICK => show_window(),
            WM_RBUTTONUP => menu(h),
            _ => {}
        },
        UPDATE => draw(false),
        QUIT => {
            // SAFETY: remove o nosso icone.
            unsafe { Shell_NotifyIconW(NIM_DELETE, &base()) };
        }
        WM_ENDSESSION if w != 0 => {
            if let Some(t) = TRAY.get() {
                t.engine.lock().unwrap().save();
            }
        }
        // SAFETY: registra o aviso de que a barra de tarefas reiniciou.
        _ if m == *RESTARTED.get_or_init(|| unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) }) => draw(true),
        _ => {}
    }
    // SAFETY: tratamento padrao.
    unsafe { DefWindowProcW(h, m, w, l) }
}

pub fn start(engine: Arc<Mutex<Engine>>, tx: Sender<Msg>, show: isize) {
    let _ = TRAY.set(Tray { info: Mutex::default(), balloons: Mutex::default(), tx: Mutex::new(tx), engine });
    let (ok, ready) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        // SAFETY: classe, janela e laco de mensagens desta thread.
        unsafe {
            let name = wide("M800Control.Oculta");
            let mut c: WNDCLASSW = std::mem::zeroed();
            c.lpfnWndProc = Some(proc);
            c.hInstance = GetModuleHandleW(std::ptr::null());
            c.lpszClassName = name.as_ptr();
            RegisterClassW(&c);
            let h = CreateWindowExW(WS_EX_TOOLWINDOW, name.as_ptr(), name.as_ptr(), WS_POPUP, 0, 0, 0, 0, null_mut(), null_mut(), c.hInstance, std::ptr::null());
            HIDDEN.store(h as isize, SeqCst);
            draw(true);
            let _ = ok.send(());
            let mut m: MSG = std::mem::zeroed();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                DispatchMessageW(&m);
            }
        }
    });
    let _ = ready.recv();
    std::thread::spawn(move || loop {
        // SAFETY: evento criado por main e mantido aberto ate o fim.
        if unsafe { WaitForSingleObject(show as HANDLE, INFINITE) } != WAIT_OBJECT_0 {
            break;
        }
        show_window();
    });
}
