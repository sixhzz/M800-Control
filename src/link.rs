//! Mantem o mouse conectado em segundo plano e grava sempre o pedido mais recente.
use crate::device::{find, Config, Device};
use crate::Msg;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

pub enum Ev {
    /// configuracao, botoes, por cabo
    Connected(Config, [u8; 36], bool),
    Disconnected,
    Asleep,
    Battery(i32, bool),
    Saved(Config, [u8; 36]),
    Failed(String),
}

#[derive(Default)]
struct Wish {
    job: Option<(u64, Config, [u8; 21])>,
    seq: u64,
    wake: bool,
    stop: bool,
}
type Shared = Arc<(Mutex<Wish>, Condvar)>;
pub struct Link {
    s: Shared,
    thread: Option<JoinHandle<()>>,
}
impl Link {
    pub fn start(tx: Sender<Msg>) -> Link {
        let s = Shared::default();
        let t = s.clone();
        Link { s, thread: Some(std::thread::spawn(move || run(&t, &tx))) }
    }
    fn poke(&self, f: impl FnOnce(&mut Wish)) {
        let mut w = self.s.0.lock().unwrap();
        f(&mut w);
        w.wake = true;
        self.s.1.notify_all();
    }
    pub fn request(&self, c: &Config, keys: [u8; 21]) {
        self.poke(|w| {
            w.seq += 1;
            w.job = Some((w.seq, c.clone(), keys));
        });
    }
    /// Espera a gravacao em andamento, no maximo 4 s.
    pub fn stop(&mut self) {
        self.poke(|w| w.stop = true);
        let end = Instant::now() + Duration::from_secs(4);
        while self.thread.as_ref().is_some_and(|t| !t.is_finished()) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

struct Conn {
    dev: Device,
    /// Mapa de botoes atual; None = ainda nao lido.
    keys: Option<[u8; 36]>,
}

fn run(s: &Shared, tx: &Sender<Msg>) {
    let post = |e| {
        let _ = tx.send(Msg::Link(e));
    };
    let (mut conn, mut told, mut fails): (Option<Conn>, bool, u32) = (None, false, 0);
    let now = Instant::now();
    let (mut next_bat, mut next_find) = (now, now);
    loop {
        let r = step(s, tx, &mut conn, &mut told, &mut fails, &mut next_bat, &mut next_find);
        let wait = match r {
            Ok(true) => continue, // chegou pedido mais novo durante a gravacao
            Ok(false) => 1000,
            Err(m) => {
                match &mut conn {
                    Some(c) if c.dev.is_open() && c.keys.is_none() => {
                        if !told {
                            told = true;
                            post(Ev::Asleep);
                        }
                    }
                    None => {}
                    Some(c) => {
                        fails += 1;
                        if fails >= 4 {
                            fails = 0;
                            s.0.lock().unwrap().job = None;
                            c.keys = None; // rele o estado real
                            post(Ev::Failed(m));
                        }
                    }
                }
                1500
            }
        };
        let w = s.0.lock().unwrap();
        let wait = Duration::from_millis(if conn.is_none() { 2000 } else { wait });
        let mut w = s.1.wait_timeout_while(w, wait, |w| !w.wake).unwrap().0;
        w.wake = false;
        if w.stop && w.job.is_none() || w.stop && conn.is_none() {
            return;
        }
        if w.stop {
            w.wake = true; // grava o pedido final antes de sair
        }
    }
}

/// Uma volta do laco. Ok(true) = repetir ja.
fn step(s: &Shared, tx: &Sender<Msg>, conn: &mut Option<Conn>, told: &mut bool, fails: &mut u32, next_bat: &mut Instant, next_find: &mut Instant) -> Result<bool, String> {
    let post = |e| {
        let _ = tx.send(Msg::Link(e));
    };
    if conn.as_ref().is_some_and(|c| !c.dev.is_open()) {
        *conn = None;
        post(Ev::Disconnected);
    }
    if Instant::now() >= *next_find || conn.is_none() {
        *next_find = Instant::now() + Duration::from_secs(10);
        match find().first() {
            Some(p) if conn.as_ref().is_none_or(|c| c.dev.path != *p) => {
                *conn = None;
                *told = false;
                let t = tx.clone();
                let dev = Device::open(p, Box::new(move |p, c| drop(t.send(Msg::Link(Ev::Battery(p, c))))), None)?;
                *conn = Some(Conn { dev, keys: None });
                *next_bat = Instant::now();
                std::thread::sleep(Duration::from_millis(150));
            }
            None if !*told => {
                *told = true;
                post(Ev::Disconnected);
            }
            _ => {}
        }
    }
    let Some(c) = conn else { return Ok(false) };
    let mut keys = match c.keys {
        Some(k) => k,
        None => {
            let (cfg, k) = (c.dev.read_config()?, c.dev.read_keys()?);
            c.keys = Some(k);
            *told = false;
            post(Ev::Connected(cfg, k, c.dev.wired()));
            // da tempo de o programa mandar o que ficou pendente
            std::thread::sleep(Duration::from_millis(30));
            k
        }
    };
    let job = s.0.lock().unwrap().job.clone();
    if let Some((id, cfg, want)) = job {
        let got = c.dev.write_config(&cfg)?;
        if keys[..21] != want {
            let mut full = keys;
            full[..21].copy_from_slice(&want); // o resto do mapa fica como esta
            keys = c.dev.write_keys(&full)?;
            c.keys = Some(keys);
        }
        *fails = 0;
        let mut w = s.0.lock().unwrap();
        if w.job.as_ref().is_some_and(|j| j.0 != id) {
            return Ok(true);
        }
        w.job = None;
        drop(w);
        post(Ev::Saved(got, keys));
    }
    if Instant::now() >= *next_bat {
        let ok = c.dev.ask_battery()?.is_some(); // a resposta chega pelo evento de bateria
        *next_bat = Instant::now() + Duration::from_secs(if ok { 60 } else { 1 });
    }
    Ok(false)
}
