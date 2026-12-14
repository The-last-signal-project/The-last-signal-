//! Boucle du combat côté serveur.
//!
//! Toutes les 100 ms :
//!   * une horde apparaît en haut de la carte toutes les 30 secondes (tant
//!     qu'un joueur est présent, avec au plus 6 monstres vivants par joueur
//!     et 15 secondes de délai après chaque monstre tué) ; leur niveau est
//!     celui d'un joueur +/- 5 ;
//!   * chaque monstre marche vers le joueur le plus proche et le frappe au
//!     contact toutes les 2 secondes ;
//!   * l'état des monstres est diffusé aux clients (paquet MonstersState).
//!
//! Un coup de monstre : 1d20 + attaque contre la DEF du joueur ; s'il est
//! supérieur ou égal, le joueur perd `niveau`d4 PV. Un 20 naturel touche
//! toujours et double les dégâts. Chaque coup reçu use UNE pièce d'armure.
//! À 0 PV, le joueur est mort jusqu'à ce qu'il demande à ressusciter.

use std::time::Duration;

use log::{debug, error};
use rand::{Rng, RngExt};
use serde_json::{Value, json};
use sqlx::SqlitePool;
use uuid::Uuid;

use crate::combat::etat::EtatCombat;
use crate::combat::regles::{self, INTERVALLE_HORDE_MS, INTERVALLE_ATTAQUE_MONSTRE_MS};
use crate::gameplay::character_stats;
use crate::gameplay::equipement::{self, Usure};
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

/// Fait avancer le combat d'un tick. `niveaux` : niveaux des joueurs présents
/// (une horde prend celui de l'un d'eux au hasard, 1 à défaut) ; `joueurs` :
/// session et centre de chaque joueur présent.
pub fn avancer_tick(
    etat: &mut EtatCombat,
    niveaux: &[i64],
    joueurs: &[(Uuid, (f64, f64))],
    numero_tick: u64,
    rng: &mut impl Rng,
) -> ResultatTick {
    let mut resultat = ResultatTick::default();
    let maintenant = etat.maintenant_ms();

    // ----- une horde toutes les 30 s, avec de la place pour elle -----
    if etat.horde_attendue(joueurs.len(), maintenant) {
        let reference = if niveaux.is_empty() {
            1
        } else {
            niveaux[rng.random_range(0..niveaux.len())]
        };
        let place = etat.place_pour_horde(joueurs.len());

        resultat.apparus = etat.ajouter(&regles::tirer_horde(rng, reference, place), maintenant);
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
    /// Dégâts subis (doublés sur un 20 naturel).
    pub degats: i64,
    /// 20 naturel : touche toujours, dégâts doublés.
    pub critique: bool,
    /// Vie restante du joueur.
    pub hp: f64,
    /// Le joueur est tombé à 0 PV.
    pub ko: bool,
    /// Pièce d'armure usée par ce coup (une seule), s'il y en avait une.
    pub usure: Option<Usure>,
}

/// Résout un coup avec des jets donnés : d20 + attaque contre la DEF du
/// joueur ; si c'est supérieur ou égal (ou sur un 20 naturel), le joueur
/// subit `degats` (doublés sur un 20 naturel) et UNE pièce d'armure perd de la
/// durabilité, proportionnellement aux dégâts.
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

    if !regles::coup_monstre_touche(d20, attaque as f64, def) {
        return Ok(IssueCoup {
            touche: false,
            total,
            def,
            degats: 0,
            critique: false,
            hp: hp_avant,
            ko: false,
            usure: None,
        });
    }

    let critique = regles::est_20_naturel(d20);
    let degats = regles::degats_coup_monstre(degats, d20);

    let hp = character_stats::appliquer_degats(pool, account_id, degats as f64).await?;
    let ko = hp <= 0.0;

    // Une seule perte de durabilité par événement de dégâts. Un échec ici ne
    // doit pas annuler le coup déjà subi.
    let usure = match equipement::user_armure(pool, account_id, regles::perte_durabilite_degats(degats)).await {
        Ok(usure) => usure,
        Err(e) => {
            error!("COMBAT: usure de l'armure impossible : {}", e);
            None
        }
    };

    Ok(IssueCoup { touche: true, total, def, degats, critique, hp, ko, usure })
}

async fn resoudre_coup(world: &World, pool: &SqlitePool, coup: CoupMonstre) {
    let Some(account_id) = world.compte_de(coup.joueur).await else {
        return;
    };

    // Tué par un autre monstre pendant ce même tick.
    if est_mort(pool, account_id).await {
        return;
    }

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
            "critique": issue.critique,
            "hp": issue.hp,
            // Pièce d'armure usée (nom, perte, durabilité restante, détruite).
            "usure": issue.usure.as_ref().map(|u| json!({
                "nom": u.nom,
                "perte": u.perte,
                "restante": u.restante,
                "detruit": u.detruit,
            })),
        }),
    );

    if issue.ko {
        diffuser(
            world,
            PacketType::CombatEvent,
            &json!({ "type": "joueur_ko", "session": coup.joueur.to_string() }),
        );
    }
}

async fn est_mort(pool: &SqlitePool, account_id: i64) -> bool {
    matches!(
        sqlx::query_scalar::<_, f64>("SELECT hp FROM character_stats WHERE account_id = ?")
            .bind(account_id)
            .fetch_optional(pool)
            .await,
        Ok(Some(hp)) if hp <= 0.0
    )
}

/// Toutes les minutes : soin de l'affixe « Soin ».
const TICKS_PAR_SOIN: u64 = 60_000 / TICK_MS;

// ============================================================
// LA TÂCHE
// ============================================================

/// Niveau de chaque joueur présent (ceux dont le personnage est inconnu sont
/// ignorés).
async fn niveaux_des_joueurs(
    world: &World,
    pool: &SqlitePool,
    joueurs: &[(Uuid, (f64, f64))],
) -> Vec<i64> {
    let mut niveaux = Vec::new();

    for (session, _) in joueurs {
        let Some(account_id) = world.compte_de(*session).await else {
            continue;
        };

        match sqlx::query_scalar::<_, i64>("SELECT niv FROM character_stats WHERE account_id = ?")
            .bind(account_id)
            .fetch_optional(pool)
            .await
        {
            Ok(Some(niv)) => niveaux.push(niv),
            Ok(None) => {}
            Err(e) => error!("COMBAT: niveau du joueur illisible : {}", e),
        }
    }

    niveaux
}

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

    // Les morts ne sont ni visés ni soignés.
    let mut vivants = Vec::new();
    for (session, position) in joueurs {
        if let Some(account_id) = world.compte_de(session).await {
            if est_mort(pool, account_id).await {
                continue;
            }
            if numero_tick % TICKS_PAR_SOIN == 0 {
                match character_stats::soigner(pool, account_id).await {
                    Ok(true) => diffuser(
                        world,
                        PacketType::CombatEvent,
                        &json!({ "type": "soin", "session": session.to_string() }),
                    ),
                    Ok(false) => {}
                    Err(e) => error!("COMBAT: soin impossible : {}", e),
                }
                match character_stats::regenerer_mana(pool, account_id).await {
                    Ok(true) => diffuser(
                        world,
                        PacketType::CombatEvent,
                        &json!({ "type": "mana", "session": session.to_string() }),
                    ),
                    Ok(false) => {}
                    Err(e) => error!("COMBAT: mana impossible : {}", e),
                }
            }
        }
        vivants.push((session, position));
    }
    let joueurs = vivants;

    // Les niveaux des joueurs ne sont lus en base que si une horde est attendue.
    let horde_attendue = {
        let etat = world.combat.lock().await;
        etat.horde_attendue(joueurs.len(), etat.maintenant_ms())
    };

    let niveaux = if horde_attendue {
        niveaux_des_joueurs(world, pool, &joueurs).await
    } else {
        Vec::new()
    };

    let resultat = {
        let mut etat = world.combat.lock().await;
        let mut rng = rand::rng();

        avancer_tick(&mut etat, &niveaux, &joueurs, numero_tick, &mut rng)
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
        let r = avancer_tick(&mut etat, &[], &[], 1, &mut rng);
        assert!(r.apparus.is_empty() && etat.monstres.is_empty());

        let r = avancer_tick(&mut etat, &[], &[joueur(500.0, 600.0)], 2, &mut rng);
        assert!((regles::HORDE_MIN..=regles::HORDE_MAX).contains(&r.apparus.len()));
        assert_eq!(etat.monstres.len(), r.apparus.len());
        // Ils apparaissent en haut de la carte (ils ont à peine bougé).
        assert!(etat.monstres.values().all(|m| m.y < 50.0));
        // Et l'état est diffusé tout de suite.
        assert!(r.a_diffuser.is_some());
    }

    #[test]
    fn une_horde_apparait_toutes_les_30_secondes() {
        let mut etat = EtatCombat::new();
        let mut rng = rand::rng();
        let joueurs = [joueur(500.0, 650.0)];

        avancer_tick(&mut etat, &[], &joueurs, 1, &mut rng);
        let apres_la_premiere = etat.monstres.len();
        assert!(apres_la_premiere > 0);

        // 9,9 s plus tard : pas de nouvelle horde.
        etat.prochaine_horde_ms = etat.maintenant_ms() + 9_900;
        let r = avancer_tick(&mut etat, &[], &joueurs, 3, &mut rng);
        assert!(r.apparus.is_empty());
        assert_eq!(etat.monstres.len(), apres_la_premiere);

        // L'échéance est passée : une horde de plus, et la suivante est dans 10 s.
        etat.prochaine_horde_ms = 0;
        let r = avancer_tick(&mut etat, &[], &joueurs, 5, &mut rng);
        assert!(!r.apparus.is_empty());
        assert!(etat.monstres.len() > apres_la_premiere);
        let attendu = etat.maintenant_ms() + INTERVALLE_HORDE_MS;
        assert!(etat.prochaine_horde_ms.abs_diff(attendu) < 50);
    }

    #[test]
    fn la_horde_prend_le_niveau_d_un_joueur_plus_ou_moins_5() {
        let mut rng = rand::rng();
        let joueurs = [joueur(500.0, 650.0)];

        for _ in 0..200 {
            let mut etat = EtatCombat::new();
            avancer_tick(&mut etat, &[20], &joueurs, 1, &mut rng);

            assert!(!etat.monstres.is_empty());
            assert!(etat.monstres.values().all(|m| (15..=25).contains(&m.niv)), "niveaux hors 15..=25");
            // Les stats suivent exactement les formules du niveau.
            assert!(etat.monstres.values().all(|m| {
                m.hp_max == 10 * m.niv && m.attaque == m.niv && m.def == 5 + 2 * m.niv
            }));
        }

        // Sans niveau connu : référence 1, donc niveaux 1 à 6.
        let mut etat = EtatCombat::new();
        avancer_tick(&mut etat, &[], &joueurs, 1, &mut rng);
        assert!(etat.monstres.values().all(|m| (1..=6).contains(&m.niv)));
    }

    #[test]
    fn le_nombre_de_monstres_reste_limite_autour_du_joueur() {
        let mut rng = rand::rng();
        let mut etat = EtatCombat::new();
        let un_joueur = [joueur(500.0, 650.0)];

        // Les hordes s'enchaînent aussi vite que possible : jamais plus de 6 monstres.
        for tick in 1..=300 {
            etat.prochaine_horde_ms = 0;
            avancer_tick(&mut etat, &[], &un_joueur, tick, &mut rng);
            assert!(etat.monstres.len() <= regles::MONSTRES_MAX_PAR_JOUEUR, "{} monstres", etat.monstres.len());
        }
        assert_eq!(etat.monstres.len(), regles::MONSTRES_MAX_PAR_JOUEUR);

        // Deux joueurs : le plafond double.
        let deux = [joueur(300.0, 650.0), joueur(700.0, 650.0)];
        for tick in 1..=300 {
            etat.prochaine_horde_ms = 0;
            avancer_tick(&mut etat, &[], &deux, tick, &mut rng);
            assert!(etat.monstres.len() <= 2 * regles::MONSTRES_MAX_PAR_JOUEUR);
        }
        assert_eq!(etat.monstres.len(), 2 * regles::MONSTRES_MAX_PAR_JOUEUR);
    }

    #[test]
    fn tuer_un_monstre_retarde_la_horde_suivante() {
        let mut rng = rand::rng();
        let mut etat = EtatCombat::new();
        let joueurs = [joueur(500.0, 650.0)];

        avancer_tick(&mut etat, &[], &joueurs, 1, &mut rng);
        let id = *etat.monstres.keys().next().unwrap();

        // Une horde est attendue dans 1 s ; un kill la repousse d'au moins 15 s.
        let maintenant = etat.maintenant_ms();
        etat.prochaine_horde_ms = maintenant + 1_000;
        etat.monstres.remove(&id);
        etat.monstre_tue(maintenant);

        assert!(etat.prochaine_horde_ms >= maintenant + regles::DELAI_REAPPARITION_MS);
        let avant = etat.monstres.len();
        avancer_tick(&mut etat, &[], &joueurs, 2, &mut rng);
        assert_eq!(etat.monstres.len(), avant, "aucune horde juste après un kill");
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
            avancer_tick(&mut etat, &[], &[loin, proche], tick, &mut rng);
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

        let r = avancer_tick(&mut etat, &[], &joueurs, 1, &mut rng);
        assert_eq!(
            r.coups,
            vec![CoupMonstre { monstre_id: 1, niv: 3, attaque: 3, joueur: session }]
        );

        // Aussitôt après : il attend.
        let r = avancer_tick(&mut etat, &[], &joueurs, 2, &mut rng);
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

        let r = avancer_tick(&mut etat, &[], &[joueur(800.0, 650.0)], 1, &mut rng);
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
            .map(|t| avancer_tick(&mut etat, &[], &joueurs, t, &mut rng).a_diffuser.is_some())
            .collect();
        assert_eq!(diffuses, vec![false, true, false, true, false, true]);

        // Plus de monstre : un seul état vide, puis le silence.
        etat.monstres.clear();
        let r = avancer_tick(&mut etat, &[], &joueurs, 7, &mut rng);
        assert_eq!(r.a_diffuser, Some(json!({ "monstres": [] })));
        assert!(avancer_tick(&mut etat, &[], &joueurs, 8, &mut rng).a_diffuser.is_none());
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

        let rate = appliquer_coup(&pool, compte, 10, 19, 1).await.unwrap();
        assert!(!rate.touche, "DEF = {}", rate.def);
        assert!(rate.def > 26.0 + 50.0);
    }

    #[tokio::test]
    async fn un_20_naturel_touche_meme_une_def_enorme_et_double_les_degats() {
        let (pool, compte) = base_prete().await;

        // DEF énorme (armure de 1000 points = +500 DEF) : seul le 20 naturel passe.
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
        sqlx::query("UPDATE equipment SET niveau = 200, ameliorations_argent = 1990 WHERE stuff_id = ?")
            .bind(stuff).execute(&pool).await.unwrap();
        crate::gameplay::equipement::equiper(&pool, compte, stuff).await.unwrap();

        for d20 in 1..=19 {
            let coup = appliquer_coup(&pool, compte, 30, d20, 3).await.unwrap();
            assert!(!coup.touche, "d20 = {d20}, DEF = {}", coup.def);
        }

        let hp_avant = character_stats::snapshot(&pool, compte).await.unwrap()["hp"].as_f64().unwrap();
        let coup = appliquer_coup(&pool, compte, 1, 20, 3).await.unwrap();
        assert!(coup.touche && coup.critique);
        assert_eq!(coup.degats, 6, "3 dégâts doublés");
        assert_eq!(coup.hp, hp_avant - 6.0);

        // Un coup normal n'est pas un critique.
        let stats = character_stats::snapshot(&pool, compte).await.unwrap();
        let def = stats["DEF"].as_f64().unwrap();
        let normal = appliquer_coup(&pool, compte, def as i64 + 50, 10, 3).await.unwrap();
        assert!(normal.touche && !normal.critique && normal.degats == 3);
    }

    async fn equiper_piece(pool: &SqlitePool, compte: i64, nom: &str, emplacement: &str) -> i64 {
        let existe: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM objets_dispo WHERE nom = ?")
            .bind(nom).fetch_one(pool).await.unwrap();
        if existe == 0 {
            sqlx::query(
                "INSERT INTO objets_dispo (nom, type, image_path, prix_base, est_empilable)
                 VALUES (?, 'equipment', 'x.png', 1, 0)",
            )
            .bind(nom).execute(pool).await.unwrap();
        }
        let mut inv = crate::gameplay::stuff_manager::Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_artefact(&crate::gameplay::tresor::ArtefactTire {
            nom: nom.into(),
            quantite: 1,
            rarete: Some(crate::gameplay::objets::Rarete::Commun),
            rank: Some(crate::gameplay::objets::Rank::E),
        })
        .await
        .unwrap();
        let stuff: i64 = sqlx::query_scalar("SELECT MAX(stuff_id) FROM stuff").fetch_one(pool).await.unwrap();
        sqlx::query("UPDATE equipment SET emplacement = ? WHERE stuff_id = ?")
            .bind(emplacement).bind(stuff).execute(pool).await.unwrap();
        crate::gameplay::equipement::equiper(pool, compte, stuff).await.unwrap();
        stuff
    }

    async fn dura(pool: &SqlitePool, stuff: i64) -> Option<i64> {
        sqlx::query_scalar("SELECT durability FROM equipment WHERE stuff_id = ?")
            .bind(stuff).fetch_optional(pool).await.unwrap()
    }

    #[tokio::test]
    async fn chaque_coup_recu_use_une_seule_piece_d_armure_proportionnellement_aux_degats() {
        let (pool, compte) = base_prete().await;
        let casque = equiper_piece(&pool, compte, "casque test", "casque").await;
        let bottes = equiper_piece(&pool, compte, "bottes test", "bottes").await;
        let (c0, b0) = (dura(&pool, casque).await.unwrap(), dura(&pool, bottes).await.unwrap());

        // Un coup de 4 dégâts (d20 = 19 + attaque 99 : touche) : 4 x 5 = 20 de durabilité.
        let coup = appliquer_coup(&pool, compte, 99, 19, 4).await.unwrap();
        let usure = coup.usure.expect("une pièce est usée");
        assert_eq!(usure.perte, 4 * regles::DURABILITE_PAR_DEGAT);
        assert!(!usure.detruit);

        let (c1, b1) = (dura(&pool, casque).await.unwrap(), dura(&pool, bottes).await.unwrap());
        assert_eq!((c0 - c1) + (b0 - b1), 20, "une seule perte, proportionnelle aux dégâts");
        assert!((c0 - c1 == 20 && b0 == b1) || (b0 - b1 == 20 && c0 == c1));

        // Des dégâts doublés (20 naturel) usent deux fois plus.
        let coup = appliquer_coup(&pool, compte, 0, 20, 4).await.unwrap();
        assert_eq!(coup.degats, 8);
        assert_eq!(coup.usure.unwrap().perte, 8 * regles::DURABILITE_PAR_DEGAT);

        // Un coup qui rate n'use rien.
        let (c2, b2) = (dura(&pool, casque).await.unwrap(), dura(&pool, bottes).await.unwrap());
        let rate = appliquer_coup(&pool, compte, 0, 1, 4).await.unwrap();
        assert!(!rate.touche && rate.usure.is_none());
        assert_eq!((dura(&pool, casque).await.unwrap(), dura(&pool, bottes).await.unwrap()), (c2, b2));
    }

    #[tokio::test]
    async fn une_armure_a_zero_de_durabilite_disparait_de_l_inventaire_et_de_la_def() {
        let (pool, compte) = base_prete().await;
        let casque = equiper_piece(&pool, compte, "casque test", "casque").await;
        sqlx::query("UPDATE equipment SET durability = 10 WHERE stuff_id = ?")
            .bind(casque).execute(&pool).await.unwrap();

        let def_avec = character_stats::snapshot(&pool, compte).await.unwrap()["DEF"].as_f64().unwrap();

        // 4 dégâts = 20 de durabilité perdue > 10 restants : détruite.
        let coup = appliquer_coup(&pool, compte, 99, 19, 4).await.unwrap();
        let usure = coup.usure.unwrap();
        assert!(usure.detruit && usure.restante == 0 && usure.nom == "casque test");

        let restant: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stuff WHERE stuff_id = ?")
            .bind(casque).fetch_one(&pool).await.unwrap();
        assert_eq!(restant, 0, "l'équipement a disparu de l'inventaire");
        assert!(dura(&pool, casque).await.is_none());

        // Plus d'armure : DEF plus basse, et les coups suivants n'usent plus rien.
        let apres = character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(apres["points_armure"].as_f64().unwrap(), 0.0);
        assert!(apres["DEF"].as_f64().unwrap() < def_avec);
        assert!(appliquer_coup(&pool, compte, 99, 19, 4).await.unwrap().usure.is_none());
    }

    #[tokio::test]
    async fn sans_armure_un_coup_recu_n_use_rien() {
        let (pool, compte) = base_prete().await;
        let coup = appliquer_coup(&pool, compte, 99, 19, 4).await.unwrap();
        assert!(coup.touche && coup.usure.is_none());
    }

    #[tokio::test]
    async fn a_zero_pv_le_joueur_est_mort_puis_ressuscite_et_se_soigne() {
        let (pool, compte) = base_prete().await;
        character_stats::snapshot(&pool, compte).await.unwrap();
        sqlx::query("UPDATE character_stats SET affixs = '[\"Soin\"]' WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();

        let issue = appliquer_coup(&pool, compte, 99, 1, 500).await.unwrap();
        assert!(issue.touche && issue.ko && issue.hp == 0.0);

        // Mort : il le reste jusqu'à la résurrection (tous ses PV : 22).
        let stats = character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(stats["hp"].as_f64().unwrap(), 0.0);
        assert!(!character_stats::soigner(&pool, compte).await.unwrap());
        assert!(character_stats::relever_si_ko(&pool, compte).await.unwrap());
        // Affixe Mana : +1 par minute.
        sqlx::query("UPDATE character_stats SET mp = 1, affixs = '[\"Mana\"]' WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();
        assert!(character_stats::regenerer_mana(&pool, compte).await.unwrap());
        let mp: f64 = sqlx::query_scalar("SELECT mp FROM character_stats WHERE account_id = ?")
            .bind(compte).fetch_one(&pool).await.unwrap();
        assert_eq!(mp, 2.0);
        sqlx::query("UPDATE character_stats SET affixs = '[\"Soin\"]' WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();
        let stats = character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(stats["hp"].as_f64().unwrap(), 22.0);
        // Affixe Soin : +1 PV sur un personnage blessé.
        sqlx::query("UPDATE character_stats SET hp = 11 WHERE account_id = ?")
            .bind(compte)
            .execute(&pool)
            .await
            .unwrap();
        assert!(character_stats::soigner(&pool, compte).await.unwrap());
        let stats = character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(stats["hp"].as_f64().unwrap(), 12.0);

        // Un coup qui ne tue pas ne relève personne.
        let issue = appliquer_coup(&pool, compte, 99, 1, 2).await.unwrap();
        assert!(issue.touche && !issue.ko && issue.hp == 10.0);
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
