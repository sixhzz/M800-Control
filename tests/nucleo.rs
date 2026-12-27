//! Testes sem mouse: botoes, macros, perfis, bateria e calibragem.
use m800::actions::*;
use m800::device::{hex, keys_problem, Config};
use m800::engine::{Engine, NO_DOUBLE};
use m800::input::{play, pointer, RawEvent};
use m800::store::{self, calib, CalPoint, Macro, Step};
use std::cell::RefCell;
use std::time::{Duration, Instant};

const FACTORY: &str = include_str!("config.txt");

#[test]
fn codigos_dos_botoes() {
    let code = |id| encode(2, id).map(|c| hex(&c));
    assert_eq!(code("keys:17,67").as_deref(), Some("200106"));
    assert_eq!(code("keys:91,16,83").as_deref(), Some("200A16"));
    for bad in ["keys:65,66", "keys:abc", "x", "fire:0,0"] {
        assert_eq!(code(bad), None, "{bad}");
    }
    for id in GROUPS.iter().flat_map(|g| g.1).filter(|i| !soft(i)) {
        for b in 0..COUNT {
            let c = encode(b, id).unwrap();
            assert_eq!(encode(b, &decode(b, c)), Some(c), "ida e volta de {id} no botao {b}");
        }
    }
    assert_eq!(hex(&encode_map(&new_map())), "100100100200100400100800101000130300150300");
    assert!(keys_problem(&[0; 36]).is_some(), "mouse sem clique esquerdo");
}

#[test]
fn macros_no_tempo_certo() {
    let s = |k, u, d| Step { k, u, d };
    let mut m = Macro { name: "t".into(), mode: "count".into(), count: 3, steps: vec![s(124, false, 0), s(124, true, 30)] };
    let run = |m: &Macro, held: u128, stop: u128| {
        let (t, log) = (Instant::now(), RefCell::new(vec![]));
        play(m, || t.elapsed().as_millis() < held, || t.elapsed().as_millis() > stop, |k, u| log.borrow_mut().push((k, u)));
        (t.elapsed().as_millis(), log.into_inner())
    };
    let (ms, keys) = run(&m, 0, 9999);
    assert!((85..200).contains(&ms), "{ms} ms");
    assert_eq!(keys, [(124, false), (124, true)].repeat(3));
    for (mode, held, stop) in [("hold", 200, 9999), ("toggle", 0, 200)] {
        m.mode = mode.into();
        let (ms, keys) = run(&m, held, stop);
        assert!((190..330).contains(&ms), "{mode}: {ms} ms");
        assert_eq!(keys.last(), Some(&(124, true)), "{mode} deixa a tecla solta");
    }
}

#[test]
fn calibragem_e_leituras_falsas() {
    let (mut l, mut u, mut i, mut b, mut r) = (vec![], 0.0, 0.0, 100.0, 7u32);
    for m in 0..5760 {
        let busy = m % 1440 < 480 && m % 60 < 40;
        *(if busy { &mut u } else { &mut i }) += 1.0 / 60.0;
        b -= if busy { 1.8 } else { 0.3 } / 60.0;
        if m == 3000 {
            b = 100.0;
        }
        r = r.wrapping_mul(1103515245).wrapping_add(12345);
        let noise = f64::from(r >> 16 & 0x7FFF) / 8192.0 - 2.0;
        l.push(CalPoint { t: 0, seg: (m >= 3000).into(), pct: (b + noise).round() as i32, u, i });
    }
    let (fu, fi) = calib::fit(&l).unwrap();
    assert!((fu - 1.8).abs() < 0.15 && (fi - 0.3).abs() < 0.05, "{fu} {fi}");
    assert_eq!(calib::level(&l), 2);
    assert!(calib::fit(&l[..5]).is_none() && calib::level(&l[..300]) < 2);
    let mut last = 0;
    let got: Vec<bool> = [(0, 42), (42, 3), (42, 45), (45, 3)].iter().map(|x| calib::suspect(x.0, x.1, &mut last)).collect();
    assert_eq!(got, [false, true, false, true]);
    last = 0;
    let got: Vec<bool> = [(80, 40), (80, 39), (39, 38), (20, 42)].iter().map(|x| calib::suspect(x.0, x.1, &mut last)).collect();
    assert_eq!(got, [true, false, false, false]);
}

/// Muda os ajustes do ponteiro do Windows por um instante e devolve os originais.
#[test]
fn ponteiro_do_windows() {
    let get = || (pointer::speed(), pointer::lines(), pointer::double_click(), pointer::accel());
    let old = get();
    pointer::set_speed(if old.0 == 10 { 11 } else { 10 });
    pointer::set_lines(if old.1 == 3 { 4 } else { 3 });
    pointer::set_double_click(if old.2 == 500 { 520 } else { 500 });
    pointer::set_accel(!old.3);
    let new = get();
    pointer::set_speed(old.0);
    pointer::set_lines(old.1);
    pointer::set_double_click(old.2);
    pointer::set_accel(old.3);
    assert!(new.0 != old.0 && new.1 != old.1 && new.2 != old.2 && new.3 != old.3, "{old:?} {new:?}");
    assert_eq!(get(), old);
}

/// Um so teste para tudo que usa a pasta de dados.
#[test]
fn nucleo() {
    let _ = std::fs::remove_dir_all(std::env::current_exe().unwrap().parent().unwrap().join("dados"));
    let factory = Config::parse(FACTORY.trim()).unwrap();
    let keys = [encode_map(&new_map()).to_vec(), vec![0; 15]].concat();
    let mut e = Engine::offline();

    // troca feita antes de conectar nao se perde
    e.set_button(6, "none");
    e.on_connected(factory.clone(), &keys, false);
    assert_eq!(e.cur().buttons[6], "none");
    assert!(e.st.pending);
    e.set_button(6, "default");
    e.st.pending = false;
    // troca feita por outro programa e lida, e a macro fica
    e.set_button(3, "macro:x");
    e.st.pending = false;
    let mut other = keys.clone();
    other[6..9].copy_from_slice(&[0x20, 1, 6]);
    e.on_connected(factory.clone(), &other, false);
    assert_eq!((e.cur().buttons[2].as_str(), e.cur().buttons[3].as_str()), ("keys:17,67", "macro:x"));
    // nunca fica sem clique esquerdo
    e.set_button(0, "none");
    assert_eq!(e.cur().buttons[0], "default");
    assert!(e.note.is_some());
    // nem sem nivel de DPI
    let c = e.cfg.clone();
    e.edit(|c| (0..6).for_each(|s| c.set_enabled(s, false)));
    assert_eq!(e.cfg, c);
    e.edit(|c| c.set_dpi(5, 6400));
    assert_eq!(e.cur().config().unwrap().dpi(5), 6400);

    // grava Ctrl+C e solta o Ctrl sozinho
    e.macro_new();
    e.start_rec();
    e.rec_add(162, false);
    std::thread::sleep(Duration::from_millis(50));
    e.rec_add(67, false);
    e.rec_add(67, true);
    e.rec_add(65, true); // soltar sem ter pressionado nao conta
    e.stop_rec();
    let s = e.st.macros[0].steps.clone();
    assert_eq!(s.iter().map(|x| (x.k, x.u)).collect::<Vec<_>>(), [(162, false), (67, false), (67, true), (162, true)]);
    assert!((45..300).contains(&s[1].d));
    e.macro_same_delay(Some(30));
    assert_eq!(e.st.macros[0].steps.iter().map(|x| x.d).collect::<Vec<_>>(), [0, 30, 30, 30]);
    e.macro_same_delay(Some(70000));
    assert_eq!(e.st.macros[0].steps[1].d, 30);

    // renomear, exportar e importar
    e.set_button(4, "macro:Macro 1");
    e.set_button(3, r"run:C:\x.exe");
    e.macro_rename("Combo");
    assert_eq!(e.cur().buttons[4], "macro:Combo");
    let (raw, json) = (e.cur().raw.clone(), e.export());
    e.import(&json).unwrap();
    assert_eq!((e.st.profiles.len(), e.st.macros.len(), e.cur().raw.clone()), (2, 2, raw));
    assert_eq!((e.cur().buttons[3].as_str(), e.cur().buttons[4].as_str()), ("default", "macro:Combo 2"));
    for bad in ["{}", "lixo", r#"{"Format":"M800Control","Profile":{"Raw":"00"}}"#] {
        assert!(e.import(bad).is_err());
    }
    let disk = store::load();
    assert_eq!((disk.profiles.len(), disk.macros.len()), (2, 2));
    // apagar a macro devolve o botao
    e.mac = 1;
    e.macro_del();
    assert_eq!(e.cur().buttons[4], "default");
    // um programa so pertence a um perfil, e o principal nao pode ser apagado
    e.app_add("jogo");
    e.profile_new();
    assert!(e.cur().apps.is_empty());
    e.app_add("JOGO");
    assert!(e.st.profiles[1].apps.is_empty());
    e.profile_del();
    e.profile_del();
    assert_eq!((e.st.profiles.len(), e.st.active), (2, 0));

    // bateria: leitura falsa, tensao se recuperando, carga e cabo
    let mut read = |p, ch| {
        e.on_battery(p, ch);
        (e.pct, e.raw_pct)
    };
    assert_eq!(read(50, false), (50, 50));
    assert_eq!(read(3, false), (50, 50));
    assert_eq!(read(54, false), (50, 54));
    assert_eq!(read(60, true), (60, 60));
    let has = |e: &Engine| e.battery_text().contains("No cabo");
    assert!(!has(&e), "sem fio carregando nao mostra o aviso do cabo");
    e.on_connected(factory, &keys, true);
    assert!(has(&e) && e.side_state() == "Carregando");
    let saved = store::load_battery();
    assert_eq!(saved.iter().map(|s| s.pct).collect::<Vec<_>>(), [50, 54, 60]);

    // tela de teste: taxa e clique duplo
    e.set_visible(true);
    e.go(5);
    let t = Instant::now();
    let ev = |buttons, moved| RawEvent { buttons, moved, ours: true };
    e.on_raw(&ev(1, false), t);
    e.on_raw(&ev(2, false), t + Duration::from_millis(10));
    assert_eq!(e.test.note, NO_DOUBLE);
    e.on_raw(&ev(1, false), t + Duration::from_millis(30));
    assert!(e.test.clicks[0] == 2 && e.test.doubles == 1 && e.test.down[0]);
    e.test_reset();
    assert_eq!(e.test.note, NO_DOUBLE);
}
