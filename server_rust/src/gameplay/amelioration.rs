//! Amélioration des armes et équipements.
//!
//! # Règles
//!
//! * Un objet naît **niveau 1**. Le niveau influe sur les stats et sur la
//!   durabilité.
//! * La durabilité maximale se construit par paliers : **500** (Commun, rang
//!   G, Bois) **+ 100 par matériau** (Bois 0 ... Trixium 700) **+ 200 par
//!   rang** (G 0 ... SSS 1800) **+ 300 par rareté** (Commun 0 ... Mythique
//!   1800), puis multipliée par le niveau.
//! * Le **matériau** (Bois, Pierre, Cuivre, Fer, Diamant, Mithril, Oricalque,
//!   Trixium)
//!   augmente la durabilité et le prix.
//! * Pour passer du niveau N au niveau N+1 :
//!   1. il faut d'abord **10 améliorations avec de l'argent** (la première
//!      coûte 100, chacune coûte ensuite 1,1 fois la précédente ; le prix
//!      continue de monter d'un niveau à l'autre) ;
//!   2. puis **30 x N améliorations du type de l'objet** (« amélioration
//!      pour épée », « amélioration casque », « amélioration plastron »,
//!      « amélioration jambières », « amélioration bottes », « ... pour
//!      anneau », etc.) qui sont consommées.
//! * Une amélioration avec de l'argent n'augmente **que la durabilité**
//!   (+10 % de la durabilité de base par amélioration).
//! * Les **stats** n'augmentent qu'à la **montée de niveau** : toutes les
//!   stats principales de l'objet et **une stat au hasard** parmi les autres
//!   stats de sa catégorie.
//! * Les bonus partent de **1** (un objet de base) et grossissent petit à
//!   petit : +1 par montée de niveau au début, puis de plus en plus.
//! * Plus un objet est **rare**, plus il porte de stats bonus **différentes**
//!   (en plus de ses stats principales) : aucune pour un objet Commun, une de
//!   plus par palier de rareté. Les stats bonus sont tirées au sort parmi
//!   **toutes les stats du personnage** (`Stat::TOUTES`), sauf les stats
//!   principales de l'objet. La stat « au hasard » d'une montée de niveau est
//!   tirée parmi les stats bonus que l'objet possède.

use std::collections::BTreeMap;

use rand::RngExt;
use serde::Serialize;
use sqlx::{Sqlite, SqlitePool, Transaction};

use crate::gameplay::objets::{Rank, Rarete, STAT_BASE};
use crate::gameplay::stuff_manager::Inventaire;
use crate::gameplay::wallet_manager::WalletManager;

// ============================================================
// CONSTANTES DE RÈGLES (à ajuster à ta convenance)
// ============================================================

/// Durabilité maximale minimale d'un objet.
pub const DURABILITE_MIN: i64 = 500;

/// Améliorations avec de l'argent à faire avant de monter de niveau.
pub const AMELIORATIONS_ARGENT_PAR_NIVEAU: i64 = 10;

/// Prix de la toute première amélioration avec de l'argent.
pub const COUT_INITIAL: f64 = 100.0;

/// Le prix est multiplié par cette valeur à chaque amélioration.
pub const MULTIPLICATEUR_COUT: f64 = 1.1;

/// Améliorations « du type de l'objet » demandées, par niveau actuel.
pub const AMELIORATIONS_TYPE_PAR_NIVEAU: i64 = 30;

/// Gain de stats d'une montée de niveau : stat de base de l'objet (rank x
/// rareté, 1 pour un objet de base) x ce taux x nouveau niveau, arrondi, au
/// moins 1. Pour un objet de base : +1 jusqu'au niveau 5, +2 au niveau 6...
pub const TAUX_GAIN_STAT: f64 = 0.25;

/// Durabilité gagnée par amélioration avec de l'argent, en part de la
/// durabilité de l'objet (voir `durabilite_max`).
pub const BONUS_DURABILITE_ARGENT: f64 = 0.10;

/// Durabilité ajoutée par rang franchi (G = 0, F = 200, ... SSS = 1800).
pub const DURABILITE_PAR_RANG: i64 = 200;

/// Durabilité ajoutée par palier de rareté (Commun = 0, Peu commun = 300,
/// ... Mythique = 1800).
pub const DURABILITE_PAR_RARETE: i64 = 300;

/// Durabilité ajoutée par palier de matériau (Bois = 0, Pierre = 100, ...
/// Trixium = 700).
pub const DURABILITE_PAR_MATERIAU: i64 = 100;

fn erreur(message: impl Into<String>) -> sqlx::Error {
    sqlx::Error::Protocol(message.into())
}

// ============================================================
// STATS
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stat {
    For,
    Dex,
    Def,
    Con,
    Int,
    Sag,
    Cha,
    HpMax,
    ManaMax,
    Portee,
    Precision,
    Vitesse,
}

impl Stat {
    /// Libellé stocké en base (`equipment_stats.stat`) et envoyé au client.
    pub fn label(self) -> &'static str {
        match self {
            Stat::For => "FOR",
            Stat::Dex => "DEX",
            Stat::Def => "DEF",
            Stat::Con => "CON",
            Stat::Int => "INT",
            Stat::Sag => "SAG",
            Stat::Cha => "CHA",
            Stat::HpMax => "HP_max",
            Stat::ManaMax => "Mana_max",
            Stat::Portee => "portee",
            Stat::Precision => "precision",
            Stat::Vitesse => "vitesse",
        }
    }
}

impl Stat {
    /// Toutes les stats du personnage qu'un objet peut augmenter.
    pub const TOUTES: [Stat; 12] = [
        Stat::For,
        Stat::Dex,
        Stat::Def,
        Stat::Con,
        Stat::Int,
        Stat::Sag,
        Stat::Cha,
        Stat::HpMax,
        Stat::ManaMax,
        Stat::Portee,
        Stat::Precision,
        Stat::Vitesse,
    ];

    pub fn depuis_label(label: &str) -> Option<Self> {
        Self::TOUTES.into_iter().find(|s| s.label() == label)
    }
}

// ============================================================
// CATÉGORIES
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Categorie {
    ArmeContact,
    Equipement,
    Anneau,
    ArmeFeu,
    ArmeMagique,
    ArmeDistance,
}

impl Categorie {
    pub const TOUTES: [Categorie; 6] = [
        Categorie::ArmeContact,
        Categorie::Equipement,
        Categorie::Anneau,
        Categorie::ArmeFeu,
        Categorie::ArmeMagique,
        Categorie::ArmeDistance,
    ];

    /// Libellé stocké en base (`equipment.categorie`).
    pub fn label(self) -> &'static str {
        match self {
            Categorie::ArmeContact => "arme_contact",
            Categorie::Equipement => "equipement",
            Categorie::Anneau => "anneau",
            Categorie::ArmeFeu => "arme_feu",
            Categorie::ArmeMagique => "arme_magique",
            Categorie::ArmeDistance => "arme_distance",
        }
    }

    pub fn depuis_label(label: &str) -> Option<Self> {
        Self::TOUTES.into_iter().find(|c| c.label() == label)
    }

    /// Les armes portent une attaque, le reste une défense.
    pub fn est_arme(self) -> bool {
        matches!(
            self,
            Categorie::ArmeContact
                | Categorie::ArmeFeu
                | Categorie::ArmeMagique
                | Categorie::ArmeDistance
        )
    }

    /// Valeur de `equipment.equipment_type` (celle qu'utilisent les
    /// enchantements) : `weapon` pour les armes, `armure` pour le reste.
    pub fn equipment_type(self) -> &'static str {
        if self.est_arme() { "weapon" } else { "armure" }
    }

    /// Catégorie par défaut d'un objet absent de `objet_equipement`.
    pub fn par_defaut(type_objet: &str) -> Self {
        if type_objet == "armes" {
            Categorie::ArmeContact
        } else {
            Categorie::Equipement
        }
    }

    /// Stats principales : elles augmentent TOUTES à chaque amélioration.
    pub fn stats_principales(self) -> &'static [Stat] {
        match self {
            Categorie::ArmeContact => &[Stat::For],
            Categorie::Equipement => &[Stat::Def, Stat::Con],
            Categorie::Anneau => &[Stat::Int, Stat::Con],
            Categorie::ArmeFeu => &[Stat::Portee, Stat::Precision],
            Categorie::ArmeMagique => &[Stat::ManaMax, Stat::Int],
            Categorie::ArmeDistance => &[Stat::Portee, Stat::Precision, Stat::Dex],
        }
    }

    /// Stats bonus qu'un objet de cette catégorie peut porter : toutes les
    /// stats du personnage, sauf ses stats principales (qu'il a déjà).
    pub fn stats_bonus_possibles(self) -> Vec<Stat> {
        Stat::TOUTES
            .into_iter()
            .filter(|stat| !self.stats_principales().contains(stat))
            .collect()
    }
}

// ============================================================
// MATÉRIAUX
// ============================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Materiau {
    Bois,
    Pierre,
    Cuivre,
    Fer,
    Diamant,
    Mithril,
    Oricalque,
    Trixium,
}

impl Materiau {
    pub const TOUS: [Materiau; 8] = [
        Materiau::Bois,
        Materiau::Pierre,
        Materiau::Cuivre,
        Materiau::Fer,
        Materiau::Diamant,
        Materiau::Mithril,
        Materiau::Oricalque,
        Materiau::Trixium,
    ];

    /// Libellé stocké en base (`equipment.materiau`).
    pub fn label(self) -> &'static str {
        match self {
            Materiau::Bois => "Bois",
            Materiau::Pierre => "Pierre",
            Materiau::Cuivre => "Cuivre",
            Materiau::Fer => "Fer",
            Materiau::Diamant => "Diamant",
            Materiau::Mithril => "Mithril",
            Materiau::Oricalque => "Oricalque",
            Materiau::Trixium => "Trixium",
        }
    }

    /// Insensible à la casse (« diamant », « Diamant »...).
    pub fn depuis_label(label: &str) -> Option<Self> {
        Self::TOUS
            .into_iter()
            .find(|m| m.label().eq_ignore_ascii_case(label.trim()))
    }

    /// Durabilité ajoutée par le matériau : 100 par palier (Bois 0,
    /// Pierre 100, Cuivre 200, Fer 300, Diamant 400, Mithril 500,
    /// Oricalque 600).
    pub fn bonus_durabilite(self) -> i64 {
        let palier = Self::TOUS.iter().position(|m| *m == self).unwrap_or(0) as i64;
        palier * DURABILITE_PAR_MATERIAU
    }

    /// Multiplicateur de prix. Le prix du catalogue est celui d'un objet en
    /// bois.
    pub fn multiplicateur_prix(self) -> f64 {
        match self {
            Materiau::Bois => 1.0,
            Materiau::Pierre => 2.0,
            Materiau::Cuivre => 4.0,
            Materiau::Fer => 8.0,
            Materiau::Diamant => 20.0,
            Materiau::Mithril => 50.0,
            Materiau::Oricalque => 120.0,
            Materiau::Trixium => 300.0,
        }
    }
}

// ============================================================
// CALCULS
// ============================================================

/// Prix de l'amélioration avec de l'argent, quand `deja_faites`
/// améliorations ont déjà été payées : 100 x 1,1^deja_faites, arrondi.
pub fn cout_argent(deja_faites: i64) -> i64 {
    let n = deja_faites.clamp(0, i64::from(i32::MAX)) as i32;
    let cout = COUT_INITIAL * MULTIPLICATEUR_COUT.powi(n);
    let plafond = (i64::MAX / 2) as f64;

    if !cout.is_finite() || cout >= plafond {
        i64::MAX / 2
    } else {
        cout.round() as i64
    }
}

/// Améliorations du type de l'objet à consommer au niveau `niveau`.
pub fn ameliorations_type_requises(niveau: i64) -> i64 {
    AMELIORATIONS_TYPE_PAR_NIVEAU.saturating_mul(niveau.max(1))
}

/// Améliorations avec de l'argent déjà faites au niveau actuel (0 à 10).
pub fn faites_au_niveau(total: i64, niveau: i64) -> i64 {
    (total - AMELIORATIONS_ARGENT_PAR_NIVEAU * (niveau.max(1) - 1))
        .clamp(0, AMELIORATIONS_ARGENT_PAR_NIVEAU)
}

fn multiplicateur_qualite(rarete: Option<Rarete>, rank: Option<Rank>) -> f64 {
    rank.map_or(1.0, Rank::multiplicateur) * rarete.map_or(1.0, Rarete::multiplicateur)
}

/// Stat de base d'un exemplaire neuf : 1 x rank x rareté, au moins 1.
pub fn stat_de_base(rarete: Option<Rarete>, rank: Option<Rank>) -> i64 {
    ((STAT_BASE * multiplicateur_qualite(rarete, rank)).round() as i64).max(1)
}

/// Palier de rareté : 0 pour Commun (ou sans rareté), 1 pour Peu commun...
/// 6 pour Mythique.
pub fn palier_rarete(rarete: Option<Rarete>) -> i64 {
    match rarete {
        None | Some(Rarete::Commun) => 0,
        Some(Rarete::PeuCommun) => 1,
        Some(Rarete::Rare) => 2,
        Some(Rarete::SuperRare) => 3,
        Some(Rarete::Epique) => 4,
        Some(Rarete::Legendaire) => 5,
        Some(Rarete::Mythique) => 6,
    }
}

/// Palier de rang : 0 pour G (ou sans rang), 1 pour F... 9 pour SSS.
pub fn palier_rang(rank: Option<Rank>) -> i64 {
    rank.and_then(|r| Rank::TOUS.iter().position(|x| *x == r))
        .unwrap_or(0) as i64
}

/// Valeur de la matière dans le calcul des points d'armure et des dégâts :
/// Bois 1, Pierre 2 ... Trixium 8 (1 si inconnue).
pub fn valeur_materiau(materiau: Option<Materiau>) -> i64 {
    materiau
        .and_then(|m| Materiau::TOUS.iter().position(|x| *x == m))
        .map_or(1, |position| position as i64 + 1)
}

/// Valeur de la rareté : Commun 1 ... Mythique 7 (1 si inconnue).
pub fn valeur_rarete(rarete: Option<Rarete>) -> i64 {
    palier_rarete(rarete) + 1
}

/// Valeur du rang : G 1 ... SSS 10 (1 si inconnu).
pub fn valeur_rang(rank: Option<Rank>) -> i64 {
    palier_rang(rank) + 1
}

/// Points d'un objet : niveau x (matière + rareté + rang). Ils donnent les
/// points d'armure d'une armure (casque, plastron, jambières, bottes) et les
/// dégâts de la catégorie d'une arme.
/// Exemple : épée en bois, Commun, rang G, niveau 1 = 1 x (1 + 1 + 1) = 3.
pub fn points_objet(
    niveau: i64,
    materiau: Option<Materiau>,
    rarete: Option<Rarete>,
    rank: Option<Rank>,
) -> i64 {
    niveau.max(1) * (valeur_materiau(materiau) + valeur_rarete(rarete) + valeur_rang(rank))
}

/// Durabilité de base, avant niveau et améliorations payées :
/// 500 + 100 par palier de matériau + 200 par rang + 300 par rareté.
/// Un objet Commun de rang G en bois : 500.
pub fn durabilite_de_base(
    rarete: Option<Rarete>,
    rank: Option<Rank>,
    materiau: Option<Materiau>,
) -> i64 {
    DURABILITE_MIN
        + materiau.map_or(0, Materiau::bonus_durabilite)
        + DURABILITE_PAR_RANG * palier_rang(rank)
        + DURABILITE_PAR_RARETE * palier_rarete(rarete)
}

/// Durabilité maximale : durabilité de base x niveau x (1 + 10 % par
/// amélioration payée avec de l'argent).
pub fn durabilite_max(
    rarete: Option<Rarete>,
    rank: Option<Rank>,
    materiau: Option<Materiau>,
    niveau: i64,
    ameliorations_argent: i64,
) -> i64 {
    let m = durabilite_de_base(rarete, rank, materiau) as f64
        * niveau.max(1) as f64
        * (1.0 + BONUS_DURABILITE_ARGENT * ameliorations_argent.max(0) as f64);

    (m.round() as i64).max(DURABILITE_MIN)
}

/// Gain de chaque stat à une montée de niveau : stat de base x 25 % x
/// nouveau niveau, arrondi, au moins 1.
pub fn gain_par_amelioration(base: i64, niveau: i64) -> i64 {
    let gain = base.max(1) as f64 * TAUX_GAIN_STAT * niveau.max(1) as f64;
    (gain.round() as i64).max(1)
}

/// Nombre de stats bonus différentes selon la rareté : 0 pour Commun, puis
/// une de plus à chaque palier (Mythique : 6). Sans rareté : 0.
pub fn nb_stats_bonus(rarete: Option<Rarete>) -> usize {
    match rarete {
        None | Some(Rarete::Commun) => 0,
        Some(Rarete::PeuCommun) => 1,
        Some(Rarete::Rare) => 2,
        Some(Rarete::SuperRare) => 3,
        Some(Rarete::Epique) => 4,
        Some(Rarete::Legendaire) => 5,
        Some(Rarete::Mythique) => 6,
    }
}

/// Tire au hasard les stats bonus d'un nouvel objet : `nb_stats_bonus`
/// stats différentes parmi celles que sa catégorie permet.
pub fn tirer_stats_bonus(categorie: Categorie, rarete: Option<Rarete>) -> Vec<Stat> {
    let mut possibles = categorie.stats_bonus_possibles();
    let nombre = nb_stats_bonus(rarete).min(possibles.len());
    let mut rng = rand::rng();

    // Tirage sans remise.
    let mut choisies = Vec::with_capacity(nombre);
    for _ in 0..nombre {
        choisies.push(possibles.remove(rng.random_range(0..possibles.len())));
    }

    choisies
}

/// Gains d'une montée de niveau : toutes les stats principales, plus la stat
/// bonus `autre` tirée au hasard parmi celles de l'objet (aucune pour un
/// objet qui n'a que ses stats principales).
pub fn gains(categorie: Categorie, autre: Option<Stat>, gain: i64) -> BTreeMap<Stat, i64> {
    let mut resultat = BTreeMap::new();

    for stat in categorie.stats_principales() {
        *resultat.entry(*stat).or_insert(0) += gain;
    }

    if let Some(autre) = autre {
        *resultat.entry(autre).or_insert(0) += gain;
    }

    resultat
}

// ============================================================
// ÉTAT D'UN OBJET (envoyé au client)
// ============================================================

#[derive(Debug, Clone, Serialize)]
pub struct EtatAmelioration {
    pub stuff_id: i64,
    pub nom: String,
    pub categorie: String,
    pub categorie_nom: String,
    pub materiau: String,
    pub niveau: i64,
    pub rarete: Option<String>,
    pub rang: Option<String>,
    pub durabilite: i64,
    pub durabilite_max: i64,
    /// Valeur de chaque stat de l'objet (les stats à 0 sont omises).
    pub stats: BTreeMap<String, i64>,
    pub stats_principales: Vec<String>,
    /// Améliorations avec de l'argent faites au niveau actuel (0 à 10).
    pub ameliorations_argent: i64,
    pub ameliorations_argent_requises: i64,
    /// Prix de la prochaine amélioration avec de l'argent (`None` quand les
    /// 10 sont faites).
    pub cout_argent: Option<i64>,
    pub objet_amelioration: String,
    pub ameliorations_requises: i64,
    pub ameliorations_possedees: i64,
    pub peut_monter_niveau: bool,
}

/// Résultat d'une amélioration ou d'une montée de niveau.
#[derive(Debug, Clone, Serialize)]
pub struct ResultatAmelioration {
    /// `argent` ou `niveau`.
    pub type_amelioration: &'static str,
    pub niveau: i64,
    /// Stats gagnées (montée de niveau uniquement).
    pub stats_gagnees: BTreeMap<String, i64>,
    /// Durabilité maximale gagnée (amélioration avec de l'argent).
    pub durabilite_gagnee: Option<i64>,
    /// Argent dépensé (amélioration avec de l'argent).
    pub cout: Option<i64>,
    /// Objets « amélioration » consommés (montée de niveau).
    pub objets_consommes: Option<i64>,
    pub etat: EtatAmelioration,
}

// ============================================================
// REQUÊTES
// ============================================================

#[derive(Debug, sqlx::FromRow)]
struct LigneEquipement {
    equipment_id: i64,
    stuff_id: i64,
    nom: String,
    categorie: String,
    categorie_nom: String,
    materiau: String,
    niveau: i64,
    ameliorations_argent: i64,
    durability: i64,
    durability_max: i64,
    rarete: Option<String>,
    rang: Option<String>,
    objet_amelioration_id: i64,
    objet_amelioration: String,
}

/// Armes et équipements VISIBLES du compte (?1) ; `?2` = un seul exemplaire
/// (NULL = tous).
const SQL_LIGNES: &str = r#"
SELECT
    eq.equipment_id          AS equipment_id,
    s.stuff_id               AS stuff_id,
    o.nom                    AS nom,
    eq.categorie             AS categorie,
    c.nom                    AS categorie_nom,
    eq.materiau              AS materiau,
    eq.niveau                AS niveau,
    eq.ameliorations_argent  AS ameliorations_argent,
    eq.durability            AS durability,
    eq.durability_max        AS durability_max,
    s.rarete                 AS rarete,
    s.rang                   AS rang,
    em.objet_amelioration_id AS objet_amelioration_id,
    a.nom                    AS objet_amelioration
FROM equipment eq
JOIN stuff s                  ON s.stuff_id = eq.stuff_id
JOIN objets_dispo o           ON o.objet_id = s.objet_id
JOIN categories_equipement c  ON c.categorie = eq.categorie
JOIN emplacements_equipement em ON em.emplacement = eq.emplacement
JOIN objets_dispo a           ON a.objet_id = em.objet_amelioration_id
WHERE s.account_id = ?1
  AND s.visible = 1
  AND (?2 IS NULL OR s.stuff_id = ?2)
ORDER BY o.nom, s.stuff_id
"#;

/// Stats des équipements visibles du compte (?1).
const SQL_STATS: &str = r#"
SELECT st.equipment_id, st.stat, st.valeur
FROM equipment_stats st
JOIN equipment eq ON eq.equipment_id = st.equipment_id
JOIN stuff s      ON s.stuff_id = eq.stuff_id
WHERE s.account_id = ?1
  AND s.visible = 1
  AND st.valeur > 0
"#;

/// Objets « amélioration » possédés (pile de base visible) du compte (?1).
const SQL_POSSEDES: &str = r#"
SELECT objet_id, COALESCE(SUM(quantity), 0)
FROM stuff
WHERE account_id = ?1
  AND visible = 1
  AND stack_key = 'base'
GROUP BY objet_id
"#;

fn construire_etat(
    ligne: &LigneEquipement,
    stats: BTreeMap<String, i64>,
    possedees: i64,
) -> EtatAmelioration {
    let categorie = Categorie::depuis_label(&ligne.categorie).unwrap_or(Categorie::ArmeContact);
    let faites = faites_au_niveau(ligne.ameliorations_argent, ligne.niveau);
    let requises = ameliorations_type_requises(ligne.niveau);

    EtatAmelioration {
        stuff_id: ligne.stuff_id,
        nom: ligne.nom.clone(),
        categorie: ligne.categorie.clone(),
        categorie_nom: ligne.categorie_nom.clone(),
        materiau: ligne.materiau.clone(),
        niveau: ligne.niveau,
        rarete: ligne.rarete.clone(),
        rang: ligne.rang.clone(),
        durabilite: ligne.durability,
        durabilite_max: ligne.durability_max,
        stats,
        stats_principales: categorie
            .stats_principales()
            .iter()
            .map(|s| s.label().to_string())
            .collect(),
        ameliorations_argent: faites,
        ameliorations_argent_requises: AMELIORATIONS_ARGENT_PAR_NIVEAU,
        cout_argent: (faites < AMELIORATIONS_ARGENT_PAR_NIVEAU)
            .then(|| cout_argent(ligne.ameliorations_argent)),
        objet_amelioration: ligne.objet_amelioration.clone(),
        ameliorations_requises: requises,
        ameliorations_possedees: possedees,
        peut_monter_niveau: faites >= AMELIORATIONS_ARGENT_PAR_NIVEAU && possedees >= requises,
    }
}

/// Armes et équipements du compte avec leur état d'amélioration.
pub async fn lister(
    pool: &SqlitePool,
    account_id: i64,
) -> Result<Vec<EtatAmelioration>, sqlx::Error> {
    lister_filtre(pool, account_id, None).await
}

/// État d'un exemplaire précis du compte.
pub async fn etat(
    pool: &SqlitePool,
    account_id: i64,
    stuff_id: i64,
) -> Result<EtatAmelioration, sqlx::Error> {
    lister_filtre(pool, account_id, Some(stuff_id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| erreur("Équipement introuvable"))
}

async fn lister_filtre(
    pool: &SqlitePool,
    account_id: i64,
    stuff_id: Option<i64>,
) -> Result<Vec<EtatAmelioration>, sqlx::Error> {
    let lignes: Vec<LigneEquipement> = sqlx::query_as(SQL_LIGNES)
        .bind(account_id)
        .bind(stuff_id)
        .fetch_all(pool)
        .await?;

    let stats: Vec<(i64, String, i64)> = sqlx::query_as(SQL_STATS)
        .bind(account_id)
        .fetch_all(pool)
        .await?;

    let possedes: Vec<(i64, i64)> = sqlx::query_as(SQL_POSSEDES)
        .bind(account_id)
        .fetch_all(pool)
        .await?;

    let mut stats_par_equipement: std::collections::HashMap<i64, BTreeMap<String, i64>> =
        std::collections::HashMap::new();

    for (equipment_id, stat, valeur) in stats {
        stats_par_equipement
            .entry(equipment_id)
            .or_default()
            .insert(stat, valeur);
    }

    let possedes: std::collections::HashMap<i64, i64> = possedes.into_iter().collect();

    Ok(lignes
        .iter()
        .map(|ligne| {
            construire_etat(
                ligne,
                stats_par_equipement
                    .remove(&ligne.equipment_id)
                    .unwrap_or_default(),
                possedes
                    .get(&ligne.objet_amelioration_id)
                    .copied()
                    .unwrap_or(0),
            )
        })
        .collect())
}

// ============================================================
// STATS D'UN NOUVEL EXEMPLAIRE
// ============================================================

/// Somme des stats de départ d'un exemplaire (colonne `equipment.stats_base`) :
/// chaque stat principale et chaque stat bonus part de `valeur`.
pub fn stats_base_total(categorie: Categorie, valeur: i64, nb_bonus: usize) -> i64 {
    valeur.max(0) * (categorie.stats_principales().len() + nb_bonus) as i64
}

/// Écrit les stats de départ d'un exemplaire : chaque stat principale et
/// chaque stat bonus tirée (selon la rareté) vaut `valeur`.
pub async fn initialiser_stats_tx(
    tx: &mut Transaction<'_, Sqlite>,
    equipment_id: i64,
    categorie: Categorie,
    valeur: i64,
    bonus: &[Stat],
) -> Result<(), sqlx::Error> {
    for stat in categorie.stats_principales().iter().chain(bonus.iter()) {
        sqlx::query(
            r#"
            INSERT OR IGNORE INTO equipment_stats (equipment_id, stat, valeur)
            VALUES (?, ?, ?)
            "#,
        )
        .bind(equipment_id)
        .bind(stat.label())
        .bind(valeur.max(0))
        .execute(&mut **tx)
        .await?;
    }

    Ok(())
}

/// Ajoute les gains aux stats de l'exemplaire et recopie la stat principale
/// dans les colonnes historiques `attack` (FOR d'une arme de contact) et
/// `defense` (DEF d'un équipement).
async fn appliquer_gains_tx(
    tx: &mut Transaction<'_, Sqlite>,
    equipment_id: i64,
    categorie: Categorie,
    gains: &BTreeMap<Stat, i64>,
) -> Result<(), sqlx::Error> {
    for (stat, gain) in gains {
        sqlx::query(
            r#"
            INSERT INTO equipment_stats (equipment_id, stat, valeur)
            VALUES (?, ?, ?)
            ON CONFLICT (equipment_id, stat)
            DO UPDATE SET valeur = valeur + excluded.valeur
            "#,
        )
        .bind(equipment_id)
        .bind(stat.label())
        .bind(gain)
        .execute(&mut **tx)
        .await?;
    }

    match categorie {
        Categorie::ArmeContact => {
            sqlx::query(
                r#"
                UPDATE equipment
                SET attack = COALESCE(
                    (SELECT valeur FROM equipment_stats
                     WHERE equipment_id = ?1 AND stat = 'FOR'),
                    attack
                )
                WHERE equipment_id = ?1
                "#,
            )
            .bind(equipment_id)
            .execute(&mut **tx)
            .await?;
        }
        Categorie::Equipement => {
            sqlx::query(
                r#"
                UPDATE equipment
                SET defense = COALESCE(
                    (SELECT valeur FROM equipment_stats
                     WHERE equipment_id = ?1 AND stat = 'DEF'),
                    defense
                )
                WHERE equipment_id = ?1
                "#,
            )
            .bind(equipment_id)
            .execute(&mut **tx)
            .await?;
        }
        _ => {}
    }

    Ok(())
}

fn gains_en_texte(gains: &BTreeMap<Stat, i64>) -> BTreeMap<String, i64> {
    gains
        .iter()
        .map(|(stat, gain)| (stat.label().to_string(), *gain))
        .collect()
}

// ============================================================
// TRANSACTIONS
// ============================================================

/// Prend le verrou d'écriture AVANT toute lecture (évite
/// SQLITE_BUSY_SNAPSHOT) et vérifie que l'exemplaire appartient au compte
/// et n'est pas masqué (par exemple en séquestre sur le marché).
async fn verrouiller_tx(
    tx: &mut Transaction<'_, Sqlite>,
    account_id: i64,
    stuff_id: i64,
) -> Result<(), sqlx::Error> {
    let resultat = sqlx::query(
        r#"
        UPDATE equipment
        SET niveau = niveau
        WHERE stuff_id = ?1
          AND stuff_id IN (
              SELECT stuff_id FROM stuff
              WHERE stuff_id = ?1 AND account_id = ?2 AND visible = 1
          )
        "#,
    )
    .bind(stuff_id)
    .bind(account_id)
    .execute(&mut **tx)
    .await?;

    if resultat.rows_affected() == 0 {
        return Err(erreur(
            "Équipement introuvable (ou en vente sur le marché)",
        ));
    }

    Ok(())
}

async fn charger_ligne_tx(
    tx: &mut Transaction<'_, Sqlite>,
    account_id: i64,
    stuff_id: i64,
) -> Result<LigneEquipement, sqlx::Error> {
    sqlx::query_as::<_, LigneEquipement>(SQL_LIGNES)
        .bind(account_id)
        .bind(Some(stuff_id))
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| erreur("Équipement introuvable"))
}

/// Tire la stat bonus d'une montée de niveau parmi celles de l'objet, sans
/// garder le générateur (qui n'est pas `Send`) pendant un `await`.
fn tirer_autre(bonus: &[Stat]) -> Option<Stat> {
    if bonus.is_empty() {
        return None;
    }

    let mut rng = rand::rng();
    Some(bonus[rng.random_range(0..bonus.len())])
}

/// Gain d'une amélioration pour cet exemplaire, au niveau `niveau`.
fn gain_exemplaire(ligne: &LigneEquipement, niveau: i64) -> i64 {
    let base = stat_de_base(
        ligne.rarete.as_deref().and_then(Rarete::depuis_label),
        ligne.rang.as_deref().and_then(Rank::depuis_label),
    );
    gain_par_amelioration(base, niveau)
}

/// Amélioration avec de l'argent (10 par niveau).
pub async fn ameliorer_argent(
    pool: &SqlitePool,
    account_id: i64,
    stuff_id: i64,
) -> Result<ResultatAmelioration, sqlx::Error> {
    let mut tx = pool.begin().await?;

    verrouiller_tx(&mut tx, account_id, stuff_id).await?;

    let ligne = charger_ligne_tx(&mut tx, account_id, stuff_id).await?;
    let categorie = Categorie::depuis_label(&ligne.categorie)
        .ok_or_else(|| erreur("Catégorie d'équipement inconnue"))?;

    let faites = faites_au_niveau(ligne.ameliorations_argent, ligne.niveau);

    if faites >= AMELIORATIONS_ARGENT_PAR_NIVEAU {
        return Err(erreur(format!(
            "Les {AMELIORATIONS_ARGENT_PAR_NIVEAU} améliorations avec de l'argent du niveau {} \
             sont faites : il faut maintenant {} × « {} » pour monter de niveau",
            ligne.niveau,
            ameliorations_type_requises(ligne.niveau),
            ligne.objet_amelioration,
        )));
    }

    let cout = cout_argent(ligne.ameliorations_argent);

    if let Err(e) = WalletManager::debiter_tx(&mut tx, account_id, cout).await {
        return Err(match e {
            sqlx::Error::Protocol(_) => erreur(format!("Argent insuffisant : {cout} requis")),
            autre => autre,
        });
    }

    // L'argent n'augmente que la durabilité (maximum et courante) : les
    // stats ne montent qu'avec le niveau.
    let nouvelle_max = durabilite_max(
        ligne.rarete.as_deref().and_then(Rarete::depuis_label),
        ligne.rang.as_deref().and_then(Rank::depuis_label),
        Materiau::depuis_label(&ligne.materiau),
        ligne.niveau,
        ligne.ameliorations_argent + 1,
    )
    .max(ligne.durability_max);

    let difference = nouvelle_max - ligne.durability_max;

    sqlx::query(
        r#"
        UPDATE equipment
        SET ameliorations_argent = ameliorations_argent + 1,
            durability_max = ?,
            durability = MIN(?, durability + ?)
        WHERE equipment_id = ?
        "#,
    )
    .bind(nouvelle_max)
    .bind(nouvelle_max)
    .bind(difference)
    .bind(ligne.equipment_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    let _ = categorie;

    Ok(ResultatAmelioration {
        type_amelioration: "argent",
        niveau: ligne.niveau,
        stats_gagnees: BTreeMap::new(),
        durabilite_gagnee: Some(difference),
        cout: Some(cout),
        objets_consommes: None,
        etat: etat(pool, account_id, stuff_id).await?,
    })
}

/// Montée de niveau : 10 améliorations avec de l'argent faites, puis
/// 30 x niveau objets « amélioration » du type de l'objet consommés.
pub async fn monter_niveau(
    pool: &SqlitePool,
    account_id: i64,
    stuff_id: i64,
) -> Result<ResultatAmelioration, sqlx::Error> {
    let mut tx = pool.begin().await?;

    verrouiller_tx(&mut tx, account_id, stuff_id).await?;

    let ligne = charger_ligne_tx(&mut tx, account_id, stuff_id).await?;
    let categorie = Categorie::depuis_label(&ligne.categorie)
        .ok_or_else(|| erreur("Catégorie d'équipement inconnue"))?;

    let faites = faites_au_niveau(ligne.ameliorations_argent, ligne.niveau);

    if faites < AMELIORATIONS_ARGENT_PAR_NIVEAU {
        return Err(erreur(format!(
            "Il faut d'abord {AMELIORATIONS_ARGENT_PAR_NIVEAU} améliorations avec de l'argent \
             ({faites}/{AMELIORATIONS_ARGENT_PAR_NIVEAU})",
        )));
    }

    let requises = ameliorations_type_requises(ligne.niveau);

    // Le verrou d'écriture est déjà pris : la lecture est sûre.
    let possedees: i64 = sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(quantity), 0)
        FROM stuff
        WHERE account_id = ? AND objet_id = ? AND stack_key = 'base' AND visible = 1
        "#,
    )
    .bind(account_id)
    .bind(ligne.objet_amelioration_id)
    .fetch_one(&mut *tx)
    .await?;

    if possedees < requises {
        return Err(erreur(format!(
            "Il faut {requises} × « {} » (vous en avez {possedees})",
            ligne.objet_amelioration,
        )));
    }

    Inventaire::retirer_tx(
        &mut tx,
        account_id,
        ligne.objet_amelioration_id,
        requises as u64,
    )
    .await?;

    let nouveau_niveau = ligne.niveau + 1;

    // La durabilité maximale ne diminue jamais ; la durabilité actuelle
    // gagne la même différence.
    let nouvelle_max = durabilite_max(
        ligne.rarete.as_deref().and_then(Rarete::depuis_label),
        ligne.rang.as_deref().and_then(Rank::depuis_label),
        Materiau::depuis_label(&ligne.materiau),
        nouveau_niveau,
        ligne.ameliorations_argent,
    )
    .max(ligne.durability_max);

    let difference = nouvelle_max - ligne.durability_max;

    sqlx::query(
        r#"
        UPDATE equipment
        SET niveau = ?,
            durability_max = ?,
            durability = MIN(?, durability + ?)
        WHERE equipment_id = ?
        "#,
    )
    .bind(nouveau_niveau)
    .bind(nouvelle_max)
    .bind(nouvelle_max)
    .bind(difference)
    .bind(ligne.equipment_id)
    .execute(&mut *tx)
    .await?;

    // Stats bonus de l'objet (celles qui ne sont pas principales).
    let presentes: Vec<String> =
        sqlx::query_scalar("SELECT stat FROM equipment_stats WHERE equipment_id = ?")
            .bind(ligne.equipment_id)
            .fetch_all(&mut *tx)
            .await?;

    let bonus: Vec<Stat> = presentes
        .iter()
        .filter_map(|label| Stat::depuis_label(label))
        .filter(|stat| !categorie.stats_principales().contains(stat))
        .collect();

    let gains = gains(
        categorie,
        tirer_autre(&bonus),
        gain_exemplaire(&ligne, nouveau_niveau),
    );

    appliquer_gains_tx(&mut tx, ligne.equipment_id, categorie, &gains).await?;

    tx.commit().await?;

    Ok(ResultatAmelioration {
        type_amelioration: "niveau",
        niveau: nouveau_niveau,
        stats_gagnees: gains_en_texte(&gains),
        durabilite_gagnee: Some(difference),
        cout: None,
        objets_consommes: Some(requises),
        etat: etat(pool, account_id, stuff_id).await?,
    })
}

// ============================================================
// TESTS
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_cout_commence_a_100_et_monte_de_10_pour_cent() {
        let couts: Vec<i64> = (0..10).map(cout_argent).collect();
        assert_eq!(couts, vec![100, 110, 121, 133, 146, 161, 177, 195, 214, 236]);
    }

    #[test]
    fn le_cout_ne_deborde_jamais() {
        assert_eq!(cout_argent(-5), 100);
        assert!(cout_argent(10_000) > 0);
        assert!(cout_argent(i64::MAX) > 0);
    }

    #[test]
    fn la_durabilite_ne_descend_jamais_sous_500() {
        // Rank G x Commun = 0,6 : 300 avant le minimum.
        let d = durabilite_max(Some(Rarete::Commun), Some(Rank::G), Some(Materiau::Bois), 1, 0);
        assert_eq!(d, 500);
        assert_eq!(durabilite_max(None, None, None, 1, 0), 500);
        assert_eq!(durabilite_max(None, None, None, 0, 0), 500);
    }

    #[test]
    fn les_points_d_un_objet_sont_niveau_fois_matiere_rarete_rang() {
        // Épée en bois, Commun, rang G, niveau 1 : 1 x (1 + 1 + 1).
        assert_eq!(
            points_objet(1, Some(Materiau::Bois), Some(Rarete::Commun), Some(Rank::G)),
            3
        );
        // Pierre (2) + Rare (3) + rang C (5) = 10, niveau 2 : 20.
        assert_eq!(
            points_objet(2, Some(Materiau::Pierre), Some(Rarete::Rare), Some(Rank::C)),
            20
        );
        // Le maximum : Trixium (8) + Mythique (7) + SSS (10) = 25, niveau 3 : 75.
        assert_eq!(
            points_objet(3, Some(Materiau::Trixium), Some(Rarete::Mythique), Some(Rank::SSS)),
            75
        );
        // Valeurs inconnues : 1 chacune ; niveau 0 compte pour 1.
        assert_eq!(points_objet(0, None, None, None), 3);

        // Chaque palier de matière, de rareté et de rang augmente les points.
        let matieres: Vec<i64> = Materiau::TOUS.iter().map(|m| valeur_materiau(Some(*m))).collect();
        assert_eq!(matieres, vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let rangs: Vec<i64> = Rank::TOUS.iter().map(|r| valeur_rang(Some(*r))).collect();
        assert_eq!(rangs, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
        assert_eq!(valeur_rarete(Some(Rarete::Mythique)), 7);
    }

    #[test]
    fn la_durabilite_monte_par_paliers_de_materiau_de_rang_et_de_rarete() {
        // Commun, rang G, Bois : 500.
        let d = |r, k, m| durabilite_de_base(Some(r), Some(k), Some(m));
        assert_eq!(d(Rarete::Commun, Rank::G, Materiau::Bois), 500);

        // Le matériau ajoute 100 par palier : Bois 0 ... Trixium 700.
        let par_materiau: Vec<i64> = Materiau::TOUS
            .iter()
            .map(|m| d(Rarete::Commun, Rank::G, *m))
            .collect();
        assert_eq!(par_materiau, vec![500, 600, 700, 800, 900, 1000, 1100, 1200]);

        // Chaque rang ajoute 200 : G 500 ... SSS 2300.
        let par_rang: Vec<i64> = Rank::TOUS
            .iter()
            .map(|k| d(Rarete::Commun, *k, Materiau::Bois))
            .collect();
        assert_eq!(par_rang, vec![500, 700, 900, 1100, 1300, 1500, 1700, 1900, 2100, 2300]);

        // Chaque rareté ajoute 300 : Commun 500 ... Mythique 2300.
        let raretes = [
            Rarete::Commun,
            Rarete::PeuCommun,
            Rarete::Rare,
            Rarete::SuperRare,
            Rarete::Epique,
            Rarete::Legendaire,
            Rarete::Mythique,
        ];
        let par_rarete: Vec<i64> = raretes
            .iter()
            .map(|r| d(*r, Rank::G, Materiau::Bois))
            .collect();
        assert_eq!(par_rarete, vec![500, 800, 1100, 1400, 1700, 2000, 2300]);

        // Tout s'additionne : Mythique SSS Oricalque = 500 + 600 + 1800 + 1800.
        assert_eq!(d(Rarete::Mythique, Rank::SSS, Materiau::Oricalque), 4700);

        // Sans rareté, rang ni matériau : le minimum.
        assert_eq!(durabilite_de_base(None, None, None), 500);
    }

    #[test]
    fn le_materiau_et_le_niveau_augmentent_la_durabilite() {
        let mut precedente = 0;
        for materiau in Materiau::TOUS {
            let d = durabilite_max(None, None, Some(materiau), 1, 0);
            assert!(d > precedente, "{materiau:?}");
            precedente = d;
        }

        let n1 = durabilite_max(Some(Rarete::Rare), Some(Rank::C), Some(Materiau::Fer), 1, 0);
        let n2 = durabilite_max(Some(Rarete::Rare), Some(Rank::C), Some(Materiau::Fer), 2, 0);
        assert_eq!(n2, n1 * 2);
    }

    #[test]
    fn chaque_amelioration_d_argent_ajoute_10_pour_cent_de_durabilite() {
        let d = |n| durabilite_max(None, None, None, 1, n);
        assert_eq!(d(0), 500);
        assert_eq!(d(1), 550);
        assert_eq!(d(10), 1000);
    }

    #[test]
    fn le_materiau_augmente_le_prix() {
        let mut precedent = 0.0;
        for materiau in Materiau::TOUS {
            assert!(materiau.multiplicateur_prix() > precedent, "{materiau:?}");
            precedent = materiau.multiplicateur_prix();
        }
        assert_eq!(Materiau::Bois.multiplicateur_prix(), 1.0);
    }

    #[test]
    fn les_materiaux_se_lisent_sans_tenir_compte_de_la_casse() {
        assert_eq!(Materiau::depuis_label("diamant"), Some(Materiau::Diamant));
        assert_eq!(Materiau::depuis_label("ORICALQUE"), Some(Materiau::Oricalque));
        assert_eq!(Materiau::depuis_label("plastique"), None);
    }

    #[test]
    fn les_ameliorations_de_type_sont_30_fois_le_niveau() {
        assert_eq!(ameliorations_type_requises(1), 30);
        assert_eq!(ameliorations_type_requises(2), 60);
        assert_eq!(ameliorations_type_requises(7), 210);
    }

    #[test]
    fn dix_ameliorations_par_niveau() {
        assert_eq!(faites_au_niveau(0, 1), 0);
        assert_eq!(faites_au_niveau(10, 1), 10);
        assert_eq!(faites_au_niveau(10, 2), 0);
        assert_eq!(faites_au_niveau(14, 2), 4);
        assert_eq!(faites_au_niveau(99, 2), 10);
    }

    #[test]
    fn les_stats_principales_suivent_la_regle() {
        use Stat::*;
        assert_eq!(Categorie::ArmeContact.stats_principales(), &[For]);
        assert_eq!(Categorie::Equipement.stats_principales(), &[Def, Con]);
        assert_eq!(Categorie::Anneau.stats_principales(), &[Int, Con]);
        assert_eq!(Categorie::ArmeFeu.stats_principales(), &[Portee, Precision]);
        assert_eq!(Categorie::ArmeMagique.stats_principales(), &[ManaMax, Int]);
        assert_eq!(
            Categorie::ArmeDistance.stats_principales(),
            &[Portee, Precision, Dex]
        );
    }

    #[test]
    fn un_gain_augmente_les_principales_et_la_bonus_tiree() {
        for categorie in Categorie::TOUTES {
            for autre in categorie.stats_bonus_possibles() {
                let g = gains(categorie, Some(autre), 3);

                for principale in categorie.stats_principales() {
                    assert!(g[principale] >= 3, "{categorie:?} {principale:?}");
                }
                assert_eq!(g[&autre], 3);
                assert_eq!(g.len(), categorie.stats_principales().len() + 1);
            }

            // Un objet sans stat bonus (Commun) ne gagne que ses principales.
            let g = gains(categorie, None, 3);
            assert_eq!(g.len(), categorie.stats_principales().len());
        }
    }

    #[test]
    fn les_stats_bonus_viennent_de_toutes_les_stats_du_personnage() {
        use Stat::*;

        // 12 stats de personnage, sans doublon.
        assert_eq!(Stat::TOUTES.len(), 12);
        for stat in Stat::TOUTES {
            assert_eq!(Stat::depuis_label(stat.label()), Some(stat));
        }

        for categorie in Categorie::TOUTES {
            let possibles = categorie.stats_bonus_possibles();

            // Toutes les stats, sauf les principales de la catégorie.
            assert_eq!(possibles.len(), 12 - categorie.stats_principales().len());
            for principale in categorie.stats_principales() {
                assert!(!possibles.contains(principale));
            }
        }

        // L'arme de contact peut recevoir n'importe quelle stat hors FOR.
        let contact = Categorie::ArmeContact.stats_bonus_possibles();
        assert!(contact.contains(&Sag) && contact.contains(&Cha) && contact.contains(&Dex));
        assert!(!contact.contains(&For));
    }

    #[test]
    fn plus_l_objet_est_rare_plus_il_a_de_stats_bonus() {
        let raretes = [
            Rarete::Commun,
            Rarete::PeuCommun,
            Rarete::Rare,
            Rarete::SuperRare,
            Rarete::Epique,
            Rarete::Legendaire,
            Rarete::Mythique,
        ];

        let nombres: Vec<usize> = raretes.iter().map(|r| nb_stats_bonus(Some(*r))).collect();
        assert_eq!(nombres, vec![0, 1, 2, 3, 4, 5, 6]);
        assert_eq!(nb_stats_bonus(None), 0);

        // Toutes les catégories ont assez de stats possibles pour que le
        // nombre de stats bonus suive exactement la rareté.
        for categorie in Categorie::TOUTES {
            for (rarete, attendu) in raretes.iter().zip(&nombres) {
                assert_eq!(tirer_stats_bonus(categorie, Some(*rarete)).len(), *attendu);
            }
        }

        let tires = |r| tirer_stats_bonus(Categorie::Anneau, Some(r));
        assert!(tires(Rarete::Commun).is_empty());
        assert_eq!(tires(Rarete::Mythique).len(), 6);

        // Toujours des stats différentes, de la catégorie, jamais principales.
        for _ in 0..50 {
            let t = tires(Rarete::Rare);
            assert_ne!(t[0], t[1]);
            for stat in t {
                assert!(Categorie::Anneau.stats_bonus_possibles().contains(&stat));
                assert!(!Categorie::Anneau.stats_principales().contains(&stat));
            }
        }
    }

    #[test]
    fn le_gain_monte_avec_le_niveau_et_la_qualite() {
        // Objet de base : +1 au début, puis ça grossit petit à petit.
        let gains: Vec<i64> = (2..=12).map(|n| gain_par_amelioration(1, n)).collect();
        assert_eq!(gains, vec![1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3]);
        // Une meilleure qualité de base gagne plus.
        assert_eq!(gain_par_amelioration(13, 1), 3);
        assert_eq!(gain_par_amelioration(13, 2), 7);
        // Jamais 0.
        assert_eq!(gain_par_amelioration(0, 1), 1);
    }

    #[test]
    fn les_categories_se_relisent_depuis_la_base() {
        for categorie in Categorie::TOUTES {
            assert_eq!(Categorie::depuis_label(categorie.label()), Some(categorie));
        }
        assert_eq!(Categorie::par_defaut("armes"), Categorie::ArmeContact);
        assert_eq!(Categorie::par_defaut("equipment"), Categorie::Equipement);
        assert_eq!(Categorie::ArmeFeu.equipment_type(), "weapon");
        assert_eq!(Categorie::Anneau.equipment_type(), "armure");
    }
}

// ============================================================
// TEST D'INTÉGRATION (base SQLite en mémoire)
// ============================================================

#[cfg(test)]
mod tests_base {
    use super::*;
    use crate::gameplay::tresor::ArtefactTire;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn base_prete() -> (SqlitePool, i64) {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();

        sqlx::migrate!("./migrations").run(&pool).await.unwrap();

        sqlx::query("INSERT INTO users (user_id, email, password_hash) VALUES ('u1', 'a@b.c', 'x')")
            .execute(&pool)
            .await
            .unwrap();

        let account_id: i64 = sqlx::query_scalar(
            "INSERT INTO accounts (user_id, account_name, class_name, role_id)
             VALUES ('u1', 'Test', 'Épéiste', (SELECT role_id FROM roles LIMIT 1))
             RETURNING account_id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();

        sqlx::query("INSERT INTO wallets (account_id, balance) VALUES (?, 1000000)")
            .bind(account_id)
            .execute(&pool)
            .await
            .unwrap();

        (pool, account_id)
    }

    async fn donner_epee(pool: &SqlitePool, account_id: i64, nom: &str) -> i64 {
        let mut inv = Inventaire::new(pool.clone(), account_id).await.unwrap();
        inv.ajouter_artefact(&ArtefactTire {
            nom: nom.to_string(),
            quantite: 1,
            rarete: Some(Rarete::Commun),
            rank: Some(Rank::E),
        })
        .await
        .unwrap();

        sqlx::query_scalar(
            "SELECT s.stuff_id FROM stuff s JOIN objets_dispo o ON o.objet_id = s.objet_id
             WHERE s.account_id = ? AND o.nom = ?",
        )
        .bind(account_id)
        .bind(nom)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn une_epee_naît_niveau_1_avec_ses_stats_et_500_de_durabilite() {
        let (pool, compte) = base_prete().await;
        let stuff = donner_epee(&pool, compte, "épée de pierre").await;

        let e = etat(&pool, compte, stuff).await.unwrap();
        assert_eq!(e.niveau, 1);
        assert_eq!(e.materiau, "Pierre");
        assert_eq!(e.categorie, "arme_contact");
        assert_eq!(e.durabilite_max, 1000); // 500 + 100 (Pierre) + 2 x 200 (rang E) + 0 (Commun)
        assert_eq!(e.stats.get("FOR"), Some(&1));
        assert_eq!(e.cout_argent, Some(100));
        assert_eq!(e.ameliorations_requises, 30);
        assert!(!e.peut_monter_niveau);
    }

    #[tokio::test]
    async fn les_dix_ameliorations_puis_la_montee_de_niveau() {
        let (pool, compte) = base_prete().await;
        let stuff = donner_epee(&pool, compte, "épée de bois").await;

        let solde_avant: i64 = sqlx::query_scalar("SELECT balance FROM wallets WHERE account_id = ?")
            .bind(compte).fetch_one(&pool).await.unwrap();

        // Montée de niveau impossible avant les 10 améliorations.
        assert!(monter_niveau(&pool, compte, stuff).await.is_err());

        let mut depense = 0;
        for i in 0..10 {
            let r = ameliorer_argent(&pool, compte, stuff).await.unwrap();
            assert_eq!(r.cout, Some(cout_argent(i)));
            depense += r.cout.unwrap();
            // L'argent n'augmente que la durabilité : +50, jamais de stats.
            assert!(r.stats_gagnees.is_empty());
            assert_eq!(r.durabilite_gagnee, Some(90)); // 10 % de 900 (500 + 2 x 200)
            assert_eq!(r.etat.stats["FOR"], 1);
            assert!(!r.etat.stats.contains_key("DEX"));
            assert_eq!(r.etat.durabilite, r.etat.durabilite_max);
        }

        let solde_apres: i64 = sqlx::query_scalar("SELECT balance FROM wallets WHERE account_id = ?")
            .bind(compte).fetch_one(&pool).await.unwrap();
        assert_eq!(solde_avant - solde_apres, depense);

        // Une 11e amélioration d'argent est refusée.
        assert!(ameliorer_argent(&pool, compte, stuff).await.is_err());

        // Pas assez d'objets « amélioration » : refus et rien n'est consommé.
        assert!(monter_niveau(&pool, compte, stuff).await.is_err());

        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_objet("amélioration pour épée", 31).await.unwrap();

        let e = etat(&pool, compte, stuff).await.unwrap();
        assert!(e.peut_monter_niveau);
        assert_eq!(e.durabilite_max, 1800); // 900 x (1 + 10 x 10 %)

        let r = monter_niveau(&pool, compte, stuff).await.unwrap();
        assert_eq!(r.niveau, 2);
        assert_eq!(r.objets_consommes, Some(30));
        assert_eq!(r.etat.ameliorations_possedees, 1);
        assert_eq!(r.etat.ameliorations_argent, 0);
        assert_eq!(r.etat.ameliorations_requises, 60);
        // Le niveau double la durabilité de base (900 x 2) et garde le bonus d'argent.
        assert_eq!(r.etat.durabilite_max, 3600);
        assert_eq!(r.etat.durabilite, r.etat.durabilite_max);
        // Les stats montent à la montée de niveau : FOR 1 -> 2 (+1 au début) et une autre stat.
        assert_eq!(r.etat.stats["FOR"], 2);
        assert_eq!(r.stats_gagnees["FOR"], 1);
        // Objet Commun : seulement sa stat principale, pas de stat bonus.
        assert_eq!(r.stats_gagnees.len(), 1);
        assert!(!r.etat.stats.contains_key("DEX"));
        // Le prix continue de monter : 11e amélioration au niveau 2.
        assert_eq!(r.etat.cout_argent, Some(cout_argent(10)));
    }

    #[tokio::test]
    async fn argent_insuffisant_et_objet_d_un_autre_compte_sont_refuses() {
        let (pool, compte) = base_prete().await;
        let stuff = donner_epee(&pool, compte, "épée de bois").await;

        sqlx::query("UPDATE wallets SET balance = 50 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();
        let e = ameliorer_argent(&pool, compte, stuff).await.unwrap_err();
        assert!(e.to_string().contains("Argent insuffisant"), "{e}");

        // Rien n'a été modifié.
        let e = etat(&pool, compte, stuff).await.unwrap();
        assert_eq!(e.ameliorations_argent, 0);

        assert!(ameliorer_argent(&pool, compte + 99, stuff).await.is_err());
    }

    #[tokio::test]
    async fn la_base_refuse_une_durabilite_sous_500() {
        let (pool, compte) = base_prete().await;
        let stuff = donner_epee(&pool, compte, "épée de bois").await;

        let r = sqlx::query("UPDATE equipment SET durability_max = 400, durability = 100 WHERE stuff_id = ?")
            .bind(stuff).execute(&pool).await;
        assert!(r.is_err());
    }

    /// Même calcul que les requêtes du marché : stats actuelles / stats de départ.
    async fn buffs(pool: &SqlitePool, stuff_id: i64) -> Option<f64> {
        sqlx::query_scalar(
            "SELECT CASE WHEN e.stats_base > 0
                    THEN (SELECT COALESCE(SUM(valeur), 0) FROM equipment_stats
                          WHERE equipment_id = e.equipment_id) * 1.0 / e.stats_base
                    END
             FROM equipment e WHERE e.stuff_id = ?",
        )
        .bind(stuff_id)
        .fetch_one(pool)
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn les_buffs_des_niveaux_font_monter_le_prix() {
        use crate::gameplay::prix::facteur_qualite;

        let (pool, compte) = base_prete().await;
        let stuff = donner_epee(&pool, compte, "épée de bois").await;

        let avant = buffs(&pool, stuff).await;
        assert_eq!(avant, Some(1.0));
        let f_avant = facteur_qualite("armes", Some("Commun"), Some("E"), Some(900), Some("Bois"), avant);

        // L'argent ne touche pas aux stats : le prix (hors durabilité) ne bouge pas.
        for _ in 0..10 {
            ameliorer_argent(&pool, compte, stuff).await.unwrap();
        }
        assert_eq!(buffs(&pool, stuff).await, Some(1.0));

        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_objet("amélioration pour épée", 30).await.unwrap();
        monter_niveau(&pool, compte, stuff).await.unwrap();

        // Objet Commun : seule FOR monte, 1 -> 2 : x2.
        let apres = buffs(&pool, stuff).await;
        assert_eq!(apres, Some(2.0));
        let f_apres = facteur_qualite("armes", Some("Commun"), Some("E"), Some(900), Some("Bois"), apres);
        assert!(f_apres > f_avant);
        assert!((f_apres / f_avant - 2.0).abs() < 1e-9);
    }

    async fn donner_armure(pool: &SqlitePool, compte: i64, nom: &str, emplacement: Option<&str>) -> i64 {
        sqlx::query("INSERT INTO objets_dispo (nom, type, image_path, prix_base) VALUES (?, 'equipment', 'x.png', 40)")
            .bind(nom).execute(pool).await.unwrap();
        sqlx::query(
            "INSERT INTO objet_equipement (objet_id, categorie, materiau, emplacement)
             SELECT objet_id, 'equipement', 'Fer', ? FROM objets_dispo WHERE nom = ?",
        )
        .bind(emplacement).bind(nom).execute(pool).await.unwrap();

        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_artefact(&ArtefactTire {
            nom: nom.to_string(),
            quantite: 1,
            rarete: Some(Rarete::Commun),
            rank: Some(Rank::E),
        })
        .await
        .unwrap();

        sqlx::query_scalar(
            "SELECT s.stuff_id FROM stuff s JOIN objets_dispo o ON o.objet_id = s.objet_id
             WHERE s.account_id = ? AND o.nom = ?",
        )
        .bind(compte).bind(nom).fetch_one(pool).await.unwrap()
    }

    #[tokio::test]
    async fn chaque_piece_d_armure_a_sa_propre_amelioration() {
        let (pool, compte) = base_prete().await;

        // Emplacement du catalogue, ou deviné d'après le nom.
        let casque = donner_armure(&pool, compte, "heaume de fer d'essai", Some("casque")).await;
        let plastron = donner_armure(&pool, compte, "plastron de fer d'essai", None).await;
        let jambieres = donner_armure(&pool, compte, "jambières de fer d'essai", None).await;
        let bottes = donner_armure(&pool, compte, "bottes de fer d'essai", None).await;

        for (stuff, attendu) in [
            (casque, "amélioration casque"),
            (plastron, "amélioration plastron"),
            (jambieres, "amélioration jambières"),
            (bottes, "amélioration bottes"),
        ] {
            let e = etat(&pool, compte, stuff).await.unwrap();
            assert_eq!(e.objet_amelioration, attendu);
            assert_eq!(e.categorie, "equipement");
            assert_eq!(e.stats_principales, vec!["DEF", "CON"]);
            assert_eq!(e.stats["DEF"], 1);
            assert_eq!(e.stats["CON"], 1);
        }

        // La montée de niveau d'un casque consomme « amélioration casque »
        // (et pas celle d'une autre pièce).
        for _ in 0..10 {
            ameliorer_argent(&pool, compte, casque).await.unwrap();
        }
        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_objet("amélioration bottes", 30).await.unwrap();
        assert!(monter_niveau(&pool, compte, casque).await.is_err());

        inv.ajouter_objet("amélioration casque", 30).await.unwrap();
        let r = monter_niveau(&pool, compte, casque).await.unwrap();
        assert_eq!(r.niveau, 2);
        // DEF et CON augmentent toutes les deux ; defense recopiée.
        assert!(r.stats_gagnees["DEF"] >= 1 && r.stats_gagnees["CON"] >= 1);
        let defense: i64 = sqlx::query_scalar("SELECT defense FROM equipment WHERE stuff_id = ?")
            .bind(casque).fetch_one(&pool).await.unwrap();
        assert_eq!(defense, r.etat.stats["DEF"]);

        // Les bottes n'ont pas été consommées.
        let bottes_restantes: i64 = sqlx::query_scalar(
            "SELECT COALESCE(SUM(quantity), 0) FROM stuff s JOIN objets_dispo o ON o.objet_id = s.objet_id
             WHERE s.account_id = ? AND o.nom = 'amélioration bottes'",
        )
        .bind(compte).fetch_one(&pool).await.unwrap();
        assert_eq!(bottes_restantes, 30);
    }

    #[tokio::test]
    async fn une_armure_sans_emplacement_connu_est_refusee_a_la_creation() {
        let (pool, compte) = base_prete().await;

        sqlx::query("INSERT INTO objets_dispo (nom, type, image_path, prix_base) VALUES ('truc', 'equipment', 'x.png', 40)")
            .execute(&pool).await.unwrap();
        sqlx::query("INSERT INTO objet_equipement (objet_id, categorie, materiau) SELECT objet_id, 'equipement', 'Fer' FROM objets_dispo WHERE nom = 'truc'")
            .execute(&pool).await.unwrap();

        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        let r = inv
            .ajouter_artefact(&ArtefactTire {
                nom: "truc".to_string(),
                quantite: 1,
                rarete: Some(Rarete::Commun),
                rank: Some(Rank::E),
            })
            .await;
        assert!(r.is_err());
        assert!(r.unwrap_err().to_string().contains("Emplacement inconnu"));
    }

    /// Prix conseillé par le marché pour un exemplaire de l'inventaire.
    async fn prix_marche(pool: &SqlitePool, compte: i64, stuff: i64) -> i64 {
        use crate::gameplay::market_manager::MarketManager;

        MarketManager::new(pool.clone())
            .inventaire_vendable(compte)
            .await
            .unwrap()
            .into_iter()
            .find(|o| o.stuff_id == stuff)
            .unwrap()
            .prix_conseille
    }

    #[tokio::test]
    async fn le_marche_prix_la_matiere_les_stats_et_la_durabilite() {
        let (pool, compte) = base_prete().await;
        let bois = donner_epee(&pool, compte, "épée de bois").await;
        let pierre = donner_epee(&pool, compte, "épée de pierre").await;

        // Prix du catalogue (propres à chaque base de données).
        let catalogue = |nom: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, i64>("SELECT prix_base FROM objets_dispo WHERE nom = ?")
                    .bind(nom)
                    .fetch_one(&pool)
                    .await
                    .unwrap()
            }
        };
        let base_bois = catalogue("épée de bois").await;
        let base_pierre = catalogue("épée de pierre").await;

        // Commun, rang E (x1), neuves : prix du catalogue, x2 pour la pierre (matière).
        let prix_bois = prix_marche(&pool, compte, bois).await;
        let prix_pierre = prix_marche(&pool, compte, pierre).await;
        assert_eq!(prix_bois, base_bois);
        assert_eq!(prix_pierre, base_pierre * 2);

        // L'usure fait baisser le prix : moitié de durabilité, moitié prix.
        sqlx::query("UPDATE equipment SET durability = durability_max / 2 WHERE stuff_id = ?")
            .bind(pierre).execute(&pool).await.unwrap();
        assert_eq!(prix_marche(&pool, compte, pierre).await, base_pierre);

        // Un objet cassé ne vaut jamais 0 : au minimum 1 % du prix du catalogue.
        sqlx::query("UPDATE equipment SET durability = 0 WHERE stuff_id = ?")
            .bind(pierre).execute(&pool).await.unwrap();
        let minimum = ((base_pierre as f64 * crate::gameplay::prix::FACTEUR_MIN).round() as i64).max(1);
        assert_eq!(prix_marche(&pool, compte, pierre).await, minimum);

        // Une durabilité plus haute augmente le prix : chaque amélioration payée
        // ajoute +10 % de durabilité (900 -> 1800 après 10 améliorations), donc x2.
        let mut precedent = prix_bois;
        for _ in 0..10 {
            ameliorer_argent(&pool, compte, bois).await.unwrap();
            let prix = prix_marche(&pool, compte, bois).await;
            assert!(prix >= precedent);
            precedent = prix;
        }
        assert_eq!(precedent, prix_bois * 2);

        // Montée de niveau : durabilité x2 (niveau 2, soit 3600 / 900 = x4) et
        // stats FOR 1 -> 2 (x2) : le prix est multiplié par 8.
        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_objet("amélioration pour épée", 30).await.unwrap();
        monter_niveau(&pool, compte, bois).await.unwrap();
        assert_eq!(prix_marche(&pool, compte, bois).await, prix_bois * 8);
    }
}
