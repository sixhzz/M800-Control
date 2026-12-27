//! Dados salvos (mesmo formato da versao 2) e calibragem da bateria.
use crate::actions;
use crate::device::{wide, Config};
use chrono::{DateTime, Local, TimeDelta, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;

fn lenient<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(d: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Lista que aceita null no lugar dela ou de um item.
fn list<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Vec<T>, D::Error> {
    Ok(Option::<Vec<Option<T>>>::deserialize(d)?.unwrap_or_default().into_iter().flatten().collect())
}
fn index<'de, D: Deserializer<'de>>(d: D) -> Result<usize, D::Error> {
    Ok(usize::try_from(i64::deserialize(d)?).unwrap_or(0))
}

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Profile {
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    #[serde(deserialize_with = "lenient")]
    pub raw: String,
    /// esquerdo, direito, meio, tras, frente, DPI, embaixo
    #[serde(deserialize_with = "button_list")]
    pub buttons: Vec<String>,
    #[serde(deserialize_with = "list")]
    pub apps: Vec<String>,
}
fn button_list<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    let l = Option::<Vec<Option<String>>>::deserialize(d)?.unwrap_or_default();
    Ok(l.into_iter().map(|x| x.unwrap_or_else(|| "default".into())).collect())
}
impl Default for Profile {
    fn default() -> Self {
        Profile { name: "Padrão".into(), raw: String::new(), buttons: actions::new_map(), apps: vec![] }
    }
}
impl Profile {
    pub fn config(&self) -> Option<Config> {
        Config::parse(&self.raw)
    }
}

/// D = espera antes (ms), K = codigo da tecla (1, 2, 4, 5, 6 sao os botoes do mouse), U = soltar.
#[derive(Clone, Copy, Default, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Step {
    pub d: i32,
    pub k: i32,
    pub u: bool,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename_all = "PascalCase", default)]
pub struct Macro {
    #[serde(deserialize_with = "lenient")]
    pub name: String,
    /// once, count, hold, toggle
    #[serde(deserialize_with = "lenient")]
    pub mode: String,
    pub count: i32,
    #[serde(deserialize_with = "list")]
    pub steps: Vec<Step>,
}
impl Default for Macro {
    fn default() -> Self {
        Macro { name: String::new(), mode: "once".into(), count: 2, steps: vec![] }
    }
}
impl Macro {
    pub fn valid(&self) -> bool {
        !self.name.is_empty() && self.steps.len() <= 1000 && self.steps.iter().all(|s| (1..255).contains(&s.k) && (0..=60000).contains(&s.d))
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct ShareFile {
    pub format: String,
    pub profile: Option<Profile>,
    #[serde(deserialize_with = "list")]
    pub macros: Vec<Macro>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct State {
    #[serde(deserialize_with = "list")]
    pub macros: Vec<Macro>,
    #[serde(deserialize_with = "list")]
    pub profiles: Vec<Profile>,
    #[serde(deserialize_with = "index")]
    pub active: usize,
    /// O perfil mudou e ainda nao foi confirmado no mouse.
    pub pending: bool,
    pub auto_switch: bool,
    pub low_alert: bool,
    pub tray_hint_shown: bool,
    /// Inicio da calibragem da bateria (0 = desligada).
    pub cal_start: i64,
    /// Configuracao encontrada na primeira conexao.
    #[serde(deserialize_with = "lenient")]
    pub original: String,
}
impl Default for State {
    fn default() -> Self {
        State { macros: vec![], profiles: vec![], active: 0, pending: false, auto_switch: true, low_alert: true, tray_hint_shown: false, cal_start: 0, original: String::new() }
    }
}

#[derive(Clone, Copy)]
pub struct Sample {
    pub t: DateTime<Local>,
    pub pct: i32,
    pub charging: bool,
}

const EPOCH: i64 = 621_355_968_000_000_000;
/// Contagem de 100 ns desde o ano 1, a mesma da versao 2.
pub fn ticks(t: DateTime<Utc>) -> i64 {
    t.timestamp_micros() * 10 + EPOCH
}
fn from_ticks(t: i64) -> Option<DateTime<Local>> {
    DateTime::from_timestamp_micros((t - EPOCH) / 10).map(|x| x.with_timezone(&Local))
}

/// Portatil: os dados ficam ao lado do programa quando a pasta permite gravacao.
pub fn dir() -> &'static PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let d = std::env::current_exe().ok().and_then(|p| Some(p.parent()?.join("dados"))).unwrap_or_else(|| "dados".into());
        let probe = d.join(".teste");
        if fs::create_dir_all(&d).and_then(|()| fs::write(&probe, "")).is_ok() {
            let _ = fs::remove_file(probe);
            return d;
        }
        let d = PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("M800Control");
        let _ = fs::create_dir_all(&d);
        d
    })
}
fn append(file: &str, line: &str) {
    if let Ok(mut f) = fs::OpenOptions::new().append(true).create(true).open(dir().join(file)) {
        let _ = f.write_all(line.as_bytes());
    }
}
pub fn log_error(m: &str) {
    append("erros.log", &format!("{} {m}\r\n\r\n", Local::now().format("%d/%m/%Y %H:%M:%S")));
}

pub fn parse_state(json: &str) -> Option<State> {
    let mut s: State = serde_json::from_str(json.trim_start_matches('\u{feff}')).ok()?;
    fix_state(&mut s);
    Some(s)
}
fn fix_state(s: &mut State) {
    if s.profiles.is_empty() {
        s.profiles.push(Profile::default());
    }
    for p in &mut s.profiles {
        if p.buttons.len() == 3 && p.buttons.iter().any(|x| x != "default") {
            s.pending = true; // agora vai para o mouse
        }
        p.buttons = actions::fix_map(&p.buttons);
    }
    s.macros.retain(Macro::valid);
    if s.active >= s.profiles.len() {
        s.active = 0;
    }
}
pub fn load() -> State {
    ["perfis.json", "perfis.bak"].iter().find_map(|f| parse_state(&fs::read_to_string(dir().join(f)).ok()?)).unwrap_or_else(|| {
        let mut s = State::default();
        fix_state(&mut s);
        s
    })
}
pub fn save(s: &State) {
    let (t, f, b) = (dir().join("perfis.tmp"), dir().join("perfis.json"), dir().join("perfis.bak"));
    let Ok(json) = serde_json::to_string(s) else { return };
    if fs::write(&t, json).is_err() {
        return;
    }
    if f.exists() {
        let w = |p: &PathBuf| wide(&p.to_string_lossy());
        // SAFETY: caminhos terminados em zero, vivos durante a chamada.
        unsafe { windows_sys::Win32::Storage::FileSystem::ReplaceFileW(w(&f).as_ptr(), w(&t).as_ptr(), w(&b).as_ptr(), 0, std::ptr::null(), std::ptr::null()) };
    } else {
        let _ = fs::rename(t, f);
    }
}

fn line(s: &Sample) -> String {
    format!("{};{};{}\r\n", ticks(s.t.to_utc()), s.pct, s.charging as u8)
}
pub fn load_battery() -> Vec<Sample> {
    let Ok(txt) = fs::read_to_string(dir().join("bateria.csv")) else { return vec![] };
    let mut l: Vec<Sample> = txt
        .lines()
        .filter_map(|x| {
            let [t, p, c] = x.split(';').collect::<Vec<_>>()[..] else { return None };
            let pct = p.parse().ok().filter(|p| (1..=100).contains(p))?;
            Some(Sample { t: from_ticks(t.parse().ok()?)?, pct, charging: c == "1" })
        })
        .collect();
    let n = l.len();
    let limit = Local::now() - TimeDelta::days(7);
    l.retain(|x| x.t >= limit);
    if l.len() < n {
        let _ = fs::write(dir().join("bateria.csv"), l.iter().map(line).collect::<String>());
    }
    l
}
pub fn add_battery(s: &Sample) {
    append("bateria.csv", &line(s));
}

/// Calibragem: `seg` = trecho sem interrupcao; `u` e `i` = horas somadas em uso e ocioso.
#[derive(Clone, Copy, Default)]
pub struct CalPoint {
    pub t: i64,
    pub seg: i32,
    pub pct: i32,
    pub u: f64,
    pub i: f64,
}
pub mod calib {
    use super::*;
    const FILE: &str = "calibragem.csv";
    pub fn load() -> Vec<CalPoint> {
        let txt = fs::read_to_string(dir().join(FILE)).unwrap_or_default();
        txt.lines()
            .filter_map(|x| {
                let [t, seg, pct, u, i] = x.split(';').collect::<Vec<_>>()[..] else { return None };
                Some(CalPoint { t: t.parse().ok()?, seg: seg.parse().ok()?, pct: pct.parse().ok()?, u: u.parse().ok()?, i: i.parse().ok()? })
            })
            .collect()
    }
    pub fn add(x: &CalPoint) {
        append(FILE, &format!("{};{};{};{:.5};{:.5}\r\n", x.t, x.seg, x.pct, x.u, x.i));
    }
    pub fn clear() {
        let _ = fs::remove_file(dir().join(FILE));
    }
    /// Queda brusca so vale se a leitura seguinte confirmar.
    pub fn suspect(cur: i32, p: i32, last: &mut i32) -> bool {
        let bad = cur > 0 && p < cur - 10 && (p - *last).abs() > 2;
        *last = p;
        bad
    }
    fn segments(l: &[CalPoint]) -> impl Iterator<Item = &[CalPoint]> {
        l.chunk_by(|a, b| a.seg == b.seg)
    }
    /// Quanto a bateria caiu, somando os trechos.
    pub fn drop(l: &[CalPoint]) -> i32 {
        segments(l).map(|g| (g[0].pct - g[g.len() - 1].pct).max(0)).sum()
    }
    /// 0 = ainda medindo, 1 = resultado inicial, 2 = resultado firme.
    pub fn level(l: &[CalPoint]) -> i32 {
        let Some(z) = l.last() else { return 0 };
        let d = drop(l);
        if z.u >= 5.0 && z.i >= 5.0 && d >= 30 {
            2
        } else if z.u >= 1.0 && z.i >= 1.0 && d >= 5 {
            1
        } else {
            0
        }
    }
    /// Percentual gasto por hora (em uso, ocioso), por minimos quadrados dentro de cada trecho.
    pub fn fit(l: &[CalPoint]) -> Option<(f64, f64)> {
        let (mut uu, mut ii, mut ui, mut up, mut ip) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for g in segments(l) {
            let mean = |f: fn(&CalPoint) -> f64| g.iter().map(f).sum::<f64>() / g.len() as f64;
            let (mu, mi, mp) = (mean(|x| x.u), mean(|x| x.i), mean(|x| x.pct.into()));
            for x in g {
                let (u, i, p) = (x.u - mu, x.i - mi, mp - f64::from(x.pct));
                uu += u * u;
                ii += i * i;
                ui += u * i;
                up += u * p;
                ip += i * p;
            }
        }
        let det = uu * ii - ui * ui;
        if uu <= 0.0 || ii <= 0.0 || det < 1e-3 * uu * ii {
            return None;
        }
        let (mut a, mut b) = ((up * ii - ip * ui) / det, (ip * uu - up * ui) / det);
        if b < 0.0 {
            (a, b) = (up / uu, 0.0);
        } else if a < 0.0 {
            (a, b) = (0.0, ip / ii);
        }
        (a > 0.0).then_some((a, b))
    }
}
