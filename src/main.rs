#![windows_subsystem = "windows"]
//! M800 Control: configura o mouse Delux M800 Ultra.
use m800::device::wide;
use m800::engine::{self, Engine};
use m800::{input, store, tray, ui};
use std::ptr::null;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW};

fn main() {
    // SAFETY: nomes terminados em zero; os dois objetos ficam abertos ate o fim do processo.
    let (show, first) = unsafe {
        CreateMutexW(null(), 1, wide("M800Control.Unico").as_ptr());
        let first = GetLastError() != ERROR_ALREADY_EXISTS;
        (CreateEventW(null(), 0, 0, wide(tray::SHOW_EVENT).as_ptr()), first)
    };
    if !first {
        return tray::signal_other();
    }
    std::panic::set_hook(Box::new(|p| store::log_error(&p.to_string())));
    let args: Vec<String> = std::env::args().collect();
    let mut shots = args.iter().position(|a| a == "--capturas").and_then(|i| args.get(i + 1)).map(Into::into);

    let (tx, rx) = channel();
    let e = Arc::new(Mutex::new(Engine::new(Box::new(ui::repaint))));
    tray::start(e.clone(), tx.clone(), show as isize);
    input::start_hooks(tx.clone());
    e.lock().unwrap().connect(tx);
    let core = e.clone();
    std::thread::spawn(move || engine::run(core, rx));

    if args.iter().any(|a| a == "--bandeja") {
        tray::wait_open();
    }
    loop {
        if let Err(x) = ui::run(e.clone(), shots.take()) {
            store::log_error(&format!("janela: {x}"));
            tray::balloon("Não foi possível abrir a janela", "Atualize o driver de vídeo. O programa continua funcionando ao lado do relógio.", true);
        }
        tray::wait_open(); // a janela so existe enquanto esta aberta
    }
}
