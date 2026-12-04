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

use serde::Serialize;
use sqlx::SqlitePool;

use crate::gameplay::amelioration::Categorie;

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
}
