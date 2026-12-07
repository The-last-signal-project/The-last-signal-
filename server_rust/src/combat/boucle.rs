//! Boucle du combat côté serveur.
//!
//! Toutes les 100 ms :
//!   * une horde apparaît en haut de la carte toutes les 10 secondes (tant
//!     qu'un joueur est présent) ;
//!   * chaque monstre marche vers le joueur le plus proche et le frappe au
//!     contact toutes les 2 secondes ;
//!   * l'état des monstres est diffusé aux clients (paquet MonstersState).
//!
//! Un coup de monstre : 1d20 + attaque contre la DEF du joueur ; s'il est
//! supérieur ou égal, le joueur perd `niveau`d4 PV. À 0 PV, le joueur est
//! relevé avec la moitié de sa vie maximale, à une nouvelle position.

use std::time::Duration;

use log::{debug, error};
use rand::{Rng, RngExt};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::combat::etat::EtatCombat;
use crate::combat::regles::{self, INTERVALLE_HORDE_MS, INTERVALLE_ATTAQUE_MONSTRE_MS};
use crate::gameplay::character_stats;
use crate::network::packet::{Packet, PacketType};
use crate::world::world::{Position, World};

/// Durée d'un tick de la boucle.
pub const TICK_MS: u64 = 100;

/// L'état des monstres est diffusé un tick sur deux (5 fois par seconde).
const TICKS_PAR_DIFFUSION: u64 = 2;

/// Envoie un paquet JSON à tous les clients connectés.
pub fn diffuser(world: &World, type_paquet: PacketType, valeur: &Value) {
    let _ = world
        .tx
        .send(Packet::new(type_paquet, valeur.to_string().into_bytes()));
}

// ============================================================
// UN TICK (sans accès réseau ni base : testable)
// ============================================================

/// Un coup de monstre à résoudre.
#[derive(Debug, Clone, PartialEq)]
pub struct CoupMonstre {
    pub monstre_id: u64,
    pub niv: i64,
    pub attaque: i64,
    pub joueur: Uuid,
}

#[derive(Debug, Default)]
pub struct ResultatTick {
    /// Monstres apparus pendant ce tick.
    pub apparus: Vec<u64>,
    pub coups: Vec<CoupMonstre>,
    /// État à diffuser aux clients, s'il y a lieu.
    pub a_diffuser: Option<Value>,
}

/// Fait avancer le combat d'un tick. `joueurs` : session et centre de chaque
/// joueur présent.
pub fn avancer_tick(
    etat: &mut EtatCombat,
    joueurs: &[(Uuid, (f64, f64))],
    numero_tick: u64,
    rng: &mut impl Rng,
) -> ResultatTick {
    let mut resultat = ResultatTick::default();
    let maintenant = etat.maintenant_ms();

    // ----- horde toutes les 10 s, seulement si un joueur est là -----
    if !joueurs.is_empty() && maintenant >= etat.prochaine_horde_ms {
        resultat.apparus = etat.ajouter(&regles::tirer_horde(rng), maintenant);
        etat.prochaine_horde_ms = maintenant + INTERVALLE_HORDE_MS;
    }

    // ----- marche et coups -----
    if !joueurs.is_empty() {
        let dt = TICK_MS as f64 / 1000.0;

        for monstre in etat.monstres.values_mut() {
            let centre = monstre.centre();

            // Joueur le plus proche.
            let Some((joueur, position)) = joueurs.iter().copied().min_by(|a, b| {
                let da = (a.1.0 - centre.0).hypot(a.1.1 - centre.1);
                let db = (b.1.0 - centre.0).hypot(b.1.1 - centre.1);
                da.total_cmp(&db)
            }) else {
                continue;
            };

            (monstre.x, monstre.y) = regles::avancer(monstre.x, monstre.y, position, dt);

            if regles::au_contact(monstre.x, monstre.y, position) && maintenant >= monstre.prochain_coup_ms {
                monstre.prochain_coup_ms = maintenant + INTERVALLE_ATTAQUE_MONSTRE_MS;
                resultat.coups.push(CoupMonstre {
                    monstre_id: monstre.id,
                    niv: monstre.niv,
                    attaque: monstre.attaque,
                    joueur,
                });
            }
        }
    }

    // ----- diffusion -----
    if etat.monstres.is_empty() {
        // Un seul état vide, pour effacer les derniers monstres chez les clients.
        if !etat.dernier_etat_vide {
            etat.dernier_etat_vide = true;
            resultat.a_diffuser = Some(etat.en_json());
        }
    } else if numero_tick % TICKS_PAR_DIFFUSION == 0 || !resultat.apparus.is_empty() {
        etat.dernier_etat_vide = false;
        resultat.a_diffuser = Some(etat.en_json());
    }

    resultat
}

// ============================================================
// COUP D'UN MONSTRE SUR UN JOUEUR
// ============================================================

#[derive(Debug, Clone, PartialEq)]
pub struct IssueCoup {
    pub touche: bool,
    /// d20 + attaque.
    pub total: i64,
    pub def: f64,
    pub degats: i64,
    /// Vie restante du joueur.
    pub hp: f64,
    /// Le joueur est tombé à 0 PV (il a été relevé).
    pub ko: bool,
}

/// Résout un coup avec des jets donnés : d20 + attaque contre la DEF du
/// joueur ; si c'est supérieur ou égal, le joueur subit `degats`.
pub async fn appliquer_coup(
    pool: &SqlitePool,
    account_id: i64,
    attaque: i64,
    d20: i64,
    degats: i64,
) -> Result<IssueCoup, sqlx::Error> {
    let stats = character_stats::snapshot(pool, account_id).await?;
    let def = stats["DEF"].as_f64().unwrap_or(10.0);
    let hp_avant = stats["hp"].as_f64().unwrap_or(0.0);
    let total = d20 + attaque;

    if !regles::touche(d20, attaque as f64, def) {
        return Ok(IssueCoup { touche: false, total, def, degats: 0, hp: hp_avant, ko: false });
    }

    let hp = character_stats::appliquer_degats(pool, account_id, degats as f64).await?;
    let ko = hp <= 0.0 && character_stats::relever_si_ko(pool, account_id).await?;

    Ok(IssueCoup { touche: true, total, def, degats, hp, ko })
}

async fn resoudre_coup(world: &World, pool: &SqlitePool, coup: CoupMonstre) {
    let Some(account_id) = world.compte_de(coup.joueur).await else {
        return;
    };

    // Jets tirés avant tout `await` (le générateur n'est pas `Send`).
    let (d20, degats) = {
        let mut rng = rand::rng();
        (rng.random_range(1..=20), regles::degats_monstre(coup.niv, &mut rng))
    };

    let issue = match appliquer_coup(pool, account_id, coup.attaque, d20, degats).await {
        Ok(issue) => issue,
        Err(e) => {
            error!("COMBAT: coup de monstre impossible : {}", e);
            return;
        }
    };

    diffuser(
        world,
        PacketType::CombatEvent,
        &json!({
            "type": if issue.touche { "joueur_touche" } else { "joueur_esquive" },
            "session": coup.joueur.to_string(),
            "monstre": coup.monstre_id,
            "jet": issue.total,
            "def": issue.def,
            "degats": issue.degats,
            "hp": issue.hp,
        }),
    );

    if issue.ko {
        // Relevé à la moitié de sa vie, à une nouvelle position.
        let position = {
            let mut rng = rand::rng();
            Position::new(rng.random_range(0..100), rng.random_range(0..100), 0)
        };

        world.set_position(coup.joueur, position).await;
        world.broadcast_player_state(coup.joueur, position);

        diffuser(
            world,
            PacketType::CombatEvent,
            &json!({
                "type": "joueur_ko",
                "session": coup.joueur.to_string(),
                "x": position.x,
                "y": position.y,
            }),
        );
    }
}

// ============================================================
// LA TÂCHE
// ============================================================

async fn un_tick(world: &World, pool: &SqlitePool, numero_tick: u64) {
    // Joueurs présents (position + compte), sans garder de verrou ensuite.
    let joueurs: Vec<(Uuid, (f64, f64))> = {
        let positions = world.positions.lock().await;
        let comptes = world.comptes.lock().await;

        positions
            .iter()
            .filter(|(session, _)| comptes.contains_key(session))
            .map(|(session, p)| {
                (
                    *session,
                    (
                        f64::from(p.x) + regles::TAILLE_JOUEUR / 2.0,
                        f64::from(p.y) + regles::TAILLE_JOUEUR / 2.0,
                    ),
                )
            })
            .collect()
    };

    let resultat = {
        let mut etat = world.combat.lock().await;
        let mut rng = rand::rng();

        avancer_tick(&mut etat, &joueurs, numero_tick, &mut rng)
    };

    if !resultat.apparus.is_empty() {
        debug!("COMBAT: horde de {} monstre(s)", resultat.apparus.len());
    }

    if let Some(etat) = &resultat.a_diffuser {
        diffuser(world, PacketType::MonstersState, etat);
    }

    for coup in resultat.coups {
        resoudre_coup(world, pool, coup).await;
    }
}

/// Lance la boucle du combat en tâche de fond.
pub fn lancer(world: World, pool: SqlitePool) {
    tokio::spawn(async move {
        let mut intervalle = tokio::time::interval(Duration::from_millis(TICK_MS));
        intervalle.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut numero = 0u64;

        loop {
            intervalle.tick().await;
            numero += 1;
            un_tick(&world, &pool, numero).await;
        }
    });
}

// ============================================================
// TESTS
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::etat::EtatCombat;
    use crate::combat::regles::NouveauMonstre;
    use sqlx::sqlite::SqlitePoolOptions;

    fn joueur(x: f64, y: f64) -> (Uuid, (f64, f64)) {
        (Uuid::new_v4(), (x, y))
    }

    #[test]
    fn la_premiere_horde_apparait_des_qu_un_joueur_est_present() {
        let mut etat = EtatCombat::new();
        let mut rng = rand::rng();

        // Personne : rien n'apparaît.
        let r = avancer_tick(&mut etat, &[], 1, &mut rng);
        assert!(r.apparus.is_empty() && etat.monstres.is_empty());

        let r = avancer_tick(&mut etat, &[joueur(500.0, 600.0)], 2, &mut rng);
        assert!((regles::HORDE_MIN..=regles::HORDE_MAX).contains(&r.apparus.len()));
        assert_eq!(etat.monstres.len(), r.apparus.len());
        // Ils apparaissent en haut de la carte (ils ont à peine bougé).
        assert!(etat.monstres.values().all(|m| m.y < 50.0));
        // Et l'état est diffusé tout de suite.
        assert!(r.a_diffuser.is_some());
    }

    #[test]
    fn une_horde_apparait_toutes_les_10_secondes() {
        let mut etat = EtatCombat::new();
        let mut rng = rand::rng();
        let joueurs = [joueur(500.0, 650.0)];

        avancer_tick(&mut etat, &joueurs, 1, &mut rng);
        let apres_la_premiere = etat.monstres.len();
        assert!(apres_la_premiere > 0);

        // 9,9 s plus tard : pas de nouvelle horde.
        etat.prochaine_horde_ms = etat.maintenant_ms() + 9_900;
        let r = avancer_tick(&mut etat, &joueurs, 3, &mut rng);
        assert!(r.apparus.is_empty());
        assert_eq!(etat.monstres.len(), apres_la_premiere);

        // L'échéance est passée : une horde de plus, et la suivante est dans 10 s.
        etat.prochaine_horde_ms = 0;
        let r = avancer_tick(&mut etat, &joueurs, 5, &mut rng);
        assert!(!r.apparus.is_empty());
        assert!(etat.monstres.len() > apres_la_premiere);
        let attendu = etat.maintenant_ms() + INTERVALLE_HORDE_MS;
        assert!(etat.prochaine_horde_ms.abs_diff(attendu) < 50);
    }

    #[test]
    fn les_monstres_marchent_vers_le_joueur_le_plus_proche() {
        let mut etat = EtatCombat::new();
        let mut rng = rand::rng();
        etat.prochaine_horde_ms = u64::MAX; // pas de nouvelle horde
        etat.ajouter(&[NouveauMonstre { niv: 1, x: 100.0, y: 0.0 }], 0);

        let proche = joueur(115.0, 400.0);
        let loin = joueur(900.0, 650.0);

        let avant = etat.monstres[&1].y;
        for tick in 0..10 {
            avancer_tick(&mut etat, &[loin, proche], tick, &mut rng);
        }
        let apres = &etat.monstres[&1];

        // 1 s de marche à 40 px/s, vers le bas (le joueur proche est en dessous).
        assert!(apres.y > avant + 30.0 && apres.y < avant + 50.0, "y = {}", apres.y);
        assert!((apres.x - 100.0).abs() < 5.0, "x = {}", apres.x);
    }

    #[test]
    fn un_monstre_au_contact_frappe_puis_attend_2_secondes() {
        let mut etat = EtatCombat::new();
        let mut rng = rand::rng();
        etat.prochaine_horde_ms = u64::MAX;
        etat.ajouter(&[NouveauMonstre { niv: 3, x: 100.0, y: 100.0 }], 0);
        etat.monstres.get_mut(&1).unwrap().prochain_coup_ms = 0;

        let (session, _) = joueur(0.0, 0.0);
        let joueurs = [(session, (125.0, 130.0))]; // au contact

        let r = avancer_tick(&mut etat, &joueurs, 1, &mut rng);
        assert_eq!(
            r.coups,
            vec![CoupMonstre { monstre_id: 1, niv: 3, attaque: 3, joueur: session }]
        );

        // Aussitôt après : il attend.
        let r = avancer_tick(&mut etat, &joueurs, 2, &mut rng);
        assert!(r.coups.is_empty());
        assert!(etat.monstres[&1].prochain_coup_ms >= etat.maintenant_ms() + INTERVALLE_ATTAQUE_MONSTRE_MS - 50);
    }

    #[test]
    fn un_monstre_loin_ne_frappe_pas() {
        let mut etat = EtatCombat::new();
        let mut rng = rand::rng();
        etat.prochaine_horde_ms = u64::MAX;
        etat.ajouter(&[NouveauMonstre { niv: 1, x: 100.0, y: 0.0 }], 0);
        etat.monstres.get_mut(&1).unwrap().prochain_coup_ms = 0;

        let r = avancer_tick(&mut etat, &[joueur(800.0, 650.0)], 1, &mut rng);
        assert!(r.coups.is_empty());
    }

    #[test]
    fn l_etat_est_diffuse_5_fois_par_seconde_et_une_fois_quand_il_est_vide() {
        let mut etat = EtatCombat::new();
        let mut rng = rand::rng();
        etat.prochaine_horde_ms = u64::MAX;
        etat.ajouter(&[NouveauMonstre { niv: 1, x: 100.0, y: 0.0 }], 0);
        let joueurs = [joueur(115.0, 400.0)];

        // Un tick sur deux.
        let diffuses: Vec<bool> = (1..=6)
            .map(|t| avancer_tick(&mut etat, &joueurs, t, &mut rng).a_diffuser.is_some())
            .collect();
        assert_eq!(diffuses, vec![false, true, false, true, false, true]);

        // Plus de monstre : un seul état vide, puis le silence.
        etat.monstres.clear();
        let r = avancer_tick(&mut etat, &joueurs, 7, &mut rng);
        assert_eq!(r.a_diffuser, Some(json!({ "monstres": [] })));
        assert!(avancer_tick(&mut etat, &joueurs, 8, &mut rng).a_diffuser.is_none());
    }

    // ----- coups sur un joueur (base de données) -----

    async fn base_prete() -> (SqlitePool, i64) {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();

        sqlx::migrate!("./migrations").run(&pool).await.unwrap();

        sqlx::query("INSERT INTO users (user_id, email, password_hash) VALUES ('u1', 'a@b.c', 'x')")
            .execute(&pool).await.unwrap();

        let compte: i64 = sqlx::query_scalar(
            "INSERT INTO accounts (user_id, account_name, class_name, role_id)
             VALUES ('u1', 'Test', 'Épéiste', (SELECT role_id FROM roles LIMIT 1))
             RETURNING account_id",
        )
        .fetch_one(&pool).await.unwrap();

        // Crée la ligne de stats : vie 22, DEF 10 + DEX 16 = 26.
        character_stats::snapshot(&pool, compte).await.unwrap();

        (pool, compte)
    }

    #[tokio::test]
    async fn le_coup_touche_si_d20_plus_attaque_atteint_la_def_du_joueur() {
        let (pool, compte) = base_prete().await;

        // DEF 26 : un monstre d'attaque 10 touche à partir d'un 16 (16 + 10 = 26).
        let rate = appliquer_coup(&pool, compte, 10, 15, 7).await.unwrap();
        assert!(!rate.touche && rate.def == 26.0 && rate.total == 25);
        assert_eq!(rate.hp, 22.0);

        let touche = appliquer_coup(&pool, compte, 10, 16, 7).await.unwrap();
        assert!(touche.touche && touche.total == 26 && touche.degats == 7);
        assert_eq!(touche.hp, 15.0);
        assert!(!touche.ko);

        // La vie est bien enregistrée.
        let stats = character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(stats["hp"].as_f64().unwrap(), 15.0);
    }

    #[tokio::test]
    async fn la_def_du_joueur_compte_les_points_d_armure() {
        let (pool, compte) = base_prete().await;

        // Sans armure : DEF 26, un 19 + attaque 10 touche.
        assert!(appliquer_coup(&pool, compte, 10, 19, 1).await.unwrap().touche);

        // 100 points d'armure donnent +50 de DEF : plus rien ne touche.
        sqlx::query(
            "INSERT INTO objets_dispo (nom, type, image_path, prix_base, est_empilable)
             VALUES ('plastron test', 'equipment', 'x.png', 1, 0)",
        )
        .execute(&pool).await.unwrap();
        let mut inv = crate::gameplay::stuff_manager::Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_artefact(&crate::gameplay::tresor::ArtefactTire {
            nom: "plastron test".into(),
            quantite: 1,
            rarete: Some(crate::gameplay::objets::Rarete::Commun),
            rank: Some(crate::gameplay::objets::Rank::E),
        })
        .await
        .unwrap();
        let stuff: i64 = sqlx::query_scalar("SELECT MAX(stuff_id) FROM stuff").fetch_one(&pool).await.unwrap();
        sqlx::query("UPDATE equipment SET niveau = 20, ameliorations_argent = 190 WHERE stuff_id = ?").bind(stuff).execute(&pool).await.unwrap();
        crate::gameplay::equipement::equiper(&pool, compte, stuff).await.unwrap();

        let rate = appliquer_coup(&pool, compte, 10, 20, 1).await.unwrap();
        assert!(!rate.touche, "DEF = {}", rate.def);
        assert!(rate.def > 26.0 + 50.0);
    }

    #[tokio::test]
    async fn a_zero_pv_le_joueur_est_releve_a_la_moitie_de_sa_vie() {
        let (pool, compte) = base_prete().await;

        let issue = appliquer_coup(&pool, compte, 99, 1, 500).await.unwrap();
        assert!(issue.touche && issue.ko && issue.hp == 0.0);

        let stats = character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(stats["hp"].as_f64().unwrap(), 11.0); // 50 % de 22

        // Un coup qui ne tue pas ne relève personne.
        let issue = appliquer_coup(&pool, compte, 99, 1, 2).await.unwrap();
        assert!(issue.touche && !issue.ko && issue.hp == 9.0);
    }
}

#[cfg(test)]
mod tests_monde {
    use super::*;
    use crate::combat::regles::NouveauMonstre;
    use sqlx::sqlite::SqlitePoolOptions;

    fn recus(recepteur: &mut tokio::sync::broadcast::Receiver<Packet>) -> Vec<(PacketType, Value)> {
        let mut paquets = Vec::new();

        while let Ok(paquet) = recepteur.try_recv() {
            paquets.push((
                paquet.packet_type,
                serde_json::from_slice(&paquet.payload).unwrap_or(Value::Null),
            ));
        }

        paquets
    }

    #[tokio::test]
    async fn un_tick_diffuse_les_monstres_et_resout_les_coups() {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        sqlx::query("INSERT INTO users (user_id, email, password_hash) VALUES ('u1', 'a@b.c', 'x')")
            .execute(&pool).await.unwrap();
        let compte: i64 = sqlx::query_scalar(
            "INSERT INTO accounts (user_id, account_name, class_name, role_id)
             VALUES ('u1', 'Test', 'Épéiste', (SELECT role_id FROM roles LIMIT 1)) RETURNING account_id",
        )
        .fetch_one(&pool).await.unwrap();
        character_stats::snapshot(&pool, compte).await.unwrap();

        let world = World::new();
        let session = Uuid::new_v4();
        world.set_position(session, Position::new(100, 100, 0)).await;
        world.enregistrer_compte(session, compte).await;

        // Un monstre de niveau 5 au contact, prêt à frapper.
        {
            let mut etat = world.combat.lock().await;
            etat.prochaine_horde_ms = u64::MAX;
            etat.ajouter(&[NouveauMonstre { niv: 5, x: 110.0, y: 100.0 }], 0);
            etat.monstres.get_mut(&1).unwrap().prochain_coup_ms = 0;
        }

        let mut ecoute = world.tx.subscribe();
        un_tick(&world, &pool, 2).await; // tick pair : l'état est diffusé

        let paquets = recus(&mut ecoute);

        // L'état des monstres est diffusé à tous.
        let etat = paquets.iter().find(|(t, _)| *t == PacketType::MonstersState).expect("MonstersState");
        assert_eq!(etat.1["monstres"][0]["niv"], 5);
        assert_eq!(etat.1["monstres"][0]["hp"], 50);

        // Le coup est résolu : touché ou esquivé, avec le jet et la DEF.
        let coup = paquets
            .iter()
            .find(|(t, j)| *t == PacketType::CombatEvent && j["type"].as_str().is_some_and(|s| s.starts_with("joueur_")))
            .expect("un événement de coup");
        assert_eq!(coup.1["session"], session.to_string());
        assert_eq!(coup.1["monstre"], 1);
        assert_eq!(coup.1["def"], 26.0);

        // Le monstre attend 2 s avant de frapper de nouveau.
        let etat = world.combat.lock().await;
        assert!(etat.monstres[&1].prochain_coup_ms >= etat.maintenant_ms());
    }

    #[tokio::test]
    async fn sans_joueur_enregistre_rien_ne_se_passe() {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        let world = World::new();
        let mut ecoute = world.tx.subscribe();

        // Un joueur sans compte (pas encore apparu côté combat) est ignoré.
        world.set_position(Uuid::new_v4(), Position::new(100, 100, 0)).await;
        un_tick(&world, &pool, 2).await;

        assert!(world.combat.lock().await.monstres.is_empty());
        assert!(recus(&mut ecoute).iter().all(|(t, _)| *t != PacketType::CombatEvent));
    }
}
