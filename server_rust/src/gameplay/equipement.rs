//! Équipement des objets (touche E du client).
//!
//! Un personnage porte au plus **un exemplaire par emplacement** :
//! casque, plastron, jambières, bottes, anneau, arme de contact, arme à
//! distance, arme à feu et arme magique. Les stats des objets équipés
//! s'ajoutent à celles du personnage (voir `character_stats::snapshot`).
//!
//! Un objet cassé (durabilité 0) peut rester équipé mais ne donne plus rien.
//! Un objet mis en vente sur le marché est retiré automatiquement (trigger
//! `unequip_when_stuff_leaves`).

use std::collections::{BTreeMap, HashMap};

use rand::RngExt;
use serde::Serialize;
use sqlx::SqlitePool;

use crate::gameplay::amelioration::{self, Categorie, Materiau};
use crate::gameplay::objets::{Rank, Rarete};

fn erreur(message: impl Into<String>) -> sqlx::Error {
    sqlx::Error::Protocol(message.into())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Emplacement {
    Casque,
    Plastron,
    Jambieres,
    Bottes,
    Anneau,
    ArmeContact,
    ArmeDistance,
    ArmeFeu,
    ArmeMagique,
}

impl Emplacement {
    /// Ordre d'affichage.
    pub const TOUS: [Emplacement; 9] = [
        Emplacement::ArmeContact,
        Emplacement::ArmeDistance,
        Emplacement::ArmeFeu,
        Emplacement::ArmeMagique,
        Emplacement::Casque,
        Emplacement::Plastron,
        Emplacement::Jambieres,
        Emplacement::Bottes,
        Emplacement::Anneau,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Emplacement::Casque => "casque",
            Emplacement::Plastron => "plastron",
            Emplacement::Jambieres => "jambieres",
            Emplacement::Bottes => "bottes",
            Emplacement::Anneau => "anneau",
            Emplacement::ArmeContact => "arme_contact",
            Emplacement::ArmeDistance => "arme_distance",
            Emplacement::ArmeFeu => "arme_feu",
            Emplacement::ArmeMagique => "arme_magique",
        }
    }

    pub fn nom(self) -> &'static str {
        match self {
            Emplacement::Casque => "Casque",
            Emplacement::Plastron => "Plastron",
            Emplacement::Jambieres => "Jambières",
            Emplacement::Bottes => "Bottes",
            Emplacement::Anneau => "Anneau",
            Emplacement::ArmeContact => "Arme de contact",
            Emplacement::ArmeDistance => "Arme à distance",
            Emplacement::ArmeFeu => "Arme à feu",
            Emplacement::ArmeMagique => "Arme magique",
        }
    }

    pub fn depuis_label(label: &str) -> Option<Self> {
        Self::TOUS.into_iter().find(|e| e.label() == label)
    }

    /// Emplacement d'un objet : celui du catalogue s'il existe, sinon celui
    /// de sa catégorie ; pour un « équipement », à défaut, il est deviné
    /// d'après le nom (casque, plastron, jambières, bottes).
    pub fn pour(categorie: Categorie, catalogue: Option<&str>, nom: &str) -> Option<Self> {
        if let Some(emplacement) = catalogue.and_then(Self::depuis_label) {
            return Some(emplacement);
        }

        match categorie {
            Categorie::ArmeContact => Some(Emplacement::ArmeContact),
            Categorie::ArmeDistance => Some(Emplacement::ArmeDistance),
            Categorie::ArmeFeu => Some(Emplacement::ArmeFeu),
            Categorie::ArmeMagique => Some(Emplacement::ArmeMagique),
            Categorie::Anneau => Some(Emplacement::Anneau),
            Categorie::Equipement => {
                let nom = nom.to_lowercase();
                [
                    ("casque", Emplacement::Casque),
                    ("plastron", Emplacement::Plastron),
                    ("jambi", Emplacement::Jambieres),
                    ("botte", Emplacement::Bottes),
                ]
                .into_iter()
                .find(|(mot, _)| nom.contains(mot))
                .map(|(_, e)| e)
            }
        }
    }
}

// ============================================================
// CLASSEMENT D'UN OBJET D'APRÈS SON NOM
// ============================================================

/// Ce qu'on devine du nom d'un objet (« casque de fer », « épée de bois »...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClasseDevinee {
    pub categorie: Option<Categorie>,
    pub emplacement: Option<Emplacement>,
    pub materiau: Option<Materiau>,
}

/// Minuscules et sans accents : « Jambières » -> « jambieres ».
fn normaliser(texte: &str) -> String {
    texte
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            autre => autre,
        })
        .collect()
}

/// Mots (sans accents, au singulier ou au pluriel) qui désignent un type
/// d'objet. L'ordre n'a pas d'importance : le premier mot du nom qui
/// correspond l'emporte.
const MOTS_TYPE: &[(&str, Categorie, Option<Emplacement>)] = &[
    // Équipements
    ("casque", Categorie::Equipement, Some(Emplacement::Casque)),
    ("casques", Categorie::Equipement, Some(Emplacement::Casque)),
    ("heaume", Categorie::Equipement, Some(Emplacement::Casque)),
    ("heaumes", Categorie::Equipement, Some(Emplacement::Casque)),
    ("capuche", Categorie::Equipement, Some(Emplacement::Casque)),
    ("chapeau", Categorie::Equipement, Some(Emplacement::Casque)),
    ("couronne", Categorie::Equipement, Some(Emplacement::Casque)),
    ("plastron", Categorie::Equipement, Some(Emplacement::Plastron)),
    ("plastrons", Categorie::Equipement, Some(Emplacement::Plastron)),
    ("cuirasse", Categorie::Equipement, Some(Emplacement::Plastron)),
    ("cuirasses", Categorie::Equipement, Some(Emplacement::Plastron)),
    ("armure", Categorie::Equipement, Some(Emplacement::Plastron)),
    ("armures", Categorie::Equipement, Some(Emplacement::Plastron)),
    ("tunique", Categorie::Equipement, Some(Emplacement::Plastron)),
    ("robe", Categorie::Equipement, Some(Emplacement::Plastron)),
    ("jambiere", Categorie::Equipement, Some(Emplacement::Jambieres)),
    ("jambieres", Categorie::Equipement, Some(Emplacement::Jambieres)),
    ("pantalon", Categorie::Equipement, Some(Emplacement::Jambieres)),
    ("greve", Categorie::Equipement, Some(Emplacement::Jambieres)),
    ("greves", Categorie::Equipement, Some(Emplacement::Jambieres)),
    ("botte", Categorie::Equipement, Some(Emplacement::Bottes)),
    ("bottes", Categorie::Equipement, Some(Emplacement::Bottes)),
    ("bottine", Categorie::Equipement, Some(Emplacement::Bottes)),
    ("bottines", Categorie::Equipement, Some(Emplacement::Bottes)),
    ("chaussure", Categorie::Equipement, Some(Emplacement::Bottes)),
    ("chaussures", Categorie::Equipement, Some(Emplacement::Bottes)),
    ("sandale", Categorie::Equipement, Some(Emplacement::Bottes)),
    ("sandales", Categorie::Equipement, Some(Emplacement::Bottes)),
    // Anneaux
    ("anneau", Categorie::Anneau, Some(Emplacement::Anneau)),
    ("anneaux", Categorie::Anneau, Some(Emplacement::Anneau)),
    ("bague", Categorie::Anneau, Some(Emplacement::Anneau)),
    ("bagues", Categorie::Anneau, Some(Emplacement::Anneau)),
    // Armes à distance
    ("arc", Categorie::ArmeDistance, None),
    ("arcs", Categorie::ArmeDistance, None),
    ("arbalete", Categorie::ArmeDistance, None),
    ("arbaletes", Categorie::ArmeDistance, None),
    ("fronde", Categorie::ArmeDistance, None),
    ("javelot", Categorie::ArmeDistance, None),
    // Armes à feu
    ("fusil", Categorie::ArmeFeu, None),
    ("fusils", Categorie::ArmeFeu, None),
    ("pistolet", Categorie::ArmeFeu, None),
    ("pistolets", Categorie::ArmeFeu, None),
    ("revolver", Categorie::ArmeFeu, None),
    ("mousquet", Categorie::ArmeFeu, None),
    ("carabine", Categorie::ArmeFeu, None),
    // Armes magiques
    ("baton", Categorie::ArmeMagique, None),
    ("batons", Categorie::ArmeMagique, None),
    ("baguette", Categorie::ArmeMagique, None),
    ("baguettes", Categorie::ArmeMagique, None),
    ("sceptre", Categorie::ArmeMagique, None),
    ("grimoire", Categorie::ArmeMagique, None),
    ("orbe", Categorie::ArmeMagique, None),
    // Armes de contact
    ("epee", Categorie::ArmeContact, None),
    ("epees", Categorie::ArmeContact, None),
    ("dague", Categorie::ArmeContact, None),
    ("dagues", Categorie::ArmeContact, None),
    ("hache", Categorie::ArmeContact, None),
    ("haches", Categorie::ArmeContact, None),
    ("lance", Categorie::ArmeContact, None),
    ("lances", Categorie::ArmeContact, None),
    ("masse", Categorie::ArmeContact, None),
    ("massue", Categorie::ArmeContact, None),
    ("marteau", Categorie::ArmeContact, None),
    ("sabre", Categorie::ArmeContact, None),
    ("katana", Categorie::ArmeContact, None),
    ("rapiere", Categorie::ArmeContact, None),
    ("glaive", Categorie::ArmeContact, None),
    ("fleau", Categorie::ArmeContact, None),
    ("poignard", Categorie::ArmeContact, None),
    ("trident", Categorie::ArmeContact, None),
];

/// Mots qui désignent un matériau.
const MOTS_MATERIAU: &[(&str, Materiau)] = &[
    ("bois", Materiau::Bois),
    ("pierre", Materiau::Pierre),
    ("cuivre", Materiau::Cuivre),
    ("fer", Materiau::Fer),
    ("diamant", Materiau::Diamant),
    ("mithril", Materiau::Mithril),
    ("oricalque", Materiau::Oricalque),
    ("orichalque", Materiau::Oricalque),
    ("trixium", Materiau::Trixium),
];

/// Devine catégorie, emplacement et matériau d'un objet d'après son nom,
/// pour les objets qui ne sont pas déclarés dans `objet_equipement`.
/// Exemples : « casque de fer » -> équipement, casque, fer ;
/// « épée de pierre » -> arme de contact, pierre.
pub fn deviner_depuis_nom(nom: &str) -> ClasseDevinee {
    let nom = normaliser(nom);
    let mots: Vec<&str> = nom
        .split(|c: char| !c.is_alphanumeric())
        .filter(|m| !m.is_empty())
        .collect();

    let type_trouve = mots
        .iter()
        .find_map(|mot| MOTS_TYPE.iter().find(|(m, _, _)| m == mot));

    let materiau = mots
        .iter()
        .find_map(|mot| MOTS_MATERIAU.iter().find(|(m, _)| m == mot))
        .map(|(_, materiau)| *materiau);

    ClasseDevinee {
        categorie: type_trouve.map(|(_, categorie, _)| *categorie),
        emplacement: type_trouve.and_then(|(_, _, emplacement)| *emplacement),
        materiau,
    }
}

// ============================================================
// VUES ENVOYÉES AU CLIENT
// ============================================================

#[derive(Debug, Clone, Serialize)]
pub struct ObjetEquipable {
    pub stuff_id: i64,
    pub nom: String,
    pub categorie: String,
    /// `None` si l'emplacement ne peut pas être déterminé.
    pub emplacement: Option<String>,
    pub emplacement_nom: Option<String>,
    pub niveau: i64,
    pub materiau: String,
    pub rarete: Option<String>,
    pub rang: Option<String>,
    pub durabilite: i64,
    pub durabilite_max: i64,
    pub stats: BTreeMap<String, i64>,
    pub equipe: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EtatEquipement {
    pub objets: Vec<ObjetEquipable>,
    /// Un élément par emplacement, dans l'ordre d'affichage.
    pub emplacements: Vec<SlotEquipe>,
    /// Somme des stats des objets équipés et en état.
    pub bonus: BTreeMap<String, i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SlotEquipe {
    pub emplacement: String,
    pub nom: String,
    pub stuff_id: Option<i64>,
    pub objet: Option<String>,
}

#[derive(Debug, sqlx::FromRow)]
struct LigneObjet {
    equipment_id: i64,
    stuff_id: i64,
    nom: String,
    categorie: String,
    materiau: String,
    niveau: i64,
    durability: i64,
    durability_max: i64,
    rarete: Option<String>,
    rang: Option<String>,
    emplacement: String,
    equipe: i64,
}

const SQL_OBJETS: &str = r#"
SELECT
    eq.equipment_id   AS equipment_id,
    s.stuff_id        AS stuff_id,
    o.nom             AS nom,
    eq.categorie      AS categorie,
    eq.materiau       AS materiau,
    eq.niveau         AS niveau,
    eq.durability     AS durability,
    eq.durability_max AS durability_max,
    s.rarete          AS rarete,
    s.rang            AS rang,
    eq.emplacement    AS emplacement,
    EXISTS (SELECT 1 FROM equipped_items ei WHERE ei.stuff_id = s.stuff_id) AS equipe
FROM equipment eq
JOIN stuff s                   ON s.stuff_id = eq.stuff_id
JOIN objets_dispo o            ON o.objet_id = s.objet_id
WHERE s.account_id = ?1
  AND s.visible = 1
  AND (?2 IS NULL OR s.stuff_id = ?2)
ORDER BY o.nom, s.stuff_id
"#;

/// Bonus de stats des objets équipés, en état (durabilité > 0), du compte (?1).
const SQL_BONUS: &str = r#"
SELECT st.stat, SUM(st.valeur)
FROM equipped_items ei
JOIN stuff s           ON s.stuff_id = ei.stuff_id
JOIN equipment eq      ON eq.stuff_id = ei.stuff_id
JOIN equipment_stats st ON st.equipment_id = eq.equipment_id
WHERE ei.account_id = ?1
  AND s.account_id = ?1
  AND s.visible = 1
  AND eq.durability > 0
GROUP BY st.stat
"#;

/// Un objet porté, avec sa durabilité (barres d'usure du client).
#[derive(Debug, Clone, Serialize)]
pub struct ObjetPorte {
    pub emplacement: String,
    pub emplacement_nom: String,
    pub nom: String,
    pub durabilite: i64,
    pub durabilite_max: i64,
}

/// Objets portés par le compte, dans l'ordre d'affichage des emplacements.
pub async fn portes(pool: &SqlitePool, account_id: i64) -> Result<Vec<ObjetPorte>, sqlx::Error> {
    let lignes: Vec<(String, String, i64, i64)> = sqlx::query_as(
        r#"
        SELECT ei.emplacement, o.nom, eq.durability, eq.durability_max
        FROM equipped_items ei
        JOIN stuff s        ON s.stuff_id = ei.stuff_id
        JOIN equipment eq   ON eq.stuff_id = ei.stuff_id
        JOIN objets_dispo o ON o.objet_id = s.objet_id
        WHERE ei.account_id = ?1 AND s.account_id = ?1 AND s.visible = 1
        "#,
    )
    .bind(account_id)
    .fetch_all(pool)
    .await?;

    let mut portes: Vec<(usize, ObjetPorte)> = lignes
        .into_iter()
        .filter_map(|(emplacement, nom, durabilite, durabilite_max)| {
            let slot = Emplacement::depuis_label(&emplacement)?;
            let ordre = Emplacement::TOUS.iter().position(|e| *e == slot)?;

            Some((
                ordre,
                ObjetPorte {
                    emplacement,
                    emplacement_nom: slot.nom().to_string(),
                    nom,
                    durabilite,
                    durabilite_max,
                },
            ))
        })
        .collect();

    portes.sort_by_key(|(ordre, _)| *ordre);

    Ok(portes.into_iter().map(|(_, objet)| objet).collect())
}

// ============================================================
// USURE (combat)
// ============================================================

/// Durabilité perdue par un objet équipé.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Usure {
    pub stuff_id: i64,
    pub nom: String,
    pub emplacement: String,
    pub perte: i64,
    pub restante: i64,
    /// La durabilité est tombée à 0 : l'objet a disparu de l'inventaire.
    pub detruit: bool,
}

/// Retire `perte` de durabilité à un exemplaire du compte. À 0, il disparaît
/// de l'inventaire (donc de l'équipement, de ses stats et de ses bonus).
/// `None` si rien n'est retiré (perte nulle, objet absent, masqué ou déjà à 0).
pub async fn user(
    pool: &SqlitePool,
    account_id: i64,
    stuff_id: i64,
    perte: i64,
) -> Result<Option<Usure>, sqlx::Error> {
    if perte <= 0 {
        return Ok(None);
    }

    let mut tx = pool.begin().await?;

    // Écriture d'abord (verrou) : le décompte est atomique et borné à 0.
    let restante: Option<i64> = sqlx::query_scalar(
        r#"
        UPDATE equipment
        SET durability = MAX(0, durability - ?1)
        WHERE stuff_id = ?2
          AND durability > 0
          AND stuff_id IN (
              SELECT stuff_id FROM stuff WHERE stuff_id = ?2 AND account_id = ?3 AND visible = 1
          )
        RETURNING durability
        "#,
    )
    .bind(perte)
    .bind(stuff_id)
    .bind(account_id)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(restante) = restante else {
        return Ok(None);
    };

    let (nom, emplacement): (String, String) = sqlx::query_as(
        r#"
        SELECT o.nom, eq.emplacement
        FROM stuff s
        JOIN objets_dispo o ON o.objet_id = s.objet_id
        JOIN equipment eq   ON eq.stuff_id = s.stuff_id
        WHERE s.stuff_id = ?
        "#,
    )
    .bind(stuff_id)
    .fetch_one(&mut *tx)
    .await?;

    let detruit = restante <= 0;

    if detruit {
        // L'équipement, ses stats et son emplacement suivent en cascade.
        sqlx::query("DELETE FROM stuff WHERE stuff_id = ?")
            .bind(stuff_id)
            .execute(&mut *tx)
            .await?;
    }

    tx.commit().await?;

    Ok(Some(Usure { stuff_id, nom, emplacement, perte, restante, detruit }))
}

/// Use l'objet porté à `emplacement` (l'arme qui vient de frapper).
pub async fn user_emplacement(
    pool: &SqlitePool,
    account_id: i64,
    emplacement: &str,
    perte: i64,
) -> Result<Option<Usure>, sqlx::Error> {
    let stuff_id: Option<i64> = sqlx::query_scalar(
        "SELECT stuff_id FROM equipped_items WHERE account_id = ? AND emplacement = ?",
    )
    .bind(account_id)
    .bind(emplacement)
    .fetch_optional(pool)
    .await?;

    match stuff_id {
        Some(stuff_id) => user(pool, account_id, stuff_id, perte).await,
        None => Ok(None),
    }
}

/// Use UNE pièce d'armure portée, tirée au hasard (casque, plastron,
/// jambières ou bottes) : une seule perte par événement de dégâts. `None` si
/// le personnage ne porte aucune armure en état.
pub async fn user_armure(
    pool: &SqlitePool,
    account_id: i64,
    perte: i64,
) -> Result<Option<Usure>, sqlx::Error> {
    let pieces: Vec<i64> = sqlx::query_scalar(
        r#"
        SELECT ei.stuff_id
        FROM equipped_items ei
        JOIN stuff s      ON s.stuff_id = ei.stuff_id
        JOIN equipment eq ON eq.stuff_id = ei.stuff_id
        WHERE ei.account_id = ?1 AND s.account_id = ?1 AND s.visible = 1
          AND eq.categorie = 'equipement' AND eq.durability > 0
        ORDER BY ei.stuff_id
        "#,
    )
    .bind(account_id)
    .fetch_all(pool)
    .await?;

    if pieces.is_empty() {
        return Ok(None);
    }

    // Tirage avant tout `await` (le générateur n'est pas `Send`).
    let choisie = {
        let mut rng = rand::rng();
        pieces[rng.random_range(0..pieces.len())]
    };

    user(pool, account_id, choisie, perte).await
}

/// Apports des objets équipés et en état : points d'armure et dégâts de
/// chaque catégorie d'arme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Contributions {
    /// Somme des points des armures (casque, plastron, jambières, bottes).
    pub points_armure: i64,
    pub degats_contact: i64,
    pub degats_distance: i64,
    pub degats_feu: i64,
    pub degats_magique: i64,
}

/// Points d'armure et dégâts apportés par ce que le compte porte.
///
/// Chaque pièce vaut niveau x (matière + rareté + rang) (voir
/// `amelioration::points_objet`) : une armure ajoute des points d'armure, une
/// arme ajoute des dégâts à SA catégorie. Les anneaux n'en donnent pas. Un
/// objet cassé (durabilité 0) ne donne rien.
pub async fn contributions(
    pool: &SqlitePool,
    account_id: i64,
) -> Result<Contributions, sqlx::Error> {
    let lignes: Vec<(String, i64, String, Option<String>, Option<String>)> = sqlx::query_as(
        r#"
        SELECT eq.categorie, eq.niveau, eq.materiau, s.rarete, s.rang
        FROM equipped_items ei
        JOIN stuff s      ON s.stuff_id = ei.stuff_id
        JOIN equipment eq ON eq.stuff_id = ei.stuff_id
        WHERE ei.account_id = ?1 AND s.account_id = ?1 AND s.visible = 1
          AND eq.durability > 0
        "#,
    )
    .bind(account_id)
    .fetch_all(pool)
    .await?;

    let mut total = Contributions::default();

    for (categorie, niveau, materiau, rarete, rang) in lignes {
        let Some(categorie) = Categorie::depuis_label(&categorie) else {
            continue;
        };

        let points = amelioration::points_objet(
            niveau,
            Materiau::depuis_label(&materiau),
            rarete.as_deref().and_then(Rarete::depuis_label),
            rang.as_deref().and_then(Rank::depuis_label),
        );

        match categorie {
            Categorie::Equipement => total.points_armure += points,
            Categorie::ArmeContact => total.degats_contact += points,
            Categorie::ArmeDistance => total.degats_distance += points,
            Categorie::ArmeFeu => total.degats_feu += points,
            Categorie::ArmeMagique => total.degats_magique += points,
            Categorie::Anneau => {}
        }
    }

    Ok(total)
}

/// Somme des stats des objets équipés et en état. Sert au calcul des stats
/// du personnage.
pub async fn bonus_stats(
    pool: &SqlitePool,
    account_id: i64,
) -> Result<HashMap<String, i64>, sqlx::Error> {
    let lignes: Vec<(String, i64)> = sqlx::query_as(SQL_BONUS)
        .bind(account_id)
        .fetch_all(pool)
        .await?;

    Ok(lignes.into_iter().collect())
}

async fn lignes(
    pool: &SqlitePool,
    account_id: i64,
    stuff_id: Option<i64>,
) -> Result<Vec<LigneObjet>, sqlx::Error> {
    sqlx::query_as(SQL_OBJETS)
        .bind(account_id)
        .bind(stuff_id)
        .fetch_all(pool)
        .await
}

fn vers_objet(ligne: &LigneObjet, stats: BTreeMap<String, i64>) -> ObjetEquipable {
    let emplacement = Emplacement::depuis_label(&ligne.emplacement);

    ObjetEquipable {
        stuff_id: ligne.stuff_id,
        nom: ligne.nom.clone(),
        categorie: ligne.categorie.clone(),
        emplacement: emplacement.map(|e| e.label().to_string()),
        emplacement_nom: emplacement.map(|e| e.nom().to_string()),
        niveau: ligne.niveau,
        materiau: ligne.materiau.clone(),
        rarete: ligne.rarete.clone(),
        rang: ligne.rang.clone(),
        durabilite: ligne.durability,
        durabilite_max: ligne.durability_max,
        stats,
        equipe: ligne.equipe != 0,
    }
}

/// Armes et équipements du compte, emplacements et bonus total.
pub async fn etat(pool: &SqlitePool, account_id: i64) -> Result<EtatEquipement, sqlx::Error> {
    let lignes = lignes(pool, account_id, None).await?;

    let stats: Vec<(i64, String, i64)> = sqlx::query_as(
        r#"
        SELECT st.equipment_id, st.stat, st.valeur
        FROM equipment_stats st
        JOIN equipment eq ON eq.equipment_id = st.equipment_id
        JOIN stuff s      ON s.stuff_id = eq.stuff_id
        WHERE s.account_id = ? AND s.visible = 1 AND st.valeur > 0
        "#,
    )
    .bind(account_id)
    .fetch_all(pool)
    .await?;

    let mut par_equipement: HashMap<i64, BTreeMap<String, i64>> = HashMap::new();
    for (equipment_id, stat, valeur) in stats {
        par_equipement.entry(equipment_id).or_default().insert(stat, valeur);
    }

    let objets: Vec<ObjetEquipable> = lignes
        .iter()
        .map(|l| vers_objet(l, par_equipement.remove(&l.equipment_id).unwrap_or_default()))
        .collect();

    let emplacements = Emplacement::TOUS
        .iter()
        .map(|slot| {
            let porte = objets
                .iter()
                .find(|o| o.equipe && o.emplacement.as_deref() == Some(slot.label()));

            SlotEquipe {
                emplacement: slot.label().to_string(),
                nom: slot.nom().to_string(),
                stuff_id: porte.map(|o| o.stuff_id),
                objet: porte.map(|o| o.nom.clone()),
            }
        })
        .collect();

    let bonus = bonus_stats(pool, account_id).await?.into_iter().collect();

    Ok(EtatEquipement { objets, emplacements, bonus })
}

/// Équipe un exemplaire : il remplace celui de son emplacement.
pub async fn equiper(
    pool: &SqlitePool,
    account_id: i64,
    stuff_id: i64,
) -> Result<EtatEquipement, sqlx::Error> {
    let ligne = lignes(pool, account_id, Some(stuff_id))
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| erreur("Objet introuvable (ou en vente sur le marché)"))?;

    let emplacement = Emplacement::depuis_label(&ligne.emplacement)
        .ok_or_else(|| erreur("Emplacement de cet objet inconnu"))?;

    if ligne.durability <= 0 {
        return Err(erreur("Cet objet est cassé : il ne peut pas être équipé"));
    }

    // Écriture gardée : l'objet doit toujours appartenir au compte et être
    // visible au moment de l'écriture.
    let resultat = sqlx::query(
        r#"
        INSERT INTO equipped_items (account_id, emplacement, stuff_id)
        SELECT ?1, ?2, stuff_id
        FROM stuff
        WHERE stuff_id = ?3 AND account_id = ?1 AND visible = 1
        ON CONFLICT (account_id, emplacement)
        DO UPDATE SET stuff_id = excluded.stuff_id
        "#,
    )
    .bind(account_id)
    .bind(emplacement.label())
    .bind(stuff_id)
    .execute(pool)
    .await?;

    if resultat.rows_affected() == 0 {
        return Err(erreur("Objet introuvable (ou en vente sur le marché)"));
    }

    etat(pool, account_id).await
}

/// Retire l'objet équipé à un emplacement.
pub async fn retirer(
    pool: &SqlitePool,
    account_id: i64,
    emplacement: &str,
) -> Result<EtatEquipement, sqlx::Error> {
    let emplacement = Emplacement::depuis_label(emplacement)
        .ok_or_else(|| erreur("Emplacement inconnu"))?;

    let resultat = sqlx::query("DELETE FROM equipped_items WHERE account_id = ? AND emplacement = ?")
        .bind(account_id)
        .bind(emplacement.label())
        .execute(pool)
        .await?;

    if resultat.rows_affected() == 0 {
        return Err(erreur("Rien n'est équipé à cet emplacement"));
    }

    etat(pool, account_id).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gameplay::objets::{Rank, Rarete};
    use crate::gameplay::stuff_manager::Inventaire;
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
            .execute(&pool).await.unwrap();

        let account_id: i64 = sqlx::query_scalar(
            "INSERT INTO accounts (user_id, account_name, class_name, role_id)
             VALUES ('u1', 'Test', 'Épéiste', (SELECT role_id FROM roles LIMIT 1))
             RETURNING account_id",
        )
        .fetch_one(&pool).await.unwrap();

        sqlx::query("INSERT INTO wallets (account_id, balance) VALUES (?, 0)")
            .bind(account_id).execute(&pool).await.unwrap();

        (pool, account_id)
    }

    async fn donner(pool: &SqlitePool, compte: i64, nom: &str, rank: Rank) -> i64 {
        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_artefact(&ArtefactTire {
            nom: nom.to_string(),
            quantite: 1,
            rarete: Some(Rarete::Commun),
            rank: Some(rank),
        })
        .await
        .unwrap();

        sqlx::query_scalar(
            "SELECT s.stuff_id FROM stuff s JOIN objets_dispo o ON o.objet_id = s.objet_id
             WHERE s.account_id = ? AND o.nom = ? ORDER BY s.stuff_id DESC LIMIT 1",
        )
        .bind(compte).bind(nom).fetch_one(pool).await.unwrap()
    }

    #[test]
    fn les_emplacements_se_deduisent_de_la_categorie_ou_du_nom() {
        assert_eq!(Emplacement::pour(Categorie::ArmeFeu, None, "x"), Some(Emplacement::ArmeFeu));
        assert_eq!(Emplacement::pour(Categorie::Anneau, None, "x"), Some(Emplacement::Anneau));
        assert_eq!(
            Emplacement::pour(Categorie::Equipement, None, "Casque en fer"),
            Some(Emplacement::Casque)
        );
        assert_eq!(
            Emplacement::pour(Categorie::Equipement, None, "jambières de cuir"),
            Some(Emplacement::Jambieres)
        );
        assert_eq!(Emplacement::pour(Categorie::Equipement, None, "truc"), None);
        assert_eq!(
            Emplacement::pour(Categorie::Equipement, Some("bottes"), "truc"),
            Some(Emplacement::Bottes)
        );
        for e in Emplacement::TOUS {
            assert_eq!(Emplacement::depuis_label(e.label()), Some(e));
        }
    }

    #[tokio::test]
    async fn equiper_remplace_l_objet_du_meme_emplacement_et_donne_les_stats() {
        let (pool, compte) = base_prete().await;
        let faible = donner(&pool, compte, "épée de bois", Rank::E).await;
        let forte = donner(&pool, compte, "épée de pierre", Rank::C).await;

        assert!(bonus_stats(&pool, compte).await.unwrap().is_empty());

        let e = equiper(&pool, compte, faible).await.unwrap();
        assert_eq!(e.bonus["FOR"], 1);
        let slot = e.emplacements.iter().find(|s| s.emplacement == "arme_contact").unwrap();
        assert_eq!(slot.stuff_id, Some(faible));

        // Une seule arme de contact à la fois : la seconde remplace la première.
        let e = equiper(&pool, compte, forte).await.unwrap();
        assert_eq!(e.bonus["FOR"], 2); // Commun x rank C (x2) = 2
        assert_eq!(e.objets.iter().filter(|o| o.equipe).count(), 1);
        assert!(e.objets.iter().find(|o| o.stuff_id == forte).unwrap().equipe);
        assert!(!e.objets.iter().find(|o| o.stuff_id == faible).unwrap().equipe);

        let e = retirer(&pool, compte, "arme_contact").await.unwrap();
        assert!(e.bonus.is_empty());
        assert!(retirer(&pool, compte, "arme_contact").await.is_err());
        assert!(retirer(&pool, compte, "chapeau").await.is_err());
    }

    #[tokio::test]
    async fn un_objet_casse_ou_vendu_ne_donne_rien() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;

        equiper(&pool, compte, epee).await.unwrap();

        // Cassé : toujours équipé mais plus de bonus.
        sqlx::query("UPDATE equipment SET durability = 0 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        assert!(bonus_stats(&pool, compte).await.unwrap().is_empty());
        assert!(equiper(&pool, compte, epee).await.is_err());

        // Réparé puis masqué (séquestre du marché) : retiré automatiquement.
        sqlx::query("UPDATE equipment SET durability = durability_max WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        equiper(&pool, compte, epee).await.unwrap();
        sqlx::query("UPDATE stuff SET visible = 0 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();

        let restant: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM equipped_items")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(restant, 0);
        assert!(equiper(&pool, compte, epee).await.is_err());
    }

    #[tokio::test]
    async fn on_ne_peut_pas_equiper_l_objet_d_un_autre_compte() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;
        assert!(equiper(&pool, compte + 1, epee).await.is_err());
    }

    #[tokio::test]
    async fn les_stats_du_personnage_incluent_l_equipement() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;

        // Épéiste : FOR de base 17 ; l'épée de départ donne +1.
        let avant = crate::gameplay::character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(avant["FOR"], 17.0);
        let hp_avant = avant["hp_max"].as_f64().unwrap();

        equiper(&pool, compte, epee).await.unwrap();
        let apres = crate::gameplay::character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(apres["FOR"], 18.0);
        assert_eq!(apres["att_contact"], 19.0);
        assert_eq!(apres["hp_max"].as_f64().unwrap(), hp_avant);

        retirer(&pool, compte, "arme_contact").await.unwrap();
        let fin = crate::gameplay::character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(fin["FOR"], 17.0);
    }

    #[tokio::test]
    async fn les_stats_du_personnage_donnent_la_durabilite_des_objets_portes() {
        let (pool, compte) = base_prete().await;

        let vide = crate::gameplay::character_stats::snapshot(&pool, compte).await.unwrap();
        assert_eq!(vide["equipement"].as_array().unwrap().len(), 0);

        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;
        equiper(&pool, compte, epee).await.unwrap();
        sqlx::query("UPDATE equipment SET durability = 450 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();

        let stats = crate::gameplay::character_stats::snapshot(&pool, compte).await.unwrap();
        let portes = stats["equipement"].as_array().unwrap();
        assert_eq!(portes.len(), 1);
        assert_eq!(portes[0]["emplacement"], "arme_contact");
        assert_eq!(portes[0]["emplacement_nom"], "Arme de contact");
        assert_eq!(portes[0]["nom"], "épée de bois");
        assert_eq!(portes[0]["durabilite"], 450);
        assert_eq!(portes[0]["durabilite_max"], 900); // 500 + 2 x 200 (rang E)
    }

    // ----- classement d'un objet non déclaré dans objet_equipement -----

    #[test]
    fn le_nom_donne_la_categorie_l_emplacement_et_le_materiau() {
        use Categorie as C;
        use Emplacement as E;

        let d = |nom| deviner_depuis_nom(nom);

        assert_eq!(d("casque de fer"), ClasseDevinee { categorie: Some(C::Equipement), emplacement: Some(E::Casque), materiau: Some(Materiau::Fer) });
        assert_eq!(d("Plastron en cuivre").emplacement, Some(E::Plastron));
        assert_eq!(d("Plastron en cuivre").materiau, Some(Materiau::Cuivre));
        assert_eq!(d("jambières de mithril").emplacement, Some(E::Jambieres));
        assert_eq!(d("jambières de mithril").materiau, Some(Materiau::Mithril));
        assert_eq!(d("bottes de diamant").emplacement, Some(E::Bottes));
        assert_eq!(d("bottes de diamant").materiau, Some(Materiau::Diamant));
        assert_eq!(d("anneau d'oricalque").categorie, Some(C::Anneau));
        assert_eq!(d("anneau d'oricalque").materiau, Some(Materiau::Oricalque));
        assert_eq!(d("casque de trixium").materiau, Some(Materiau::Trixium));
        assert_eq!(d("épée de pierre").categorie, Some(C::ArmeContact));
        assert_eq!(d("épée de pierre").materiau, Some(Materiau::Pierre));
        assert_eq!(d("épée de fer").materiau, Some(Materiau::Fer));
        assert_eq!(d("épée de bois").materiau, Some(Materiau::Bois));
        assert_eq!(d("arc en bois").categorie, Some(C::ArmeDistance));
        assert_eq!(d("fusil de fer").categorie, Some(C::ArmeFeu));
        assert_eq!(d("bâton de cuivre").categorie, Some(C::ArmeMagique));

        // Les armes n'ont pas d'emplacement à part : celui de leur catégorie.
        assert_eq!(d("épée de fer").emplacement, None);

        // Des mots qui en contiennent d'autres ne se confondent pas.
        assert_eq!(d("marche de bois").categorie, None);
        assert_eq!(d("fruit et légumes"), ClasseDevinee::default());
    }

    async fn au_catalogue(pool: &SqlitePool, nom: &str, type_objet: &str) {
        sqlx::query(
            "INSERT INTO objets_dispo (nom, type, image_path, prix_base, est_empilable)
             VALUES (?, ?, 'x.png', 30, 0)",
        )
        .bind(nom)
        .bind(type_objet)
        .execute(pool)
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn des_objets_ajoutes_sans_objet_equipement_sont_bien_classes() {
        let (pool, compte) = base_prete().await;

        // Cas rapporté : un casque saisi avec le type « armes », comme une épée,
        // et des épées de pierre / de fer sans ligne dans objet_equipement.
        au_catalogue(&pool, "heaume de fer", "armes").await;
        au_catalogue(&pool, "glaive de fer", "armes").await;
        au_catalogue(&pool, "plastron de cuivre", "equipment").await;
        au_catalogue(&pool, "jambières de diamant", "equipment").await;
        au_catalogue(&pool, "bottes de mithril", "equipment").await;

        let casque = donner(&pool, compte, "heaume de fer", Rank::E).await;
        let fer = donner(&pool, compte, "glaive de fer", Rank::E).await;
        let plastron = donner(&pool, compte, "plastron de cuivre", Rank::E).await;
        let jambieres = donner(&pool, compte, "jambières de diamant", Rank::E).await;
        let bottes = donner(&pool, compte, "bottes de mithril", Rank::E).await;
        let pierre = donner(&pool, compte, "épée de pierre", Rank::E).await;

        for (stuff, categorie, emplacement, materiau, amelioration) in [
            (casque, "equipement", "casque", "Fer", "amélioration casque"),
            (fer, "arme_contact", "arme_contact", "Fer", "amélioration pour épée"),
            (plastron, "equipement", "plastron", "Cuivre", "amélioration plastron"),
            (jambieres, "equipement", "jambieres", "Diamant", "amélioration jambières"),
            (bottes, "equipement", "bottes", "Mithril", "amélioration bottes"),
            (pierre, "arme_contact", "arme_contact", "Pierre", "amélioration pour épée"),
        ] {
            let e = crate::gameplay::amelioration::etat(&pool, compte, stuff).await.unwrap();
            assert_eq!(e.categorie, categorie, "{}", e.nom);
            assert_eq!(e.materiau, materiau, "{}", e.nom);
            assert_eq!(e.objet_amelioration, amelioration, "{}", e.nom);

            let ligne: String = sqlx::query_scalar("SELECT emplacement FROM equipment WHERE stuff_id = ?")
                .bind(stuff).fetch_one(&pool).await.unwrap();
            assert_eq!(ligne, emplacement, "{}", e.nom);
        }

        // Le casque porte des stats d'équipement (DEF, CON), pas de FOR.
        let e = crate::gameplay::amelioration::etat(&pool, compte, casque).await.unwrap();
        assert!(e.stats.contains_key("DEF") && e.stats.contains_key("CON"));
        assert!(!e.stats.contains_key("FOR"));

        // Il se range dans l'emplacement casque, pas dans celui des armes.
        let etat = etat(&pool, compte).await.unwrap();
        let objet = etat.objets.iter().find(|o| o.stuff_id == casque).unwrap();
        assert_eq!(objet.emplacement.as_deref(), Some("casque"));
        equiper(&pool, compte, casque).await.unwrap();
        equiper(&pool, compte, fer).await.unwrap();
        let etat = super::etat(&pool, compte).await.unwrap();
        assert_eq!(etat.objets.iter().filter(|o| o.equipe).count(), 2);
    }

    #[tokio::test]
    async fn la_declaration_dans_objet_equipement_l_emporte_sur_le_nom() {
        let (pool, compte) = base_prete().await;

        au_catalogue(&pool, "heaume de fer", "equipment").await;
        sqlx::query(
            "INSERT INTO objet_equipement (objet_id, categorie, materiau, emplacement)
             SELECT objet_id, 'equipement', 'Mithril', 'bottes' FROM objets_dispo WHERE nom = 'heaume de fer'",
        )
        .execute(&pool).await.unwrap();

        let stuff = donner(&pool, compte, "heaume de fer", Rank::E).await;
        let e = crate::gameplay::amelioration::etat(&pool, compte, stuff).await.unwrap();
        assert_eq!(e.materiau, "Mithril");

        let etat = etat(&pool, compte).await.unwrap();
        assert_eq!(etat.objets[0].emplacement.as_deref(), Some("bottes"));
    }

    // ----- jauges proportionnelles aux maximums -----

    async fn jauges(pool: &SqlitePool, compte: i64) -> (f64, f64, f64, f64, f64, f64) {
        let s = crate::gameplay::character_stats::snapshot(pool, compte).await.unwrap();
        let v = |k: &str| s[k].as_f64().unwrap();
        (v("hp"), v("hp_max"), v("mp"), v("mp_max"), v("bouff"), v("bouff_max"))
    }

    #[tokio::test]
    async fn les_jauges_gardent_leur_proportion_quand_les_maximums_changent() {
        let (pool, compte) = base_prete().await;

        // Épéiste : vie max 15 + 14/2 = 22, mana max 2 x 8 = 16, faim max 20.
        let (hp, hp_max, mp, mp_max, bouff, bouff_max) = jauges(&pool, compte).await;
        assert_eq!((hp, hp_max, mp, mp_max, bouff, bouff_max), (22.0, 22.0, 16.0, 16.0, 20.0, 20.0));

        // Vie à 50 %, mana à 25 %, faim à 75 %.
        sqlx::query("UPDATE character_stats SET hp = 11, mp = 4, bouff = 15 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();

        // Rien ne change tant que les maximums ne bougent pas (relire est sans effet).
        for _ in 0..3 {
            let (hp, _, mp, _, bouff, _) = jauges(&pool, compte).await;
            assert_eq!((hp, mp, bouff), (11.0, 4.0, 15.0));
        }

        // Une épée qui donne +22 de vie max et +16 de mana max : les maximums doublent.
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;
        sqlx::query(
            "INSERT INTO equipment_stats (equipment_id, stat, valeur)
             SELECT equipment_id, s.stat, s.v FROM equipment,
                    (SELECT 'HP_max' AS stat, 22 AS v UNION ALL SELECT 'Mana_max', 16) s
             WHERE stuff_id = ?",
        )
        .bind(epee).execute(&pool).await.unwrap();

        equiper(&pool, compte, epee).await.unwrap();
        let (hp, hp_max, mp, mp_max, bouff, bouff_max) = jauges(&pool, compte).await;
        assert_eq!((hp_max, mp_max, bouff_max), (44.0, 32.0, 20.0));
        // Mêmes proportions : 50 %, 25 %, 75 %.
        assert_eq!((hp, mp, bouff), (22.0, 8.0, 15.0));
        assert_eq!(hp / hp_max, 0.5);
        assert_eq!(mp / mp_max, 0.25);

        // On retire l'épée : les maximums redescendent, les proportions restent.
        retirer(&pool, compte, "arme_contact").await.unwrap();
        let (hp, hp_max, mp, mp_max, _, _) = jauges(&pool, compte).await;
        assert_eq!((hp_max, mp_max), (22.0, 16.0));
        assert_eq!((hp, mp), (11.0, 4.0));
    }

    #[tokio::test]
    async fn plusieurs_changements_de_maximum_d_affilee_gardent_la_proportion() {
        let (pool, compte) = base_prete().await;
        jauges(&pool, compte).await;
        sqlx::query("UPDATE character_stats SET hp = 5.5 WHERE account_id = ?") // 25 % de 22
            .bind(compte).execute(&pool).await.unwrap();

        // La constitution monte deux fois sans relire les stats entre les deux.
        for con in [18, 30] {
            sqlx::query("UPDATE character_stats SET stat_con = ? WHERE account_id = ?")
                .bind(con).bind(compte).execute(&pool).await.unwrap();
        }

        let (hp, hp_max, ..) = jauges(&pool, compte).await;
        assert_eq!(hp_max, 30.0); // 15 + 30 / 2
        assert_eq!(hp / hp_max, 0.25);
    }

    #[tokio::test]
    async fn la_faim_et_un_maximum_inconnu_sont_geres() {
        let (pool, compte) = base_prete().await;
        jauges(&pool, compte).await;

        // Faim : l'ancien maximum était 10 et valait 5 (50 %). Le maximum est
        // maintenant 20 : la jauge passe à 10, toujours 50 %.
        sqlx::query("UPDATE character_stats SET bouff = 5, bouff_max_ref = 10 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();
        let (.., bouff, bouff_max) = jauges(&pool, compte).await;
        assert_eq!((bouff, bouff_max), (10.0, 20.0));

        // Maximum de référence inconnu (0) : pas de mise à l'échelle, on le mémorise.
        sqlx::query("UPDATE character_stats SET hp = 7, hp_max_ref = 0 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();
        let (hp, ..) = jauges(&pool, compte).await;
        assert_eq!(hp, 7.0);
        let reference: f64 = sqlx::query_scalar("SELECT hp_max_ref FROM character_stats WHERE account_id = ?")
            .bind(compte).fetch_one(&pool).await.unwrap();
        assert_eq!(reference, 22.0);
    }

    #[tokio::test]
    async fn gagner_un_niveau_ne_ramene_pas_la_vie_a_un_maximum_sans_equipement() {
        let (pool, compte) = base_prete().await;
        jauges(&pool, compte).await;

        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;
        sqlx::query(
            "INSERT INTO equipment_stats (equipment_id, stat, valeur)
             SELECT equipment_id, 'HP_max', 22 FROM equipment WHERE stuff_id = ?",
        )
        .bind(epee).execute(&pool).await.unwrap();
        equiper(&pool, compte, epee).await.unwrap();

        // Vie max 44 avec l'épée, vie pleine puis à moitié.
        let (hp, hp_max, ..) = jauges(&pool, compte).await;
        assert_eq!((hp, hp_max), (44.0, 44.0));
        sqlx::query("UPDATE character_stats SET hp = 30 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();

        crate::gameplay::character_stats::add_xp(&pool, compte, 100).await.unwrap();
        let (hp, hp_max, ..) = jauges(&pool, compte).await;
        assert_eq!(hp_max, 44.5); // CON +1
        assert!(hp > 30.0 && hp <= 44.5, "hp = {hp}");
    }

    // ----- points d'armure, dégâts par catégorie, affixe, passage de niveau -----

    async fn stats(pool: &SqlitePool, compte: i64) -> serde_json::Value {
        crate::gameplay::character_stats::snapshot(pool, compte).await.unwrap()
    }

    fn nombre(v: &serde_json::Value, cle: &str) -> f64 {
        v[cle].as_f64().unwrap_or_else(|| panic!("clé absente : {cle}"))
    }

    #[tokio::test]
    async fn sans_equipement_les_points_d_armure_et_les_degats_sont_nuls() {
        let (pool, compte) = base_prete().await;
        let s = stats(&pool, compte).await;

        assert_eq!(nombre(&s, "points_armure"), 0.0);
        for cle in ["degats_contact", "degats_distance", "degats_feu", "degats_magique"] {
            assert_eq!(nombre(&s, cle), 1.0, "{cle}");
        }
        // DEF de base : 10 + DEX (Épéiste : 14).
        assert_eq!(nombre(&s, "DEF"), 10.0 + nombre(&s, "DEX"));
    }

    #[tokio::test]
    async fn une_arme_ajoute_des_degats_a_sa_categorie_seulement() {
        let (pool, compte) = base_prete().await;
        let sans = stats(&pool, compte).await;

        // Épée en bois, Commun, rang G, niveau 1 : 1 x (1 + 1 + 1) = 3 dégâts de contact.
        let epee = donner(&pool, compte, "épée de bois", Rank::G).await;
        equiper(&pool, compte, epee).await.unwrap();
        let s = stats(&pool, compte).await;

        assert_eq!(nombre(&s, "degats_contact"), 3.0);
        assert_eq!(nombre(&s, "degats_distance"), 1.0);
        assert_eq!(nombre(&s, "degats_feu"), 1.0);
        assert_eq!(nombre(&s, "degats_magique"), 1.0);
        // Une arme ne donne pas de points d'armure ni de DEF.
        assert_eq!(nombre(&s, "points_armure"), 0.0);
        assert_eq!(nombre(&s, "DEF"), nombre(&sans, "DEF"));

        // Le niveau multiplie : niveau 2 = 6 dégâts.
        sqlx::query("UPDATE equipment SET niveau = 2, ameliorations_argent = 10 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        assert_eq!(nombre(&stats(&pool, compte).await, "degats_contact"), 6.0);

        // Une arme cassée ne donne plus rien.
        sqlx::query("UPDATE equipment SET durability = 0 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        assert_eq!(nombre(&stats(&pool, compte).await, "degats_contact"), 1.0);
    }

    #[tokio::test]
    async fn la_matiere_la_rarete_et_le_rang_augmentent_les_degats() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de pierre", Rank::C).await;
        // Pierre (2) + Rare (3) + rang C (5) = 10.
        sqlx::query("UPDATE stuff SET rarete = 'Rare' WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        equiper(&pool, compte, epee).await.unwrap();

        assert_eq!(nombre(&stats(&pool, compte).await, "degats_contact"), 10.0);

        // Le trixium (8) vaut plus que la pierre (2) : +6.
        sqlx::query("UPDATE equipment SET materiau = 'Trixium' WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        assert_eq!(nombre(&stats(&pool, compte).await, "degats_contact"), 16.0);
    }

    #[tokio::test]
    async fn une_armure_ajoute_des_points_d_armure_et_la_moitie_en_defense() {
        let (pool, compte) = base_prete().await;
        let avant = stats(&pool, compte).await;

        // Casque de fer, Commun, rang E, niveau 1 : Fer (4) + Commun (1) + E (3) = 8.
        let casque = donner(&pool, compte, "casque de fer", Rank::E).await;
        equiper(&pool, compte, casque).await.unwrap();
        let s = stats(&pool, compte).await;

        assert_eq!(nombre(&s, "points_armure"), 8.0);
        // DEF += points d'armure / 2 (en plus de la stat DEF propre au casque).
        let def_du_casque = crate::gameplay::amelioration::etat(&pool, compte, casque)
            .await.unwrap().stats["DEF"] as f64;
        assert_eq!(nombre(&s, "DEF"), nombre(&avant, "DEF") + def_du_casque + 4.0);
        // Une armure ne donne pas de dégâts.
        assert_eq!(nombre(&s, "degats_contact"), 1.0);

        // Le niveau multiplie les points : niveau 2 = 16 points, +8 DEF.
        sqlx::query("UPDATE equipment SET niveau = 2, ameliorations_argent = 10 WHERE stuff_id = ?")
            .bind(casque).execute(&pool).await.unwrap();
        let s = stats(&pool, compte).await;
        assert_eq!(nombre(&s, "points_armure"), 16.0);
        assert_eq!(nombre(&s, "DEF"), nombre(&avant, "DEF") + def_du_casque + 8.0);

        // Plusieurs armures s'additionnent ; un anneau n'en donne pas.
        let bottes = donner(&pool, compte, "casque de bois", Rank::G).await;
        sqlx::query("UPDATE equipment SET emplacement = 'bottes' WHERE stuff_id = ?")
            .bind(bottes).execute(&pool).await.unwrap();
        equiper(&pool, compte, bottes).await.unwrap();
        // Bois (1) + Commun (1) + G (1) = 3 de plus.
        assert_eq!(nombre(&stats(&pool, compte).await, "points_armure"), 19.0);

        // Une armure cassée ne donne rien.
        sqlx::query("UPDATE equipment SET durability = 0 WHERE stuff_id = ?")
            .bind(casque).execute(&pool).await.unwrap();
        assert_eq!(nombre(&stats(&pool, compte).await, "points_armure"), 3.0);
    }

    #[tokio::test]
    async fn l_affixe_unique_augmente_les_degats_de_chaque_categorie_a_chaque_kill() {
        use crate::gameplay::character_stats::{AFFIXE_MASSACRE, enregistrer_kill};

        let (pool, compte) = base_prete().await; // compte n°1 : autorisé
        let s = stats(&pool, compte).await;

        // Un seul affixe, donné au compte autorisé à la création.
        assert_eq!(s["affixs"].as_array().unwrap().len(), 1);
        // Affixe tiré au sort : on impose Massacre pour la suite.
        sqlx::query("UPDATE character_stats SET affixs = '[\"Massacre\"]' WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();

        // Chaque kill : +1 dégât de contact, distance, armes à feu ET magique.
        for kill in 1..=3 {
            assert_eq!(enregistrer_kill(&pool, compte).await.unwrap(), 1);
            let s = stats(&pool, compte).await;
            for cle in ["degats_contact", "degats_distance", "degats_feu", "degats_magique"] {
                assert_eq!(nombre(&s, cle), kill as f64, "{cle} après {kill} kills");
            }
        }

        // Le bonus s'ajoute à celui de l'arme équipée.
        let epee = donner(&pool, compte, "épée de bois", Rank::G).await;
        equiper(&pool, compte, epee).await.unwrap();
        let s = stats(&pool, compte).await;
        assert_eq!(nombre(&s, "degats_contact"), 3.0 + 3.0);
        assert_eq!(nombre(&s, "degats_distance"), 3.0);
    }

    #[tokio::test]
    async fn un_compte_sans_l_affixe_ne_gagne_rien_aux_kills() {
        use crate::gameplay::character_stats::enregistrer_kill;

        let (pool, _) = base_prete().await;
        sqlx::query(
            "INSERT INTO accounts (account_id, user_id, account_name, class_name, role_id)
             VALUES (50, 'u1', 'Autre', 'Épéiste', (SELECT role_id FROM roles LIMIT 1))",
        )
        .execute(&pool).await.unwrap();

        let s = stats(&pool, 50).await;
        assert_eq!(s["affixs"], serde_json::json!([]));
        assert_eq!(enregistrer_kill(&pool, 50).await.unwrap(), 0);
        assert_eq!(nombre(&stats(&pool, 50).await, "degats_contact"), 1.0);
    }

    #[tokio::test]
    async fn le_passage_de_niveau_soigne_20_pour_cent_augmente_le_critique_et_donne_un_affixe() {
        use crate::gameplay::character_stats::{AFFIXE_MASSACRE, add_xp, compter_affixe};

        let (pool, compte) = base_prete().await;
        let avant = stats(&pool, compte).await; // vie 22, mana 16, faim 20
        let (hp_max, mp_max) = (nombre(&avant, "hp_max"), nombre(&avant, "mp_max"));

        sqlx::query("UPDATE character_stats SET hp = 1, mp = 1, bouff = 1 WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();

        let niveau = nombre(&avant, "niv") as i64;
        let besoin = 100 * niveau; // xp_pour_niveau
        let r = add_xp(&pool, compte, besoin).await.unwrap();
        assert_eq!((r.niv_avant, r.niv, r.niveaux_gagnes, r.affixes_gagnes), (niveau, niveau + 1, 1, 1));

        let apres = stats(&pool, compte).await;
        // +20 % de HP_max, de MP_max et de bouff_max.
        assert!((nombre(&apres, "hp") - (1.0 + 0.2 * hp_max) * nombre(&apres, "hp_max") / hp_max).abs() < 1e-6);
        assert!((nombre(&apres, "mp") - (1.0 + 0.2 * mp_max) * nombre(&apres, "mp_max") / mp_max).abs() < 1e-6);
        assert!((nombre(&apres, "bouff") - (1.0 + 0.2 * 20.0)).abs() < 1e-6);
        // Taux de critique + 0,1 %.
        assert!((nombre(&apres, "taux_critique") - nombre(&avant, "taux_critique") - 0.1).abs() < 1e-6);
        // Compte autorisé : un affixe de plus, un par niveau.
        assert_eq!(apres["affixs"].as_array().unwrap().len(), 2);
        let niveaux = (apres["niv"].as_i64().unwrap() - 1) as f64;
        for cle in ["degats_contact", "degats_distance", "degats_feu", "degats_magique"] {
            assert!(apres[cle].as_f64().unwrap() >= niveaux + 1.0, "{cle}");
        }
        for cle in ["FOR", "DEX", "CON", "INT", "SAG", "CHA"] {
            assert!(apres[cle].as_f64().unwrap() >= niveaux + 1.0, "{cle}");
        }
        sqlx::query("UPDATE character_stats SET affixs = '[\"Massacre\",\"Massacre\"]' WHERE account_id = ?")
            .bind(compte).execute(&pool).await.unwrap();
        assert_eq!(compter_affixe(r#"["Massacre","Massacre"]"#, AFFIXE_MASSACRE), 2);

        // Chaque exemplaire compte : un kill donne maintenant +2 à chaque catégorie.
        assert_eq!(crate::gameplay::character_stats::enregistrer_kill(&pool, compte).await.unwrap(), 2);
        assert_eq!(nombre(&stats(&pool, compte).await, "degats_magique"), 3.0);
    }

    #[tokio::test]
    async fn le_passage_de_niveau_ne_depasse_jamais_les_maximums() {
        use crate::gameplay::character_stats::add_xp;

        let (pool, compte) = base_prete().await;
        let s = stats(&pool, compte).await; // jauges pleines
        let r = add_xp(&pool, compte, 100 * nombre(&s, "niv") as i64).await.unwrap();
        assert_eq!(r.niveaux_gagnes, 1);

        let apres = stats(&pool, compte).await;
        assert_eq!(nombre(&apres, "hp"), nombre(&apres, "hp_max"));
        assert_eq!(nombre(&apres, "mp"), nombre(&apres, "mp_max"));
        assert_eq!(nombre(&apres, "bouff"), nombre(&apres, "bouff_max"));

        // Un compte non autorisé ne gagne pas d'affixe aux niveaux.
        sqlx::query(
            "INSERT INTO accounts (account_id, user_id, account_name, class_name, role_id)
             VALUES (50, 'u1', 'Autre', 'Épéiste', (SELECT role_id FROM roles LIMIT 1))",
        )
        .execute(&pool).await.unwrap();
        stats(&pool, 50).await;
        let r = add_xp(&pool, 50, 100).await.unwrap();
        assert_eq!((r.niveaux_gagnes, r.affixes_gagnes), (1, 0));
    }

    // ----- usure : durabilité perdue, objet détruit à 0 -----

    async fn durabilite(pool: &SqlitePool, stuff: i64) -> Option<i64> {
        sqlx::query_scalar("SELECT durability FROM equipment WHERE stuff_id = ?")
            .bind(stuff).fetch_optional(pool).await.unwrap()
    }

    async fn nombre_d_objets(pool: &SqlitePool, stuff: i64) -> i64 {
        sqlx::query_scalar("SELECT COUNT(*) FROM stuff WHERE stuff_id = ?")
            .bind(stuff).fetch_one(pool).await.unwrap()
    }

    #[tokio::test]
    async fn user_retire_de_la_durabilite_sans_detruire_tant_qu_il_en_reste() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await; // 900
        equiper(&pool, compte, epee).await.unwrap();

        let u = user(&pool, compte, epee, 10).await.unwrap().unwrap();
        assert_eq!((u.perte, u.restante, u.detruit), (10, 890, false));
        assert_eq!(u.nom, "épée de bois");
        assert_eq!(u.emplacement, "arme_contact");
        assert_eq!(durabilite(&pool, epee).await, Some(890));

        // Toujours équipée et utile.
        // Bois (1) + Commun (1) + rang E (3) = 5 dégâts de contact.
        assert_eq!(nombre(&stats(&pool, compte).await, "degats_contact"), 5.0);
        assert_eq!(etat(&pool, compte).await.unwrap().objets.iter().filter(|o| o.equipe).count(), 1);

        // Une perte nulle ou négative ne fait rien.
        assert!(user(&pool, compte, epee, 0).await.unwrap().is_none());
        assert!(user(&pool, compte, epee, -5).await.unwrap().is_none());
        assert_eq!(durabilite(&pool, epee).await, Some(890));
    }

    #[tokio::test]
    async fn a_zero_de_durabilite_l_objet_disparait_de_l_inventaire() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;
        equiper(&pool, compte, epee).await.unwrap();
        sqlx::query("UPDATE equipment SET durability = 5 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();

        // Perte supérieure au reste : bornée à 0, l'objet est détruit.
        let u = user(&pool, compte, epee, 20).await.unwrap().unwrap();
        assert_eq!((u.restante, u.detruit), (0, true));

        // Plus dans l'inventaire, plus équipé, plus aucun bonus.
        assert_eq!(nombre_d_objets(&pool, epee).await, 0);
        assert_eq!(durabilite(&pool, epee).await, None);
        let equipes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM equipped_items")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(equipes, 0);
        let stats_restantes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM equipment_stats")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(stats_restantes, 0);
        assert_eq!(nombre(&stats(&pool, compte).await, "degats_contact"), 1.0);
        assert!(etat(&pool, compte).await.unwrap().objets.is_empty());

        // Un objet détruit ne peut plus être usé.
        assert!(user(&pool, compte, epee, 1).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn on_ne_peut_user_que_ses_propres_objets_visibles() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;

        assert!(user(&pool, compte + 1, epee, 5).await.unwrap().is_none());

        sqlx::query("UPDATE stuff SET visible = 0 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        assert!(user(&pool, compte, epee, 5).await.unwrap().is_none());
        assert_eq!(durabilite(&pool, epee).await, Some(900));
    }

    #[tokio::test]
    async fn user_emplacement_use_l_objet_porte_a_cet_emplacement() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;

        // Rien de porté : rien à user.
        assert!(user_emplacement(&pool, compte, "arme_contact", 1).await.unwrap().is_none());

        equiper(&pool, compte, epee).await.unwrap();
        let u = user_emplacement(&pool, compte, "arme_contact", 1).await.unwrap().unwrap();
        assert_eq!((u.stuff_id, u.restante), (epee, 899));
        assert!(user_emplacement(&pool, compte, "arme_feu", 1).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn un_degat_use_une_seule_piece_d_armure_et_jamais_les_armes() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;
        let casque = donner(&pool, compte, "casque de fer", Rank::E).await;
        let bottes = donner(&pool, compte, "casque de bois", Rank::G).await;
        sqlx::query("UPDATE equipment SET emplacement = 'bottes' WHERE stuff_id = ?")
            .bind(bottes).execute(&pool).await.unwrap();
        for objet in [epee, casque, bottes] {
            equiper(&pool, compte, objet).await.unwrap();
        }

        let avant = (
            durabilite(&pool, casque).await.unwrap(),
            durabilite(&pool, bottes).await.unwrap(),
            durabilite(&pool, epee).await.unwrap(),
        );

        // Cent événements de dégâts : à chaque fois exactement UNE pièce perd
        // exactement `perte`, et l'arme n'est jamais touchée.
        for _ in 0..100 {
            let c = durabilite(&pool, casque).await.unwrap();
            let b = durabilite(&pool, bottes).await.unwrap();

            let u = user_armure(&pool, compte, 3).await.unwrap().unwrap();
            assert_eq!(u.perte, 3);
            assert!(u.stuff_id == casque || u.stuff_id == bottes);

            let (c2, b2) = (durabilite(&pool, casque).await.unwrap(), durabilite(&pool, bottes).await.unwrap());
            assert_eq!((c - c2) + (b - b2), 3, "une seule perte par événement");
            assert!((c - c2 == 3 && b == b2) || (b - b2 == 3 && c == c2));
        }

        assert_eq!(durabilite(&pool, epee).await.unwrap(), avant.2);
        // Les deux pièces ont servi (probabilité d'échec ~ 2^-99).
        assert!(durabilite(&pool, casque).await.unwrap() < avant.0);
        assert!(durabilite(&pool, bottes).await.unwrap() < avant.1);
    }

    #[tokio::test]
    async fn sans_armure_un_degat_n_use_rien() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, "épée de bois", Rank::E).await;
        equiper(&pool, compte, epee).await.unwrap();

        assert!(user_armure(&pool, compte, 10).await.unwrap().is_none());
        assert_eq!(durabilite(&pool, epee).await, Some(900));
    }
}
