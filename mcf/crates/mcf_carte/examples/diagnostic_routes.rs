//! Diagnostic des hauteurs de routes sur une vraie carte (mesures brutes) :
//! - marche entre la chaussée d'un tronçon et le carrefour plat où il arrive ;
//! - écart entre la chaussée et le terrain final juste au bord de l'emprise (route enterrée ou perchée) ;
//! - écart entre la chaussée et le relief sculpté (ce que l'utilisateur a dessiné).
//!
//! `cargo run -p mcf_carte --release --example diagnostic_routes -- <dossier de carte>`

use mcf_carte::Carte;

fn quantiles(mut v: Vec<f64>) -> String {
    if v.is_empty() {
        return "aucune mesure".into();
    }
    v.sort_by(f64::total_cmp);
    let q = |f: f64| v[((v.len() - 1) as f64 * f).round() as usize];
    format!(
        "n={} médiane {:.2} · p90 {:.2} · p99 {:.2} · max {:.2} m",
        v.len(),
        q(0.5),
        q(0.9),
        q(0.99),
        q(1.0)
    )
}

fn main() {
    let dossier = std::env::args().nth(1).expect("dossier de carte attendu");
    let mut carte = Carte::ouvrir(std::path::Path::new(&dossier)).expect("carte");
    let profils = carte.manifeste.profils;
    let relief = carte.relief.clone();
    let reseau = carte.reseau.clone();
    let d = carte.derive();
    let mut marches = Vec::new();
    let mut pires_marches = Vec::new();
    let mut bord = Vec::new();
    let mut pires_bords = Vec::new();
    let mut sculpte = Vec::new();
    for (id, g) in &d.geo.troncons {
        let (Some(long), Some(t)) = (d.altitudes.troncons.get(id), reseau.troncons.get(id)) else {
            continue;
        };
        // 1. Marches aux carrefours (seulement si le carrefour a un polygone : sinon rien de plat n'est dessiné).
        for (noeud, abscisse) in [(t.de, g.recul_debut), (t.vers, g.longueur - g.recul_fin)] {
            let Some(n) = d.geo.noeuds.get(&noeud) else {
                continue;
            };
            if n.carrefour.chaussee.is_empty() {
                continue;
            }
            let Some(&h) = d.altitudes.noeuds.get(&noeud) else {
                continue;
            };
            let m = (long.altitude(abscisse) - h).abs();
            marches.push(m);
            pires_marches.push((m, n.position));
        }
        // 2. Bord de l'emprise et 3. relief sculpté, tous les 2 m le long de l'axe rogné.
        let demi = profils.get(g.classe).emprise_m() * 0.5;
        let abs = g.abscisses_rognees();
        for (i, p) in g.axe_rogne.iter().enumerate() {
            let route = long.altitude(abs[i]);
            sculpte.push((route - relief.hauteur(*p)).abs());
            let (a, b) = if i + 1 < g.axe_rogne.len() {
                (*p, g.axe_rogne[i + 1])
            } else if i > 0 {
                (g.axe_rogne[i - 1], *p)
            } else {
                continue;
            };
            let l = mcf_geo::distance(a, b).max(1e-9);
            let n = [-(b[1] - a[1]) / l, (b[0] - a[0]) / l];
            for s in [-1.0, 1.0] {
                let q = [p[0] + n[0] * demi * s, p[1] + n[1] * demi * s];
                let e = d.terrain.hauteur(q) - (route + 0.10);
                bord.push(e.abs());
                pires_bords.push((e, q));
            }
        }
    }
    println!("tronçons {} · nœuds {}", d.geo.troncons.len(), d.geo.noeuds.len());
    println!("1. marche chaussée ↔ carrefour : {}", quantiles(marches));
    pires_marches.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (m, p) in pires_marches.iter().take(5) {
        println!("   {m:.2} m en ({:.0} ; {:.0})", p[0], p[1]);
    }
    println!(
        "2. terrain final au bord de l'emprise − chaussée : {}",
        quantiles(bord)
    );
    pires_bords.sort_by(|a, b| b.0.abs().total_cmp(&a.0.abs()));
    for (e, p) in pires_bords.iter().take(5) {
        println!("   {e:+.2} m en ({:.0} ; {:.0})", p[0], p[1]);
    }
    println!("3. chaussée − relief sculpté sous l'axe : {}", quantiles(sculpte));
    let raides: Vec<f64> = d
        .altitudes
        .troncons
        .values()
        .flat_map(|p| p.trop_raide.iter().map(|[a, b]| b - a))
        .collect();
    println!(
        "4. portions plus raides que leur classe : {} pour {:.1} km",
        raides.len(),
        raides.iter().sum::<f64>() / 1000.0
    );
    println!("résolution du relief : {} m", relief.resolution);
}
