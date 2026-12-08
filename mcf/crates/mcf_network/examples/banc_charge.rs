//! Banc de charge réseau (test B **réduit**, voir `mcf/docs/bancs-essai.md`) : 1 serveur dédié et N bots
//! headless sur UDP. Chaque bot pilote un avatar (marche, course, arrêt) ; le serveur valide les entrées,
//! déplace les avatars et réplique leur position. Sans `--pertinence 1`, **chaque** avatar part vers **tous**
//! les clients (pire cas). Avec `--pertinence 1`, la pertinence par client du moteur
//! (`mcf_network::pertinence`, réglages par défaut) filtre et espace les envois selon la distance.
//!
//! Placement de départ : grille de 4 m autour de l'origine (place très chargée, défaut), ou
//! `--etalement <m>` : positions pseudo-aléatoires dans un carré de ce côté.
//!
//! Ce banc ne couvre pas tout le test B : pas de conduite, de bâtiment, de chat ni d'échange d'objet, pas de
//! réseau dégradé, une seule bibliothèque (`lightyear`). Il mesure le coût de base du serveur.
//!
//! Deux processus, sur la même machine, avec la **même** clé tirée au hasard (`paliers.sh` le fait seul) :
//! ```text
//! export MCF_BANC_CLE=$(od -An -tx1 -N32 /dev/urandom | tr -d ' \n')
//! cargo run -p mcf_network --example banc_charge --profile bench-release -- serveur --clients 32 --hz 30 --port 7777 [--pertinence 1] [--etalement 2000]
//! cargo run -p mcf_network --example banc_charge --profile bench-release -- bots --clients 32 --hz 30 --port 7777
//! ```
//! Le serveur attend les N clients, chauffe, mesure, écrit une ligne `RESULTAT` et s'arrête. Les bots
//! s'arrêtent quand leur durée maximale est atteinte et écrivent une ligne `BOTS`.
//!
//! Connexion par jetons (E-25), comme un vrai client. ⚠️ Le processus des bots tient aussi la clé du banc pour
//! émettre ses propres jetons (il joue le rôle de la passerelle) : banc local seulement.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use bevy::ecs::schedule::{Schedules, SingleThreadedExecutor};
use bevy::prelude::*;
use lightyear::connection::ConnectionSystems;
use lightyear::link::{Link, LinkSystems};
use lightyear::prelude::*;
use mcf_network::config::ConfigReseau;
use mcf_network::jeton::{DUREE_JETON_MAX_S, EmetteurJetons, lire_cle_hex};
use mcf_network::pertinence::{
    ObservateurPertinence, Palier, PertinencePlugin, PointPertinence, ReglagesPertinence, StatsPertinence,
};
use mcf_network::quantification::PositionReseau;
use mcf_network::session::{
    ParametresNetcode, ajouter_plugins_dedie, ajouter_plugins_invite, connecter_invite_udp_jeton,
    demarrer_serveur_udp_jetons, duree_tick,
};
use serde::{Deserialize, Serialize};

/// Début du processus : base des instants des journaux de déconnexion.
static DEBUT: OnceLock<Instant> = OnceLock::new();

fn secondes() -> f64 {
    DEBUT.get_or_init(Instant::now).elapsed().as_secs_f64()
}

/// En-têtes IPv4 (20 octets) + UDP (8 octets) par datagramme, non vus par `Link`.
const ENTETES_IP_UDP: u64 = 28;
const VITESSE_MARCHE: f32 = 1.4;
const VITESSE_COURSE: f32 = 5.0;
/// Demi-côté de la zone de jeu (m) : les avatars restent dans un carré de 2 km.
const DEMI_ZONE: f32 = 1000.0;

// ---------------------------------------------------------------------------------------------------------
// Protocole du banc
// ---------------------------------------------------------------------------------------------------------

/// Canal des entrées : séquencé non fiable (seule la plus récente compte).
struct CanalEntrees;

/// Identifiant réseau d'un avatar, attribué par le serveur.
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
struct IdAvatar(u32);

/// Position d'un avatar (m, repère du moteur : Y en haut).
#[derive(Component, Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
struct PositionBanc([f32; 3]);

/// Entrée d'un bot, envoyée à chaque tick : direction (-1, 0 ou 1 sur X et Z) et course.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
struct EntreeBanc {
    dir: [i8; 2],
    course: bool,
    seq: u32,
}

struct ProtocoleBanc;

impl Plugin for ProtocoleBanc {
    fn build(&self, app: &mut App) {
        app.add_channel::<CanalEntrees>(ChannelSettings {
            mode: ChannelMode::SequencedUnreliable,
            ..default()
        })
        .add_direction(NetworkDirection::ClientToServer);
        app.register_message::<EntreeBanc>()
            .add_direction(NetworkDirection::ClientToServer);
        app.component::<IdAvatar>().replicate();
        app.component::<PositionBanc>().replicate();
        app.component::<PositionReseau>().replicate();
    }
}

// ---------------------------------------------------------------------------------------------------------
// Arguments
// ---------------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Args {
    mode: String,
    clients: usize,
    hz: f64,
    port: u16,
    chauffe: f64,
    duree: f64,
    attente_max: f64,
    duree_max: f64,
    fils: usize,
    pertinence: bool,
    etalement: f32,
    quantification: bool,
    paliers: Option<Vec<Palier>>,
}

fn lire_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mode = it.next().ok_or("mode attendu : serveur | bots")?;
    if mode != "serveur" && mode != "bots" {
        return Err(format!("mode inconnu : {mode} (attendu : serveur | bots)"));
    }
    let mut a = Args {
        mode,
        clients: 32,
        hz: 30.0,
        port: 7777,
        chauffe: 5.0,
        duree: 30.0,
        attente_max: 60.0,
        duree_max: 120.0,
        fils: 12,
        pertinence: false,
        etalement: 0.0,
        quantification: false,
        paliers: None,
    };
    while let Some(cle) = it.next() {
        let val = it.next().ok_or_else(|| format!("valeur manquante après {cle}"))?;
        let nombre = |v: &str| {
            v.parse::<f64>()
                .map_err(|_| format!("{cle} : nombre attendu, reçu « {v} »"))
        };
        match cle.as_str() {
            "--clients" => a.clients = nombre(&val)? as usize,
            "--hz" => a.hz = nombre(&val)?,
            "--port" => a.port = nombre(&val)? as u16,
            "--chauffe" => a.chauffe = nombre(&val)?,
            "--duree" => a.duree = nombre(&val)?,
            "--attente-max" => a.attente_max = nombre(&val)?,
            "--duree-max" => a.duree_max = nombre(&val)?,
            "--fils" => a.fils = nombre(&val)? as usize,
            "--pertinence" => a.pertinence = nombre(&val)? != 0.0,
            "--etalement" => a.etalement = nombre(&val)? as f32,
            "--quantification" => a.quantification = nombre(&val)? != 0.0,
            // « rayon:période,… », ex. 32:1,96:6,250:12
            "--paliers" => {
                let mut v = Vec::new();
                for morceau in val.split(',') {
                    let (r, p) = morceau.split_once(':').ok_or_else(|| {
                        format!("--paliers : « rayon:période » attendu, reçu « {morceau} »")
                    })?;
                    v.push(Palier {
                        rayon: nombre(r)? as f32,
                        periode: nombre(p)? as u32,
                    });
                }
                a.paliers = Some(v);
            }
            _ => return Err(format!("option inconnue : {cle}")),
        }
    }
    // netcode : 256 clients au plus par serveur (lightyear_netcode::server::MAX_CLIENTS).
    if !(1..=256).contains(&a.clients) {
        return Err(format!("--clients : 1 à 256 (reçu {})", a.clients));
    }
    if !(1.0..=240.0).contains(&a.hz) {
        return Err(format!("--hz : 1 à 240 (reçu {})", a.hz));
    }
    if !(0.0..=2.0 * DEMI_ZONE).contains(&a.etalement) {
        return Err(format!(
            "--etalement : 0 à {} m (reçu {})",
            2.0 * DEMI_ZONE,
            a.etalement
        ));
    }
    a.fils = a.fils.clamp(1, a.clients);
    Ok(a)
}

/// Clé du banc, lue une fois dans `MCF_BANC_CLE` (64 chiffres hexadécimaux) : aucune clé dans le code.
static CLE_BANC: OnceLock<lightyear::netcode::Key> = OnceLock::new();

fn parametres() -> ParametresNetcode {
    ParametresNetcode {
        protocol_id: 0x4d43_465f_4241_4e43, // « MCF_BANC »
        cle: *CLE_BANC.get().expect("clé du banc lue au démarrage"),
    }
}

fn adresse(port: u16) -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

fn main() {
    let _ = secondes();
    let args = match lire_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("banc_charge : {e}");
            std::process::exit(2);
        }
    };
    let cle = std::env::var("MCF_BANC_CLE")
        .map_err(|e| e.to_string())
        .and_then(|t| lire_cle_hex(&t).map_err(|e| e.to_string()));
    match cle {
        Ok(cle) => {
            let _ = CLE_BANC.set(cle);
        }
        Err(e) => {
            eprintln!(
                "banc_charge : MCF_BANC_CLE (64 chiffres hexadécimaux, la même pour serveur et bots) : {e}"
            );
            std::process::exit(2);
        }
    }
    let code = if args.mode == "serveur" {
        serveur(&args)
    } else {
        bots(&args)
    };
    std::process::exit(code);
}

// ---------------------------------------------------------------------------------------------------------
// Serveur
// ---------------------------------------------------------------------------------------------------------

/// Avatar piloté par ce lien.
#[derive(Component)]
struct AvatarDuLien(Entity);

/// Dernière entrée valide reçue sur ce lien.
#[derive(Component, Default)]
struct EntreeCourante(EntreeBanc);

/// Octets et datagrammes vus par lien (charge UDP, en-têtes IP/UDP exclus).
#[derive(Component, Default, Clone, Copy)]
struct Compteurs {
    octets_env: u64,
    paquets_env: u64,
    octets_rec: u64,
    paquets_rec: u64,
}

#[derive(Resource, Default)]
struct StatsServeur {
    entrees: u64,
    rejetees: u64,
    prochain_id: u32,
}

#[derive(Resource)]
struct PasBanc(f32);

/// Côté du carré de départ (m) ; 0 = grille de 4 m autour de l'origine.
#[derive(Resource)]
struct Etalement(f32);

/// Position répliquée quantifiée au centimètre (`--quantification 1`) au lieu de trois `f32`.
#[derive(Resource)]
struct Quantification(bool);

struct AutoriteBanc;

impl Plugin for AutoriteBanc {
    fn build(&self, app: &mut App) {
        app.init_resource::<StatsServeur>()
            .add_observer(creer_avatar)
            .add_observer(retirer_avatar)
            .add_observer(journal_deconnexion_serveur)
            .add_systems(Update, (lire_entrees, deplacer_avatars).chain())
            .add_systems(
                PreUpdate,
                compter_reception
                    .after(LinkSystems::Receive)
                    .before(ConnectionSystems::Receive),
            )
            .add_systems(
                PostUpdate,
                compter_envoi
                    .after(ConnectionSystems::Send)
                    .before(LinkSystems::Send),
            );
    }
}

fn creer_avatar(
    trigger: On<Add<Connected>>,
    liens: Query<(), With<LinkOf>>,
    mut stats: ResMut<StatsServeur>,
    etalement: Res<Etalement>,
    quantification: Res<Quantification>,
    mut commands: Commands,
) {
    if !liens.contains(trigger.entity) {
        return;
    }
    let id = stats.prochain_id;
    stats.prochain_id += 1;
    let (x, z) = if etalement.0 > 0.0 {
        // Positions pseudo-aléatoires reproductibles dans le carré de départ.
        let mut h = Hasard(0x51_7CC1_B727_220A ^ (u64::from(id) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let u = |h: &mut Hasard| (h.suivant() % 1_000_000) as f32 / 1_000_000.0 - 0.5;
        (u(&mut h) * etalement.0, u(&mut h) * etalement.0)
    } else {
        // Placement en grille de 4 m autour de l'origine : une place très chargée (pire cas du test B).
        ((id % 16) as f32 * 4.0 - 32.0, (id / 16) as f32 * 4.0 - 32.0)
    };
    let mut avatar = commands.spawn((
        IdAvatar(id),
        PointPertinence(Vec3::new(x, 0.0, z)),
        Replicate::to_clients(NetworkTarget::All),
    ));
    if quantification.0 {
        avatar.insert(PositionReseau(Vec3::new(x, 0.0, z)));
    } else {
        avatar.insert(PositionBanc([x, 0.0, z]));
    }
    let avatar = avatar.id();
    // L'observateur est ignoré sans `PertinencePlugin` (`--pertinence 0`).
    commands.entity(trigger.entity).insert((
        ObservateurPertinence(avatar),
        AvatarDuLien(avatar),
        EntreeCourante::default(),
        Compteurs::default(),
    ));
}

/// Diagnostic : chaque lien client perdu, avec l'instant et la raison vue par le serveur.
fn journal_deconnexion_serveur(
    trigger: On<Add<Disconnected>>,
    liens: Query<(Option<&Disconnected>, Option<&Compteurs>), With<LinkOf>>,
) {
    if let Ok((d, c)) = liens.get(trigger.entity) {
        println!(
            "DECONNEXION serveur t={:.2} lien={:?} raison={:?} paquets_rec={}",
            secondes(),
            trigger.entity,
            d.map(|d| &d.reason),
            c.map_or(0, |c| c.paquets_rec),
        );
    }
}

fn retirer_avatar(trigger: On<Remove<Connected>>, liens: Query<&AvatarDuLien>, mut commands: Commands) {
    if let Ok(avatar) = liens.get(trigger.entity) {
        commands.entity(avatar.0).try_despawn();
    }
}

/// Valide les entrées : direction hors de -1..=1 = rejetée (un client ne choisit pas sa vitesse).
fn lire_entrees(
    mut liens: Query<(&mut MessageReceiver<EntreeBanc>, &mut EntreeCourante)>,
    mut stats: ResMut<StatsServeur>,
) {
    for (mut recepteur, mut courante) in &mut liens {
        for entree in recepteur.receive() {
            stats.entrees += 1;
            if entree.dir.iter().any(|d| !(-1..=1).contains(d)) {
                stats.rejetees += 1;
                continue;
            }
            if entree.seq >= courante.0.seq {
                courante.0 = entree;
            }
        }
    }
}

fn deplacer_avatars(
    liens: Query<(&AvatarDuLien, &EntreeCourante)>,
    // `PointPertinence` porte l'état du serveur ; la position répliquée (l'une ou l'autre) en est la copie.
    mut avatars: Query<(
        &mut PointPertinence,
        Option<&mut PositionBanc>,
        Option<&mut PositionReseau>,
    )>,
    pas: Res<PasBanc>,
) {
    for (avatar, entree) in &liens {
        let Ok((mut point, banc, reseau)) = avatars.get_mut(avatar.0) else {
            continue;
        };
        let [dx, dz] = entree.0.dir;
        if dx == 0 && dz == 0 {
            continue;
        }
        let vitesse = if entree.0.course {
            VITESSE_COURSE
        } else {
            VITESSE_MARCHE
        };
        let norme = if dx != 0 && dz != 0 {
            core::f32::consts::FRAC_1_SQRT_2
        } else {
            1.0
        };
        let p = &mut point.0;
        p.x = (p.x + f32::from(dx) * vitesse * norme * pas.0).clamp(-DEMI_ZONE, DEMI_ZONE);
        p.z = (p.z + f32::from(dz) * vitesse * norme * pas.0).clamp(-DEMI_ZONE, DEMI_ZONE);
        if let Some(mut b) = banc {
            b.0 = p.to_array();
        }
        if let Some(mut r) = reseau {
            r.0 = *p;
        }
    }
}

// `LinkReceiver::iter` / `LinkSender::iter` n'existent qu'avec la feature `test_utils` de lightyear : les
// paquets sont retirés puis remis dans le même ordre (un tour complet de la file).
fn compter_reception(mut liens: Query<(&mut Link, &mut Compteurs), With<LinkOf>>) {
    for (mut lien, mut c) in &mut liens {
        for _ in 0..lien.recv.len() {
            let Some(paquet) = lien.recv.pop() else { break };
            c.octets_rec += paquet.len() as u64;
            c.paquets_rec += 1;
            lien.recv.push_raw(paquet);
        }
    }
}

fn compter_envoi(mut liens: Query<(&mut Link, &mut Compteurs), With<LinkOf>>) {
    for (mut lien, mut c) in &mut liens {
        for _ in 0..lien.send.len() {
            let Some(paquet) = lien.send.pop() else { break };
            c.octets_env += paquet.len() as u64;
            c.paquets_env += 1;
            lien.send.push(paquet);
        }
    }
}

/// Temps CPU du processus (s) et mémoire résidente actuelle / maximale (Mo). Linux seulement.
fn cpu_et_memoire() -> Option<(f64, f64, f64)> {
    #[cfg(target_os = "linux")]
    {
        let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
        // Champs après le nom entre parenthèses : utime = 14e, stime = 15e champ (1-indexés).
        let apres = stat.rsplit_once(')')?.1;
        let champs: Vec<&str> = apres.split_whitespace().collect();
        let utime: f64 = champs.get(11)?.parse().ok()?;
        let stime: f64 = champs.get(12)?.parse().ok()?;
        let hz = 100.0; // USER_HZ, 100 sur Linux x86_64
        let status = std::fs::read_to_string("/proc/self/status").ok()?;
        let lire_ko = |nom: &str| -> Option<f64> {
            status
                .lines()
                .find(|l| l.starts_with(nom))?
                .split_whitespace()
                .nth(1)?
                .parse::<f64>()
                .ok()
        };
        Some((
            (utime + stime) / hz,
            lire_ko("VmRSS:")? / 1024.0,
            lire_ko("VmHWM:")? / 1024.0,
        ))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

fn centile(tries: &[f64], q: f64) -> f64 {
    if tries.is_empty() {
        return f64::NAN;
    }
    let i = ((tries.len() - 1) as f64 * q).round() as usize;
    tries[i]
}

fn serveur(a: &Args) -> i32 {
    let pas = duree_tick(a.hz);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    app.insert_resource(PasBanc(pas.as_secs_f32()));
    app.insert_resource(Etalement(a.etalement));
    app.insert_resource(Quantification(a.quantification));
    if let Err(e) = ajouter_plugins_dedie(
        &mut app,
        &ConfigReseau::dedie_exclusif(),
        pas,
        (ProtocoleBanc, AutoriteBanc),
    ) {
        eprintln!("serveur : {e}");
        return 1;
    }
    if a.pertinence {
        let mut reglages = ReglagesPertinence::default();
        if let Some(p) = &a.paliers {
            reglages.paliers = p.clone();
        }
        if let Err(e) = reglages.valider() {
            eprintln!("serveur : {e}");
            return 2;
        }
        app.add_plugins(PertinencePlugin(reglages));
    }
    app.finish();
    app.cleanup();
    demarrer_serveur_udp_jetons(app.world_mut(), parametres(), adresse(a.port), &[adresse(a.port)]);
    let mut connectes_q = app
        .world_mut()
        .query_filtered::<(), (With<LinkOf>, With<Connected>)>();
    let mut compteurs_q = app.world_mut().query::<&mut Compteurs>();

    println!(
        "[serveur] {} clients attendus, {} ticks/s, port {}",
        a.clients, a.hz, a.port
    );
    // Phases : 0 = attente des clients, 1 = chauffe, 2 = mesure.
    let debut = Instant::now();
    let mut phase = 0;
    let mut debut_phase = Instant::now();
    let mut prochaine = Instant::now();
    let mut durees_ms: Vec<f64> = Vec::with_capacity((a.duree * a.hz * 1.2) as usize);
    let mut instants_hors_budget: Vec<f64> = Vec::new();
    let mut retards = 0u64;
    let mut cpu_debut = 0.0;
    let mut connectes_min = usize::MAX;
    let mut tour = 0u64;
    // Paires (client, avatar) à portée et à plein débit, cumulées sur la mesure.
    let (mut paires, mut paires_plein) = (0u64, 0u64);
    loop {
        prochaine += pas;
        let t0 = Instant::now();
        app.update();
        let d = t0.elapsed();
        tour += 1;
        let connectes = if tour.is_multiple_of(10) || phase != 2 {
            Some(connectes_q.iter(app.world()).count())
        } else {
            None
        };
        match phase {
            0 => {
                let n = connectes.unwrap_or(0);
                if n >= a.clients {
                    println!(
                        "[serveur] {n} clients connectés en {:.1} s",
                        debut.elapsed().as_secs_f64()
                    );
                    phase = 1;
                    debut_phase = Instant::now();
                } else if debut.elapsed().as_secs_f64() > a.attente_max {
                    println!(
                        "RESULTAT clients={} hz={} ECHEC connexion : {n}/{} connectés après {:.0} s",
                        a.clients, a.hz, a.clients, a.attente_max
                    );
                    return 1;
                }
            }
            1 => {
                if debut_phase.elapsed().as_secs_f64() >= a.chauffe {
                    for mut c in compteurs_q.iter_mut(app.world_mut()) {
                        *c = Compteurs::default();
                    }
                    cpu_debut = cpu_et_memoire().map_or(0.0, |(c, _, _)| c);
                    durees_ms.clear();
                    retards = 0;
                    phase = 2;
                    debut_phase = Instant::now();
                }
            }
            _ => {
                durees_ms.push(d.as_secs_f64() * 1000.0);
                if let Some(s) = app.world().get_resource::<StatsPertinence>() {
                    paires += s.paires as u64;
                    paires_plein += s.paires_plein_debit as u64;
                }
                if d > pas {
                    instants_hors_budget.push(debut_phase.elapsed().as_secs_f64());
                }
                if let Some(n) = connectes {
                    connectes_min = connectes_min.min(n);
                }
                if debut_phase.elapsed().as_secs_f64() >= a.duree {
                    break;
                }
            }
        }
        let maintenant = Instant::now();
        match prochaine.checked_duration_since(maintenant) {
            Some(reste) => std::thread::sleep(reste),
            None => {
                if phase == 2 {
                    retards += 1;
                }
                // Plus de 5 ticks de retard : on ne rattrape pas (évite l'emballement).
                if maintenant.duration_since(prochaine) > pas * 5 {
                    prochaine = maintenant;
                }
            }
        }
    }
    let duree = debut_phase.elapsed().as_secs_f64();
    let (cpu_fin, rss, hwm) = cpu_et_memoire().unwrap_or((f64::NAN, f64::NAN, f64::NAN));
    let cpu_pct = (cpu_fin - cpu_debut) / duree * 100.0;

    let mut tries = durees_ms.clone();
    tries.sort_by(f64::total_cmp);
    let moyenne = tries.iter().sum::<f64>() / tries.len().max(1) as f64;
    let budget_ms = 1000.0 / a.hz;
    let hors_budget = tries.iter().filter(|d| **d > budget_ms).count();
    let pires: Vec<String> = tries.iter().rev().take(5).map(|d| format!("{d:.1}")).collect();
    // Instants (s depuis le début de la mesure) des ticks hors budget : périodiques ou non ?
    let instants: Vec<String> = instants_hors_budget
        .iter()
        .take(12)
        .map(|s| format!("{s:.2}"))
        .collect();

    let comptes: Vec<Compteurs> = compteurs_q.iter_mut(app.world_mut()).map(|c| *c).collect();
    let ko_s = |o: u64, p: u64, entetes: bool| {
        let total = o + if entetes { p * ENTETES_IP_UDP } else { 0 };
        total as f64 / duree / 1000.0
    };
    let desc: Vec<f64> = comptes
        .iter()
        .map(|c| ko_s(c.octets_env, c.paquets_env, false))
        .collect();
    let desc_ip: Vec<f64> = comptes
        .iter()
        .map(|c| ko_s(c.octets_env, c.paquets_env, true))
        .collect();
    let mont: Vec<f64> = comptes
        .iter()
        .map(|c| ko_s(c.octets_rec, c.paquets_rec, false))
        .collect();
    let paquets_desc: Vec<f64> = comptes.iter().map(|c| c.paquets_env as f64 / duree).collect();
    let moy = |v: &[f64]| v.iter().sum::<f64>() / v.len().max(1) as f64;
    let max = |v: &[f64]| v.iter().copied().fold(f64::NAN, f64::max);
    let min = |v: &[f64]| v.iter().copied().fold(f64::NAN, f64::min);
    let avatars = app.world_mut().query::<&IdAvatar>().iter(app.world()).count();
    let stats = app.world().resource::<StatsServeur>();
    let n_ticks = tries.len().max(1) as f64;

    println!(
        "RESULTAT clients={} hz={} pertinence={} quantification={} paliers={} etalement_m={} paires_moy={:.0} paires_plein_moy={:.0} duree_s={:.1} ticks={} ticks_par_s={:.1} retards={} \
         tick_moy_ms={:.3} tick_p50_ms={:.3} tick_p99_ms={:.3} tick_max_ms={:.3} p99_budget_pct={:.1} hors_budget={} pires_ms={} instants_hors_budget_s={} \
         desc_ko_s_moy={:.2} desc_ko_s_min={:.2} desc_ko_s_max={:.2} desc_ip_ko_s_moy={:.2} \
         mont_ko_s_moy={:.2} mont_ko_s_max={:.2} paquets_desc_s_moy={:.1} \
         cpu_pct_1coeur={:.1} rss_mo={:.1} rss_max_mo={:.1} connectes_min={} avatars={} entrees={} rejetees={}",
        a.clients,
        a.hz,
        u8::from(a.pertinence),
        u8::from(a.quantification),
        a.paliers.as_ref().map_or("defaut".to_string(), |v| v
            .iter()
            .map(|p| format!("{}:{}", p.rayon, p.periode))
            .collect::<Vec<_>>()
            .join(",")),
        a.etalement,
        paires as f64 / n_ticks,
        paires_plein as f64 / n_ticks,
        duree,
        tries.len(),
        tries.len() as f64 / duree,
        retards,
        moyenne,
        centile(&tries, 0.5),
        centile(&tries, 0.99),
        tries.last().copied().unwrap_or(f64::NAN),
        centile(&tries, 0.99) / budget_ms * 100.0,
        hors_budget,
        pires.join(","),
        instants.join(","),
        moy(&desc),
        min(&desc),
        max(&desc),
        moy(&desc_ip),
        moy(&mont),
        max(&mont),
        moy(&paquets_desc),
        cpu_pct,
        rss,
        hwm,
        if connectes_min == usize::MAX {
            0
        } else {
            connectes_min
        },
        avatars,
        stats.entrees,
        stats.rejetees,
    );
    0
}

// ---------------------------------------------------------------------------------------------------------
// Bots
// ---------------------------------------------------------------------------------------------------------

/// Générateur pseudo-aléatoire déterministe (xorshift), un par bot : scénarios reproductibles.
struct Hasard(u64);

impl Hasard {
    fn suivant(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

struct Bot {
    app: App,
    client: Entity,
    hasard: Hasard,
    entree: EntreeBanc,
    prochain_changement: f64,
}

fn creer_bot(a: &Args, id: u64) -> Option<Bot> {
    let pas = duree_tick(a.hz);
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    ajouter_plugins_invite(&mut app, &ConfigReseau::dedie_exclusif(), pas, ProtocoleBanc).ok()?;
    app.finish();
    app.cleanup();
    // Un bot = un fil d'exécution partagé avec d'autres bots : pas d'exécuteur multi-fils par bot.
    for (_, schedule) in app.world_mut().resource_mut::<Schedules>().iter_mut() {
        schedule.set_executor(SingleThreadedExecutor::default());
    }
    // Diagnostic : instant et raison de la déconnexion vue par le bot.
    app.add_observer(move |trigger: On<Add<Disconnected>>, q: Query<&Disconnected>| {
        if let Ok(d) = q.get(trigger.entity) {
            println!("DECONNEXION bot={id} t={:.2} raison={:?}", secondes(), d.reason);
        }
    });
    // Jeton valable 5 min : la création de centaines de bots ne le fait pas expirer avant la connexion.
    let (_, jeton) = EmetteurJetons::new(parametres(), &[adresse(a.port)])
        .and_then(|e| e.duree(DUREE_JETON_MAX_S))
        .and_then(|e| e.emettre(&id.to_le_bytes()))
        .ok()?;
    let client = connecter_invite_udp_jeton(app.world_mut(), &jeton, adresse(a.port)).ok()?;
    Some(Bot {
        app,
        client,
        hasard: Hasard(0x9E37_79B9_7F4A_7C15 ^ (id.wrapping_mul(0x2545_F491_4F6C_DD1D) | 1)),
        entree: EntreeBanc::default(),
        prochain_changement: 0.0,
    })
}

/// Scénario d'un bot : toutes les 1 à 4 s, nouvelle direction ; 20 % d'arrêts, 25 % de course.
fn piloter(bot: &mut Bot, t: f64) {
    if t >= bot.prochain_changement {
        let r = bot.hasard.suivant();
        let arret = r.is_multiple_of(5);
        bot.entree.dir = if arret {
            [0, 0]
        } else {
            [((r >> 8) % 3) as i8 - 1, ((r >> 16) % 3) as i8 - 1]
        };
        bot.entree.course = (r >> 24).is_multiple_of(4);
        bot.prochain_changement = t + 1.0 + ((r >> 32) % 3000) as f64 / 1000.0;
    }
    bot.entree.seq = bot.entree.seq.wrapping_add(1);
    let entree = bot.entree;
    let monde = bot.app.world_mut();
    if !monde.entity(bot.client).contains::<Connected>() {
        return;
    }
    if let Some(mut envoi) = monde
        .entity_mut(bot.client)
        .get_mut::<MessageSender<EntreeBanc>>()
    {
        envoi.send::<CanalEntrees>(entree);
    }
}

fn bots(a: &Args) -> i32 {
    let pas = duree_tick(a.hz);
    let arret = Arc::new(AtomicBool::new(false));
    let connectes = Arc::new(AtomicU64::new(0));
    let debut = Instant::now();
    println!(
        "[bots] {} bots, {} fils, {} ticks/s, durée max {} s",
        a.clients, a.fils, a.hz, a.duree_max
    );
    let mut fils = Vec::new();
    for f in 0..a.fils {
        let ids: Vec<u64> = (0..a.clients as u64)
            .filter(|i| (*i as usize) % a.fils == f)
            .collect();
        let arret = arret.clone();
        let connectes = connectes.clone();
        let duree_max = a.duree_max;
        let args = a.clone();
        fils.push(std::thread::spawn(move || {
            let mut bots: Vec<Bot> = ids.iter().filter_map(|id| creer_bot(&args, id + 1)).collect();
            let crees = bots.len();
            let mut prochaine = Instant::now();
            let mut tours = 0u64;
            let mut retards = 0u64;
            let mut deja_connectes = vec![false; bots.len()];
            // Avatars vus par chaque bot, relevés une fois par seconde tant qu'il est connecté
            // (réplication complète = N avatars ; après l'arrêt du serveur, les entités disparaissent).
            let mut vus = vec![0usize; bots.len()];
            let releve = (args.hz.round() as u64).max(1);
            while !arret.load(Ordering::Relaxed) && debut.elapsed().as_secs_f64() < duree_max {
                prochaine += pas;
                let t = debut.elapsed().as_secs_f64();
                let mut encore_connectes = 0;
                for (i, bot) in bots.iter_mut().enumerate() {
                    piloter(bot, t);
                    bot.app.update();
                    let connecte = bot.app.world().entity(bot.client).contains::<Connected>();
                    if connecte {
                        encore_connectes += 1;
                        if tours.is_multiple_of(releve) {
                            let monde = bot.app.world_mut();
                            vus[i] = monde.query::<&IdAvatar>().iter(monde).count();
                        }
                    }
                    if !deja_connectes[i] && connecte {
                        deja_connectes[i] = true;
                        connectes.fetch_add(1, Ordering::Relaxed);
                    }
                }
                tours += 1;
                // Tous les bots de ce fil ont été connectés puis ne le sont plus : le serveur a fini.
                if encore_connectes == 0 && !deja_connectes.is_empty() && deja_connectes.iter().all(|c| *c) {
                    break;
                }
                let maintenant = Instant::now();
                match prochaine.checked_duration_since(maintenant) {
                    Some(reste) => std::thread::sleep(reste),
                    None => {
                        retards += 1;
                        if maintenant.duration_since(prochaine) > pas * 5 {
                            prochaine = maintenant;
                        }
                    }
                }
            }
            (crees, tours, retards, vus)
        }));
    }
    let mut crees = 0;
    let mut tours_total = 0;
    let mut retards_total = 0;
    let mut vus = Vec::new();
    for f in fils {
        match f.join() {
            Ok((c, t, r, v)) => {
                crees += c;
                tours_total += t;
                retards_total += r;
                vus.extend(v);
            }
            Err(_) => eprintln!("[bots] un fil a paniqué"),
        }
    }
    arret.store(true, Ordering::Relaxed);
    let vus_min = vus.iter().copied().min().unwrap_or(0);
    let vus_max = vus.iter().copied().max().unwrap_or(0);
    let vus_moy = vus.iter().sum::<usize>() as f64 / vus.len().max(1) as f64;
    println!(
        "BOTS clients={} hz={} crees={} connectes={} avatars_vus_min={} avatars_vus_moy={:.1} avatars_vus_max={} \
         tours_fil_moy={:.0} retards_pct={:.1}",
        a.clients,
        a.hz,
        crees,
        connectes.load(Ordering::Relaxed),
        vus_min,
        vus_moy,
        vus_max,
        tours_total as f64 / a.fils as f64,
        retards_total as f64 / tours_total.max(1) as f64 * 100.0,
    );
    0
}
