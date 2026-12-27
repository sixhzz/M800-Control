//! Comunicacao com o Delux M800 Ultra (receptor 320F:225B, colecao HID FF1C:0092).
//! Mapa de bytes baseado em TC-zerol/M800-Ultra-WebDriver (licenca MIT), ver LICENCAS.txt.
use std::collections::VecDeque;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::*;
use windows_sys::Win32::Devices::HumanInterfaceDevice::*;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
use windows_sys::Win32::System::IO::*;

pub type Report = [u8; 64];
pub const SIZE: usize = 96;
pub const RATES_HZ: [i32; 4] = [125, 250, 500, 1000];
const ASLEEP: &str = "O mouse não respondeu. Mexa nele para acordar.";

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02X}")).collect()
}
pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.is_ascii() {
        return None;
    }
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()).collect()
}

/// Copia dos 96 bytes de configuracao do mouse, com acesso por nome.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Config(pub [u8; SIZE]);

fn stage(s: usize) -> usize {
    14 + 9 * s
}
impl Config {
    pub fn parse(s: &str) -> Option<Config> {
        let c = Config(unhex(s)?.try_into().ok()?);
        c.problem().is_none().then_some(c)
    }
    pub fn hex(&self) -> String {
        hex(&self.0)
    }
    fn word(&self, p: usize) -> i32 {
        i32::from(self.0[p]) | i32::from(self.0[p + 1]) << 8
    }
    pub fn enabled(&self, s: usize) -> bool {
        self.0[stage(s)] == 1
    }
    pub fn set_enabled(&mut self, s: usize, v: bool) {
        self.0[stage(s)] = v as u8;
    }
    pub fn dpi(&self, s: usize) -> i32 {
        self.word(stage(s) + 2)
    }
    pub fn dpi_y(&self, s: usize) -> i32 {
        self.word(stage(s) + 4)
    }
    pub fn set_dpi(&mut self, s: usize, v: i32) {
        let [lo, hi, ..] = v.clamp(100, 26000).to_le_bytes();
        let p = stage(s) + 2;
        self.0[p..p + 4].copy_from_slice(&[lo, hi, lo, hi]);
    }
    pub fn color(&self, s: usize) -> [u8; 3] {
        let p = stage(s) + 6;
        [self.0[p], self.0[p + 1], self.0[p + 2]]
    }
    pub fn set_color(&mut self, s: usize, c: [u8; 3]) {
        for p in [stage(s) + 6, 0x48 + 3 + 3 * s] {
            self.0[p..p + 3].copy_from_slice(&c);
        }
    }
    pub fn rate(&self) -> i32 {
        self.0[11].into()
    }
    pub fn set_rate(&mut self, v: i32) {
        self.0[11] = v as u8;
        self.0[0x48 + 23] = v as u8;
    }
    pub fn lift_high(&self) -> bool {
        self.0[13] == 1
    }
    pub fn set_lift_high(&mut self, v: bool) {
        self.0[13] = v as u8;
    }
    pub fn angle_snap(&self) -> bool {
        self.0[10] == 1
    }
    pub fn set_angle_snap(&mut self, v: bool) {
        self.0[10] = v as u8;
    }
    pub fn motion_sync(&self) -> bool {
        self.0[0x4A] == 1
    }
    pub fn set_motion_sync(&mut self, v: bool) {
        self.0[0x4A] = v as u8;
    }
    pub fn deep_sleep(&self) -> bool {
        self.0[0x5D] == 1
    }
    pub fn set_deep_sleep(&mut self, v: bool) {
        self.0[0x5D] = v as u8;
    }
    pub fn debounce(&self) -> i32 {
        i32::from(self.0[0x48]) + 1
    }
    pub fn set_debounce(&mut self, v: i32) {
        self.0[0x48] = (v - 1) as u8;
    }
    pub fn sleep_seconds(&self) -> i32 {
        self.word(0x46)
    }
    pub fn set_sleep_seconds(&mut self, v: i32) {
        self.0[0x46] = v as u8;
        self.0[0x47] = (v >> 8) as u8;
    }
    /// Barreira contra gravar lixo: so aceita configuracoes que fazem sentido.
    pub fn problem(&self) -> Option<String> {
        for s in 0..6 {
            if self.0[stage(s)] > 1 {
                return Some(format!("marcador do nível {} inválido", s + 1));
            }
            if !(50..=26000).contains(&self.dpi(s)) || !(50..=26000).contains(&self.dpi_y(s)) {
                return Some(format!("DPI do nível {} fora da faixa", s + 1));
            }
        }
        if !(0..6).any(|s| self.enabled(s)) {
            return Some("nenhum nível de DPI ativo".into());
        }
        (self.rate() > 6).then(|| "taxa de resposta inválida".into())
    }
}

pub fn crc(b: &[u8]) -> u16 {
    b.iter().fold(0xFFFF, |c, x| (0..8).fold(c ^ u16::from(*x), |c, _| if c & 1 != 0 { c >> 1 ^ 0xA001 } else { c >> 1 }))
}
fn crc_ok(r: &Report) -> bool {
    crc(&r[3..32]).to_le_bytes() == [r[1], r[2]]
}

/// O mapa so vale se algum botao fisico continuar sendo o clique esquerdo.
pub fn keys_problem(k: &[u8]) -> Option<&'static str> {
    if k.len() != 36 {
        Some("mapa de botões com tamanho inesperado")
    } else if (0..7).any(|b| k[b * 3] == 0x10 && k[b * 3 + 1] == 1) {
        None
    } else {
        Some("pelo menos um botão precisa ser o clique esquerdo")
    }
}

struct Handle(HANDLE);
// SAFETY: o HANDLE e so um identificador do sistema; leitura e escrita sobrepostas podem vir de threads diferentes.
unsafe impl Send for Handle {}
// SAFETY: idem.
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: fechado uma unica vez, pelo dono.
        unsafe { CloseHandle(self.0) };
    }
}
fn create(path: &str, access: u32, flags: u32) -> Option<Handle> {
    let p = wide(path);
    // SAFETY: `p` termina em zero e vive durante a chamada.
    let h = unsafe { CreateFileW(p.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, flags, null_mut()) };
    (h != INVALID_HANDLE_VALUE).then_some(Handle(h))
}

fn is_config_channel(path: &str) -> bool {
    let Some(h) = create(path, 0, 0) else { return false };
    // SAFETY: estruturas locais, e os dados preparados sao liberados aqui mesmo.
    unsafe {
        let mut pp = 0;
        if HidD_GetPreparsedData(h.0, &mut pp) == 0 {
            return false;
        }
        let mut c: HIDP_CAPS = std::mem::zeroed();
        HidP_GetCaps(pp, &mut c);
        HidD_FreePreparsedData(pp);
        c.UsagePage == 0xFF1C && c.Usage == 0x92 && c.InputReportByteLength == 64 && c.OutputReportByteLength == 64
    }
}

/// Sem fio (225b) e, pelo cabo, 225a / 2289.
fn is_wireless(path: &str) -> bool {
    path.to_lowercase().contains("pid_225b")
}

pub fn find() -> Vec<String> {
    let mut found = Vec::new();
    // SAFETY: segue o protocolo da SetupAPI: tamanho primeiro, depois um buffer alinhado desse tamanho.
    unsafe {
        let mut g = std::mem::zeroed();
        HidD_GetHidGuid(&mut g);
        let set = SetupDiGetClassDevsW(&g, null(), null_mut(), DIGCF_PRESENT | DIGCF_DEVICEINTERFACE);
        for i in 0.. {
            let mut d: SP_DEVICE_INTERFACE_DATA = std::mem::zeroed();
            d.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
            if SetupDiEnumDeviceInterfaces(set, null(), &g, i, &mut d) == 0 {
                break;
            }
            let mut need = 0;
            SetupDiGetDeviceInterfaceDetailW(set, &d, null_mut(), 0, &mut need, null_mut());
            if need < 8 {
                continue;
            }
            let mut buf = vec![0u64; need as usize / 8 + 1];
            let det = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*det).cbSize = 8;
            if SetupDiGetDeviceInterfaceDetailW(set, &d, det, need, &mut need, null_mut()) == 0 {
                continue;
            }
            let txt = std::slice::from_raw_parts(buf.as_ptr().cast::<u16>().add(2), need as usize / 2 - 2);
            let p = String::from_utf16_lossy(txt.split(|c| *c == 0).next().unwrap_or(&[]));
            let l = p.to_lowercase();
            if l.contains("vid_320f") && ["pid_225b", "pid_225a", "pid_2289"].iter().any(|x| l.contains(x)) && is_config_channel(&p) {
                found.push(p);
            }
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    found.sort_by_key(|p| is_wireless(p)); // cabo primeiro, quando os dois existem
    found
}

struct Shared {
    h: Handle,
    inbox: Mutex<VecDeque<Report>>,
    news: Condvar,
    closed: AtomicBool,
}
impl Shared {
    /// Le ou escreve um relatorio inteiro. None = aparelho perdido.
    fn transfer(&self, ev: &Handle, buf: &mut Report, write: bool, wait: u32) -> Option<usize> {
        // SAFETY: `ov` e `buf` vivem ate GetOverlappedResult confirmar o fim da operacao, inclusive quando cancelada.
        unsafe {
            let mut ov: OVERLAPPED = std::mem::zeroed();
            ov.hEvent = ev.0;
            let ok = if write { WriteFile(self.h.0, buf.as_ptr(), 64, null_mut(), &mut ov) } else { ReadFile(self.h.0, buf.as_mut_ptr(), 64, null_mut(), &mut ov) };
            if ok == 0 && GetLastError() != ERROR_IO_PENDING {
                return None;
            }
            if WaitForSingleObject(ev.0, wait) != WAIT_OBJECT_0 {
                CancelIoEx(self.h.0, &ov);
            }
            let mut n = 0;
            (GetOverlappedResult(self.h.0, &ov, &mut n, 1) != 0).then_some(n as usize)
        }
    }
}
fn event() -> Handle {
    // SAFETY: evento anonimo de reinicio automatico.
    Handle(unsafe { CreateEventW(null(), 0, 0, null()) })
}

type OnBattery = Box<dyn Fn(i32, bool) + Send>;
type Trace = Box<dyn Fn(&Report) + Send>;
pub struct Device {
    s: Arc<Shared>,
    pub path: String,
    reader: Option<JoinHandle<()>>,
    wev: Handle,
}
impl Drop for Device {
    fn drop(&mut self) {
        self.s.closed.store(true, Ordering::SeqCst);
        if let Some(t) = self.reader.take() {
            while !t.is_finished() {
                // SAFETY: cancela a leitura pendente para a thread terminar antes de o HANDLE fechar.
                unsafe { CancelIoEx(self.s.h.0, null()) };
                std::thread::sleep(Duration::from_millis(5));
            }
            let _ = t.join();
        }
    }
}
impl Device {
    pub fn open(path: &str, battery: OnBattery, trace: Option<Trace>) -> Result<Device, String> {
        let h = create(path, GENERIC_READ | GENERIC_WRITE, FILE_FLAG_OVERLAPPED).ok_or_else(|| format!("O Windows não liberou o acesso ao mouse ({}).", std::io::Error::last_os_error()))?;
        let s = Arc::new(Shared { h, inbox: Mutex::new(VecDeque::new()), news: Condvar::new(), closed: AtomicBool::new(false) });
        let r = s.clone();
        let reader = std::thread::spawn(move || {
            let (ev, mut buf) = (event(), [0u8; 64]);
            while !r.closed.load(Ordering::SeqCst) {
                let Some(n) = r.transfer(&ev, &mut buf, false, INFINITE) else { break };
                if n < 32 || buf[0] != 4 {
                    continue;
                }
                if let Some(t) = &trace {
                    t(&buf);
                }
                if buf[3] == 0x1A && (1..=100).contains(&buf[8]) {
                    battery(buf[8].into(), buf[9] == 1);
                }
                let mut q = r.inbox.lock().unwrap();
                q.push_back(buf);
                if q.len() > 64 {
                    q.pop_front();
                }
                r.news.notify_all();
            }
            r.closed.store(true, Ordering::SeqCst);
            r.news.notify_all();
        });
        Ok(Device { s, path: path.into(), reader: Some(reader), wev: event() })
    }
    pub fn is_open(&self) -> bool {
        !self.s.closed.load(Ordering::SeqCst)
    }
    pub fn wired(&self) -> bool {
        !is_wireless(&self.path)
    }
    /// Pelo cabo o codigo de conferencia vem em outro formato; o proprio USB ja garante a integridade.
    fn good(&self, r: &Report) -> bool {
        self.wired() || crc_ok(r)
    }

    fn exchange(&mut self, cmd: u8, len: u8, off: u8, payload: &[u8], ms: u64, ok: impl Fn(&Report) -> bool) -> Result<Option<Report>, String> {
        if !self.is_open() {
            return Err("Mouse desconectado.".into());
        }
        let mut rep = [0u8; 64];
        (rep[0], rep[3], rep[4], rep[5]) = (4, cmd, len, off);
        rep[8..8 + payload.len()].copy_from_slice(payload);
        let c = crc(&rep[3..32]).to_le_bytes();
        rep[1..3].copy_from_slice(&c);
        self.s.inbox.lock().unwrap().clear();
        self.s.transfer(&self.wev, &mut rep, true, 3000).ok_or("Falha ao enviar o comando ao mouse.")?;
        let end = Instant::now() + Duration::from_millis(ms);
        let mut q = self.s.inbox.lock().unwrap();
        loop {
            while let Some(r) = q.pop_front() {
                if ok(&r) {
                    return Ok(Some(r));
                }
            }
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() || !self.is_open() {
                return Ok(None);
            }
            q = self.s.news.wait_timeout(q, left).unwrap().0;
        }
    }
    /// Le um bloco, repetindo se o mouse nao responder.
    fn read_block(&mut self, cmd: u8, len: u8, off: u8, ms: u64) -> Result<Report, String> {
        let w = self.wired();
        for _ in 0..3 {
            if let Some(r) = self.exchange(cmd, len, off, &[], ms, |x| x[3] == cmd && x[4] == len && x[5] == off && (w || crc_ok(x)))? {
                return Ok(r);
            }
        }
        Err(ASLEEP.into())
    }

    pub fn ask_battery(&mut self) -> Result<Option<(i32, bool)>, String> {
        let r = self.exchange(0x1A, 0, 0, &[], 1600, |x| x[3] == 0x1A)?;
        Ok(r.filter(|r| (1..=100).contains(&r[8])).map(|r| (r[8].into(), r[9] == 1)))
    }
    pub fn read_config(&mut self) -> Result<Config, String> {
        let mut raw = [0u8; SIZE];
        for off in (0..SIZE).step_by(24) {
            raw[off..off + 24].copy_from_slice(&self.read_block(5, 24, off as u8, 700)?[8..32]);
        }
        let c = Config(raw);
        match c.problem() {
            Some(p) => Err(format!("Leitura inesperada do mouse: {p}.")),
            None => Ok(c),
        }
    }
    /// Mapa em uso: 12 botoes x 3 bytes. (07 le o de fabrica, 08 o em uso; depois do byte 36 ha memoria interna: nunca gravar la.)
    pub fn read_keys(&mut self) -> Result<[u8; 36], String> {
        let mut raw = [0u8; 36];
        for (off, len) in [(0, 24), (24, 12)] {
            raw[off..off + len].copy_from_slice(&self.read_block(8, len as u8, off as u8, 1200)?[8..8 + len]);
        }
        Ok(raw)
    }
    /// Grava o mapa de botoes na mesma sequencia do programa da Delux (01, 09, 02) e confere relendo.
    pub fn write_keys(&mut self, want: &[u8; 36]) -> Result<[u8; 36], String> {
        if let Some(p) = keys_problem(want) {
            return Err(format!("Botões recusados: {p}."));
        }
        let mut now = self.read_keys()?;
        for _ in 0..3 {
            if now == *want {
                return Ok(now);
            }
            self.exchange(1, 0, 0, &[], 1200, |x| x[3] == 1)?;
            for (off, len) in [(0, 24), (24, 12)] {
                self.exchange(9, len as u8, off as u8, &want[off..off + len], 1200, |x| x[3] == 9 && x[5] == off as u8)?;
            }
            self.exchange(2, 0, 0, &[], 1200, |x| x[3] == 2)?;
            std::thread::sleep(Duration::from_millis(60));
            now = self.read_keys()?;
        }
        if now == *want {
            Ok(now)
        } else {
            Err("O mouse não aceitou a troca de botões.".into())
        }
    }
    /// Grava so os blocos que mudaram e confere relendo. Devolve o que ficou no mouse.
    pub fn write_config(&mut self, want: &Config) -> Result<Config, String> {
        if let Some(p) = want.problem() {
            return Err(format!("Configuração recusada: {p}."));
        }
        let mut now = self.read_config()?;
        for _ in 0..2 {
            if now == *want {
                return Ok(now);
            }
            for off in (0..SIZE).step_by(24) {
                let part = &want.0[off..off + 24];
                if *part == now.0[off..off + 24] {
                    continue;
                }
                for _ in 0..2 {
                    if self.exchange(6, 24, off as u8, part, 1200, |x| x[3] == 6 && x[5] == off as u8)?.is_some() {
                        break;
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(60));
            now = self.read_config()?;
        }
        match (0..SIZE).find(|i| now.0[*i] != want.0[*i]) {
            None => Ok(now),
            Some(i) => Err(format!("O mouse não aceitou toda a configuração (byte {i:02X}).")),
        }
    }
    /// Informacoes do aparelho, para diagnostico.
    pub fn read_info(&mut self) -> Result<Option<Report>, String> {
        let r = self.exchange(3, 24, 0, &[], 1500, |x| x[3] == 3)?;
        Ok(r.filter(|r| self.good(r)))
    }
}
