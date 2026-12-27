//! Envio de teclas, macros, ganchos de mouse e teclado e ajustes do ponteiro do Windows.
use crate::device::wide;
use crate::store::Macro;
use crate::{actions, Msg};
use std::collections::HashSet;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering::SeqCst};
use std::sync::mpsc::Sender as Tx;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Media::{timeBeginPeriod, timeEndPeriod};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Input::*;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- teclas e macros
pub fn send_key(vk: i32, up: bool) {
    // SAFETY: INPUT zerado e valido; so o campo da uniao indicado por `type` e preenchido.
    unsafe {
        let mut i: INPUT = std::mem::zeroed();
        if vk <= 6 && vk != 3 {
            let f = match vk {
                1 => MOUSEEVENTF_LEFTDOWN,
                2 => MOUSEEVENTF_RIGHTDOWN,
                4 => MOUSEEVENTF_MIDDLEDOWN,
                _ => MOUSEEVENTF_XDOWN,
            };
            i.r#type = INPUT_MOUSE;
            i.Anonymous.mi.dwFlags = if up { f * 2 } else { f };
            i.Anonymous.mi.mouseData = if vk >= 5 { vk as u32 - 4 } else { 0 };
        } else {
            let ext = matches!(vk, 91..=93 | 111 | 144 | 163 | 165 | 33..=46 | 166..=183);
            i.r#type = INPUT_KEYBOARD;
            i.Anonymous.ki.wVk = vk as u16;
            i.Anonymous.ki.wScan = MapVirtualKeyW(vk as u32, 0) as u16;
            i.Anonymous.ki.dwFlags = if ext { KEYEVENTF_EXTENDEDKEY } else { 0 } | if up { KEYEVENTF_KEYUP } else { 0 };
        }
        SendInput(1, &i, size_of::<INPUT>() as i32);
    }
}
/// Toca a macro ate o fim do modo escolhido. Sempre solta o que ficou pressionado.
pub fn play(m: &Macro, held: impl Fn() -> bool, stop: impl Fn() -> bool, key: impl Fn(i32, bool)) {
    if m.steps.is_empty() {
        return;
    }
    let mut down: Vec<i32> = vec![];
    // SAFETY: par begin/end na mesma funcao.
    unsafe { timeBeginPeriod(1) };
    let sleep = |ms: i32| std::thread::sleep(Duration::from_millis(ms as u64));
    for round in 0.. {
        let done = match m.mode.as_str() {
            "count" => round >= m.count,
            "hold" => round > 0 && !held(),
            "toggle" => false,
            _ => round > 0,
        };
        if done || stop() {
            break;
        }
        let mut waited = 0;
        for s in &m.steps {
            let mut left = s.d;
            while left > 0 && !stop() {
                sleep(left.min(20));
                left -= 20;
            }
            waited += s.d;
            if stop() || m.mode == "hold" && !held() && round > 0 {
                break;
            }
            key(s.k, s.u);
            down.retain(|k| *k != s.k);
            if !s.u {
                down.push(s.k);
            }
        }
        if waited < 10 {
            sleep(10); // evita travar o PC com macro sem espera
        }
    }
    for k in down {
        key(k, true);
    }
    // SAFETY: idem.
    unsafe { timeEndPeriod(1) };
}

// ---------------------------------------------------------------- ganchos
enum Job {
    Profile,
    Run(String),
    Play(Macro),
}
#[derive(Default)]
struct Slot {
    job: Mutex<Option<Arc<Job>>>,
    held: AtomicBool,
    playing: AtomicBool,
    cancel: AtomicBool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Capture {
    Off = 0,
    Record = 1,
    Shortcut = 2,
}
struct Hooks {
    slots: [Slot; 3],
    want_mouse: AtomicBool,
    capture: AtomicU8,
    down: Mutex<HashSet<i32>>,
    tid: AtomicU32,
    tx: Mutex<Tx<Msg>>,
}
static HOOKS: OnceLock<Hooks> = OnceLock::new();
const REFRESH: u32 = WM_APP + 1;

/// Thread dos ganchos. Cada gancho so existe enquanto e necessario.
pub fn start_hooks(tx: Tx<Msg>) {
    let _ = HOOKS.set(Hooks { slots: Default::default(), want_mouse: false.into(), capture: 0.into(), down: Mutex::default(), tid: 0.into(), tx: Mutex::new(tx) });
    let (ok, ready) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let h = HOOKS.get().unwrap();
        // SAFETY: laco de mensagens padrao; os ganchos sao instalados e removidos nesta mesma thread.
        unsafe {
            SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
            let mut m: MSG = std::mem::zeroed();
            PeekMessageW(&mut m, null_mut(), 0, 0, PM_NOREMOVE); // cria a fila antes de avisar
            h.tid.store(GetCurrentThreadId(), SeqCst);
            let _ = ok.send(());
            let (mut mouse, mut keys): (HHOOK, HHOOK) = (null_mut(), null_mut());
            let module = GetModuleHandleW(null());
            let sync = |cur: &mut HHOOK, want: bool, id, f| {
                if want && cur.is_null() {
                    *cur = SetWindowsHookExW(id, f, module, 0);
                } else if !want && !cur.is_null() {
                    UnhookWindowsHookEx(*cur);
                    *cur = null_mut();
                }
            };
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                if m.message == REFRESH {
                    let w = h.want_mouse.load(SeqCst);
                    sync(&mut mouse, w, WH_MOUSE_LL, Some(on_mouse));
                    if !w {
                        h.slots.iter().for_each(|s| s.held.store(false, SeqCst));
                    }
                    let k = h.capture.load(SeqCst) != 0 || !h.down.lock().unwrap().is_empty();
                    sync(&mut keys, k, WH_KEYBOARD_LL, Some(on_key));
                }
            }
        }
    });
    let _ = ready.recv();
}
fn refresh(h: &Hooks) {
    // SAFETY: mensagem sem ponteiros para a thread dos ganchos.
    unsafe { PostThreadMessageW(h.tid.load(SeqCst), REFRESH, 0, 0) };
}
pub fn set_buttons(buttons: &[String], macros: &[Macro]) {
    let Some(h) = HOOKS.get() else { return };
    let mut need = false;
    for (i, s) in h.slots.iter().enumerate() {
        let job = match buttons[i + 2].split_once(':') {
            None if buttons[i + 2] == "profile" => Some(Job::Profile),
            Some(("run", p)) => Some(Job::Run(p.into())),
            Some(("macro", n)) => macros.iter().find(|m| m.name == n).cloned().map(Job::Play),
            _ => None,
        };
        need |= job.is_some();
        s.cancel.store(true, SeqCst);
        *s.job.lock().unwrap() = job.map(Arc::new);
    }
    h.want_mouse.store(need, SeqCst);
    refresh(h);
}
/// Enquanto ligado, as teclas vao so para o programa (gravacao de macro ou atalho).
pub fn set_capture(c: Capture) {
    let Some(h) = HOOKS.get() else { return };
    if h.capture.swap(c as u8, SeqCst) != c as u8 {
        if c != Capture::Off {
            // o winit registra o teclado em modo bruto, e isso cala o gancho com a nossa janela na frente
            let d = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_REMOVE, hwndTarget: null_mut() };
            // SAFETY: uma estrutura valida, com o tamanho informado.
            unsafe { RegisterRawInputDevices(&d, 1, size_of::<RAWINPUTDEVICE>() as u32) };
        }
        refresh(h);
    }
}

unsafe extern "system" fn on_mouse(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    let m = w as u32;
    if let (true, Some(h)) = (n >= 0 && matches!(m, WM_MBUTTONDOWN | WM_MBUTTONUP | WM_XBUTTONDOWN | WM_XBUTTONUP), HOOKS.get()) {
        // SAFETY: o Windows garante um MSLLHOOKSTRUCT valido em `l` durante a chamada.
        let d = unsafe { &*(l as *const MSLLHOOKSTRUCT) };
        let b = if matches!(m, WM_MBUTTONDOWN | WM_MBUTTONUP) { 0 } else { 2 - usize::from(d.mouseData >> 16 == 1) };
        let down = matches!(m, WM_MBUTTONDOWN | WM_XBUTTONDOWN);
        let s = &h.slots[b];
        // ignora eventos gerados por programas (menos na copia de teste)
        if d.flags & LLMHF_INJECTED == 0 || cfg!(feature = "teste") {
            let job = s.job.lock().unwrap().clone();
            if let (true, Some(j)) = (down, job) {
                s.held.store(true, SeqCst);
                start(h, b, j);
                return 1;
            }
            if !down && s.held.swap(false, SeqCst) {
                return 1;
            }
        }
    }
    // SAFETY: repasse padrao.
    unsafe { CallNextHookEx(null_mut(), n, w, l) }
}
fn start(h: &'static Hooks, b: usize, j: Arc<Job>) {
    let s = &h.slots[b];
    match &*j {
        Job::Profile => drop(h.tx.lock().unwrap().send(Msg::NextProfile)),
        Job::Run(p) => {
            let p = wide(p);
            // SAFETY: textos terminados em zero, vivos durante a chamada.
            std::thread::spawn(move || unsafe { ShellExecuteW(null_mut(), null(), p.as_ptr(), null(), null(), SW_SHOWNORMAL) as isize });
        }
        Job::Play(m) => {
            if s.playing.swap(true, SeqCst) {
                if m.mode == "toggle" {
                    s.cancel.store(true, SeqCst);
                }
                return;
            }
            s.cancel.store(false, SeqCst);
            let j = j.clone();
            std::thread::spawn(move || {
                if let Job::Play(m) = &*j {
                    play(m, || s.held.load(SeqCst), || s.cancel.load(SeqCst), send_key);
                }
                s.playing.store(false, SeqCst);
            });
        }
    }
}

unsafe extern "system" fn on_key(n: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if let (true, Some(h)) = (n == HC_ACTION as i32, HOOKS.get()) {
        // SAFETY: o Windows garante um KBDLLHOOKSTRUCT valido em `l` durante a chamada.
        let d = unsafe { &*(l as *const KBDLLHOOKSTRUCT) };
        let (vk, up) = (d.vkCode as i32, matches!(w as u32, WM_KEYUP | WM_SYSKEYUP));
        let mode = h.capture.load(SeqCst);
        let send = |m| drop(h.tx.lock().unwrap().send(m));
        let mut down = h.down.lock().unwrap();
        if up {
            if down.remove(&vk) {
                if mode == Capture::Record as u8 {
                    send(Msg::Key(vk, true));
                } else if mode == 0 && down.is_empty() {
                    refresh(h);
                }
                return 1;
            }
        } else if mode != 0 {
            if d.scanCode == 0x21D {
                return 1; // Ctrl falso que acompanha o Alt Gr
            }
            let any = |l: &[i32]| l.iter().any(|k| down.contains(k));
            let mods: Vec<i32> = [(17, any(&[162, 163])), (18, any(&[164, 165])), (16, any(&[160, 161])), (91, any(&[91, 92]))].iter().filter(|x| x.1).map(|x| x.0).collect();
            let shortcut = mode == Capture::Shortcut as u8;
            if !(shortcut && vk == 9 && mods.is_empty()) {
                let fresh = down.insert(vk);
                if !shortcut && fresh {
                    send(Msg::Key(vk, false));
                } else if shortcut && fresh && !matches!(vk, 160..=165 | 91 | 92) {
                    let ids: Vec<String> = mods.iter().chain([&vk]).map(i32::to_string).collect();
                    send(Msg::Shortcut(format!("keys:{}", ids.join(","))));
                }
                return 1;
            }
        }
    }
    // SAFETY: repasse padrao.
    unsafe { CallNextHookEx(null_mut(), n, w, l) }
}

// ---------------------------------------------------------------- ponteiro do Windows
pub mod pointer {
    use super::*;
    fn get(a: u32, def: i32) -> i32 {
        let mut v = def;
        // SAFETY: estas consultas escrevem um inteiro.
        unsafe { SystemParametersInfoW(a, 0, (&raw mut v).cast(), 0) };
        v
    }
    fn set(a: u32, p: u32, v: *mut core::ffi::c_void) {
        // SAFETY: `v` e o valor ou o ponteiro que cada ajuste documenta.
        unsafe { SystemParametersInfoW(a, p, v, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) };
    }
    pub fn speed() -> i32 {
        get(SPI_GETMOUSESPEED, 10)
    }
    pub fn set_speed(v: i32) {
        set(SPI_SETMOUSESPEED, 0, v.clamp(1, 20) as usize as *mut _);
    }
    pub fn accel() -> bool {
        let mut v = [0i32; 3];
        // SAFETY: SPI_GETMOUSE escreve tres inteiros.
        unsafe { SystemParametersInfoW(SPI_GETMOUSE, 0, v.as_mut_ptr().cast(), 0) };
        v[2] != 0
    }
    pub fn set_accel(on: bool) {
        let mut v = if on { [6i32, 10, 1] } else { [0; 3] };
        set(SPI_SETMOUSE, 0, v.as_mut_ptr().cast());
    }
    pub fn lines() -> i32 {
        get(SPI_GETWHEELSCROLLLINES, 3)
    }
    pub fn set_lines(v: i32) {
        set(SPI_SETWHEELSCROLLLINES, v.clamp(1, 20) as u32, null_mut());
    }
    pub fn double_click() -> i32 {
        // SAFETY: consulta pura.
        unsafe { GetDoubleClickTime() as i32 }
    }
    pub fn set_double_click(v: i32) {
        set(SPI_SETDOUBLECLICKTIME, v.clamp(200, 900) as u32, null_mut());
    }
}

// ---------------------------------------------------------------- medidor e deteccao de uso
#[derive(PartialEq, Clone, Copy)]
pub enum Raw {
    Off,
    On,
}
pub fn listen(hwnd: isize, r: Raw) {
    let on = r == Raw::On;
    let d = RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE }, hwndTarget: if on { hwnd as HWND } else { null_mut() } };
    // SAFETY: uma estrutura valida, com o tamanho informado.
    unsafe { RegisterRawInputDevices(&d, 1, size_of::<RAWINPUTDEVICE>() as u32) };
}
pub struct RawEvent {
    pub buttons: u16,
    pub moved: bool,
    /// Veio do M800, e nao de outro mouse?
    pub ours: bool,
}
pub fn read_raw(l: LPARAM) -> Option<RawEvent> {
    static OURS: Mutex<Vec<(isize, bool)>> = Mutex::new(vec![]);
    // SAFETY: o buffer tem o tamanho exato de RAWINPUT, suficiente para eventos de mouse.
    unsafe {
        let mut r: RAWINPUT = std::mem::zeroed();
        let mut n = size_of::<RAWINPUT>() as u32;
        let got = GetRawInputData(l as HRAWINPUT, RID_INPUT, (&raw mut r).cast(), &mut n, size_of::<RAWINPUTHEADER>() as u32);
        if got == 0 || got == u32::MAX || r.header.dwType != RIM_TYPEMOUSE {
            return None;
        }
        let (dev, m) = (r.header.hDevice as isize, r.data.mouse);
        let mut c = OURS.lock().unwrap();
        let ours = match c.iter().find(|x| x.0 == dev) {
            Some(x) => x.1,
            None => {
                let (mut s, mut n) = ([0u16; 512], 512);
                let ok = GetRawInputDeviceInfoW(r.header.hDevice, RIDI_DEVICENAME, s.as_mut_ptr().cast(), &mut n);
                let name = String::from_utf16_lossy(&s).to_lowercase();
                let y = ok != u32::MAX && ok > 0 && name.contains("vid_320f") || dev == 0 && cfg!(feature = "teste");
                c.push((dev, y));
                y
            }
        };
        Some(RawEvent { buttons: m.Anonymous.Anonymous.usButtonFlags, moved: m.lLastX != 0 || m.lLastY != 0, ours })
    }
}

// ---------------------------------------------------------------- programas abertos
fn process_name(pid: u32) -> Option<String> {
    // SAFETY: HANDLE aberto e fechado aqui; o buffer tem o tamanho informado.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let (mut b, mut n) = ([0u16; 1024], 1024);
        let ok = QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n);
        CloseHandle(h);
        let p = String::from_utf16_lossy(&b[..n as usize]);
        (ok != 0).then(|| std::path::Path::new(&p).file_stem().unwrap_or_default().to_string_lossy().into_owned())
    }
}
fn pid_of(h: HWND) -> u32 {
    let mut pid = 0;
    // SAFETY: aceita qualquer HWND, inclusive nulo.
    unsafe { GetWindowThreadProcessId(h, &mut pid) };
    pid
}
pub fn foreground() -> Option<String> {
    // SAFETY: consulta pura.
    let pid = pid_of(unsafe { GetForegroundWindow() });
    (pid != 0 && pid != std::process::id()).then(|| process_name(pid)).flatten()
}
/// Programas com janela: (nome, titulo).
pub fn open_apps() -> Vec<(String, String)> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` aponta para o Vec abaixo, vivo durante EnumWindows.
        unsafe {
            if IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
                let mut b = [0u16; 256];
                let n = GetWindowTextW(h, b.as_mut_ptr(), 256);
                if n > 0 {
                    (*(l as *mut Vec<(u32, String)>)).push((pid_of(h), String::from_utf16_lossy(&b[..n as usize])));
                }
            }
        }
        1
    }
    let mut w: Vec<(u32, String)> = vec![];
    // SAFETY: a chamada termina antes de `w` sair de escopo.
    unsafe { EnumWindows(Some(each), (&raw mut w) as LPARAM) };
    let mut seen = HashSet::from([std::process::id()]);
    let mut r: Vec<(String, String)> = w.into_iter().filter(|x| seen.insert(x.0)).filter_map(|x| Some((process_name(x.0)?, x.1))).collect();
    r.sort_by_key(|x| x.0.to_lowercase());
    r
}
pub fn stop_hooks() {
    set_capture(Capture::Off);
    set_buttons(&actions::new_map(), &[]);
}
