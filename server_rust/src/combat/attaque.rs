//! Attaque d'un joueur (paquet CombatRequest).
//!
//! Requête JSON : `{"action":"attack","arme":"arme_contact","x":420,"y":180,
//! "charge_ms":0}` où `x`, `y` est le curseur dans le monde, `arme` l'arme
//! choisie (parmi celles qui sont équipées) et `charge_ms` le temps passé à
//! bander un arc ou une arbalète.
//!
//! `arme` vaut `"mains_nues"` pour frapper sans arme (réservé au joueur qui n'a
//! aucune arme équipée) : attaque de contact, dégâts de contact (au moins 1).
//!
//! Déroulement :
//!   1. l'arme doit être équipée et en état ; un arc se bande au moins
//!      `CHARGE_MIN_MS` ; la recharge (0,5 s) doit être terminée ;
//!   2. cibles : les monstres à portée les plus proches du curseur ; sans
//!      cible, rien n'est dépensé ;
//!   3. une attaque magique retire le niveau du joueur en mana ;
//!   4. 1d20 + attaque de l'arme contre la DEF de chaque cible ; si c'est
//!      supérieur ou égal, 1d100 pour le critique, puis les dégâts de la
//!      catégorie de l'arme (+ bonus de critique) ;
//!   5. un monstre tué donne de l'XP, un bonus de dégâts (affixe) et un butin ;
//!   6. chaque frappe use l'arme de 1 point de durabilité ; à 0, l'arme
//!      disparaît de l'inventaire.

use log::{error, warn};
use rand::RngExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;
use tokio::sync::Mutex;
use uuid::Uuid;

use crate::combat::boucle::diffuser;
use crate::combat::etat::EtatCombat;
use crate::combat::regles::{
    self, Arme, CHARGE_MIN_MS, COOLDOWN_ATTAQUE_MS, DEGATS_MAINS_NUES_MIN, DURABILITE_PAR_FRAPPE,
    MAINS_NUES,
};
use crate::gameplay::character_stats;
use crate::gameplay::equipement::{self, Usure};
use crate::gameplay::stuff_manager::Inventaire;
use crate::gameplay::tresor::{ArtefactTire, Tresor};
use crate::network::packet::PacketType;
use crate::world::world::{Position, World};

// ============================================================
// TYPES
// ============================================================

#[derive(Debug, Deserialize)]
struct Requete {
    action: String,
    arme: String,
    x: f64,
    y: f64,
    #[serde(default)]
    charge_ms: u64,
}

/// Une attaque demandée par un joueur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Demande {
    pub arme: Arme,
    pub curseur: (f64, f64),
    pub charge_ms: u64,
    /// Frappe sans arme (attaque de contact) : seulement si aucune arme n'est
    /// équipée.
    pub mains_nues: bool,
}

/// Les deux jets de l'attaque (le d100 ne sert que si l'attaque touche).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Jets {
    pub d20: i64,
    pub d100: i64,
}

impl Jets {
    pub fn tirer() -> Self {
        let mut rng = rand::rng();

        Self {
            d20: rng.random_range(1..=20),
            d100: rng.random_range(1..=100),
        }
    }
}

/// Refus d'une attaque : rien n'a été dépensé.
#[derive(Debug, Clone, PartialEq)]
pub struct Refus {
    pub message: String,
    /// Recharge restante, si c'est la cause du refus.
    pub cooldown_restant_ms: Option<u64>,
}

impl Refus {
    fn nouveau(message: impl Into<String>) -> Self {
        Self { message: message.into(), cooldown_restant_ms: None }
    }
}

impl From<sqlx::Error> for Refus {
    fn from(e: sqlx::Error) -> Self {
        error!("COMBAT: erreur SQL : {}", e);
        Self::nouveau("Erreur serveur")
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CibleResultat {
    pub id: u64,
    pub niv: i64,
    pub def: i64,
    pub touche: bool,
    pub degats: i64,
    pub critique: bool,
    pub hp_restant: i64,
    pub mort: bool,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone)]
pub struct Gain {
    pub monstre: u64,
    pub xp: i64,
    pub butin: Option<ArtefactTire>,
}

#[derive(Debug, Clone)]
pub struct Resultat {
    pub arme: Arme,
    pub d20: i64,
    pub attaque: f64,
    pub total: i64,
    pub d100: Option<i64>,
    pub cibles: Vec<CibleResultat>,
    pub mana_depense: f64,
    pub gains: Vec<Gain>,
    pub niv_avant: i64,
    pub niv: i64,
    pub affixes_gagnes: i64,
    /// Dégâts gagnés par catégorie grâce aux kills (affixe).
    pub bonus_kill: i64,
    pub mains_nues: bool,
    /// Durabilité perdue par l'arme à cette frappe (`None` à mains nues).
    pub usure: Option<Usure>,
}

// ============================================================
// RÉSOLUTION
// ============================================================

/// Résout une attaque avec des jets donnés.
///
/// `centre` est le centre du joueur dans le monde. Ne diffuse rien : voir
/// `traiter`.
pub async fn resoudre(
    pool: &SqlitePool,
    etat: &Mutex<EtatCombat>,
    account_id: i64,
    session: Uuid,
    centre: (f64, f64),
    demande: Demande,
    jets: Jets,
) -> Result<Resultat, Refus> {
    let arme = demande.arme;

    // ----- 1. l'arme est équipée et en état (ou aucune arme : mains nues) -----
    let portes = equipement::portes(pool, account_id).await?;
    let a_une_arme = portes
        .iter()
        .any(|o| Arme::depuis_emplacement(&o.emplacement).is_some() && o.durabilite > 0);

    if demande.mains_nues {
        if a_une_arme {
            return Err(Refus::nouveau(
                "Vous avez une arme équipée : les mains nues sont réservées à qui n'en a pas",
            ));
        }
    } else if !portes
        .iter()
        .any(|o| o.emplacement == arme.emplacement() && o.durabilite > 0)
    {
        return Err(Refus::nouveau("Aucune arme en état dans cet emplacement"));
    }

    let stats = character_stats::snapshot(pool, account_id).await?;
    let nombre = |cle: &str| stats[cle].as_f64().unwrap_or(0.0);
    let niv = nombre("niv") as i64;

    if nombre("hp") <= 0.0 {
        return Err(Refus::nouveau("Vous êtes à terre"));
    }

    if arme.demande_charge() && demande.charge_ms < CHARGE_MIN_MS {
        return Err(Refus::nouveau("Bandez l'arc plus longtemps avant de tirer"));
    }

    let cout_mana = arme.cout_mana(niv);

    if nombre("mp") < cout_mana {
        return Err(Refus::nouveau(format!("Pas assez de mana ({cout_mana} requis)")));
    }

    // ----- 2. recharge et cibles ; la recharge démarre tout de suite -----
    let ids = {
        let mut combat = etat.lock().await;
        let maintenant = combat.maintenant_ms();

        if let Err(reste) = combat.verifier_cooldown(session, maintenant) {
            return Err(Refus {
                message: format!("Recharge : encore {:.1} s", reste as f64 / 1000.0),
                cooldown_restant_ms: Some(reste),
            });
        }

        let ids = regles::choisir_cibles(
            &combat.cibles(),
            demande.curseur,
            centre,
            arme.portee_px(nombre("portee")),
        );

        if ids.is_empty() {
            return Err(Refus::nouveau("Aucune cible à portée"));
        }

        combat.demarrer_cooldown(session, maintenant);
        ids
    };

    // ----- 3. le mana (la recharge est rendue s'il manque) -----
    if cout_mana > 0.0 && !character_stats::depenser_mana(pool, account_id, cout_mana).await? {
        etat.lock().await.oublier_joueur(session);
        return Err(Refus::nouveau(format!("Pas assez de mana ({cout_mana} requis)")));
    }

    // ----- 4. jets et dégâts -----
    let attaque = nombre(arme.cle_attaque());
    let total = jets.d20 + attaque as i64;
    let degats_arme = if demande.mains_nues {
        (nombre(arme.cle_degats()) as i64).max(DEGATS_MAINS_NUES_MIN)
    } else {
        nombre(arme.cle_degats()) as i64
    };
    let mut cibles = Vec::new();
    let mut d100_utilise = None;

    {
        let mut combat = etat.lock().await;

        for id in ids {
            let Some(monstre) = combat.monstres.get_mut(&id) else {
                continue; // tué entre-temps par un autre joueur
            };

            let touche = regles::touche(jets.d20, attaque, monstre.def as f64);
            let mut degats = 0;
            let mut critique = false;

            if touche {
                d100_utilise = Some(jets.d100);
                critique = regles::est_critique(jets.d100, nombre("taux_critique"));
                degats = if critique {
                    regles::degats_critique(degats_arme, nombre("critique"))
                } else {
                    degats_arme
                };
                monstre.hp = (monstre.hp - degats).max(0);
            }

            let (x, y) = monstre.centre();

            cibles.push(CibleResultat {
                id,
                niv: monstre.niv,
                def: monstre.def,
                touche,
                degats,
                critique,
                hp_restant: monstre.hp,
                mort: monstre.hp <= 0,
                x,
                y,
            });
        }

        for cible in cibles.iter().filter(|c| c.mort) {
            combat.monstres.remove(&cible.id);

            // Délai de réapparition : pas de nouvelle horde juste après un kill.
            let maintenant = combat.maintenant_ms();
            combat.monstre_tue(maintenant);
        }
    }

    // ----- 4 bis. la frappe use l'arme (à 0, elle disparaît) -----
    let usure = if demande.mains_nues {
        None
    } else {
        match equipement::user_emplacement(pool, account_id, arme.emplacement(), DURABILITE_PAR_FRAPPE).await {
            Ok(usure) => usure,
            Err(e) => {
                error!("COMBAT: usure de l'arme impossible : {}", e);
                None
            }
        }
    };

    // ----- 5. gains des monstres tués -----
    let mut niv_courant = niv;
    let mut affixes_gagnes = 0;
    let mut bonus_kill = 0;
    let mut gains = Vec::new();

    for cible in cibles.iter().filter(|c| c.mort) {
        let xp = regles::xp_monstre(cible.niv, niv_courant);

        match character_stats::add_xp(pool, account_id, xp).await {
            Ok(r) => {
                niv_courant = r.niv;
                affixes_gagnes += r.affixes_gagnes;
            }
            Err(e) => error!("COMBAT: XP impossible : {}", e),
        }

        match character_stats::enregistrer_kill(pool, account_id).await {
            Ok(exemplaires) => bonus_kill = exemplaires,
            Err(e) => error!("COMBAT: bonus de kill impossible : {}", e),
        }

        gains.push(Gain {
            monstre: cible.id,
            xp,
            butin: tirer_butin(pool, account_id).await,
        });
    }

    Ok(Resultat {
        arme,
        d20: jets.d20,
        attaque,
        total,
        d100: d100_utilise,
        cibles,
        mana_depense: cout_mana,
        gains,
        niv_avant: niv,
        niv: niv_courant,
        affixes_gagnes,
        bonus_kill,
        mains_nues: demande.mains_nues,
        usure,
    })
}

async fn ressusciter(world: &World, pool: &SqlitePool, session: Uuid, account_id: i64) -> Value {
    match character_stats::relever_si_ko(pool, account_id).await {
        Ok(true) => {
            let position = {
                let mut rng = rand::rng();
                Position::new(rng.random_range(0..100), rng.random_range(0..100), 0)
            };
            world.set_position(session, position).await;
            world.broadcast_player_state(session, position);
            json!({ "action": "respawn", "ok": true })
        }
        Ok(false) => json!({ "action": "respawn", "ok": false, "message": "Vous n'êtes pas mort" }),
        Err(e) => {
            error!("COMBAT: résurrection impossible : {}", e);
            json!({ "action": "respawn", "ok": false, "message": "Erreur serveur" })
        }
    }
}

/// Boule de feu : 1d20 + attaque magique contre la DEF de chaque monstre du
/// rayon, puis dégâts magiques (et critique) sur ceux qui sont touchés.
async fn boule_de_feu(
    world: &World,
    pool: &SqlitePool,
    session: Uuid,
    account_id: i64,
    cible: (f64, f64),
) -> Value {
    let echec = |message: &str| json!({ "action": "fireball", "ok": false, "message": message });

    let Some(p) = world.get_position(session).await else {
        return echec("Joueur absent de la carte");
    };
    let centre = (
        f64::from(p.x) + regles::TAILLE_JOUEUR / 2.0,
        f64::from(p.y) + regles::TAILLE_JOUEUR / 2.0,
    );
    let (Ok(stats), Ok(rang)) = (
        character_stats::snapshot(pool, account_id).await,
        character_stats::rang_feu(pool, account_id).await,
    ) else {
        return echec("Erreur serveur");
    };
    let nombre = |cle: &str| stats[cle].as_f64().unwrap_or(0.0);
    if nombre("hp") <= 0.0 {
        return echec("Vous êtes à terre");
    }
    if nombre("mp") < regles::BOULE_COUT_MANA {
        return echec("Pas assez de mana (5 requis)");
    }

    // L'épicentre est ramené dans la portée.
    let (dx, dy) = (cible.0 - centre.0, cible.1 - centre.1);
    let distance = dx.hypot(dy);
    let portee = Arme::Magique.portee_px(nombre("portee"));
    let k = if distance > portee { portee / distance } else { 1.0 };
    let (x, y) = (centre.0 + dx * k, centre.1 + dy * k);
    let rayon = regles::rayon_boule(rang);
    let base = regles::BOULE_DEGATS_BASE + nombre("degats_magique") as i64;
    let attaque = nombre("att_magique");
    let jets = Jets::tirer();
    let critique = regles::est_critique(jets.d100, nombre("taux_critique"));

    let touches: Vec<(u64, i64, i64, i64, f64, f64, bool)> = {
        let mut combat = world.combat.lock().await;
        let maintenant = combat.maintenant_ms();
        if let Err(reste) = combat.verifier_cooldown(session, maintenant) {
            return json!({ "action": "fireball", "ok": false, "message": "Recharge en cours",
                           "cooldown_restant_ms": reste });
        }
        if !combat.monstres.values().any(|m| {
            let c = m.centre();
            (c.0 - x).hypot(c.1 - y) <= rayon
        }) {
            return echec("Aucune cible dans l'explosion");
        }
        // Verrou gardé : le mana est pris avant d'infliger les dégâts.
        if !matches!(
            character_stats::depenser_mana(pool, account_id, regles::BOULE_COUT_MANA).await,
            Ok(true)
        ) {
            return echec("Pas assez de mana (5 requis)");
        }
        combat.demarrer_cooldown(session, maintenant);

        let mut touches = Vec::new();
        for m in combat.monstres.values_mut() {
            let c = m.centre();
            let d = (c.0 - x).hypot(c.1 - y);
            if d <= rayon {
                let touche = regles::touche(jets.d20, attaque, m.def as f64);
                let mut degats = 0;
                if touche {
                    degats = regles::degats_boule(base, d, rang);
                    if critique {
                        degats = regles::degats_critique(degats, nombre("critique"));
                    }
                    m.hp = (m.hp - degats).max(0);
                }
                touches.push((m.id, m.niv, degats, m.hp, c.0, c.1, touche));
            }
        }
        for t in touches.iter().filter(|t| t.3 <= 0) {
            combat.monstres.remove(&t.0);
            combat.monstre_tue(maintenant);
        }
        touches
    };

    diffuser(world, PacketType::CombatEvent,
        &json!({ "type": "boule_de_feu", "x": x, "y": y, "rayon": rayon }));

    let niv_avant = nombre("niv") as i64;
    let (mut niv, mut affixes, mut tues, mut butin) = (niv_avant, 0, 0, Vec::new());

    for (id, niv_monstre, degats, hp, mx, my, touche) in &touches {
        diffuser(world, PacketType::CombatEvent, &json!({
            "type": if *touche { "monstre_touche" } else { "monstre_rate" },
            "monstre": id, "degats": degats,
            "critique": *touche && critique, "hp": hp, "x": mx, "y": my,
        }));
        if *hp > 0 {
            continue;
        }
        tues += 1;
        diffuser(world, PacketType::CombatEvent, &json!({
            "type": "monstre_mort", "monstre": id, "session": session.to_string(), "x": mx, "y": my,
        }));
        match character_stats::add_xp(pool, account_id, regles::xp_monstre(*niv_monstre, niv)).await {
            Ok(r) => {
                niv = r.niv;
                affixes += r.affixes_gagnes;
            }
            Err(e) => error!("COMBAT: XP impossible : {}", e),
        }
        if let Err(e) = character_stats::enregistrer_kill(pool, account_id).await {
            error!("COMBAT: bonus de kill impossible : {}", e);
        }
        if let Some(a) = tirer_butin(pool, account_id).await {
            butin.push(json_butin(&a));
        }
    }

    json!({
        "action": "fireball", "ok": true,
        "message": format!("Boule de feu : jet {} + {}, {} touché(s), {} tué(s)",
            jets.d20, attaque as i64, touches.iter().filter(|t| t.6).count(), tues),
        "cooldown_ms": COOLDOWN_ATTAQUE_MS,
        "niv": niv, "niveaux_gagnes": niv - niv_avant,
        "affixes_gagnes": affixes, "butin": butin,
    })
}

/// Nombre maximal de tirages pour un même monstre : certaines entrées des
/// tables de butin ne correspondent à aucun objet de `objets_dispo` (le tirage
/// renvoie alors un nom de catégorie) et ne peuvent pas être ajoutées.
const ESSAIS_BUTIN: usize = 20;

/// Butin d'un monstre : une rareté tirée selon `regles::BUTIN`, puis un objet
/// dans la table de cette rareté du trésor, ajouté à l'inventaire du tueur.
///
/// Si l'objet tiré ne peut pas être ajouté, on tire à nouveau (au plus
/// `ESSAIS_BUTIN` fois) au lieu de laisser le joueur sans butin.
pub async fn tirer_butin(pool: &SqlitePool, account_id: i64) -> Option<ArtefactTire> {
    for _ in 0..ESSAIS_BUTIN {
        let rarete = {
            let mut rng = rand::rng();
            regles::rarete_butin(&mut rng)
        };

        let artefact = match Tresor::new().tirer_butin(pool, account_id, rarete).await {
            Ok(artefact) => artefact,
            Err(e) => {
                error!("COMBAT: tirage du butin impossible : {}", e);
                return None;
            }
        };

        let ajout = match Inventaire::new(pool.clone(), account_id).await {
            Ok(mut inventaire) => inventaire.ajouter_artefact(&artefact).await,
            Err(e) => Err(e),
        };

        match ajout {
            Ok(_) => return Some(artefact),
            Err(e) => warn!("COMBAT: butin « {} » non ajouté, nouveau tirage : {}", artefact.nom, e),
        }
    }

    None
}

// ============================================================
// REQUÊTE RÉSEAU
// ============================================================

fn nom_arme(arme: Arme, mains_nues: bool) -> &'static str {
    if mains_nues { MAINS_NUES } else { arme.emplacement() }
}

fn json_butin(artefact: &ArtefactTire) -> Value {
    json!({
        "nom": artefact.nom,
        "quantite": artefact.quantite,
        "rarete": artefact.rarete.map(|r| r.label()),
        "rang": artefact.rank.map(|r| r.label()),
    })
}

/// Texte récapitulatif de l'attaque, affiché au joueur.
pub fn resume(resultat: &Resultat) -> String {
    let mut morceaux = Vec::new();

    for cible in &resultat.cibles {
        if !cible.touche {
            morceaux.push(format!("raté (niv {})", cible.niv));
        } else if cible.mort {
            morceaux.push(format!("{} dégâts, tué !", cible.degats));
        } else {
            morceaux.push(format!(
                "{}{} dégâts",
                cible.degats,
                if cible.critique { " (critique)" } else { "" }
            ));
        }
    }

    let xp: i64 = resultat.gains.iter().map(|g| g.xp).sum();

    let mut texte = format!("1d20 {} : {}", resultat.d20, morceaux.join(", "));

    if xp > 0 {
        texte += &format!(" | +{xp} XP");
    }

    if resultat.niv > resultat.niv_avant {
        texte += &format!(" | niveau {} !", resultat.niv);
    }

    if let Some(usure) = resultat.usure.as_ref().filter(|u| u.detruit) {
        texte += &format!(" | votre {} se brise !", usure.nom);
    }

    texte
}

/// Traite un paquet CombatRequest : résout l'attaque, diffuse ses effets aux
/// clients et retourne la réponse du joueur (JSON).
pub async fn traiter(
    world: &World,
    pool: &SqlitePool,
    session: Uuid,
    account_id: i64,
    payload: &[u8],
) -> Vec<u8> {
    let reponse = executer(world, pool, session, account_id, payload).await;

    serde_json::to_vec(&reponse)
        .unwrap_or_else(|_| br#"{"ok":false,"message":"Erreur serveur"}"#.to_vec())
}

async fn executer(
    world: &World,
    pool: &SqlitePool,
    session: Uuid,
    account_id: i64,
    payload: &[u8],
) -> Value {
    let echec = |message: &str| json!({ "action": "attack", "ok": false, "message": message });

    if let Ok(v) = serde_json::from_slice::<Value>(payload) {
        match v["action"].as_str() {
            Some("respawn") => return ressusciter(world, pool, session, account_id).await,
            Some("fireball") => {
                let (Some(x), Some(y)) = (v["x"].as_f64(), v["y"].as_f64()) else {
                    return json!({ "action": "fireball", "ok": false, "message": "Requête invalide" });
                };
                return boule_de_feu(world, pool, session, account_id, (x, y)).await;
            }
            _ => {}
        }
    }

    let Ok(requete) = serde_json::from_slice::<Requete>(payload) else {
        return echec("Requête invalide");
    };

    if requete.action != "attack" {
        return echec("Action inconnue");
    }

    let mains_nues = requete.arme == MAINS_NUES;

    let Some(arme) = (if mains_nues {
        Some(Arme::Contact)
    } else {
        Arme::depuis_emplacement(&requete.arme)
    }) else {
        return echec("Arme inconnue");
    };

    if !(requete.x.is_finite() && requete.y.is_finite()) {
        return echec("Requête invalide");
    }

    let Some(position) = world.get_position(session).await else {
        return echec("Joueur absent de la carte");
    };

    let centre = (
        f64::from(position.x) + regles::TAILLE_JOUEUR / 2.0,
        f64::from(position.y) + regles::TAILLE_JOUEUR / 2.0,
    );

    let demande = Demande {
        arme,
        curseur: (requete.x, requete.y),
        charge_ms: requete.charge_ms,
        mains_nues,
    };

    let resultat = match resoudre(pool, &world.combat, account_id, session, centre, demande, Jets::tirer()).await {
        Ok(resultat) => resultat,
        Err(refus) => {
            return json!({
                "action": "attack",
                "ok": false,
                "message": refus.message,
                "cooldown_restant_ms": refus.cooldown_restant_ms,
            });
        }
    };

    // ----- effets visibles par tous les joueurs -----
    diffuser(
        world,
        PacketType::CombatEvent,
        &json!({
            "type": "attaque",
            "session": session.to_string(),
            "arme": nom_arme(arme, mains_nues),
            "px": centre.0,
            "py": centre.1,
            "x": requete.x,
            "y": requete.y,
        }),
    );

    for cible in &resultat.cibles {
        diffuser(
            world,
            PacketType::CombatEvent,
            &json!({
                "type": if cible.touche { "monstre_touche" } else { "monstre_rate" },
                "monstre": cible.id,
                "degats": cible.degats,
                "critique": cible.critique,
                "hp": cible.hp_restant,
                "x": cible.x,
                "y": cible.y,
            }),
        );

        if cible.mort {
            diffuser(
                world,
                PacketType::CombatEvent,
                &json!({
                    "type": "monstre_mort",
                    "monstre": cible.id,
                    "session": session.to_string(),
                    "x": cible.x,
                    "y": cible.y,
                }),
            );
        }
    }

    if let Some(usure) = resultat.usure.as_ref().filter(|u| u.detruit) {
        diffuser(
            world,
            PacketType::CombatEvent,
            &json!({
                "type": "equipement_detruit",
                "session": session.to_string(),
                "nom": usure.nom,
            }),
        );
    }

    // ----- réponse du joueur -----
    json!({
        "action": "attack",
        "ok": true,
        "message": resume(&resultat),
        "cooldown_ms": COOLDOWN_ATTAQUE_MS,
        "arme": nom_arme(arme, mains_nues),
        "mains_nues": mains_nues,
        // Durabilité perdue par l'arme à cette frappe.
        "usure": resultat.usure.as_ref().map(|u| json!({
            "nom": u.nom, "perte": u.perte, "restante": u.restante, "detruit": u.detruit,
        })),
        "jet": { "d20": resultat.d20, "attaque": resultat.attaque, "total": resultat.total, "d100": resultat.d100 },
        "mana_depense": resultat.mana_depense,
        "cibles": resultat.cibles.iter().map(|c| json!({
            "id": c.id, "niv": c.niv, "def": c.def, "touche": c.touche,
            "degats": c.degats, "critique": c.critique, "hp": c.hp_restant, "mort": c.mort,
        })).collect::<Vec<_>>(),
        "xp": resultat.gains.iter().map(|g| g.xp).sum::<i64>(),
        "niv": resultat.niv,
        "niveaux_gagnes": resultat.niv - resultat.niv_avant,
        "affixes_gagnes": resultat.affixes_gagnes,
        "bonus_kill": resultat.bonus_kill,
        "butin": resultat.gains.iter().filter_map(|g| g.butin.as_ref().map(json_butin)).collect::<Vec<_>>(),
    })
}

// ============================================================
// TESTS
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::combat::regles::NouveauMonstre;
    use crate::gameplay::objets::{Rank, Rarete};
    use crate::gameplay::tresor::ArtefactTire;
    use sqlx::sqlite::SqlitePoolOptions;

    /// Centre du joueur de tous les tests.
    const CENTRE: (f64, f64) = (115.0, 115.0);

    /// Les affixes sont tirés au sort : les tests en imposent un.
    async fn fixer_affixe(pool: &SqlitePool, compte: i64, nom: &str) {
        sqlx::query("UPDATE character_stats SET affixs = json_array(?) WHERE account_id = ?")
            .bind(nom).bind(compte).execute(pool).await.unwrap();
    }

    async fn base_prete() -> (SqlitePool, i64) {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();

        sqlx::migrate!("./migrations").run(&pool).await.unwrap();

        sqlx::query("INSERT INTO users (user_id, email, password_hash) VALUES ('u1', 'a@b.c', 'x')")
            .execute(&pool).await.unwrap();

        // Compte n°1 : Épéiste (FOR 17, DEX 14...), il reçoit l'affixe unique.
        let compte: i64 = sqlx::query_scalar(
            "INSERT INTO accounts (user_id, account_name, class_name, role_id)
             VALUES ('u1', 'Test', 'Épéiste', (SELECT role_id FROM roles LIMIT 1))
             RETURNING account_id",
        )
        .fetch_one(&pool).await.unwrap();

        // Les affixes sont tirés au sort à la création des stats : on les
        // neutralise pour que les tests soient déterministes (un test qui en
        // a besoin impose le sien avec `fixer_affixe`).
        stats(&pool, compte).await;
        fixer_affixe(&pool, compte, "Aucun").await;

        (pool, compte)
    }

    async fn equiper_arme(pool: &SqlitePool, compte: i64, nom: &str, type_objet: &str) -> i64 {
        let existe: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM objets_dispo WHERE nom = ?")
            .bind(nom).fetch_one(pool).await.unwrap();

        if existe == 0 {
            sqlx::query(
                "INSERT INTO objets_dispo (nom, type, image_path, prix_base, est_empilable)
                 VALUES (?, ?, 'x.png', 10, 0)",
            )
            .bind(nom).bind(type_objet).execute(pool).await.unwrap();
        }

        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_artefact(&ArtefactTire {
            nom: nom.to_string(),
            quantite: 1,
            rarete: Some(Rarete::Commun),
            rank: Some(Rank::G),
        })
        .await
        .unwrap();

        let stuff: i64 = sqlx::query_scalar("SELECT MAX(stuff_id) FROM stuff WHERE account_id = ?")
            .bind(compte).fetch_one(pool).await.unwrap();

        equipement::equiper(pool, compte, stuff).await.unwrap();
        stuff
    }

    fn demande(arme: Arme, x: f64, y: f64) -> Demande {
        Demande { arme, curseur: (x, y), charge_ms: 0, mains_nues: false }
    }

    fn jets(d20: i64, d100: i64) -> Jets {
        Jets { d20, d100 }
    }

    async fn combat_avec(niveaux: &[(i64, f64, f64)]) -> Mutex<EtatCombat> {
        let mut etat = EtatCombat::new();
        let nouveaux: Vec<NouveauMonstre> = niveaux
            .iter()
            .map(|(niv, x, y)| NouveauMonstre { niv: *niv, x: *x, y: *y })
            .collect();
        etat.ajouter(&nouveaux, 0);

        Mutex::new(etat)
    }

    async fn stats(pool: &SqlitePool, compte: i64) -> Value {
        character_stats::snapshot(pool, compte).await.unwrap()
    }

    #[tokio::test]
    async fn une_attaque_qui_touche_inflige_les_degats_de_l_arme() {
        let (pool, compte) = base_prete().await;
        // Épée de bois, Commun, rang G, niveau 1 : 3 dégâts de contact.
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        let session = Uuid::new_v4();

        let r = resoudre(&pool, &etat, compte, session, CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 50))
            .await
            .unwrap();

        // 1d20 (10) + attaque de contact = total, comparé à la DEF 7 du monstre.
        let att = stats(&pool, compte).await["att_contact"].as_f64().unwrap();
        assert!(att >= 18.0); // FOR 17 + niveau 1 (+ la stat FOR de l'épée)
        assert_eq!((r.d20, r.attaque, r.total), (10, att, 10 + att as i64));
        assert_eq!(r.cibles.len(), 1);
        let cible = &r.cibles[0];
        assert!(cible.touche && !cible.critique && !cible.mort);
        assert_eq!(cible.degats, 3);
        assert_eq!(cible.hp_restant, 7);
        assert_eq!(r.d100, Some(50));

        // Les dégâts sont bien enregistrés sur le monstre.
        assert_eq!(etat.lock().await.monstres[&1].hp, 7);
    }

    #[tokio::test]
    async fn le_critique_ajoute_le_bonus_de_critique() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        // Taux de critique 5 % (d100 de 96 à 100) et +2 de critique.
        stats(&pool, compte).await;
        sqlx::query("UPDATE character_stats SET taux_critique = 5, critique = 2 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();

        // d100 = 96 : critique, dégâts de l'arme + critique = 3 + 2.
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 96))
            .await
            .unwrap();
        assert!(r.cibles[0].critique);
        assert_eq!(r.cibles[0].degats, 12);

        // d100 = 95 : pas de critique, dégâts de l'arme seuls.
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 95))
            .await
            .unwrap();
        assert!(!r.cibles[0].critique);
        assert_eq!(r.cibles[0].degats, 3);
    }

    #[tokio::test]
    async fn une_attaque_qui_ne_touche_pas_ne_fait_aucun_degat_et_ne_lance_pas_le_critique() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        etat.lock().await.monstres.get_mut(&1).unwrap().def = 100; // hors de portée du jet

        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(20, 100))
            .await
            .unwrap();

        assert!(!r.cibles[0].touche);
        assert_eq!(r.cibles[0].degats, 0);
        assert_eq!(r.d100, None);
        assert_eq!(etat.lock().await.monstres[&1].hp, 10);
        // La recharge a quand même démarré.
        assert!(etat.lock().await.verifier_cooldown(Uuid::nil(), 0).is_ok());
    }

    #[tokio::test]
    async fn la_recharge_d_une_demi_seconde_bloque_la_seconde_attaque() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        let session = Uuid::new_v4();
        let d = demande(Arme::Contact, 115.0, 115.0);

        resoudre(&pool, &etat, compte, session, CENTRE, d, jets(10, 50)).await.unwrap();

        let refus = resoudre(&pool, &etat, compte, session, CENTRE, d, jets(10, 50)).await.unwrap_err();
        let reste = refus.cooldown_restant_ms.expect("recharge");
        assert!(reste > 0 && reste <= 500, "reste = {reste}");
        assert!(refus.message.contains("Recharge"));

        // Un autre joueur n'est pas concerné par la recharge du premier.
        resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, d, jets(10, 50)).await.unwrap();
    }

    #[tokio::test]
    async fn sans_cible_a_portee_rien_n_est_depense() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let session = Uuid::new_v4();

        // Aucun monstre : refus, et la recharge ne démarre pas.
        let etat = combat_avec(&[]).await;
        let refus = resoudre(&pool, &etat, compte, session, CENTRE, demande(Arme::Contact, 300.0, 300.0), jets(10, 50))
            .await
            .unwrap_err();
        assert_eq!(refus.message, "Aucune cible à portée");
        assert!(etat.lock().await.verifier_cooldown(session, 0).is_ok());

        // Un monstre trop loin pour l'épée (70 px) : même chose.
        let etat = combat_avec(&[(1, 600.0, 600.0)]).await;
        let refus = resoudre(&pool, &etat, compte, session, CENTRE, demande(Arme::Contact, 615.0, 615.0), jets(10, 50))
            .await
            .unwrap_err();
        assert_eq!(refus.message, "Aucune cible à portée");
        assert!(refus.cooldown_restant_ms.is_none());
    }

    #[tokio::test]
    async fn il_faut_une_arme_equipee_en_etat_dans_l_emplacement_choisi() {
        let (pool, compte) = base_prete().await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        let d = demande(Arme::Contact, 115.0, 115.0);

        // Aucune arme.
        let refus = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, d, jets(10, 50)).await.unwrap_err();
        assert!(refus.message.contains("Aucune arme"));

        // Une épée équipée ne permet pas de tirer à l'arc.
        let epee = equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let refus = resoudre(
            &pool, &etat, compte, Uuid::new_v4(), CENTRE,
            Demande { arme: Arme::Distance, curseur: (115.0, 115.0), charge_ms: 2_000, mains_nues: false }, jets(10, 50),
        )
        .await
        .unwrap_err();
        assert!(refus.message.contains("Aucune arme"));

        // Une arme cassée ne sert plus.
        sqlx::query("UPDATE equipment SET durability = 0 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        let refus = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, d, jets(10, 50)).await.unwrap_err();
        assert!(refus.message.contains("Aucune arme"));
    }

    #[tokio::test]
    async fn un_arc_doit_etre_bande_avant_de_tirer() {
        let (pool, compte) = base_prete().await;
        // Arc en bois : 3 dégâts à distance, portée 150 px.
        equiper_arme(&pool, compte, "arc de bois", "armes").await;
        let etat = combat_avec(&[(1, 250.0, 100.0)]).await;
        let session = Uuid::new_v4();

        let court = Demande { arme: Arme::Distance, curseur: (265.0, 115.0), charge_ms: 300, mains_nues: false };
        let refus = resoudre(&pool, &etat, compte, session, CENTRE, court, jets(10, 50)).await.unwrap_err();
        assert!(refus.message.contains("Bandez"));
        // Un tir refusé ne démarre pas la recharge.
        assert!(etat.lock().await.verifier_cooldown(session, 0).is_ok());

        let bande = Demande { charge_ms: CHARGE_MIN_MS, ..court };
        let r = resoudre(&pool, &etat, compte, session, CENTRE, bande, jets(10, 50)).await.unwrap();
        assert_eq!(r.cibles[0].degats, 3);
        assert_eq!(r.arme, Arme::Distance);
        // Le tir de l'arc se joue avec l'attaque à distance, pas celle de contact.
        let stats_arc = stats(&pool, compte).await;
        assert_eq!(r.attaque, stats_arc["att_distance"].as_f64().unwrap());
    }

    #[tokio::test]
    async fn une_attaque_magique_retire_le_niveau_du_joueur_en_mana() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "bâton de bois", "armes").await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        let session = Uuid::new_v4();
        let d = demande(Arme::Magique, 115.0, 115.0);

        let avant = stats(&pool, compte).await["mp"].as_f64().unwrap();
        let niv = stats(&pool, compte).await["niv"].as_f64().unwrap();

        let r = resoudre(&pool, &etat, compte, session, CENTRE, d, jets(10, 50)).await.unwrap();
        assert_eq!(r.mana_depense, niv);
        assert_eq!(stats(&pool, compte).await["mp"].as_f64().unwrap(), avant - niv);

        // Plus de mana : refus, et la recharge n'est pas consommée.
        sqlx::query("UPDATE character_stats SET mp = 0 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();
        etat.lock().await.oublier_joueur(session);
        let refus = resoudre(&pool, &etat, compte, session, CENTRE, d, jets(10, 50)).await.unwrap_err();
        assert!(refus.message.contains("mana"), "{}", refus.message);
        assert!(etat.lock().await.verifier_cooldown(session, 0).is_ok());

        // Les autres armes ne coûtent rien.
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let r = resoudre(&pool, &etat, compte, session, CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 50))
            .await
            .unwrap();
        assert_eq!(r.mana_depense, 0.0);
    }

    #[tokio::test]
    async fn on_frappe_les_cibles_les_plus_proches_du_curseur() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        // Deux monstres collés (le curseur est entre eux) et un troisième plus loin.
        let etat = combat_avec(&[(1, 100.0, 100.0), (1, 130.0, 100.0), (1, 150.0, 150.0)]).await;

        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, demande(Arme::Contact, 130.0, 115.0), jets(10, 50))
            .await
            .unwrap();

        let ids: Vec<u64> = r.cibles.iter().map(|c| c.id).collect();
        assert!(ids.contains(&1) && ids.contains(&2), "{ids:?}");
        assert!(r.cibles.iter().all(|c| c.touche && c.degats == 3));
        assert_eq!(etat.lock().await.monstres[&1].hp, 7);
        assert_eq!(etat.lock().await.monstres[&2].hp, 7);
    }

    #[tokio::test]
    async fn tuer_un_monstre_donne_xp_bonus_de_degats_et_butin() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        stats(&pool, compte).await;
        fixer_affixe(&pool, compte, "Massacre").await;
        // Monstre de niveau 3 (30 PV) réduit à 3 PV : le coup de 3 le tue.
        let etat = combat_avec(&[(3, 100.0, 100.0)]).await;
        etat.lock().await.monstres.get_mut(&1).unwrap().hp = 3;

        let avant = stats(&pool, compte).await;
        let objets_avant: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(quantity), 0) FROM stuff WHERE account_id = ?")
            .bind(compte).fetch_one(&pool).await.unwrap();

        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 50))
            .await
            .unwrap();

        assert!(r.cibles[0].mort);
        assert!(etat.lock().await.monstres.is_empty()); // il disparaît de la carte

        // Joueur niveau 1, monstre niveau 3 : 10 XP + 20 % = 12.
        assert_eq!(r.gains.len(), 1);
        assert_eq!(r.gains[0].xp, 12);
        let apres = stats(&pool, compte).await;
        assert_eq!(apres["xp"].as_f64().unwrap(), avant["xp"].as_f64().unwrap() + 12.0);

        // Affixe unique : le kill augmente de 1 les dégâts de CHAQUE catégorie.
        assert_eq!(r.bonus_kill, 1);
        assert_eq!(apres["degats_contact"].as_f64().unwrap(), 3.0 + 1.0);
        assert_eq!(apres["degats_distance"].as_f64().unwrap(), 1.0);
        assert_eq!(apres["degats_feu"].as_f64().unwrap(), 1.0);
        assert_eq!(apres["degats_magique"].as_f64().unwrap(), 1.0);

        // Butin ajouté à l'inventaire.
        let butin = r.gains[0].butin.as_ref().expect("un butin est tiré");
        assert!(!butin.nom.is_empty() && butin.quantite >= 1);
        let objets_apres: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(quantity), 0) FROM stuff WHERE account_id = ?")
            .bind(compte).fetch_one(&pool).await.unwrap();
        assert_eq!(objets_apres, objets_avant + i64::from(butin.quantite));
    }

    #[tokio::test]
    async fn l_xp_baisse_quand_le_joueur_est_plus_fort_que_le_monstre() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        stats(&pool, compte).await;
        sqlx::query("UPDATE character_stats SET niv = 4 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();

        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        etat.lock().await.monstres.get_mut(&1).unwrap().hp = 1;

        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 50))
            .await
            .unwrap();

        // Joueur niveau 4, monstre niveau 1 : 10 XP - 30 % = 7.
        assert_eq!(r.gains[0].xp, 7);
    }

    #[tokio::test]
    async fn un_kill_peut_faire_passer_de_niveau() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let ancien_max = stats(&pool, compte).await["hp_max"].as_f64().unwrap();
        // Il manque 5 XP pour le niveau 2 (100 XP) ; un kill de niveau 1 en donne 10.
        sqlx::query("UPDATE character_stats SET xp = 95, hp = 5, mp = 1 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();

        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        etat.lock().await.monstres.get_mut(&1).unwrap().hp = 1;

        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 50))
            .await
            .unwrap();

        assert_eq!((r.niv_avant, r.niv), (1, 2));
        // Le compte n°1 gagne un exemplaire de l'affixe de plus.
        assert_eq!(r.affixes_gagnes, 1);
        assert!(resume(&r).contains("niveau 2"));

        // Récupération : +20 % de la vie et du mana maximaux.
        let apres = stats(&pool, compte).await;
        let hp_max = apres["hp_max"].as_f64().unwrap();
        assert!((apres["hp"].as_f64().unwrap() - (5.0 + 0.2 * ancien_max) * hp_max / ancien_max).abs() < 1e-6);
    }

    #[test]
    fn le_resume_decrit_l_attaque() {
        let resultat = Resultat {
            arme: Arme::Contact,
            d20: 12,
            attaque: 18.0,
            total: 30,
            d100: Some(99),
            cibles: vec![
                CibleResultat { id: 1, niv: 1, def: 7, touche: true, degats: 5, critique: true, hp_restant: 5, mort: false, x: 0.0, y: 0.0 },
                CibleResultat { id: 2, niv: 2, def: 9, touche: false, degats: 0, critique: false, hp_restant: 20, mort: false, x: 0.0, y: 0.0 },
            ],
            mana_depense: 0.0,
            gains: vec![],
            niv_avant: 1,
            niv: 1,
            affixes_gagnes: 0,
            bonus_kill: 0,
            mains_nues: false,
            usure: None,
        };

        let texte = resume(&resultat);
        assert!(texte.contains("1d20 12") && texte.contains("5 (critique) dégâts") || texte.contains("5 dégâts (critique)"), "{texte}");
        assert!(texte.contains("raté (niv 2)"), "{texte}");
    }

    // ----- la requête réseau complète, avec un vrai monde -----

    use crate::network::packet::{Packet, PacketType};
    use crate::world::world::{Position, World};

    /// Types et JSON des paquets diffusés jusqu'ici.
    fn paquets_recus(recepteur: &mut tokio::sync::broadcast::Receiver<Packet>) -> Vec<(PacketType, Value)> {
        let mut recus = Vec::new();

        while let Ok(paquet) = recepteur.try_recv() {
            let json = serde_json::from_slice(&paquet.payload).unwrap_or(Value::Null);
            recus.push((paquet.packet_type, json));
        }

        recus
    }

    #[tokio::test]
    async fn la_requete_json_attaque_diffuse_les_evenements_et_repond_a_l_attaquant() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;

        let world = World::new();
        let session = Uuid::new_v4();
        world.set_position(session, Position::new(100, 100, 0)).await;
        world.enregistrer_compte(session, compte).await;
        // Monstre niveau 1 à 3 PV, sous le curseur.
        world.combat.lock().await.ajouter(&[NouveauMonstre { niv: 1, x: 100.0, y: 100.0 }], 0);
        world.combat.lock().await.monstres.get_mut(&1).unwrap().hp = 3;

        let mut ecoute = world.tx.subscribe();

        let corps = br#"{"action":"attack","arme":"arme_contact","x":115,"y":115,"charge_ms":0}"#;
        let reponse: Value = serde_json::from_slice(&traiter(&world, &pool, session, compte, corps).await).unwrap();

        // Réponse de l'attaquant.
        assert_eq!(reponse["ok"], true, "{reponse}");
        assert_eq!(reponse["cooldown_ms"], 500);
        assert_eq!(reponse["cibles"][0]["mort"], true);
        assert_eq!(reponse["xp"], 10);
        assert!(reponse["message"].as_str().unwrap().contains("tué"));

        // Événements diffusés à tous : attaque, monstre touché, monstre mort.
        let types: Vec<String> = paquets_recus(&mut ecoute)
            .into_iter()
            .filter(|(t, _)| *t == PacketType::CombatEvent)
            .map(|(_, j)| j["type"].as_str().unwrap().to_string())
            .collect();
        assert_eq!(types, vec!["attaque", "monstre_touche", "monstre_mort"]);

        // Recharge de 0,5 s : la seconde attaque est refusée avec le temps restant.
        let corps = br#"{"action":"attack","arme":"arme_contact","x":115,"y":115}"#;
        let refus: Value = serde_json::from_slice(&traiter(&world, &pool, session, compte, corps).await).unwrap();
        assert_eq!(refus["ok"], false);
        assert!(refus["message"].as_str().unwrap().contains("Aucune cible") || refus["cooldown_restant_ms"].as_u64().is_some());
    }

    #[tokio::test]
    async fn la_boule_de_feu_fait_un_jet_et_un_kill_augmente_la_portee() {
        let (pool, compte) = base_prete().await;
        stats(&pool, compte).await;
        fixer_affixe(&pool, compte, "Portée").await;
        let avant = stats(&pool, compte).await;
        let world = World::new();
        let session = Uuid::new_v4();
        world.set_position(session, Position::new(100, 100, 0)).await;
        world.enregistrer_compte(session, compte).await;
        {
            let mut combat = world.combat.lock().await;
            combat.ajouter(&[NouveauMonstre { niv: 1, x: 100.0, y: 100.0 }], 0);
            let m = combat.monstres.get_mut(&1).unwrap();
            (m.hp, m.def) = (1, 0); // toujours touché et tué
        }

        let corps = br#"{"action":"fireball","x":115,"y":115}"#;
        let r: Value = serde_json::from_slice(&traiter(&world, &pool, session, compte, corps).await).unwrap();

        assert_eq!(r["ok"], true, "{r}");
        assert!(r["message"].as_str().unwrap().contains("jet"));
        let apres = stats(&pool, compte).await;
        assert_eq!(apres["portee"].as_f64().unwrap(), avant["portee"].as_f64().unwrap() + 1.0);
    }

    #[tokio::test]
    async fn les_requetes_invalides_sont_refusees_proprement() {
        let (pool, compte) = base_prete().await;
        let world = World::new();
        let session = Uuid::new_v4();

        let essai = |corps: &'static [u8]| {
            let (world, pool) = (world.clone(), pool.clone());
            async move {
                let reponse = traiter(&world, &pool, session, compte, corps).await;
                serde_json::from_slice::<Value>(&reponse).unwrap()
            }
        };

        for (corps, attendu) in [
            (&br#"pas du json"#[..], "Requête invalide"),
            (&br#"{"action":"attack","arme":"arme_contact"}"#[..], "Requête invalide"),
            (&br#"{"action":"voler","arme":"arme_contact","x":1,"y":1}"#[..], "Action inconnue"),
            (&br#"{"action":"attack","arme":"casque","x":1,"y":1}"#[..], "Arme inconnue"),
            // Joueur jamais apparu sur la carte.
            (&br#"{"action":"attack","arme":"arme_contact","x":1,"y":1}"#[..], "Joueur absent de la carte"),
        ] {
            let reponse = essai(corps).await;
            assert_eq!(reponse["ok"], false);
            assert_eq!(reponse["message"], attendu);
        }
    }

    #[tokio::test]
    async fn deux_joueurs_qui_visent_le_meme_monstre_ne_le_tuent_pas_deux_fois() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        etat.lock().await.monstres.get_mut(&1).unwrap().hp = 1;
        let d = demande(Arme::Contact, 115.0, 115.0);

        // Le premier joueur tue le monstre ; le second n'a plus rien à frapper.
        let premier = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, d, jets(10, 50)).await.unwrap();
        assert!(premier.cibles[0].mort);

        let second = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, d, jets(10, 50)).await.unwrap_err();
        assert_eq!(second.message, "Aucune cible à portée");
    }

    // ----- mains nues, usure de l'arme, délai après un kill -----

    fn mains_nues() -> Demande {
        Demande { arme: Arme::Contact, curseur: (115.0, 115.0), charge_ms: 0, mains_nues: true }
    }

    async fn durabilite(pool: &SqlitePool, stuff: i64) -> Option<i64> {
        sqlx::query_scalar("SELECT durability FROM equipment WHERE stuff_id = ?")
            .bind(stuff).fetch_optional(pool).await.unwrap()
    }

    #[tokio::test]
    async fn sans_arme_equipee_on_attaque_a_mains_nues() {
        let (pool, compte) = base_prete().await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;

        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, mains_nues(), jets(10, 50))
            .await
            .unwrap();

        // Attaque de contact, au moins 1 dégât, aucune usure, aucun mana.
        let att = stats(&pool, compte).await["att_contact"].as_f64().unwrap();
        assert_eq!((r.arme, r.attaque, r.mana_depense), (Arme::Contact, att, 0.0));
        assert!(r.mains_nues && r.usure.is_none());
        assert!(r.cibles[0].touche);
        assert_eq!(r.cibles[0].degats, regles::DEGATS_MAINS_NUES_MIN);
        assert_eq!(etat.lock().await.monstres[&1].hp, 10 - regles::DEGATS_MAINS_NUES_MIN);
    }

    #[tokio::test]
    async fn les_mains_nues_ont_aussi_la_recharge_d_une_demi_seconde() {
        let (pool, compte) = base_prete().await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        let session = Uuid::new_v4();

        resoudre(&pool, &etat, compte, session, CENTRE, mains_nues(), jets(10, 50)).await.unwrap();

        let refus = resoudre(&pool, &etat, compte, session, CENTRE, mains_nues(), jets(10, 50)).await.unwrap_err();
        let reste = refus.cooldown_restant_ms.expect("recharge");
        assert!(reste > 0 && reste <= COOLDOWN_ATTAQUE_MS, "reste = {reste}");
        assert_eq!(COOLDOWN_ATTAQUE_MS, 500);
    }

    #[tokio::test]
    async fn les_mains_nues_gagnent_le_bonus_de_kills_de_l_affixe() {
        let (pool, compte) = base_prete().await;
        stats(&pool, compte).await;
        sqlx::query("UPDATE character_stats SET bonus_degats_contact = 4 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();

        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, mains_nues(), jets(10, 50))
            .await
            .unwrap();

        assert_eq!(r.cibles[0].degats, 4);
    }

    #[tokio::test]
    async fn les_mains_nues_sont_refusees_quand_une_arme_est_equipee() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        let session = Uuid::new_v4();

        let refus = resoudre(&pool, &etat, compte, session, CENTRE, mains_nues(), jets(10, 50)).await.unwrap_err();
        assert!(refus.message.contains("arme équipée"), "{}", refus.message);
        // Rien n'est dépensé.
        assert!(etat.lock().await.verifier_cooldown(session, 0).is_ok());
        assert_eq!(etat.lock().await.monstres[&1].hp, 10);
    }

    #[tokio::test]
    async fn chaque_frappe_use_l_arme_d_un_point_de_durabilite() {
        let (pool, compte) = base_prete().await;
        let epee = equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        etat.lock().await.monstres.get_mut(&1).unwrap().hp = 1000;
        let session = Uuid::new_v4();
        let d = demande(Arme::Contact, 115.0, 115.0);

        let depart = durabilite(&pool, epee).await.unwrap();

        for frappe in 1..=3 {
            etat.lock().await.oublier_joueur(session); // la recharge est testée ailleurs
            let r = resoudre(&pool, &etat, compte, session, CENTRE, d, jets(10, 50)).await.unwrap();

            let usure = r.usure.expect("la frappe use l'arme");
            assert_eq!((usure.perte, usure.detruit), (regles::DURABILITE_PAR_FRAPPE, false));
            assert_eq!(usure.restante, depart - frappe);
            assert_eq!(durabilite(&pool, epee).await, Some(depart - frappe));
        }

        // Une frappe qui rate use quand même l'arme.
        etat.lock().await.oublier_joueur(session);
        etat.lock().await.monstres.get_mut(&1).unwrap().def = 1000;
        let r = resoudre(&pool, &etat, compte, session, CENTRE, d, jets(1, 50)).await.unwrap();
        assert!(!r.cibles[0].touche);
        assert_eq!(durabilite(&pool, epee).await, Some(depart - 4));
    }

    #[tokio::test]
    async fn une_attaque_refusee_n_use_pas_l_arme() {
        let (pool, compte) = base_prete().await;
        let epee = equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let session = Uuid::new_v4();
        let d = demande(Arme::Contact, 115.0, 115.0);
        let depart = durabilite(&pool, epee).await.unwrap();

        // Aucune cible.
        let vide = combat_avec(&[]).await;
        assert!(resoudre(&pool, &vide, compte, session, CENTRE, d, jets(10, 50)).await.is_err());

        // En recharge.
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        etat.lock().await.monstres.get_mut(&1).unwrap().hp = 1000;
        resoudre(&pool, &etat, compte, session, CENTRE, d, jets(10, 50)).await.unwrap();
        assert!(resoudre(&pool, &etat, compte, session, CENTRE, d, jets(10, 50)).await.is_err());

        // Une seule frappe a été comptée.
        assert_eq!(durabilite(&pool, epee).await, Some(depart - 1));
    }

    #[tokio::test]
    async fn a_zero_de_durabilite_l_arme_disparait_et_les_mains_nues_redeviennent_possibles() {
        let (pool, compte) = base_prete().await;
        let epee = equiper_arme(&pool, compte, "épée de bois", "armes").await;
        sqlx::query("UPDATE equipment SET durability = 1 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        etat.lock().await.monstres.get_mut(&1).unwrap().hp = 1000;
        let session = Uuid::new_v4();

        // La dernière frappe porte, puis l'arme se brise.
        let r = resoudre(&pool, &etat, compte, session, CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 50))
            .await
            .unwrap();
        assert!(r.cibles[0].touche && r.cibles[0].degats > 0);
        let usure = r.usure.as_ref().unwrap();
        assert!(usure.detruit && usure.restante == 0);
        assert!(resume(&r).contains("se brise"), "{}", resume(&r));

        // Disparue de l'inventaire et de l'équipement.
        let presente: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stuff WHERE stuff_id = ?")
            .bind(epee).fetch_one(&pool).await.unwrap();
        assert_eq!(presente, 0);
        assert!(durabilite(&pool, epee).await.is_none());
        assert_eq!(stats(&pool, compte).await["degats_contact"].as_f64().unwrap(), 1.0);

        // Plus d'arme : l'attaque d'arme est refusée, les mains nues sont permises.
        etat.lock().await.oublier_joueur(session);
        let refus = resoudre(&pool, &etat, compte, session, CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 50))
            .await
            .unwrap_err();
        assert!(refus.message.contains("Aucune arme"));

        let r = resoudre(&pool, &etat, compte, session, CENTRE, mains_nues(), jets(10, 50)).await.unwrap();
        assert!(r.mains_nues && r.cibles[0].degats >= 1);
    }

    #[tokio::test]
    async fn tuer_un_monstre_retarde_la_prochaine_horde() {
        let (pool, compte) = base_prete().await;
        equiper_arme(&pool, compte, "épée de bois", "armes").await;
        let etat = combat_avec(&[(1, 100.0, 100.0)]).await;
        etat.lock().await.monstres.get_mut(&1).unwrap().hp = 1;
        etat.lock().await.prochaine_horde_ms = 0;

        let r = resoudre(&pool, &etat, compte, Uuid::new_v4(), CENTRE, demande(Arme::Contact, 115.0, 115.0), jets(10, 50))
            .await
            .unwrap();
        assert!(r.cibles[0].mort);

        let combat = etat.lock().await;
        assert!(combat.prochaine_horde_ms >= regles::DELAI_REAPPARITION_MS, "horde dans {} ms", combat.prochaine_horde_ms);
        assert!(!combat.horde_attendue(1, combat.maintenant_ms()));
    }

    #[tokio::test]
    async fn la_requete_json_accepte_les_mains_nues_et_signale_l_usure() {
        let (pool, compte) = base_prete().await;
        let world = World::new();
        let session = Uuid::new_v4();
        world.set_position(session, Position::new(100, 100, 0)).await;
        world.enregistrer_compte(session, compte).await;
        world.combat.lock().await.ajouter(&[NouveauMonstre { niv: 1, x: 100.0, y: 100.0 }], 0);
        world.combat.lock().await.monstres.get_mut(&1).unwrap().hp = 1000;

        let envoyer = |corps: &'static [u8]| {
            let (world, pool) = (world.clone(), pool.clone());
            async move {
                serde_json::from_slice::<Value>(&traiter(&world, &pool, session, compte, corps).await).unwrap()
            }
        };

        // Mains nues : acceptées sans arme.
        let r = envoyer(br#"{"action":"attack","arme":"mains_nues","x":115,"y":115}"#).await;
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["mains_nues"], true);
        assert_eq!(r["arme"], "mains_nues");
        assert!(r["usure"].is_null());
        assert_eq!(r["cooldown_ms"], 500);

        // Avec une arme équipée : l'arme s'use, les mains nues sont refusées.
        let epee = equiper_arme(&pool, compte, "épée de bois", "armes").await;
        world.combat.lock().await.oublier_joueur(session);
        let r = envoyer(br#"{"action":"attack","arme":"mains_nues","x":115,"y":115}"#).await;
        assert_eq!(r["ok"], false);

        let r = envoyer(br#"{"action":"attack","arme":"arme_contact","x":115,"y":115}"#).await;
        assert_eq!(r["ok"], true, "{r}");
        assert_eq!(r["mains_nues"], false);
        assert_eq!(r["usure"]["perte"], 1);
        assert_eq!(r["usure"]["detruit"], false);
        // Bois, Commun, rang G : 500 de durabilité, moins la frappe.
        assert_eq!(durabilite(&pool, epee).await, Some(499));
    }
}
