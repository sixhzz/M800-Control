//! O nucleo do programa: perfis, botoes, bateria, macros e troca automatica. Funciona com a janela fechada.
use crate::actions::{self, encode_map, has_left, tab_of, Map};
use crate::device::{wide, Config};
use crate::input::{self, Capture, Raw, RawEvent};
use crate::link::{Ev, Link};
use crate::store::{self, calib, CalPoint, Macro, Profile, Sample, ShareFile, State, Step};
use crate::{tray, Msg};
use chrono::{Local, TimeDelta, Utc};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TESTE: bool = cfg!(feature = "teste");
/// Anota a cada minuto; ocioso depois de 30 s sem mexer.
const CAL_STEP: u64 = if TESTE { 3 } else { 60 };
const CAL_IDLE: u64 = if TESTE { 3 } else { 30 };
const SAVING: &str = "Salvando no mouse…";
pub const NO_DOUBLE: &str = "Nenhum clique duplo suspeito.";
pub const TEST_NAMES: [&str; 5] = ["Esquerdo", "Direito", "Meio", "Trás", "Frente"];
const NOTIFY_TEXT: &str = "Ele fica ao lado do relógio. Para encerrar, clique com o botão direito no ícone.";

#[derive(Default)]
pub struct Test {
    pub clicks: [u32; 5],
    pub down: [bool; 5],
    last: [Option<Instant>; 5],
    pub doubles: u32,
    pub note: String,
    moves: u32,
    span: Option<(Instant, Instant)>,
    pub hz: i32,
    pub peak: i32,
}
struct Cal {
    points: Vec<CalPoint>,
    seen: bool,
    broken: bool,
    last: Instant,
    active: Option<Instant>,
    next: Option<Instant>,
}
pub struct CalView {
    pub on: bool,
    pub note: String,
    pub usage: (String, String),
    pub idle: (String, String),
}

pub struct Engine {
    pub st: State,
    pub bat: Vec<Sample>,
    pub cfg: Option<Config>,
    pub online: bool,
    pub wired: bool,
    pub pct: i32,
    pub raw_pct: i32,
    pub charging: bool,
    low_read: i32,
    alerted: i32,
    pub status: String,
    pub page: usize,
    pub visible: bool,
    pub sel: usize,
    pub tab: usize,
    pub note: Option<&'static str>,
    /// Muda quando o que esta na tela deixa de valer (troca de perfil, recusa).
    pub epoch: u64,
    pub mac: usize,
    pub rec: Option<Vec<Step>>,
    rec_at: Instant,
    pub test: Test,
    listening: bool,
    cal: Cal,
    pub cal_u: f64,
    pub cal_i: f64,
    save_at: Option<Instant>,
    next_tick: Instant,
    last_fg: Option<String>,
    fg_seen: u32,
    last_target: Option<usize>,
    link: Option<Link>,
    repaint: Box<dyn Fn() + Send>,
}

fn round(v: f64) -> i64 {
    v.round_ties_even() as i64
}
fn hours(h: f64) -> String {
    if h < 1.0 { format!("{} min", (h * 60.0).floor()) } else { format!("{} h {:02} min", h.floor(), (h % 1.0 * 60.0).floor()) }
}
fn per_hour(r: f64) -> String {
    if r < 0.05 { "menos de 0,1% por hora".into() } else { format!("{r:.1}% por hora").replace('.', ",") }
}
fn full(r: f64) -> String {
    let h = 100.0 / r;
    if r < 0.05 {
        "Carga cheia: mais de 80 dias".into()
    } else if h < 48.0 {
        format!("Carga cheia: cerca de {} horas", round(h))
    } else {
        format!("Carga cheia: cerca de {} dias", round(h / 24.0))
    }
}
fn lasts(pace: &str, h: f64) -> String {
    if h < 48.0 { format!("{pace}, dura mais umas {} horas.", round(h).max(1)) } else { format!("{pace}, dura mais uns {} dias.", round(h / 24.0)) }
}
fn free_name(base: &str, sep: &str, first: i32, taken: impl Fn(&str) -> bool) -> String {
    (first..).map(|k| format!("{base}{sep}{k}")).find(|n| !taken(n)).unwrap_or_default()
}

impl Engine {
    pub fn new(repaint: Box<dyn Fn() + Send>) -> Engine {
        let st = store::load();
        let points = if st.cal_start != 0 { calib::load() } else { vec![] };
        let z = points.last().copied().unwrap_or_default();
        let now = Instant::now();
        let mut e = Engine {
            cfg: st.profiles[st.active].config(),
            bat: store::load_battery(),
            st,
            online: false,
            wired: false,
            pct: 0,
            raw_pct: 0,
            charging: false,
            low_read: 0,
            alerted: 101,
            status: "Procurando o mouse".into(),
            page: 0,
            visible: false,
            sel: 2,
            tab: 0,
            note: None,
            epoch: 0,
            mac: 0,
            rec: None,
            rec_at: now,
            test: Test { note: NO_DOUBLE.into(), ..Default::default() },
            listening: false,
            cal: Cal { points, seen: false, broken: true, last: now, active: None, next: None },
            cal_u: z.u,
            cal_i: z.i,
            save_at: None,
            next_tick: now + Duration::from_secs(1),
            last_fg: None,
            fg_seen: 0,
            last_target: None,
            link: None,
            repaint,
        };
        e.refresh();
        e
    }
    /// Sem mouse nem ganchos, para testes.
    pub fn offline() -> Engine {
        Engine::new(Box::new(|| {}))
    }
    pub fn connect(&mut self, tx: Sender<Msg>) {
        self.link = Some(Link::start(tx));
        self.hook();
        self.show_tray();
    }

    pub fn cur(&self) -> &Profile {
        &self.st.profiles[self.st.active]
    }
    fn cur_mut(&mut self) -> &mut Profile {
        &mut self.st.profiles[self.st.active]
    }
    pub fn save(&self) {
        store::save(&self.st);
    }
    pub fn say(&mut self, m: impl Into<String>) {
        self.status = m.into();
    }
    fn hook(&self) {
        input::set_buttons(&self.cur().buttons, &self.st.macros);
    }
    fn refresh(&mut self) {
        self.epoch += 1;
        self.tab = tab_of(&self.cur().buttons[self.sel]);
    }
    fn show_tray(&self) {
        tray::update(tray::Info { pct: self.pct, charging: self.charging, profiles: self.st.profiles.iter().map(|p| p.name.clone()).collect(), active: self.st.active });
    }
    fn arm(&mut self) {
        self.st.pending = true;
        self.save_at = Some(Instant::now() + Duration::from_millis(450));
    }
    fn push(&mut self) {
        self.save_at = None;
        self.save();
        if let (Some(c), Some(l)) = (&self.cfg, &self.link) {
            l.request(c, encode_map(&self.cur().buttons));
        }
    }

    // ------------------------------------------------------------ mouse
    pub fn on_link(&mut self, e: Ev) {
        match e {
            Ev::Connected(c, keys, wired) => self.on_connected(c, &keys, wired),
            Ev::Disconnected => {
                self.online = false;
                self.say("Mouse não encontrado. Ligue o receptor USB ou o cabo.");
            }
            Ev::Asleep => {
                self.online = false;
                self.say("Mouse em repouso. Mexa nele para acordar.");
            }
            Ev::Battery(p, ch) => self.on_battery(p, ch),
            Ev::Saved(c, k) => {
                if self.save_at.is_none() && c.hex() == self.cur().raw && k[..21] == encode_map(&self.cur().buttons) {
                    self.st.pending = false;
                    self.save();
                    self.say("Salvo no mouse");
                }
            }
            Ev::Failed(m) => {
                self.st.pending = false;
                self.save();
                self.say(m);
            }
        }
    }
    pub fn on_connected(&mut self, c: Config, keys: &[u8], wired: bool) {
        self.wired = wired;
        if self.st.original.is_empty() {
            self.st.original = c.hex();
        }
        if self.st.pending {
            let want = self.cur().config().unwrap_or_else(|| c.clone());
            self.cur_mut().raw = want.hex();
            self.cfg = Some(want);
            self.push();
        } else {
            let raw = c.hex();
            let p = self.cur_mut();
            p.raw = raw;
            p.buttons = actions::merge(&p.buttons, keys);
            self.cfg = Some(c.clone());
            self.hook();
        }
        for p in &mut self.st.profiles {
            if p.config().is_none() {
                p.raw = c.hex();
            }
        }
        self.save();
        self.online = true;
        self.say(" ");
        self.refresh();
    }
    pub fn edit(&mut self, change: impl FnOnce(&mut Config)) {
        let Some(mut n) = self.cfg.clone().filter(|_| self.online) else { return };
        change(&mut n);
        if n.problem().is_some() {
            self.epoch += 1;
            return self.say("Deixe pelo menos um nível de DPI ligado.");
        }
        if self.cfg.as_ref() == Some(&n) {
            return;
        }
        self.cur_mut().raw = n.hex();
        self.cfg = Some(n);
        self.say(SAVING);
        self.arm();
    }
    pub fn switch(&mut self, i: usize) {
        if i >= self.st.profiles.len() {
            return;
        }
        self.st.active = i;
        if let Some(c) = self.cur().config() {
            self.cfg = Some(c);
            if self.online {
                self.say(SAVING);
            }
            self.arm();
        }
        self.save();
        self.hook();
        self.refresh();
        self.show_tray();
    }

    // ------------------------------------------------------------ botoes
    pub fn select(&mut self, b: usize) {
        self.sel = b;
        self.note = None;
        self.tab = tab_of(&self.cur().buttons[b]);
    }
    pub fn set_button(&mut self, b: usize, id: &str) {
        if self.cur().buttons[b] == id {
            return;
        }
        let mut n = self.cur().buttons.clone();
        n[b] = id.into();
        if actions::encode(b, id).is_none() {
            return self.say("O mouse não aceita essa tecla.");
        }
        if !has_left(&n) {
            self.note = Some("Escolha antes outro botão para ser o clique esquerdo. O mouse não pode ficar sem ele.");
            return self.say("Troca não feita: faltaria o clique esquerdo");
        }
        let device = encode_map(&n) != encode_map(&self.cur().buttons);
        self.cur_mut().buttons = n;
        self.note = None;
        self.hook();
        self.tab = tab_of(id);
        if device {
            self.say(if self.online { SAVING } else { "Será gravado quando o mouse conectar" });
            self.arm();
        } else {
            self.say("Função do botão salva");
        }
        self.save();
    }
    pub fn restore(&mut self) {
        let Some(o) = Config::parse(&self.st.original) else { return };
        let same = self.cfg.as_ref() == Some(&o);
        self.edit(|c| *c = o);
        let b = actions::new_map();
        if same && self.online && encode_map(&b) != encode_map(&self.cur().buttons) {
            self.say(SAVING);
            self.arm();
        }
        self.cur_mut().buttons = b;
        self.save();
        self.hook();
        self.refresh();
    }

    // ------------------------------------------------------------ perfis
    fn profile_taken(&self, n: &str) -> bool {
        self.st.profiles.iter().any(|p| p.name == n)
    }
    pub fn profile_new(&mut self) {
        let name = free_name("Perfil", " ", 2, |n| self.profile_taken(n));
        let p = Profile { name, apps: vec![], ..self.cur().clone() };
        self.st.profiles.push(p);
        self.switch(self.st.profiles.len() - 1);
    }
    pub fn profile_del(&mut self) {
        if self.st.active > 0 {
            self.st.profiles.remove(self.st.active);
            self.switch(0);
        }
    }
    pub fn profile_rename(&mut self, n: &str) {
        let n = n.trim();
        if !n.is_empty() && n != self.cur().name {
            self.cur_mut().name = n.into();
            self.save();
            self.show_tray();
            self.say("Perfil renomeado");
        }
        self.epoch += 1;
    }
    pub fn app_add(&mut self, exe: &str) {
        if self.st.active == 0 {
            return;
        }
        for p in &mut self.st.profiles {
            p.apps.retain(|x| x.to_lowercase() != exe.to_lowercase());
        }
        self.cur_mut().apps.push(exe.into());
        self.save();
    }
    pub fn app_del(&mut self, exe: &str) {
        self.cur_mut().apps.retain(|x| x != exe);
        self.save();
    }
    pub fn set_auto(&mut self, on: bool) {
        self.st.auto_switch = on;
        self.last_target = None;
        self.save();
    }
    fn watch_foreground(&mut self) {
        if !self.st.auto_switch || self.st.profiles.iter().all(|p| p.apps.is_empty()) {
            return;
        }
        let Some(f) = input::foreground() else { return };
        if self.last_fg.as_ref() != Some(&f) {
            self.last_fg = Some(f);
            self.fg_seen = 0;
            return;
        }
        self.fg_seen += 1;
        if self.fg_seen != 2 {
            return; // so troca depois de 2 s estavel no mesmo programa
        }
        let f = f.to_lowercase();
        let t = self.st.profiles.iter().position(|p| p.apps.iter().any(|a| a.to_lowercase() == f)).unwrap_or(0);
        if self.last_target == Some(t) {
            return; // respeita a escolha manual ate mudar de programa
        }
        self.last_target = Some(t);
        if t != self.st.active {
            self.switch(t);
        }
    }

    pub fn export(&self) -> String {
        let p = self.cur().clone();
        let macros = self.st.macros.iter().filter(|m| p.buttons.contains(&format!("macro:{}", m.name))).cloned().collect();
        serde_json::to_string(&ShareFile { format: "M800Control".into(), profile: Some(p), macros }).unwrap_or_default()
    }
    pub fn import(&mut self, json: &str) -> Result<(), &'static str> {
        let bad = "Este arquivo não é um perfil válido.";
        let f: ShareFile = serde_json::from_str(json.trim_start_matches('\u{feff}')).map_err(|_| bad)?;
        let mut p = f.profile.filter(|p| f.format == "M800Control" && p.config().is_some()).ok_or(bad)?;
        let mut ids: Map = actions::fix_map(&p.buttons);
        p.apps.clear();
        let mut names = vec![];
        for mut m in f.macros.into_iter().filter(Macro::valid) {
            let old = m.name.clone();
            let taken = |n: &str| self.st.macros.iter().any(|x| x.name == n);
            if taken(&old) {
                m.name = free_name(&old, " ", 2, taken);
            }
            names.push((format!("macro:{old}"), format!("macro:{}", m.name)));
            self.st.macros.push(m);
        }
        for id in &mut ids {
            if id.starts_with("run:") {
                *id = "default".into(); // arquivo de terceiros nao escolhe programa para abrir
            } else if id.starts_with("macro:") {
                *id = names.iter().find(|n| n.0 == *id).map_or("default".into(), |n| n.1.clone());
            }
        }
        p.buttons = if has_left(&ids) { ids } else { actions::new_map() };
        if p.name.is_empty() {
            p.name = "Importado".into();
        }
        if self.profile_taken(&p.name) {
            p.name = free_name(&p.name, " ", 2, |n| self.profile_taken(n));
        }
        self.st.profiles.push(p);
        self.switch(self.st.profiles.len() - 1);
        Ok(())
    }

    // ------------------------------------------------------------ bateria
    pub fn on_battery(&mut self, p: i32, ch: bool) {
        if calib::suspect(self.pct, p, &mut self.low_read) {
            return;
        }
        let raw_changed = p != self.raw_pct;
        self.raw_pct = p;
        // sem carga, subida pequena e so a tensao se recuperando: mantem o menor valor
        let hold = self.pct > 0 && !ch && !self.charging && !self.wired && p > self.pct && p - self.pct < 15;
        let shown = if hold { self.pct } else { p };
        let changed = shown != self.pct || ch != self.charging || raw_changed;
        (self.pct, self.charging) = (shown, ch);
        if changed || self.bat.last().is_none_or(|b| Local::now() - b.t > TimeDelta::minutes(10)) {
            let s = Sample { t: Local::now(), pct: p, charging: ch };
            self.bat.push(s);
            store::add_battery(&s);
        }
        if ch {
            self.alerted = 101;
        } else if self.st.low_alert && (shown <= 20 && self.alerted > 20 || shown <= 10 && self.alerted > 10) {
            self.alerted = if shown <= 10 { 10 } else { 20 };
            tray::balloon(&format!("Bateria do mouse em {shown}%"), "Ligue o cabo quando puder.", true);
        }
        self.show_tray();
    }
    pub fn side_state(&self) -> &'static str {
        match (self.online, self.charging, self.wired) {
            (false, ..) => "Sem conexão",
            (_, true, _) => "Carregando",
            (.., true) => "Conectado por cabo",
            _ => "Conectado sem fio",
        }
    }
    pub fn battery_text(&self) -> String {
        if self.pct == 0 {
            return "Aguardando leitura do mouse.".into();
        }
        let mut s = if self.charging { "Carregando agora.".into() } else { self.estimate() };
        if self.raw_pct > self.pct {
            s += &format!(" O mouse informou {}%, mas sem ter sido carregado.", self.raw_pct);
        }
        if self.online && self.wired {
            s += "\nNo cabo, a porcentagem pode ficar desatualizada. Para ver o valor atual enquanto carrega, ligue o receptor no PC e use o modo 2.4G.";
        }
        s
    }
    fn estimate(&self) -> String {
        if let Some((u, i)) = calib::fit(&self.cal.points).filter(|_| calib::level(&self.cal.points) > 0) {
            let r = (u * self.cal_u + i * self.cal_i) / (self.cal_u + self.cal_i);
            if r > 0.0 {
                return lasts("No seu ritmo", f64::from(self.pct) / r);
            }
        }
        let Some(b) = self.bat.last() else { return String::new() };
        let mut i = self.bat.len() - 1;
        while i > 0 && !self.bat[i - 1].charging && self.bat[i - 1].pct >= self.bat[i].pct {
            i -= 1;
        }
        let a = self.bat[i];
        let (h, d) = ((b.t - a.t).num_milliseconds() as f64 / 3_600_000.0, a.pct - b.pct);
        if d < 3 || h < 1.0 {
            return "A previsão de duração aparece depois de algumas horas de uso.".into();
        }
        lasts("Nesse ritmo", f64::from(b.pct) * h / f64::from(d))
    }

    // ------------------------------------------------------------ calibragem
    /// Vale a pena confirmar antes de recomecar?
    pub fn cal_has_data(&self) -> bool {
        self.st.cal_start != 0 && self.cal_u + self.cal_i > 0.2
    }
    pub fn cal_restart(&mut self) {
        calib::clear();
        self.cal.points.clear();
        (self.cal_u, self.cal_i) = (0.0, 0.0);
        self.cal.broken = true;
        self.cal.next = None;
        self.st.cal_start = store::ticks(Utc::now());
        self.save();
        self.say("Calibragem iniciada");
    }
    fn cal_tick(&mut self) {
        let now = Instant::now();
        let el = now - self.cal.last;
        self.cal.last = now;
        if self.st.cal_start == 0 {
            return;
        }
        if el.as_secs() > 10 || !self.online || self.charging || self.wired || self.raw_pct == 0 {
            self.cal.broken = true; // PC dormindo, sem mouse ou carregando: nao conta
            return;
        }
        if std::mem::take(&mut self.cal.seen) {
            self.cal.active = Some(now);
        }
        if !self.listening {
            input::listen(tray::hidden(), Raw::On); // avisa do proximo movimento
        }
        let h = el.as_secs_f64() / 3600.0;
        if self.cal.active.is_some_and(|a| (now - a).as_secs() < CAL_IDLE) {
            self.cal_u += h;
        } else {
            self.cal_i += h;
        }
        if !self.cal.broken && self.cal.next.is_some_and(|n| now < n) {
            return;
        }
        let last = self.cal.points.last().map(|p| p.seg);
        let seg = last.map_or(0, |s| s + i32::from(self.cal.broken));
        self.cal.broken = false;
        self.cal.next = Some(now + Duration::from_secs(CAL_STEP));
        let p = CalPoint { t: store::ticks(Utc::now()), seg, pct: self.raw_pct, u: self.cal_u, i: self.cal_i };
        self.cal.points.push(p);
        calib::add(&p);
    }
    pub fn cal_view(&self) -> CalView {
        let (on, l) = (self.st.cal_start != 0, &self.cal.points);
        let fit = calib::fit(l);
        let lv = if fit.is_some() { calib::level(l) } else { 0 };
        let d = calib::drop(l);
        let show = |r: f64, h: f64| {
            if lv > 0 {
                (per_hour(r), format!("{}\nMedido: {}", full(r), hours(h)))
            } else {
                (if on { "Medindo" } else { "--" }.into(), format!("Medido: {}", hours(h)))
            }
        };
        let (u, i) = fit.unwrap_or_default();
        CalView {
            on,
            usage: show(u, self.cal_u),
            idle: show(i, self.cal_i),
            note: match (on, lv) {
                (false, _) => "Mede quanto a bateria gasta com o mouse em uso e parado. Para o melhor resultado, comece com a carga cheia.".into(),
                (_, 0) => format!("O primeiro resultado sai com 1 hora em uso, 1 hora ocioso e queda de 5%. Queda até agora: {d}%. Deixe o programa aberto ao lado do relógio."),
                (_, 1) => format!("Resultado inicial, ainda pode mudar. Fica firme com 5 horas em cada estado e queda de 30%. Queda até agora: {d}%."),
                _ => format!("Resultado firme, com queda de {d}% medida."),
            },
        }
    }

    // ------------------------------------------------------------ macros
    fn macros_changed(&self) {
        self.save();
        self.hook();
    }
    pub fn macro_new(&mut self) {
        self.stop_rec();
        let name = free_name("Macro", " ", 1, |n| self.st.macros.iter().any(|m| m.name == n));
        self.st.macros.push(Macro { name, ..Default::default() });
        self.mac = self.st.macros.len() - 1;
        self.epoch += 1;
        self.macros_changed();
    }
    fn rename_uses(&mut self, old: &str, new: &str) {
        for b in self.st.profiles.iter_mut().flat_map(|p| &mut p.buttons) {
            if *b == format!("macro:{old}") {
                *b = new.into();
            }
        }
    }
    pub fn macro_del(&mut self) {
        self.stop_rec();
        if self.mac < self.st.macros.len() {
            let m = self.st.macros.remove(self.mac);
            self.rename_uses(&m.name, "default");
            self.mac = 0;
            self.epoch += 1;
            self.macros_changed();
        }
    }
    pub fn macro_rename(&mut self, n: &str) {
        let n = n.trim();
        self.epoch += 1;
        let Some(old) = self.st.macros.get(self.mac).map(|m| m.name.clone()).filter(|o| o != n) else { return };
        if n.is_empty() {
            return self.say("A macro precisa de um nome");
        }
        if self.st.macros.iter().any(|m| m.name == n) {
            return self.say("Já existe uma macro com esse nome");
        }
        self.rename_uses(&old, &format!("macro:{n}"));
        self.st.macros[self.mac].name = n.into();
        self.macros_changed();
    }
    pub fn macro_edit(&mut self, f: impl FnOnce(&mut Macro)) {
        if let Some(m) = self.st.macros.get_mut(self.mac) {
            f(m);
            self.macros_changed();
        }
    }
    pub fn macro_same_delay(&mut self, v: Option<i32>) {
        match v.filter(|v| (0..=60000).contains(v)) {
            None => self.say("Use uma espera de 0 a 60000 ms."),
            Some(v) => {
                self.macro_edit(|m| m.steps.iter_mut().enumerate().for_each(|(i, s)| s.d = if i == 0 { 0 } else { v }));
                self.epoch += 1;
            }
        }
    }
    pub fn start_rec(&mut self) {
        if self.mac < self.st.macros.len() {
            self.rec = Some(vec![]);
            input::set_capture(Capture::Record);
        }
    }
    fn is_down(l: &[Step], k: i32) -> bool {
        l.iter().rev().find(|x| x.k == k).is_some_and(|x| !x.u)
    }
    pub fn rec_add(&mut self, k: i32, up: bool) {
        let ms = self.rec_at.elapsed().as_millis().min(60000) as i32;
        let Some(l) = self.rec.as_mut().filter(|l| k > 0 && l.len() < 990) else { return };
        if up && !Self::is_down(l, k) {
            if k != 44 {
                return;
            }
            l.push(Step { k, u: false, d: if l.is_empty() { 0 } else { ms } }); // Print Screen pode avisar so ao soltar
        }
        l.push(Step { k, u: up, d: if l.is_empty() { 0 } else { ms } });
        self.rec_at = Instant::now();
    }
    pub fn stop_rec(&mut self) {
        let Some(mut l) = self.rec.take() else { return };
        input::set_capture(Capture::Off);
        let mut keys: Vec<i32> = vec![];
        l.iter().for_each(|x| if !keys.contains(&x.k) { keys.push(x.k) });
        for k in keys {
            if Self::is_down(&l, k) {
                l.push(Step { k, u: true, d: 10 });
            }
        }
        if !l.is_empty() {
            self.macro_edit(|m| m.steps = l);
            self.say("Macro salva");
        }
        self.epoch += 1;
    }
    pub fn rec_hint(&self) -> String {
        match &self.rec {
            None => "Clique em Gravar e digite a sequência. As esperas entre as teclas também são gravadas.".into(),
            Some(l) if l.is_empty() => "Gravando. Digite as teclas ou clique nesta área com o mouse.".into(),
            Some(l) => {
                let d: Vec<String> = l.iter().filter(|x| !x.u).map(|x| actions::key_name(x.k)).collect();
                format!("Gravando: {}", d[d.len().saturating_sub(14)..].join("  "))
            }
        }
    }

    // ------------------------------------------------------------ tela de teste
    pub fn go(&mut self, page: usize) {
        self.page = page;
        if page != 2 {
            self.stop_rec();
        }
        self.update_listening();
    }
    pub fn set_visible(&mut self, v: bool) {
        self.visible = v;
        if !v {
            self.stop_rec();
            input::set_capture(Capture::Off);
        }
        self.update_listening();
    }
    /// Janela fechada no X: avisa uma vez que o programa continua aberto.
    pub fn hidden_by_user(&mut self) {
        self.set_visible(false);
        if !self.st.tray_hint_shown {
            self.st.tray_hint_shown = true;
            self.save();
            tray::balloon("M800 Control continua aberto", NOTIFY_TEXT, false);
        }
    }
    fn update_listening(&mut self) {
        let want = self.page == 5 && self.visible;
        if want != self.listening {
            self.listening = want;
            self.test.moves = 0;
            input::listen(tray::hidden(), if want { Raw::On } else { Raw::Off });
        }
    }
    pub fn on_raw(&mut self, r: &RawEvent, now: Instant) {
        if self.st.cal_start != 0 && !self.cal.seen && r.ours {
            self.cal.seen = true;
            if !self.listening {
                input::listen(tray::hidden(), Raw::Off); // um evento por segundo basta
            }
        }
        if !self.listening {
            return;
        }
        let t = &mut self.test;
        if r.moved {
            let a = if t.moves == 0 { now } else { t.span.map_or(now, |s| s.0) };
            t.span = Some((a, now));
            t.moves += 1;
        }
        if r.buttons == 0 {
            return;
        }
        for i in 0..5 {
            if r.buttons & 1 << (i * 2) != 0 {
                if let Some(ms) = t.last[i].map(|l| (now - l).as_millis()).filter(|ms| *ms < 60) {
                    t.doubles += 1;
                    t.note = format!("Possível clique duplo no botão {} ({ms} ms), {} no total. Aumente o tempo de resposta do clique em Sensor.", TEST_NAMES[i].to_lowercase(), t.doubles);
                }
                t.last[i] = Some(now);
                t.clicks[i] += 1;
                t.down[i] = true;
            }
            if r.buttons & 2 << (i * 2) != 0 {
                t.down[i] = false;
            }
        }
        (self.repaint)();
    }
    fn update_test(&mut self) {
        let t = &mut self.test;
        let sec = t.span.map_or(0.0, |s| (s.1 - s.0).as_secs_f64());
        t.hz = if t.moves > 20 && sec > 0.2 { round(f64::from(t.moves - 1) / sec) as i32 } else { 0 };
        t.moves = 0;
        t.peak = t.peak.max(t.hz);
    }
    pub fn test_reset(&mut self) {
        self.test = Test { note: NO_DOUBLE.into(), ..Default::default() };
    }

    // ------------------------------------------------------------ laco
    fn handle(&mut self, m: Msg) {
        match m {
            Msg::Link(e) => self.on_link(e),
            Msg::NextProfile => self.switch((self.st.active + 1) % self.st.profiles.len()),
            Msg::Key(k, up) => self.rec_add(k, up),
            Msg::Shortcut(id) => self.set_button(self.sel, &id),
            Msg::Switch(i) => self.switch(i),
            Msg::Shown => self.set_visible(true),
            Msg::Exit => {}
        }
    }
    fn tick(&mut self) {
        let now = Instant::now();
        if self.save_at.is_some_and(|t| now >= t) {
            self.push();
        }
        if now >= self.next_tick {
            self.next_tick = now + Duration::from_secs(1);
            self.cal_tick();
            if self.page == 5 && self.visible {
                self.update_test();
            }
            self.watch_foreground();
            if self.visible && self.page >= 4 {
                (self.repaint)();
            }
        }
    }
    /// Grava o que falta e solta o mouse.
    fn finish(&mut self) -> Option<Link> {
        if self.save_at.is_some() {
            self.push();
        }
        self.save();
        self.link.take()
    }
}

/// Encerra o programa inteiro, gravando antes o que estiver pendente.
pub fn exit(e: &Mutex<Engine>) -> ! {
    let l = e.lock().unwrap_or_else(|x| x.into_inner()).finish();
    tray::close();
    input::stop_hooks();
    if let Some(mut l) = l {
        l.stop();
    }
    std::process::exit(0)
}
pub fn run(e: Arc<Mutex<Engine>>, rx: Receiver<Msg>) {
    loop {
        let wait = {
            let g = e.lock().unwrap();
            let next = g.save_at.map_or(g.next_tick, |s| s.min(g.next_tick));
            next.saturating_duration_since(Instant::now())
        };
        let m = match rx.recv_timeout(wait.min(Duration::from_millis(200))) {
            Ok(Msg::Exit) | Err(RecvTimeoutError::Disconnected) => exit(&e),
            Ok(m) => Some(m),
            Err(RecvTimeoutError::Timeout) => None,
        };
        let mut g = e.lock().unwrap();
        let changed = m.is_some();
        if let Some(m) = m {
            g.handle(m);
        }
        g.tick();
        if changed && g.visible {
            (g.repaint)();
        }
    }
}

// ---------------------------------------------------------------- abrir com o Windows
pub mod autostart {
    use super::wide;
    use windows_sys::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows_sys::Win32::System::Registry::*;
    const KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "M800Control";
    fn value() -> String {
        format!("\"{}\" --bandeja", std::env::current_exe().unwrap_or_default().display())
    }
    pub fn get() -> bool {
        let (mut b, mut n) = ([0u16; 1024], 2048);
        // SAFETY: o tamanho informado e o do buffer.
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(NAME).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), b.as_mut_ptr().cast(), &mut n) };
        r == 0 && String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]) == value()
    }
    pub fn set(on: bool) -> bool {
        let v = wide(&value());
        // SAFETY: textos terminados em zero; o tamanho inclui o terminador.
        let r = unsafe {
            if on {
                RegSetKeyValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(NAME).as_ptr(), REG_SZ, v.as_ptr().cast(), v.len() as u32 * 2)
            } else {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(KEY).as_ptr(), wide(NAME).as_ptr())
            }
        };
        r == 0 || !on && r == ERROR_FILE_NOT_FOUND
    }
}
