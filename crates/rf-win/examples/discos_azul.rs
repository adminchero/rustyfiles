//! Explorador Azul: mover entre discos de verdad (discos virtuales de la maquina de GitHub), con archivos falsos.
//!
//!     discos_azul <caso> <carpeta de origen> <disco de destino> [archivo del disco virtual]
//!
//! La regla que se comprueba siempre: cada archivo sigue en su sitio, o esta completo en el destino. Nunca falta ni queda a medias.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rf_win::fastcopy::{Verify, set_journal_dir, transfer};
use rf_win::fileops::{NoRoom, Tracker, Transfer};

fn contenido(i: usize, largo: usize) -> Vec<u8> {
    (0..largo).map(|k| ((k * 31 + i * 7) % 251) as u8).collect()
}

/// 40 archivos pequeños y `grandes` de 10 MB, con tildes, uno en una ruta de mas de 260 letras.
fn preparar(origen: &Path, grandes: usize) -> Vec<(PathBuf, Vec<u8>)> {
    let _ = std::fs::remove_dir_all(origen);
    let lista = lista(grandes);
    for (r, c) in &lista {
        std::fs::create_dir_all(origen.join(r).parent().unwrap()).unwrap();
        std::fs::write(origen.join(r), c).unwrap();
    }
    lista
}

fn lista(grandes: usize) -> Vec<(PathBuf, Vec<u8>)> {
    let mut hondo = PathBuf::from("Año");
    for k in 0..6 {
        hondo.push(format!("carpeta larga con tildes áéíóú número {k} xxxxxxxxxxxxxxx"));
    }
    let mut lista = vec![(hondo.join("muy hondo ñ.txt"), contenido(999, 5000))];
    for i in 0..40 {
        lista.push((PathBuf::from(format!("Año/canción {i}.txt")), contenido(i, 3000 + i)));
    }
    for i in 0..grandes {
        lista.push((PathBuf::from(format!("Año/vídeo {i}.bin")), contenido(100 + i, 10 << 20)));
    }
    lista
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (caso, origen, disco) = (a[1].as_str(), PathBuf::from(&a[2]), PathBuf::from(&a[3]));
    set_journal_dir(std::env::temp_dir().join("rf-diario-azul"));
    let destino = disco.join("destino");
    // despues de un caso cortado: solo mirar, sin preparar nada
    if caso == "solo-revisar" {
        let lista = lista(6);
        revisar(caso, &origen, &destino, &lista);
        return;
    }
    let _ = std::fs::remove_dir_all(&destino);
    std::fs::create_dir_all(&destino).unwrap();
    let lista = preparar(&origen, 6);

    let cancelar = Arc::new(AtomicBool::new(false));
    let mut t = Tracker::new(Box::new(|_, _, _| {}), cancelar.clone());
    t.set_verify(Verify::Full);
    let respuesta = caso.to_string();
    t.no_room = Some(Box::new(move |_, falta, libre| {
        println!("aviso de espacio: hacen falta {falta} y hay {libre}");
        if respuesta == "lleno-seguir" { NoRoom::Anyway } else { NoRoom::Cancel }
    }));
    let lento = matches!(caso, "cancelar" | "desenchufar");
    if lento {
        t.limit.store(12 << 20, Ordering::Relaxed);
    }
    // un archivo abierto por otro programa, que no se deja borrar
    let abierto = (caso == "en-uso").then(|| {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(1).open(origen.join("Año/canción 3.txt")).unwrap()
    });
    if lento {
        let (c, desenchufar, vhd) = (cancelar.clone(), caso == "desenchufar", a.get(4).cloned());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(1500));
            if desenchufar {
                let guion = std::env::temp_dir().join("quitar.txt");
                std::fs::write(&guion, format!("select vdisk file=\"{}\"\r\ndetach vdisk\r\n", vhd.unwrap())).unwrap();
                let r = std::process::Command::new("diskpart").arg("/s").arg(&guion).output().unwrap();
                println!("disco quitado a la mitad: {}", r.status);
            } else {
                c.store(true, Ordering::Relaxed);
                println!("cancelado a la mitad");
            }
        });
    }
    let r = transfer(Transfer::Move, &[origen.join("Año")], &destino, Arc::new(t));
    println!("respuesta: {r:?}");
    drop(abierto);
    revisar(caso, &origen, &destino, &lista);
}

fn revisar(caso: &str, origen: &Path, destino: &Path, lista: &[(PathBuf, Vec<u8>)]) {
    let (mut quedan, mut llegaron, mut mal) = (0, 0, 0);
    for (r, c) in lista {
        let o = std::fs::read(origen.join(r)).ok();
        let d = std::fs::read(destino.join(r)).ok();
        let (o_bien, d_bien) = (o.as_ref() == Some(c), d.as_ref() == Some(c));
        quedan += o_bien as usize;
        llegaron += d_bien as usize;
        if !o_bien && !d_bien {
            println!("PERDIDO {}", r.display());
            mal += 1;
        }
        if d.is_some() && !d_bien {
            println!("A MEDIAS en el destino: {}", r.display());
            mal += 1;
        }
    }
    println!("{caso}: {} archivos, {quedan} siguen en el origen, {llegaron} completos en el destino", lista.len());
    let n = lista.len();
    let bien = mal == 0
        && match caso {
            "mover" => quedan == 0 && llegaron == n,
            "en-uso" => quedan == 1 && llegaron == n,
            _ => quedan == n,
        };
    println!("{}", if bien { "BIEN" } else { "MAL" });
    std::process::exit(!bien as i32);
}
