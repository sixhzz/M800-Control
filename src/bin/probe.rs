//! Diagnostico pela linha de comando. Sem argumentos, so le o mouse.
use m800::device::{find, hex, unhex, Config, Device};

type R<T> = Result<T, String>;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    if let Err(m) = run(&a) {
        println!("{m}");
        std::process::exit(2);
    }
}
fn run(a: &[String]) -> R<()> {
    let has = |x: &str| a.iter().any(|y| y == x);
    let l = find();
    println!("canais: {}", l.len());
    let path = l.first().ok_or("mouse não encontrado")?;
    let trace: Option<Box<dyn Fn(&[u8; 64]) + Send>> = if has("--trace") { Some(Box::new(|r| println!("  rx {}", hex(r)))) } else { None };
    let mut d = Device::open(path, Box::new(|_, _| {}), trace)?;
    std::thread::sleep(std::time::Duration::from_millis(100));
    let arg = || a.get(1).and_then(|x| unhex(x)).ok_or("faltou o valor em hexadecimal");
    match a.first().map(String::as_str) {
        Some("--hex") => println!("{}", d.read_config()?.hex()),
        Some("--getkeys") => println!("{}", hex(&d.read_keys()?)),
        Some("--info") => println!("{}", d.read_info()?.map_or("sem resposta".into(), |r| hex(&r))),
        Some("--setkeys") => {
            let k: [u8; 36] = arg()?.try_into().map_err(|_| "são 36 bytes")?;
            println!("botoes gravados: {}", d.write_keys(&k)? == k);
        }
        Some("--restore") => {
            let c = Config(arg()?.try_into().map_err(|_| "são 96 bytes")?);
            for t in 0.. {
                match d.write_config(&c) {
                    Err(m) if t == 4 => return Err(m),
                    Err(_) => {}
                    Ok(_) => break,
                }
            }
        }
        Some("--write") => return write_test(&mut d),
        _ => {
            println!("{}", d.ask_battery()?.map_or("bateria sem resposta".into(), |(p, c)| format!("bateria {p}% carregando={c}")));
            let c = d.read_config()?;
            for s in 0..6 {
                println!("  nivel {}: {} dpi={} cor={}", s + 1, if c.enabled(s) { "ON " } else { "off" }, c.dpi(s), hex(&c.color(s)));
            }
            println!("  taxa={} altura={} linha={} sync={} profundo={} clique={}ms sono={}s", c.rate(), c.lift_high(), c.angle_snap(), c.motion_sync(), c.deep_sleep(), c.debounce(), c.sleep_seconds());
        }
    }
    Ok(())
}

/// Altera cada ajuste, confere relendo e devolve o original.
fn write_test(d: &mut Device) -> R<()> {
    let orig = d.read_config()?;
    let mut bad = 0;
    let tests: [(&str, fn(&mut Config)); 11] = [
        ("DPI nivel 6", |c| c.set_dpi(5, if c.dpi(5) == 3250 { 3300 } else { 3250 })),
        ("DPI nivel 4 (atravessa blocos)", |c| c.set_dpi(3, if c.dpi(3) == 2750 { 2800 } else { 2750 })),
        ("ligar/desligar nivel 6", |c| c.set_enabled(5, !c.enabled(5))),
        ("cor nivel 6", |c| c.set_color(5, [0x12, 0x80, 0xF0])),
        ("taxa", |c| c.set_rate(if c.rate() == 2 { 3 } else { 2 })),
        ("altura", |c| c.set_lift_high(!c.lift_high())),
        ("angulo", |c| c.set_angle_snap(!c.angle_snap())),
        ("motion sync", |c| c.set_motion_sync(!c.motion_sync())),
        ("sono profundo", |c| c.set_deep_sleep(!c.deep_sleep())),
        ("debounce", |c| c.set_debounce(if c.debounce() == 4 { 6 } else { 4 })),
        ("tempo de sono", |c| c.set_sleep_seconds(if c.sleep_seconds() == 300 { 600 } else { 300 })),
    ];
    for (name, change) in tests {
        let mut w = orig.clone();
        change(&mut w);
        match d.write_config(&w) {
            Ok(_) => println!("OK    {name}"),
            Err(e) => {
                bad += 1;
                println!("FALHA {name}: {e}");
            }
        }
    }
    println!("original restaurado: {}", d.write_config(&orig)? == orig);
    if bad == 0 { Ok(()) } else { Err(format!("falhas: {bad}")) }
}
