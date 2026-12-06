//! E-24, étape 0 : mesure seule du relief en tuiles, **aucun changement de format** (`mcf/docs/relief-pages.md`).
//!
//! Phases séparées, dans l'ordre de `Carte::ouvrir` (lecture des tuiles par leur nom, pas de listage) :
//! - listage : `read_dir` du dossier `relief/` (pour information, `Carte::ouvrir` ne liste pas) ;
//! - métadonnées : `symlink_metadata` + `metadata` de chaque tuile (comme `lire_borne`) ;
//! - lecture : `fs::read` de chaque tuile (ouverture, analyse par l'antivirus, octets) ;
//! - décodage : PNG 16 bits → altitudes `f32` (mêmes contrôles et même conversion que `decoder_tuile`).
//!
//! Puis la même lecture et le même décodage sur 8 fils (`std::thread::scope`), pour l'étape 1.
//!
//! ```text
//! cargo run -p mcf_carte --example mesure_relief -- <dossier de carte> [--passages N] [--copie <dossier>] [--ouvrir]
//! ```
//! - sans `--copie` : N passages sur la carte elle-même (le 1er peut être à froid, les suivants sont à chaud) ;
//! - `--copie <dossier>` : chaque mesure lit une copie neuve de `relief/` faite dans `<dossier>` (vide ou absent,
//!   hors de la carte), puis supprime cette copie. Fichiers neufs : le cache de l'antivirus ne les connaît pas, mais
//!   le cache de fichiers de Windows les garde. Résultat = **borne basse** du temps à froid (§ 8 de la spec) ;
//! - `--ouvrir` : ajoute `Carte::ouvrir` complet sur la carte (N fois), pour comparer au total des phases.
//!
//! La carte est lue, jamais écrite.

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use mcf_carte::Manifeste;
use mcf_carte::io::{FICHIER_MANIFESTE, MAX_MANIFESTE, MAX_TUILE};

const FILS: usize = 8;

struct Grille {
    tx: usize,
    tz: usize,
    /// Échantillons par côté de tuile (bords partagés compris).
    n: usize,
    nx: usize,
    nz: usize,
    a: f64,
    b: f64,
}

impl Grille {
    fn depuis(m: &Manifeste) -> Self {
        let (tx, tz) = m.tuiles();
        let (nx, nz) = m.echantillons();
        Grille {
            tx,
            tz,
            n: (f64::from(m.tuile_m) / m.resolution_relief_m).round() as usize + 1,
            nx,
            nz,
            a: m.altitude_min_m,
            b: m.altitude_max_m,
        }
    }

    fn noms(&self) -> Vec<(usize, usize, String)> {
        let mut v = Vec::with_capacity(self.tx * self.tz);
        for z in 0..self.tz {
            for x in 0..self.tx {
                v.push((x, z, format!("t_{x:03}_{z:03}.png")));
            }
        }
        v
    }
}

#[derive(Default, Clone, Copy)]
struct Temps {
    listage: Duration,
    meta: Duration,
    lecture: Duration,
    decodage: Duration,
    octets: u64,
    fichiers: usize,
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn lire(chemin: &Path) -> Vec<u8> {
    let o = fs::read(chemin).unwrap_or_else(|e| panic!("{} : {e}", chemin.display()));
    assert!(o.len() as u64 <= MAX_TUILE, "{} : trop gros", chemin.display());
    o
}

fn meta(chemin: &Path) {
    let l = fs::symlink_metadata(chemin).unwrap_or_else(|e| panic!("{} : {e}", chemin.display()));
    assert!(!l.file_type().is_symlink(), "{} : lien", chemin.display());
    let m = fs::metadata(chemin).unwrap_or_else(|e| panic!("{} : {e}", chemin.display()));
    assert!(
        m.is_file() && m.len() <= MAX_TUILE,
        "{} : refusé",
        chemin.display()
    );
}

/// Comme `decoder_tuile` (privée dans `io.rs`) : contrôles avant les pixels, puis conversion en altitudes.
fn decoder(octets: &[u8], g: &Grille, h: &mut [f32], tx: usize, tz: usize) {
    let n = g.n;
    let mut dec = png::Decoder::new(Cursor::new(octets));
    dec.set_limits(png::Limits {
        bytes: n * n * 2 + 1024,
    });
    let mut lecteur = dec.read_info().expect("en-tête PNG");
    let info = lecteur.info();
    assert!(
        info.width as usize == n
            && info.height as usize == n
            && info.color_type == png::ColorType::Grayscale
            && info.bit_depth == png::BitDepth::Sixteen,
        "tuile attendue : {n}×{n}, niveaux de gris 16 bits"
    );
    let mut tampon = vec![0u8; n * n * 2];
    lecteur.next_frame(&mut tampon).expect("pixels PNG");
    let (x0, z0) = (tx * (n - 1), tz * (n - 1));
    for dz in 0..n {
        for dx in 0..n {
            let (ix, iz) = (x0 + dx, z0 + dz);
            if ix < g.nx && iz < g.nz {
                let k = (dz * n + dx) * 2;
                let code = u16::from_be_bytes([tampon[k], tampon[k + 1]]);
                h[iz * g.nx + ix] = (g.a + f64::from(code) / 65535.0 * (g.b - g.a)) as f32;
            }
        }
    }
}

fn lister(relief: &Path) -> (Duration, usize) {
    let t = Instant::now();
    let n = fs::read_dir(relief).expect("dossier relief").count();
    (t.elapsed(), n)
}

/// Un fil : listage, puis métadonnées, puis lecture, puis décodage, chaque phase sur toutes les tuiles.
fn mesurer_un_fil(relief: &Path, g: &Grille) -> Temps {
    let noms = g.noms();
    let (listage, fichiers) = lister(relief);
    let t = Instant::now();
    for (_, _, nom) in &noms {
        meta(&relief.join(nom));
    }
    let t_meta = t.elapsed();
    let t = Instant::now();
    let octets: Vec<Vec<u8>> = noms.iter().map(|(_, _, nom)| lire(&relief.join(nom))).collect();
    let t_lecture = t.elapsed();
    let mut h = vec![0f32; g.nx * g.nz];
    let t = Instant::now();
    for ((x, z, _), o) in noms.iter().zip(&octets) {
        decoder(o, g, &mut h, *x, *z);
    }
    let t_dec = t.elapsed();
    std::hint::black_box(&h);
    Temps {
        listage,
        meta: t_meta,
        lecture: t_lecture,
        decodage: t_dec,
        octets: octets.iter().map(|o| o.len() as u64).sum(),
        fichiers,
    }
}

/// 8 fils : métadonnées + lecture ensemble (comme `lire_borne`), puis décodage, par rangées de tuiles.
fn mesurer_fils(relief: &Path, g: &Grille) -> Temps {
    let noms = g.noms();
    let (listage, fichiers) = lister(relief);
    let par_fil = noms.len().div_ceil(FILS);
    let t = Instant::now();
    let octets: Vec<Vec<u8>> = std::thread::scope(|s| {
        let fils: Vec<_> = noms
            .chunks(par_fil)
            .map(|lot| {
                s.spawn(move || {
                    lot.iter()
                        .map(|(_, _, nom)| {
                            let c = relief.join(nom);
                            meta(&c);
                            lire(&c)
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        fils.into_iter()
            .flat_map(|f| f.join().expect("fil de lecture"))
            .collect()
    });
    let t_lecture = t.elapsed();
    // Décodage : chaque fil écrit sa propre grille (pas de verrou), assez pour mesurer le coût.
    let t = Instant::now();
    std::thread::scope(|s| {
        for (lot, lot_o) in noms.chunks(par_fil).zip(octets.chunks(par_fil)) {
            s.spawn(move || {
                let mut h = vec![0f32; g.nx * g.nz];
                for ((x, z, _), o) in lot.iter().zip(lot_o) {
                    decoder(o, g, &mut h, *x, *z);
                }
                std::hint::black_box(&h);
            });
        }
    });
    let t_dec = t.elapsed();
    Temps {
        listage,
        meta: Duration::ZERO,
        lecture: t_lecture,
        decodage: t_dec,
        octets: octets.iter().map(|o| o.len() as u64).sum(),
        fichiers,
    }
}

fn copier(relief: &Path, cible: &Path) -> Duration {
    fs::create_dir_all(cible).expect("dossier de copie");
    let t = Instant::now();
    for e in fs::read_dir(relief).expect("dossier relief") {
        let e = e.expect("entrée");
        if e.file_type().expect("type").is_file() {
            fs::copy(e.path(), cible.join(e.file_name())).expect("copie");
        }
    }
    t.elapsed()
}

fn afficher(etat: &str, mode: &str, t: &Temps) {
    let total = t.meta + t.lecture + t.decodage;
    println!(
        "| {etat} | {mode} | {} | {:.1} Mo | {:.0} | {:.0} | {:.0} | {:.0} | {:.0} |",
        t.fichiers,
        t.octets as f64 / 1e6,
        ms(t.listage),
        ms(t.meta),
        ms(t.lecture),
        ms(t.decodage),
        ms(total),
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let dossier = PathBuf::from(args.next().expect("dossier de carte attendu"));
    let (mut passages, mut copie, mut ouvrir) = (3usize, None::<PathBuf>, false);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--passages" => {
                passages = args.next().and_then(|v| v.parse().ok()).expect("--passages N");
            }
            "--copie" => copie = Some(PathBuf::from(args.next().expect("--copie <dossier>"))),
            "--ouvrir" => ouvrir = true,
            autre => panic!("option inconnue : {autre}"),
        }
    }
    let octets_m = fs::read(dossier.join(FICHIER_MANIFESTE)).expect("manifeste");
    assert!(octets_m.len() as u64 <= MAX_MANIFESTE, "manifeste trop gros");
    let m: Manifeste = serde_json::from_slice(&octets_m).expect("manifeste JSON");
    m.valider().expect("manifeste valide");
    let g = Grille::depuis(&m);
    let relief = dossier.join("relief");
    println!(
        "Carte : {} — {} × {} tuiles de {} × {} échantillons",
        dossier.display(),
        g.tx,
        g.tz,
        g.n,
        g.n
    );

    if let Some(racine) = &copie {
        let racine_abs =
            fs::canonicalize(racine.parent().unwrap_or(Path::new("."))).expect("parent de --copie");
        let carte_abs = fs::canonicalize(&dossier).expect("dossier de carte");
        assert!(
            !racine_abs.starts_with(&carte_abs),
            "--copie doit être hors de la carte"
        );
        if racine.exists() {
            assert!(
                fs::read_dir(racine).expect("--copie").next().is_none(),
                "--copie doit être vide ou absent"
            );
        }
    }

    println!();
    println!(
        "| état | mode | fichiers | volume | listage ms | métadonnées ms | lecture ms | décodage ms | total ms |"
    );
    println!("|---|---|---|---|---|---|---|---|---|");
    for p in 1..=passages {
        match &copie {
            None => {
                let etat = if p == 1 { "1er passage" } else { "chaud" };
                afficher(etat, "1 fil", &mesurer_un_fil(&relief, &g));
                afficher("chaud", "8 fils", &mesurer_fils(&relief, &g));
            }
            Some(racine) => {
                for (mode, fils) in [("1 fil", false), ("8 fils", true)] {
                    let cible = racine.join(format!("passage_{p}_{}", if fils { "8" } else { "1" }));
                    let t_copie = copier(&relief, &cible);
                    let t = if fils {
                        mesurer_fils(&cible, &g)
                    } else {
                        mesurer_un_fil(&cible, &g)
                    };
                    afficher(&format!("copie neuve (copie {:.0} ms)", ms(t_copie)), mode, &t);
                    fs::remove_dir_all(&cible).expect("suppression de la copie");
                }
            }
        }
    }
    if let Some(racine) = &copie {
        let _ = fs::remove_dir(racine);
    }

    if ouvrir {
        println!();
        for p in 1..=passages {
            let t = Instant::now();
            let carte = mcf_carte::Carte::ouvrir(&dossier).expect("Carte::ouvrir");
            println!("Carte::ouvrir complet, passage {p} : {:.0} ms", ms(t.elapsed()));
            std::hint::black_box(&carte);
        }
    }
}
