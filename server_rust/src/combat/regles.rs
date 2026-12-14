//! Règles du combat, sans état ni base de données (donc faciles à tester).
//!
//! # Résumé
//!
//! * **Monstres** : niveau du joueur +/- 5 (au moins 1) ; pour un monstre de
//!   niveau N : PV = 10 x N ; attaque = +N au d20 ; DEF = 5 + 2 x N (une stat
//!   propre au monstre) ; dégâts = Nd4.
//! * **Attaque du joueur** : 1d20 + attaque de l'arme (contact, distance,
//!   armes à feu, magique), comparée à la DEF du monstre. Si le total est
//!   supérieur ou égal : 1d100 pour le critique, puis dégâts de la catégorie
//!   de l'arme (+ la stat « critique » en cas de coup critique).
//! * **Attaque du monstre** : 1d20 + attaque, comparée à la DEF du joueur ;
//!   si c'est supérieur ou égal, le joueur subit les dégâts du monstre. Un 20
//!   naturel touche toujours et double les dégâts.
//! * **Durabilité** : chaque frappe use l'arme de 1 ; chaque coup reçu use UNE
//!   pièce d'armure (proportionnellement aux dégâts). À 0, l'objet disparaît.
//! * **Mains nues** : sans arme équipée, on frappe avec l'attaque de contact.
//! * **XP** : 10 XP à niveau égal, +10 % par niveau d'écart si le joueur est
//!   plus faible, -10 % par niveau d'écart s'il est plus fort.

use std::collections::BTreeMap;

use rand::{Rng, RngExt};

use crate::gameplay::objets::Rarete;
use crate::world::treasure_zone::{ENCLOSURE, WORLD_HEIGHT, WORLD_WIDTH};

// ============================================================
// RÉGLAGES
// ============================================================

/// Temps de recharge entre deux attaques d'un joueur (0,5 seconde, toutes
/// armes et mains nues comprises).
pub const COOLDOWN_ATTAQUE_MS: u64 = 500;

/// Valeur de `arme` dans la requête d'attaque pour frapper sans arme.
pub const MAINS_NUES: &str = "mains_nues";

/// Dégâts minimaux d'un coup à mains nues.
pub const DEGATS_MAINS_NUES_MIN: i64 = 1;

/// Durabilité perdue par l'arme à chaque frappe.
pub const DURABILITE_PAR_FRAPPE: i64 = 1;

/// Durabilité perdue par une pièce d'armure par point de dégâts reçu.
pub const DURABILITE_PAR_DEGAT: i64 = 5;

/// Durée minimale pour bander un arc ou une arbalète avant de tirer.
pub const CHARGE_MIN_MS: u64 = 600;

/// Rayon (pixels) autour du curseur dans lequel les monstres sont visés.
pub const RAYON_CURSEUR: f64 = 40.0;

/// Boule de feu niveau 1.
pub const BOULE_DEGATS_BASE: i64 = 10;
pub const BOULE_RAYON: f64 = 50.0;
pub const BOULE_COUT_MANA: f64 = 5.0;

/// Rayon de l'explosion : +50 % par rang de l'affixe « Feu ».
pub fn rayon_boule(rang_feu: i64) -> f64 {
    BOULE_RAYON * (1.0 + 0.5 * rang_feu as f64)
}

/// Dégâts à `distance` de l'épicentre : avec « Feu », +50 % par rang au centre,
/// bonus qui diminue linéairement jusqu'à 0 au bord.
pub fn degats_boule(base: i64, distance: f64, rang_feu: i64) -> i64 {
    let proximite = (1.0 - distance / rayon_boule(rang_feu)).clamp(0.0, 1.0);
    (base as f64 * (1.0 + 0.5 * rang_feu as f64 * proximite)).round() as i64
}

pub const TAILLE_MONSTRE: f64 = 30.0;
pub const TAILLE_JOUEUR: f64 = 30.0;

/// Une horde apparaît en haut de la carte toutes les 30 secondes.
pub const INTERVALLE_HORDE_MS: u64 = 30_000;

/// Délai de réapparition : après chaque monstre tué, aucune horde n'apparaît
/// avant 15 secondes.
pub const DELAI_REAPPARITION_MS: u64 = 15_000;

pub const HORDE_MIN: usize = 2;
pub const HORDE_MAX: usize = 4;

/// Monstres vivants au maximum par joueur présent (une horde est réduite pour
/// ne pas dépasser cette limite).
pub const MONSTRES_MAX_PAR_JOUEUR: usize = 6;

/// Plafond absolu de monstres vivants, quel que soit le nombre de joueurs.
pub const MONSTRES_MAX: usize = 60;

/// Le niveau d'un monstre varie de +/- 5 autour de celui du joueur.
pub const ECART_NIVEAU_MONSTRE: i64 = 5;

pub const NIVEAU_MONSTRE_MIN: i64 = 1;

/// XP donnée par un monstre de même niveau que le joueur.
pub const XP_BASE_MONSTRE: i64 = 10;

/// Pourcentage d'XP gagné (joueur plus faible) ou perdu (joueur plus fort)
/// par niveau d'écart.
pub const POURCENT_XP_PAR_NIVEAU: i64 = 10;

/// Vitesse de marche d'un monstre (pixels par seconde).
pub const VITESSE_MONSTRE: f64 = 40.0;

/// Distance (centre à centre) à laquelle un monstre frappe.
pub const PORTEE_MONSTRE: f64 = 40.0;

/// Délai entre deux coups d'un même monstre.
pub const INTERVALLE_ATTAQUE_MONSTRE_MS: u64 = 2_000;

/// Chances du butin selon la rareté (en %, total 100) : Commun 30, Peu commun
/// 25, Rare 15, Super rare 10, Épique 9, Légendaire 8, Mythique 3.
pub const BUTIN: [(Rarete, u32); 7] = [
    (Rarete::Commun, 30),
    (Rarete::PeuCommun, 25),
    (Rarete::Rare, 15),
    (Rarete::SuperRare, 10),
    (Rarete::Epique, 9),
    (Rarete::Legendaire, 8),
    (Rarete::Mythique, 3),
];

// ============================================================
// ARMES
// ============================================================

/// Catégorie de l'arme tenue : détermine l'attaque, les dégâts, la portée et
/// le coût.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arme {
    Contact,
    Distance,
    Feu,
    Magique,
}

impl Arme {
    pub const TOUTES: [Arme; 4] = [Arme::Contact, Arme::Distance, Arme::Feu, Arme::Magique];

    /// Emplacement d'équipement de l'arme (`equipped_items.emplacement`).
    pub fn emplacement(self) -> &'static str {
        match self {
            Arme::Contact => "arme_contact",
            Arme::Distance => "arme_distance",
            Arme::Feu => "arme_feu",
            Arme::Magique => "arme_magique",
        }
    }

    pub fn depuis_emplacement(emplacement: &str) -> Option<Self> {
        Self::TOUTES.into_iter().find(|a| a.emplacement() == emplacement)
    }

    /// Clé du jet d'attaque dans les stats (`att_*`). Les armes à feu
    /// utilisent l'attaque « explosive ».
    pub fn cle_attaque(self) -> &'static str {
        match self {
            Arme::Contact => "att_contact",
            Arme::Distance => "att_distance",
            Arme::Feu => "att_explosive",
            Arme::Magique => "att_magique",
        }
    }

    /// Clé des dégâts de la catégorie dans les stats (`degats_*`).
    pub fn cle_degats(self) -> &'static str {
        match self {
            Arme::Contact => "degats_contact",
            Arme::Distance => "degats_distance",
            Arme::Feu => "degats_feu",
            Arme::Magique => "degats_magique",
        }
    }

    /// Portée de l'attaque en pixels, depuis le centre du joueur. La stat
    /// `portee` du personnage compte 10 pixels par point pour les armes à
    /// distance, à feu et magiques.
    pub fn portee_px(self, portee_stat: f64) -> f64 {
        let bonus = portee_stat.max(0.0) * 10.0;

        match self {
            Arme::Contact => 70.0,
            Arme::Distance => 150.0 + bonus,
            Arme::Feu => 200.0 + bonus,
            Arme::Magique => 120.0 + bonus,
        }
    }

    /// Un arc ou une arbalète se bande : clic maintenu puis relâché.
    pub fn demande_charge(self) -> bool {
        self == Arme::Distance
    }

    /// Une attaque magique retire le niveau du joueur en mana.
    pub fn cout_mana(self, niveau: i64) -> f64 {
        if self == Arme::Magique { niveau.max(0) as f64 } else { 0.0 }
    }
}

// ============================================================
// MONSTRES
// ============================================================

/// Caractéristiques d'un monstre de niveau `niv`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatsMonstre {
    pub hp: i64,
    /// Bonus ajouté au d20 d'attaque (= niveau).
    pub attaque: i64,
    pub def: i64,
}

pub fn stats_monstre(niv: i64) -> StatsMonstre {
    let niv = niv.max(NIVEAU_MONSTRE_MIN);

    StatsMonstre {
        hp: 10 * niv,
        attaque: niv,
        def: 5 + 2 * niv,
    }
}

/// Dégâts d'un monstre de niveau `niv` : `niv`d4.
pub fn degats_monstre(niv: i64, rng: &mut impl Rng) -> i64 {
    (0..niv.max(1)).map(|_| rng.random_range(1..=4)).sum()
}

/// Un monstre à créer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NouveauMonstre {
    pub niv: i64,
    pub x: f64,
    pub y: f64,
}

/// Niveau d'un monstre pour un joueur de niveau `niv_joueur` : de -5 à +5,
/// jamais en dessous de 1.
pub fn niveau_monstre(niv_joueur: i64, rng: &mut impl Rng) -> i64 {
    (niv_joueur + rng.random_range(-ECART_NIVEAU_MONSTRE..=ECART_NIVEAU_MONSTRE))
        .max(NIVEAU_MONSTRE_MIN)
}

/// Une horde en haut de la carte : 2 à 4 monstres, réduits à `place`, de
/// niveau `niv_reference` +/- 5.
pub fn tirer_horde(rng: &mut impl Rng, niv_reference: i64, place: usize) -> Vec<NouveauMonstre> {
    let nombre = rng.random_range(HORDE_MIN..=HORDE_MAX).min(place);

    (0..nombre)
        .map(|_| NouveauMonstre {
            niv: niveau_monstre(niv_reference, rng),
            x: rng.random_range(0.0..(f64::from(WORLD_WIDTH) - TAILLE_MONSTRE)),
            y: rng.random_range(0.0..40.0),
        })
        .collect()
}

/// Rareté du butin d'un monstre, selon `BUTIN`.
pub fn rarete_butin(rng: &mut impl Rng) -> Rarete {
    let total: u32 = BUTIN.iter().map(|(_, poids)| poids).sum();
    let mut tirage = rng.random_range(0..total);

    for (rarete, poids) in BUTIN {
        if tirage < poids {
            return rarete;
        }
        tirage -= poids;
    }

    Rarete::Commun
}

// ============================================================
// JETS
// ============================================================

/// L'attaque touche si `d20 + attaque` est supérieur ou égal à la DEF.
pub fn touche(d20: i64, attaque: f64, def: f64) -> bool {
    d20 as f64 + attaque >= def
}

/// Un 20 naturel sur le d20 d'un monstre.
pub fn est_20_naturel(d20: i64) -> bool {
    d20 == 20
}

/// Le coup d'un monstre touche : 20 naturel (toujours) ou d20 + attaque >= DEF.
pub fn coup_monstre_touche(d20: i64, attaque: f64, def: f64) -> bool {
    est_20_naturel(d20) || touche(d20, attaque, def)
}

/// Dégâts d'un coup de monstre : doublés sur un 20 naturel.
pub fn degats_coup_monstre(degats: i64, d20: i64) -> i64 {
    if est_20_naturel(d20) { degats * 2 } else { degats }
}

/// Durabilité perdue par UNE pièce d'armure pour `degats` points de dégâts
/// reçus (proportionnelle, au moins 1 si des dégâts sont subis).
pub fn perte_durabilite_degats(degats: i64) -> i64 {
    if degats <= 0 { 0 } else { (degats * DURABILITE_PAR_DEGAT).max(1) }
}

/// Critique : le d100 est dans les `taux_critique` % les plus hauts, donc une
/// chance sur `taux_critique` %. Un taux de 5 % donne un critique pour 96 à
/// 100. Le d100 étant entier, le taux compte par pourcent entier : les 0,1 %
/// gagnés à chaque niveau s'additionnent et élargissent la fenêtre dès qu'ils
/// atteignent le pourcent suivant (5,9 % = 5 chances, 6,0 % = 6 chances).
pub fn est_critique(d100: i64, taux_critique: f64) -> bool {
    d100 as f64 >= 101.0 - taux_critique
}

/// Dégâts d'un coup critique : (dégâts normaux + stat « critique ») x 2.
pub fn degats_critique(degats: i64, critique: f64) -> i64 {
    (degats + critique.round().max(0.0) as i64) * 2
}

/// XP donnée par un monstre au joueur qui le tue.
pub fn xp_monstre(niv_monstre: i64, niv_joueur: i64) -> i64 {
    let ecart = niv_monstre - niv_joueur;
    let pourcentage = (100 + POURCENT_XP_PAR_NIVEAU * ecart).max(0);

    ((XP_BASE_MONSTRE * pourcentage) as f64 / 100.0).round() as i64
}

// ============================================================
// CIBLAGE
// ============================================================

/// Centre d'un monstre, pour le ciblage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cible {
    pub id: u64,
    pub cx: f64,
    pub cy: f64,
}

fn distance(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Cibles les plus proches du centre du curseur, parmi les monstres à portée
/// du joueur : tous ceux qui sont dans `RAYON_CURSEUR` autour du curseur ou, à
/// défaut, le seul monstre le plus proche du curseur. Triées de la plus
/// proche à la plus éloignée.
pub fn choisir_cibles(
    monstres: &[Cible],
    curseur: (f64, f64),
    joueur: (f64, f64),
    portee: f64,
) -> Vec<u64> {
    let mut a_portee: Vec<(f64, u64)> = monstres
        .iter()
        .filter(|m| distance(joueur, (m.cx, m.cy)) <= portee + TAILLE_MONSTRE / 2.0)
        .map(|m| (distance(curseur, (m.cx, m.cy)), m.id))
        .collect();

    a_portee.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));

    let dans_le_rayon: Vec<u64> = a_portee
        .iter()
        .filter(|(d, _)| *d <= RAYON_CURSEUR)
        .map(|(_, id)| *id)
        .collect();

    if !dans_le_rayon.is_empty() {
        dans_le_rayon
    } else {
        a_portee.first().map(|(_, id)| vec![*id]).unwrap_or_default()
    }
}

// ============================================================
// DÉPLACEMENT DES MONSTRES
// ============================================================

fn dans_l_enceinte(x: f64, y: f64) -> bool {
    let (ex, ey) = (f64::from(ENCLOSURE.x), f64::from(ENCLOSURE.y));
    let (ew, eh) = (f64::from(ENCLOSURE.w), f64::from(ENCLOSURE.h));

    x < ex + ew && ex < x + TAILLE_MONSTRE && y < ey + eh && ey < y + TAILLE_MONSTRE
}

/// Fait avancer un monstre (coin haut gauche `x`, `y`) vers `cible` (centre
/// du joueur) pendant `dt` secondes. Il reste dans la carte et ne pénètre
/// jamais dans l'enceinte du trésor (chaque axe est bloqué séparément).
pub fn avancer(x: f64, y: f64, cible: (f64, f64), dt: f64) -> (f64, f64) {
    let centre = (x + TAILLE_MONSTRE / 2.0, y + TAILLE_MONSTRE / 2.0);
    let (dx, dy) = (cible.0 - centre.0, cible.1 - centre.1);
    let longueur = (dx * dx + dy * dy).sqrt();

    // Déjà au contact : il ne bouge plus.
    if longueur <= PORTEE_MONSTRE * 0.75 {
        return (x, y);
    }

    let pas = (VITESSE_MONSTRE * dt).min(longueur);
    let (px, py) = (dx / longueur * pas, dy / longueur * pas);

    let max_x = f64::from(WORLD_WIDTH) - TAILLE_MONSTRE;
    let max_y = f64::from(WORLD_HEIGHT) - TAILLE_MONSTRE;

    let mut nx = (x + px).clamp(0.0, max_x);
    let mut ny = y;

    if dans_l_enceinte(nx, ny) {
        nx = x;
    }

    ny = (y + py).clamp(0.0, max_y);

    if dans_l_enceinte(nx, ny) {
        ny = y;
    }

    (nx, ny)
}

/// Le monstre est assez près d'un joueur pour le frapper.
pub fn au_contact(x: f64, y: f64, joueur: (f64, f64)) -> bool {
    distance((x + TAILLE_MONSTRE / 2.0, y + TAILLE_MONSTRE / 2.0), joueur) <= PORTEE_MONSTRE
}

/// Compte les raretés tirées (pour les tests statistiques).
pub fn repartition(tirages: &[Rarete]) -> BTreeMap<&'static str, usize> {
    let mut resultat = BTreeMap::new();

    for rarete in tirages {
        *resultat.entry(rarete.label()).or_insert(0) += 1;
    }

    resultat
}

// ============================================================
// TESTS
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_monstres_ont_hp_attaque_et_def_selon_leur_niveau() {
        let niveaux: Vec<(i64, i64, i64)> = (1..=5)
            .map(|n| {
                let s = stats_monstre(n);
                (s.hp, s.attaque, s.def)
            })
            .collect();

        // HP = 10 x N ; attaque = +N ; DEF propre au monstre (5 + 2 x N).
        assert_eq!(niveaux, vec![(10, 1, 7), (20, 2, 9), (30, 3, 11), (40, 4, 13), (50, 5, 15)]);

        // Les niveaux au-delà de 5 suivent exactement les mêmes formules.
        let s = stats_monstre(12);
        assert_eq!((s.hp, s.attaque, s.def), (120, 12, 29));
        let s = stats_monstre(40);
        assert_eq!((s.hp, s.attaque, s.def), (400, 40, 85));

        // Au minimum niveau 1.
        assert_eq!(stats_monstre(0), stats_monstre(1));
        assert_eq!(stats_monstre(-7), stats_monstre(1));
    }

    #[test]
    fn le_niveau_d_un_monstre_varie_de_plus_ou_moins_5_autour_du_joueur() {
        let mut rng = rand::rng();

        for niv_joueur in [1, 3, 5, 6, 10, 30, 99] {
            let niveaux: Vec<i64> = (0..4000).map(|_| niveau_monstre(niv_joueur, &mut rng)).collect();

            let (bas, haut) = ((niv_joueur - 5).max(1), niv_joueur + 5);
            assert!(niveaux.iter().all(|n| (bas..=haut).contains(n)), "joueur niv {niv_joueur}");
            // Les deux extrémités sont atteintes.
            assert!(niveaux.contains(&bas), "joueur niv {niv_joueur} : {bas} jamais tiré");
            assert!(niveaux.contains(&haut), "joueur niv {niv_joueur} : {haut} jamais tiré");
        }

        // Jamais en dessous de 1, même pour un joueur de niveau 1.
        assert!((0..2000).all(|_| niveau_monstre(1, &mut rng) >= 1));
    }

    #[test]
    fn un_20_naturel_du_monstre_touche_toujours_et_double_les_degats() {
        // DEF inatteignable : le coup rate sauf sur un 20 naturel.
        for d20 in 1..=19 {
            assert!(!coup_monstre_touche(d20, 5.0, 1000.0), "d20 = {d20}");
        }
        assert!(coup_monstre_touche(20, 5.0, 1000.0));
        assert!(est_20_naturel(20) && !est_20_naturel(19));

        // Sans 20 naturel, la règle normale s'applique (d20 + attaque >= DEF).
        assert!(coup_monstre_touche(16, 10.0, 26.0));
        assert!(!coup_monstre_touche(15, 10.0, 26.0));

        // Dégâts doublés sur un 20 naturel seulement.
        assert_eq!(degats_coup_monstre(7, 20), 14);
        assert_eq!(degats_coup_monstre(7, 19), 7);
        assert_eq!(degats_coup_monstre(7, 1), 7);
    }

    #[test]
    fn avant_la_correction_aucun_monstre_ne_pouvait_toucher_une_def_de_26() {
        // Niveaux 1 à 5, jet maximal 20 + N = 25 : sous la DEF 26 d'un Épéiste.
        for niv in 1..=5 {
            let attaque = stats_monstre(niv).attaque as f64;
            assert!((1..=19).all(|d20| !touche(d20, attaque, 26.0)), "niveau {niv}");
        }

        // Désormais : un 20 naturel touche toujours, et un monstre de niveau
        // plus élevé que ce plafond de 25 touche aussi par le jet normal.
        assert!(coup_monstre_touche(20, stats_monstre(1).attaque as f64, 26.0));
        assert!(touche(14, stats_monstre(12).attaque as f64, 26.0)); // 14 + 12 = 26
    }

    #[test]
    fn la_perte_de_durabilite_est_proportionnelle_aux_degats() {
        assert_eq!(perte_durabilite_degats(1), DURABILITE_PAR_DEGAT);
        assert_eq!(perte_durabilite_degats(4), 4 * DURABILITE_PAR_DEGAT);
        assert_eq!(perte_durabilite_degats(8), 2 * perte_durabilite_degats(4));
        // Pas de dégâts, pas d'usure.
        assert_eq!(perte_durabilite_degats(0), 0);
        assert_eq!(perte_durabilite_degats(-3), 0);
    }

    #[test]
    fn les_reglages_de_recharge_et_d_apparition() {
        // Recharge des attaques : 0,5 seconde.
        assert_eq!(COOLDOWN_ATTAQUE_MS, 500);
        // Hordes plus espacées (30 s au lieu de 10 s), délai après un kill, plafond par joueur.
        assert_eq!(INTERVALLE_HORDE_MS, 30_000);
        assert_eq!(DELAI_REAPPARITION_MS, 15_000);
        assert!(HORDE_MAX <= MONSTRES_MAX_PAR_JOUEUR);
        assert!(MONSTRES_MAX_PAR_JOUEUR <= 8);
        // Une frappe use l'arme de 1.
        assert_eq!(DURABILITE_PAR_FRAPPE, 1);
    }

    #[test]
    fn les_degats_d_un_monstre_sont_niveau_d4() {
        let mut rng = rand::rng();

        for niv in 1..=5 {
            for _ in 0..500 {
                let degats = degats_monstre(niv, &mut rng);
                assert!((niv..=4 * niv).contains(&degats), "niv {niv} : {degats}");
            }
        }

        // Les extrêmes sont atteignables.
        let tirages: Vec<i64> = (0..3000).map(|_| degats_monstre(1, &mut rng)).collect();
        assert!(tirages.contains(&1) && tirages.contains(&4));
    }

    #[test]
    fn l_xp_depend_de_l_ecart_de_niveau() {
        // Niveau égal : 10 XP.
        assert_eq!(xp_monstre(3, 3), 10);

        // Joueur plus faible : +10 % par niveau d'écart.
        assert_eq!(xp_monstre(2, 1), 11);
        assert_eq!(xp_monstre(5, 1), 14);

        // Joueur plus fort : -10 % par niveau d'écart.
        assert_eq!(xp_monstre(1, 2), 9);
        assert_eq!(xp_monstre(1, 5), 6);

        // Jamais négatif.
        assert_eq!(xp_monstre(1, 50), 0);
    }

    #[test]
    fn l_attaque_touche_si_le_total_atteint_la_def() {
        // d20 + attaque >= DEF.
        assert!(touche(10, 5.0, 15.0)); // égal : touche
        assert!(touche(20, 5.0, 15.0));
        assert!(!touche(9, 5.0, 15.0));
        assert!(touche(1, 18.0, 15.0));
    }

    #[test]
    fn le_critique_a_une_chance_sur_taux_critique_pourcent() {
        // Taux 5 % : 96 à 100.
        let criques = (1..=100).filter(|d| est_critique(*d, 5.0)).count();
        assert_eq!(criques, 5);
        assert!(est_critique(96, 5.0) && !est_critique(95, 5.0));

        // Les 0,1 % des niveaux s'additionnent jusqu'au pourcent suivant.
        assert!(!est_critique(95, 5.9) && est_critique(95, 6.0));

        // Taux nul : jamais ; taux 100 % : toujours.
        assert_eq!((1..=100).filter(|d| est_critique(*d, 0.0)).count(), 0);
        assert_eq!((1..=100).filter(|d| est_critique(*d, 100.0)).count(), 100);
    }

    #[test]
    fn un_critique_ajoute_la_stat_critique_aux_degats() {
        assert_eq!(degats_critique(10, 5.0), 30);
        assert_eq!(degats_critique(3, 2.0), 10);
        assert_eq!(degats_critique(0, 5.0), 10);
        // Stat critique à 0 (valeur de départ) : le coup critique ne change rien.
        assert_eq!(degats_critique(10, 0.0), 20);
        // Jamais de malus.
        assert_eq!(degats_critique(10, -3.0), 20);
    }

    #[test]
    fn chaque_arme_a_son_attaque_ses_degats_et_son_emplacement() {
        for arme in Arme::TOUTES {
            assert_eq!(Arme::depuis_emplacement(arme.emplacement()), Some(arme));
        }

        assert_eq!(Arme::Contact.cle_attaque(), "att_contact");
        assert_eq!(Arme::Distance.cle_attaque(), "att_distance");
        assert_eq!(Arme::Magique.cle_attaque(), "att_magique");
        assert_eq!(Arme::Feu.cle_attaque(), "att_explosive");
        assert_eq!(Arme::Contact.cle_degats(), "degats_contact");
        assert_eq!(Arme::Distance.cle_degats(), "degats_distance");
        assert_eq!(Arme::Feu.cle_degats(), "degats_feu");
        assert_eq!(Arme::Magique.cle_degats(), "degats_magique");
        assert_eq!(Arme::depuis_emplacement("casque"), None);
    }

    #[test]
    fn seul_l_arc_se_bande_et_seule_la_magie_coute_du_mana() {
        assert!(Arme::Distance.demande_charge());
        assert!(!Arme::Contact.demande_charge());
        assert!(!Arme::Feu.demande_charge());
        assert!(!Arme::Magique.demande_charge());

        // Une attaque magique retire le niveau du joueur en mana.
        assert_eq!(Arme::Magique.cout_mana(4), 4.0);
        assert_eq!(Arme::Contact.cout_mana(4), 0.0);
        assert_eq!(Arme::Distance.cout_mana(4), 0.0);
        assert_eq!(Arme::Feu.cout_mana(4), 0.0);
    }

    #[test]
    fn la_portee_depend_de_l_arme_et_de_la_stat() {
        assert_eq!(Arme::Contact.portee_px(25.0), 70.0); // la portée n'allonge pas l'épée
        assert!(Arme::Distance.portee_px(25.0) > Arme::Distance.portee_px(3.0));
        assert_eq!(Arme::Distance.portee_px(0.0), 150.0);
        assert_eq!(Arme::Feu.portee_px(10.0), 300.0);
    }

    fn cible(id: u64, cx: f64, cy: f64) -> Cible {
        Cible { id, cx, cy }
    }

    #[test]
    fn on_vise_les_monstres_les_plus_proches_du_curseur() {
        let monstres = [cible(1, 100.0, 100.0), cible(2, 130.0, 100.0), cible(3, 400.0, 100.0)];
        let joueur = (100.0, 130.0);

        // Curseur sur le monstre 2 : 1 et 2 sont dans le rayon (40 px), 2 d'abord.
        assert_eq!(choisir_cibles(&monstres, (128.0, 100.0), joueur, 500.0), vec![2, 1]);

        // Curseur seul dans le rayon : une seule cible.
        assert_eq!(choisir_cibles(&monstres, (402.0, 100.0), joueur, 500.0), vec![3]);

        // Curseur dans le vide : le monstre le plus proche du curseur.
        assert_eq!(choisir_cibles(&monstres, (250.0, 300.0), joueur, 500.0), vec![2]);
    }

    #[test]
    fn la_portee_de_l_arme_limite_les_cibles() {
        let monstres = [cible(1, 100.0, 100.0), cible(2, 400.0, 100.0)];
        let joueur = (100.0, 130.0);

        // Contact (70 px) : seul le monstre 1 est atteignable, même si le curseur
        // est sur le 2.
        assert_eq!(choisir_cibles(&monstres, (400.0, 100.0), joueur, 70.0), vec![1]);

        // Rien à portée : aucune cible.
        assert!(choisir_cibles(&monstres, (400.0, 100.0), (900.0, 600.0), 70.0).is_empty());
        assert!(choisir_cibles(&[], (0.0, 0.0), (0.0, 0.0), 500.0).is_empty());
    }

    #[test]
    fn une_horde_a_2_a_4_monstres_autour_du_niveau_du_joueur_en_haut_de_la_carte() {
        let mut rng = rand::rng();

        for _ in 0..300 {
            let horde = tirer_horde(&mut rng, 8, 100);
            assert!((HORDE_MIN..=HORDE_MAX).contains(&horde.len()));

            for m in &horde {
                assert!((3..=13).contains(&m.niv), "niveau {}", m.niv);
                assert!((0.0..40.0).contains(&m.y), "en haut de la carte : y = {}", m.y);
                assert!(m.x >= 0.0 && m.x + TAILLE_MONSTRE <= f64::from(WORLD_WIDTH));
            }
        }

        // Toutes les tailles de horde apparaissent.
        let hordes: Vec<Vec<NouveauMonstre>> = (0..2000).map(|_| tirer_horde(&mut rng, 8, 100)).collect();
        for taille in HORDE_MIN..=HORDE_MAX {
            assert!(hordes.iter().any(|h| h.len() == taille), "taille {taille}");
        }
    }

    #[test]
    fn une_horde_ne_depasse_jamais_la_place_disponible() {
        let mut rng = rand::rng();

        for place in 0..=HORDE_MAX + 2 {
            for _ in 0..200 {
                assert!(tirer_horde(&mut rng, 1, place).len() <= place, "place {place}");
            }
        }

        assert!(tirer_horde(&mut rng, 1, 0).is_empty());
    }

    #[test]
    fn le_butin_suit_les_chances_de_rarete() {
        assert_eq!(BUTIN.iter().map(|(_, p)| p).sum::<u32>(), 100);

        let mut rng = rand::rng();
        let n = 100_000;
        let tirages: Vec<Rarete> = (0..n).map(|_| rarete_butin(&mut rng)).collect();
        let compte = repartition(&tirages);

        for (rarete, poids) in BUTIN {
            let observe = *compte.get(rarete.label()).unwrap_or(&0) as f64 / n as f64 * 100.0;
            let attendu = f64::from(poids);
            assert!(
                (observe - attendu).abs() < 1.0,
                "{} : {observe:.1} % (attendu {attendu} %)",
                rarete.label()
            );
        }
    }

    #[test]
    fn les_monstres_marchent_vers_le_joueur() {
        // Joueur en bas, monstre en haut : il descend de 40 px par seconde.
        let (x, y) = avancer(100.0, 0.0, (115.0, 300.0), 1.0);
        assert!((x - 100.0).abs() < 1.0);
        assert!((y - 40.0).abs() < 0.5, "y = {y}");

        // Au contact : il s'arrête.
        assert_eq!(avancer(100.0, 100.0, (115.0, 130.0), 1.0), (100.0, 100.0));
        assert!(au_contact(100.0, 100.0, (115.0, 130.0)));
        assert!(!au_contact(100.0, 0.0, (115.0, 300.0)));
    }

    #[test]
    fn les_monstres_ne_rentrent_ni_dans_l_enceinte_ni_hors_de_la_carte() {
        // Cible au centre de l'enceinte : le monstre s'arrête contre le mur.
        let (mut x, mut y) = (400.0, 0.0);
        for _ in 0..2000 {
            (x, y) = avancer(x, y, (500.0, 350.0), 0.1);
            assert!(!dans_l_enceinte(x, y), "dans l'enceinte : {x}, {y}");
        }

        // Cible hors de la carte : il reste dans les limites.
        let (mut x, mut y) = (990.0, 690.0);
        for _ in 0..200 {
            (x, y) = avancer(x, y, (5000.0, 5000.0), 0.1);
        }
        assert!(x <= f64::from(WORLD_WIDTH) - TAILLE_MONSTRE && y <= f64::from(WORLD_HEIGHT) - TAILLE_MONSTRE);
    }
}

#[cfg(test)]
mod tests_boule_de_feu {
    use super::*;

    #[test]
    fn le_bonus_feu_diminue_avec_la_distance() {
        assert_eq!(rayon_boule(0), 50.0);
        assert_eq!(rayon_boule(1), 75.0);
        assert_eq!(rayon_boule(2), 100.0);
        assert_eq!(degats_boule(10, 0.0, 0), 10);
        assert_eq!(degats_boule(10, 0.0, 1), 15);
        assert_eq!(degats_boule(10, 37.5, 1), 13);
        assert_eq!(degats_boule(10, 75.0, 1), 10);
        assert_eq!(degats_boule(10, 0.0, 2), 20);
    }
}
