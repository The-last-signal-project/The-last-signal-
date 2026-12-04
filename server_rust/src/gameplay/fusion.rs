//! Fusion de deux armes ou équipements (touche F du client).
//!
//! # Règles
//!
//! * Les deux objets doivent avoir la **même rareté**, le **même rang**, le
//!   **même matériau** et le **même emplacement** (deux casques en fer, deux
//!   épées de bois...). Le rang maximal (SSS) ne peut plus être fusionné.
//! * On obtient **un seul objet de rang supérieur** (+1 rang, même rareté) :
//!   c'est l'objet de base qui est conservé (nom, matériau, enchantements, et
//!   il reste équipé s'il l'était) ; l'autre objet disparaît.
//! * L'objet obtenu repart au **niveau 1**, sans amélioration payée, avec la
//!   **durabilité normale** de son nouveau rang.
//! * Les **buffs sont conservés** : un buff est ce qu'une stat a gagné
//!   au-dessus de sa valeur de départ. L'objet obtenu a, pour chaque stat,
//!   la valeur de départ de son nouveau rang plus les buffs des deux objets.
//!   Il garde les stats bonus des deux objets (rien n'est perdu).

use std::collections::BTreeMap;

use serde::Serialize;
use sqlx::{Sqlite, SqliteConnection, SqlitePool, Transaction};

use crate::gameplay::amelioration::{self, Categorie, Materiau, Stat};
use crate::gameplay::objets::{Rank, Rarete};
use crate::gameplay::variantes;

fn erreur(message: impl Into<String>) -> sqlx::Error {
    sqlx::Error::Protocol(message.into())
}

/// Rang juste au-dessus (`None` pour SSS).
pub fn rang_suivant(rang: Rank) -> Option<Rank> {
    let position = Rank::TOUS.iter().position(|r| *r == rang)?;
    Rank::TOUS.get(position + 1).copied()
}

// ============================================================
// CALCUL (sans base de données)
// ============================================================

/// Un objet tel que la fusion le lit.
#[derive(Debug, Clone)]
pub struct ObjetFusion {
    pub stuff_id: i64,
    pub equipment_id: i64,
    pub nom: String,
    pub categorie: Categorie,
    pub emplacement: String,
    pub materiau: String,
    pub rarete: Option<String>,
    pub rang: Option<String>,
    pub stats: BTreeMap<Stat, i64>,
}

/// Ce que donnerait la fusion.
#[derive(Debug, Clone, PartialEq)]
pub struct PlanFusion {
    pub rarete: Rarete,
    pub rang_avant: Rank,
    pub rang_apres: Rank,
    /// Valeur de départ des stats au nouveau rang.
    pub base: i64,
    /// Stats de l'objet obtenu (départ du nouveau rang + buffs conservés).
    pub stats: BTreeMap<Stat, i64>,
    /// Buffs conservés, par stat.
    pub buffs: BTreeMap<Stat, i64>,
    pub durabilite_max: i64,
    pub stats_base: i64,
}

/// Buffs d'un objet : ce que chaque stat a gagné au-dessus de sa valeur de
/// départ (`base` au rang actuel).
fn buffs_de(objet: &ObjetFusion, base: i64) -> BTreeMap<Stat, i64> {
    objet
        .stats
        .iter()
        .map(|(stat, valeur)| (*stat, (valeur - base).max(0)))
        .collect()
}

/// Vérifie qu'on peut fusionner `a` (objet de base) et `b`, et calcule le
/// résultat.
pub fn calculer(a: &ObjetFusion, b: &ObjetFusion) -> Result<PlanFusion, String> {
    if a.stuff_id == b.stuff_id {
        return Err("Choisissez deux objets différents".to_string());
    }

    let (Some(rarete_a), Some(rang_a)) = (a.rarete.as_deref(), a.rang.as_deref()) else {
        return Err(format!("« {} » n'a ni rareté ni rang", a.nom));
    };

    let (Some(rarete_b), Some(rang_b)) = (b.rarete.as_deref(), b.rang.as_deref()) else {
        return Err(format!("« {} » n'a ni rareté ni rang", b.nom));
    };

    if rarete_a != rarete_b {
        return Err("Les deux objets doivent avoir la même rareté".to_string());
    }

    if rang_a != rang_b {
        return Err("Les deux objets doivent avoir le même rang".to_string());
    }

    if a.materiau != b.materiau {
        return Err("Les deux objets doivent être de la même matière".to_string());
    }

    if a.emplacement != b.emplacement {
        return Err("Les deux objets doivent être du même type (même emplacement)".to_string());
    }

    let rarete = Rarete::depuis_label(rarete_a).ok_or("Rareté inconnue")?;
    let rang_avant = Rank::depuis_label(rang_a).ok_or("Rang inconnu")?;
    let rang_apres = rang_suivant(rang_avant).ok_or_else(|| {
        format!("Le rang {} est le maximum : fusion impossible", rang_avant.label())
    })?;

    let base_avant = amelioration::stat_de_base(Some(rarete), Some(rang_avant));
    let base = amelioration::stat_de_base(Some(rarete), Some(rang_apres));

    let buffs_a = buffs_de(a, base_avant);
    let buffs_b = buffs_de(b, base_avant);

    // Toutes les stats des deux objets : principales et bonus.
    let mut stats = BTreeMap::new();
    let mut buffs = BTreeMap::new();

    for stat in buffs_a.keys().chain(buffs_b.keys()) {
        let buff = buffs_a.get(stat).copied().unwrap_or(0) + buffs_b.get(stat).copied().unwrap_or(0);

        buffs.insert(*stat, buff);
        stats.insert(*stat, base + buff);
    }

    let materiau = Materiau::depuis_label(&a.materiau);

    Ok(PlanFusion {
        rarete,
        rang_avant,
        rang_apres,
        base,
        durabilite_max: amelioration::durabilite_max(Some(rarete), Some(rang_apres), materiau, 1, 0),
        stats_base: base * stats.len() as i64,
        stats,
        buffs,
    })
}

// ============================================================
// LECTURE
// ============================================================

#[derive(Debug, sqlx::FromRow)]
struct LigneFusion {
    stuff_id: i64,
    equipment_id: i64,
    nom: String,
    categorie: String,
    emplacement: String,
    materiau: String,
    rarete: Option<String>,
    rang: Option<String>,
}

async fn charger(
    conn: &mut SqliteConnection,
    account_id: i64,
    stuff_id: i64,
) -> Result<ObjetFusion, sqlx::Error> {
    let ligne: LigneFusion = sqlx::query_as(
        r#"
        SELECT
            s.stuff_id     AS stuff_id,
            eq.equipment_id AS equipment_id,
            o.nom          AS nom,
            eq.categorie   AS categorie,
            eq.emplacement AS emplacement,
            eq.materiau    AS materiau,
            s.rarete       AS rarete,
            s.rang         AS rang
        FROM equipment eq
        JOIN stuff s        ON s.stuff_id = eq.stuff_id
        JOIN objets_dispo o ON o.objet_id = s.objet_id
        WHERE s.stuff_id = ? AND s.account_id = ? AND s.visible = 1
        "#,
    )
    .bind(stuff_id)
    .bind(account_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or_else(|| erreur("Objet introuvable (ou en vente sur le marché)"))?;

    let lignes: Vec<(String, i64)> =
        sqlx::query_as("SELECT stat, valeur FROM equipment_stats WHERE equipment_id = ?")
            .bind(ligne.equipment_id)
            .fetch_all(&mut *conn)
            .await?;

    let stats = lignes
        .into_iter()
        .filter_map(|(stat, valeur)| Stat::depuis_label(&stat).map(|s| (s, valeur)))
        .collect();

    Ok(ObjetFusion {
        stuff_id: ligne.stuff_id,
        equipment_id: ligne.equipment_id,
        nom: ligne.nom,
        categorie: Categorie::depuis_label(&ligne.categorie)
            .ok_or_else(|| erreur("Catégorie d'objet inconnue"))?,
        emplacement: ligne.emplacement,
        materiau: ligne.materiau,
        rarete: ligne.rarete,
        rang: ligne.rang,
        stats,
    })
}

// ============================================================
// VUES ENVOYÉES AU CLIENT
// ============================================================

#[derive(Debug, Clone, Serialize)]
pub struct ApercuFusion {
    pub nom: String,
    pub rarete: String,
    pub rang_avant: String,
    pub rang_apres: String,
    /// Toujours 1 : la fusion remet l'objet au niveau 1.
    pub niveau: i64,
    pub durabilite_max: i64,
    pub stats: BTreeMap<String, i64>,
    pub buffs_conserves: BTreeMap<String, i64>,
}

fn apercu_depuis(a: &ObjetFusion, plan: &PlanFusion) -> ApercuFusion {
    let texte = |m: &BTreeMap<Stat, i64>| {
        m.iter()
            .map(|(stat, valeur)| (stat.label().to_string(), *valeur))
            .collect()
    };

    ApercuFusion {
        nom: a.nom.clone(),
        rarete: plan.rarete.label().to_string(),
        rang_avant: plan.rang_avant.label().to_string(),
        rang_apres: plan.rang_apres.label().to_string(),
        niveau: 1,
        durabilite_max: plan.durabilite_max,
        stats: texte(&plan.stats),
        buffs_conserves: texte(&plan.buffs),
    }
}

/// Résultat de la fusion pour l'objet de base (voir `amelioration::etat`).
#[derive(Debug, Clone, Serialize)]
pub struct ResultatFusion {
    pub apercu: ApercuFusion,
    pub objet: amelioration::EtatAmelioration,
}

/// Montre ce que donnerait la fusion, sans rien modifier.
pub async fn apercu(
    pool: &SqlitePool,
    account_id: i64,
    base: i64,
    autre: i64,
) -> Result<ApercuFusion, sqlx::Error> {
    let mut conn = pool.acquire().await?;

    let a = charger(&mut conn, account_id, base).await?;
    let b = charger(&mut conn, account_id, autre).await?;

    let plan = calculer(&a, &b).map_err(erreur)?;

    Ok(apercu_depuis(&a, &plan))
}

// ============================================================
// FUSION
// ============================================================

/// Prend le verrou d'écriture AVANT toute lecture (évite
/// SQLITE_BUSY_SNAPSHOT) et vérifie que les deux objets sont au compte et
/// visibles.
async fn verrouiller_tx(
    tx: &mut Transaction<'_, Sqlite>,
    account_id: i64,
    a: i64,
    b: i64,
) -> Result<(), sqlx::Error> {
    let resultat = sqlx::query(
        r#"
        UPDATE equipment
        SET niveau = niveau
        WHERE stuff_id IN (?1, ?2)
          AND stuff_id IN (
              SELECT stuff_id FROM stuff WHERE account_id = ?3 AND visible = 1
          )
        "#,
    )
    .bind(a)
    .bind(b)
    .bind(account_id)
    .execute(&mut **tx)
    .await?;

    // 2 objets distincts attendus.
    if a == b || resultat.rows_affected() != 2 {
        return Err(erreur(if a == b {
            "Choisissez deux objets différents"
        } else {
            "Objet introuvable (ou en vente sur le marché)"
        }));
    }

    Ok(())
}

/// Fusionne `autre` dans `base` : `base` monte d'un rang et repart au niveau
/// 1 avec les buffs des deux objets ; `autre` disparaît.
pub async fn fusionner(
    pool: &SqlitePool,
    account_id: i64,
    base: i64,
    autre: i64,
) -> Result<ResultatFusion, sqlx::Error> {
    let mut tx = pool.begin().await?;

    verrouiller_tx(&mut tx, account_id, base, autre).await?;

    let a = charger(&mut tx, account_id, base).await?;
    let b = charger(&mut tx, account_id, autre).await?;

    let plan = calculer(&a, &b).map_err(erreur)?;

    // Stats de l'objet obtenu.
    sqlx::query("DELETE FROM equipment_stats WHERE equipment_id = ?")
        .bind(a.equipment_id)
        .execute(&mut *tx)
        .await?;

    for (stat, valeur) in &plan.stats {
        sqlx::query("INSERT INTO equipment_stats (equipment_id, stat, valeur) VALUES (?, ?, ?)")
            .bind(a.equipment_id)
            .bind(stat.label())
            .bind(valeur)
            .execute(&mut *tx)
            .await?;
    }

    // Colonnes historiques `attack` / `defense` (comme à la création et aux
    // montées de niveau).
    let valeur_de = |stat: Stat| plan.stats.get(&stat).copied().unwrap_or(plan.base);

    let (attaque, defense) = match a.categorie {
        Categorie::ArmeContact => (valeur_de(Stat::For), 0),
        Categorie::Equipement => (0, valeur_de(Stat::Def)),
        c if c.est_arme() => (plan.base, 0),
        _ => (0, plan.base),
    };

    // Niveau 1, durabilité normale du nouveau rang.
    sqlx::query(
        r#"
        UPDATE equipment
        SET niveau = 1,
            ameliorations_argent = 0,
            durability_max = ?1,
            durability = ?1,
            stats_base = ?2,
            attack = ?3,
            defense = ?4
        WHERE equipment_id = ?5
        "#,
    )
    .bind(plan.durabilite_max)
    .bind(plan.stats_base)
    .bind(attaque)
    .bind(defense)
    .bind(a.equipment_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE stuff SET rang = ? WHERE stuff_id = ?")
        .bind(plan.rang_apres.label())
        .bind(a.stuff_id)
        .execute(&mut *tx)
        .await?;

    // L'autre objet disparaît (ses stats, son équipement et ses
    // enchantements suivent en cascade).
    sqlx::query("DELETE FROM stuff WHERE stuff_id = ?")
        .bind(b.stuff_id)
        .execute(&mut *tx)
        .await?;

    // Variante de marché du nouveau rang.
    variantes::assurer_variante_pour_stuff_tx(&mut tx, a.stuff_id).await?;

    tx.commit().await?;

    Ok(ResultatFusion {
        apercu: apercu_depuis(&a, &plan),
        objet: amelioration::etat(pool, account_id, a.stuff_id).await?,
    })
}

// ============================================================
// TESTS
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn objet(id: i64, rarete: &str, rang: &str, stats: &[(Stat, i64)]) -> ObjetFusion {
        ObjetFusion {
            stuff_id: id,
            equipment_id: id,
            nom: format!("épée {id}"),
            categorie: Categorie::ArmeContact,
            emplacement: "arme_contact".to_string(),
            materiau: "Bois".to_string(),
            rarete: Some(rarete.to_string()),
            rang: Some(rang.to_string()),
            stats: stats.iter().copied().collect(),
        }
    }

    #[test]
    fn le_rang_monte_d_un_cran_jusqu_a_sss() {
        assert_eq!(rang_suivant(Rank::G), Some(Rank::F));
        assert_eq!(rang_suivant(Rank::E), Some(Rank::D));
        assert_eq!(rang_suivant(Rank::SS), Some(Rank::SSS));
        assert_eq!(rang_suivant(Rank::SSS), None);
    }

    #[test]
    fn les_buffs_des_deux_objets_sont_conserves() {
        let depart = amelioration::stat_de_base(Some(Rarete::Rare), Some(Rank::C));
        let a = objet(1, "Rare", "C", &[(Stat::For, depart + 2), (Stat::Dex, depart + 1)]);
        let b = objet(2, "Rare", "C", &[(Stat::For, depart + 1), (Stat::Dex, depart)]);

        let plan = calculer(&a, &b).unwrap();
        let nouvelle_base = amelioration::stat_de_base(Some(Rarete::Rare), Some(Rank::B));

        assert_eq!(plan.rang_apres, Rank::B);
        assert_eq!(plan.base, nouvelle_base);
        assert_eq!(plan.buffs[&Stat::For], 3);
        assert_eq!(plan.buffs[&Stat::Dex], 1);
        assert_eq!(plan.stats[&Stat::For], nouvelle_base + 3);
        assert_eq!(plan.stats[&Stat::Dex], nouvelle_base + 1);
        assert_eq!(plan.stats_base, nouvelle_base * 2);
        // Niveau 1 : durabilité normale du nouveau rang.
        assert_eq!(
            plan.durabilite_max,
            amelioration::durabilite_max(Some(Rarete::Rare), Some(Rank::B), Some(Materiau::Bois), 1, 0)
        );
    }

    #[test]
    fn les_stats_bonus_des_deux_objets_sont_gardees() {
        let depart = amelioration::stat_de_base(Some(Rarete::Rare), Some(Rank::E));
        let a = objet(1, "Rare", "E", &[(Stat::For, depart), (Stat::Dex, depart + 2)]);
        let mut b = objet(2, "Rare", "E", &[(Stat::For, depart), (Stat::Vitesse, depart + 4)]);
        b.categorie = Categorie::ArmeContact;

        let plan = calculer(&a, &b).unwrap();

        assert_eq!(plan.stats.len(), 3);
        assert_eq!(plan.buffs[&Stat::Dex], 2);
        assert_eq!(plan.buffs[&Stat::Vitesse], 4);
        assert_eq!(plan.buffs[&Stat::For], 0);
    }

    #[test]
    fn un_objet_jamais_ameliore_ne_donne_aucun_buff() {
        let depart = amelioration::stat_de_base(Some(Rarete::Commun), Some(Rank::E));
        let a = objet(1, "Commun", "E", &[(Stat::For, depart)]);
        let b = objet(2, "Commun", "E", &[(Stat::For, depart)]);

        let plan = calculer(&a, &b).unwrap();
        assert_eq!(plan.buffs[&Stat::For], 0);
        assert_eq!(plan.stats[&Stat::For], plan.base);
    }

    #[test]
    fn les_conditions_de_fusion_sont_verifiees() {
        let a = objet(1, "Rare", "C", &[(Stat::For, 3)]);

        assert!(calculer(&a, &a).unwrap_err().contains("différents"));

        let autre_rarete = objet(2, "Épique", "C", &[(Stat::For, 3)]);
        assert!(calculer(&a, &autre_rarete).unwrap_err().contains("rareté"));

        let autre_rang = objet(2, "Rare", "B", &[(Stat::For, 3)]);
        assert!(calculer(&a, &autre_rang).unwrap_err().contains("rang"));

        let mut autre_matiere = objet(2, "Rare", "C", &[(Stat::For, 3)]);
        autre_matiere.materiau = "Fer".to_string();
        assert!(calculer(&a, &autre_matiere).unwrap_err().contains("même matière"));

        let mut autre_type = objet(2, "Rare", "C", &[(Stat::For, 3)]);
        autre_type.emplacement = "casque".to_string();
        assert!(calculer(&a, &autre_type).unwrap_err().contains("même type"));

        let mut sans_marque = objet(2, "Rare", "C", &[]);
        sans_marque.rarete = None;
        assert!(calculer(&a, &sans_marque).unwrap_err().contains("ni rareté ni rang"));

        let sss_1 = objet(1, "Rare", "SSS", &[(Stat::For, 3)]);
        let sss_2 = objet(2, "Rare", "SSS", &[(Stat::For, 3)]);
        assert!(calculer(&sss_1, &sss_2).unwrap_err().contains("maximum"));
    }
}

// ============================================================
// TESTS (base SQLite en mémoire)
// ============================================================

#[cfg(test)]
mod tests_base {
    use super::*;
    use crate::gameplay::equipement;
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

        let compte: i64 = sqlx::query_scalar(
            "INSERT INTO accounts (user_id, account_name, class_name, role_id)
             VALUES ('u1', 'Test', 'Épéiste', (SELECT role_id FROM roles LIMIT 1))
             RETURNING account_id",
        )
        .fetch_one(&pool).await.unwrap();

        sqlx::query("INSERT INTO wallets (account_id, balance) VALUES (?, 10000000)")
            .bind(compte).execute(&pool).await.unwrap();

        (pool, compte)
    }

    async fn donner(pool: &SqlitePool, compte: i64, rarete: Rarete, rank: Rank) -> i64 {
        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_artefact(&ArtefactTire {
            nom: "épée de bois".to_string(),
            quantite: 1,
            rarete: Some(rarete),
            rank: Some(rank),
        })
        .await
        .unwrap();

        sqlx::query_scalar("SELECT MAX(stuff_id) FROM stuff WHERE account_id = ?")
            .bind(compte).fetch_one(pool).await.unwrap()
    }

    async fn niveau_2(pool: &SqlitePool, compte: i64, stuff: i64) {
        for _ in 0..10 {
            amelioration::ameliorer_argent(pool, compte, stuff).await.unwrap();
        }
        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_objet("amélioration pour épée", 30).await.unwrap();
        amelioration::monter_niveau(pool, compte, stuff).await.unwrap();
    }

    #[tokio::test]
    async fn la_fusion_donne_un_objet_de_rang_superieur_avec_les_buffs() {
        let (pool, compte) = base_prete().await;
        let a = donner(&pool, compte, Rarete::Commun, Rank::E).await;
        let b = donner(&pool, compte, Rarete::Commun, Rank::E).await;

        // A : niveau 2 (FOR 1 -> 2 : un buff de +1). B : jamais amélioré.
        niveau_2(&pool, compte, a).await;
        equipement::equiper(&pool, compte, a).await.unwrap();

        let avant = apercu(&pool, compte, a, b).await.unwrap();
        assert_eq!((avant.rang_avant.as_str(), avant.rang_apres.as_str()), ("E", "D"));

        let r = fusionner(&pool, compte, a, b).await.unwrap();
        let depart_d = amelioration::stat_de_base(Some(Rarete::Commun), Some(Rank::D));

        // Rang supérieur, même rareté, niveau 1, durabilité normale du rang D.
        assert_eq!(r.objet.rang.as_deref(), Some("D"));
        assert_eq!(r.objet.rarete.as_deref(), Some("Commun"));
        assert_eq!(r.objet.niveau, 1);
        assert_eq!(r.objet.ameliorations_argent, 0);
        let dura = amelioration::durabilite_max(Some(Rarete::Commun), Some(Rank::D), Some(Materiau::Bois), 1, 0);
        assert_eq!(r.objet.durabilite_max, dura);
        assert_eq!(r.objet.durabilite, dura);

        // Buff conservé : +1 de A, 0 de B.
        assert_eq!(r.objet.stats["FOR"], depart_d + 1);

        // L'autre objet a disparu, l'objet de base est toujours équipé.
        let restant: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stuff WHERE stuff_id = ?")
            .bind(b).fetch_one(&pool).await.unwrap();
        assert_eq!(restant, 0);

        let etat = equipement::etat(&pool, compte).await.unwrap();
        assert_eq!(etat.objets.len(), 1);
        assert!(etat.objets[0].equipe);
        assert_eq!(etat.bonus["FOR"], depart_d + 1);

        // La colonne historique `attack` suit la stat principale.
        let attaque: i64 = sqlx::query_scalar("SELECT attack FROM equipment WHERE stuff_id = ?")
            .bind(a).fetch_one(&pool).await.unwrap();
        assert_eq!(attaque, depart_d + 1);

        // Une variante de marché existe pour le nouveau rang.
        let variantes: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM variantes_marche WHERE rang = 'D' AND rarete = 'Commun'",
        )
        .fetch_one(&pool).await.unwrap();
        assert!(variantes >= 1);
    }

    #[tokio::test]
    async fn l_objet_sacrifie_equipe_est_retire_de_l_equipement() {
        let (pool, compte) = base_prete().await;
        let a = donner(&pool, compte, Rarete::Commun, Rank::E).await;
        let b = donner(&pool, compte, Rarete::Commun, Rank::E).await;

        equipement::equiper(&pool, compte, b).await.unwrap();
        fusionner(&pool, compte, a, b).await.unwrap();

        let equipes: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM equipped_items")
            .fetch_one(&pool).await.unwrap();
        assert_eq!(equipes, 0);
    }

    #[tokio::test]
    async fn on_peut_enchainer_les_fusions_de_rang_en_rang() {
        let (pool, compte) = base_prete().await;

        let mut courant = donner(&pool, compte, Rarete::Commun, Rank::G).await;
        for attendu in ["F", "E", "D"] {
            let autre = donner(&pool, compte, Rarete::Commun, Rank::depuis_label(attendu_precedent(attendu)).unwrap()).await;
            let r = fusionner(&pool, compte, courant, autre).await.unwrap();
            assert_eq!(r.objet.rang.as_deref(), Some(attendu));
            courant = r.objet.stuff_id;
        }
    }

    fn attendu_precedent(rang: &str) -> &'static str {
        match rang {
            "F" => "G",
            "E" => "F",
            _ => "E",
        }
    }

    #[tokio::test]
    async fn les_fusions_invalides_sont_refusees_sans_rien_modifier() {
        let (pool, compte) = base_prete().await;
        let a = donner(&pool, compte, Rarete::Commun, Rank::E).await;
        let rang_different = donner(&pool, compte, Rarete::Commun, Rank::D).await;
        let rarete_differente = donner(&pool, compte, Rarete::Rare, Rank::E).await;
        let sss_1 = donner(&pool, compte, Rarete::Commun, Rank::SSS).await;
        let sss_2 = donner(&pool, compte, Rarete::Commun, Rank::SSS).await;

        for (x, y, mot) in [
            (a, a, "différents"),
            (a, rang_different, "même rang"),
            (a, rarete_differente, "même rareté"),
            (sss_1, sss_2, "maximum"),
            (a, 9999, "introuvable"),
        ] {
            let erreur = fusionner(&pool, compte, x, y).await.unwrap_err().to_string();
            assert!(erreur.contains(mot), "{erreur}");
        }

        // Rien n'a bougé.
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stuff WHERE account_id = ?")
            .bind(compte).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 5);

        // L'objet d'un autre compte n'est pas fusionnable.
        let b = donner(&pool, compte, Rarete::Commun, Rank::E).await;
        assert!(fusionner(&pool, compte + 1, a, b).await.is_err());
    }

    #[tokio::test]
    async fn la_rarete_donne_des_stats_bonus_differentes() {
        let (pool, compte) = base_prete().await;

        let commun = donner(&pool, compte, Rarete::Commun, Rank::E).await;
        let rare = donner(&pool, compte, Rarete::Rare, Rank::E).await;
        let depart = amelioration::stat_de_base(Some(Rarete::Rare), Some(Rank::E));

        // Commun : sa stat principale seulement.
        let e = amelioration::etat(&pool, compte, commun).await.unwrap();
        assert_eq!(e.stats.keys().collect::<Vec<_>>(), vec!["FOR"]);

        // Rare : FOR + 2 stats bonus différentes, tirées parmi les stats du perso.
        let e = amelioration::etat(&pool, compte, rare).await.unwrap();
        assert_eq!(e.stats.len(), 3);
        assert!(e.stats.contains_key("FOR"));
        let bonus: Vec<String> = e.stats.keys().filter(|s| *s != "FOR").cloned().collect();
        for stat in &bonus {
            assert_eq!(e.stats[stat], depart);
            assert!(Stat::depuis_label(stat).is_some());
        }

        // La montée de niveau augmente FOR et une des deux stats bonus.
        niveau_2(&pool, compte, rare).await;
        let e = amelioration::etat(&pool, compte, rare).await.unwrap();
        assert_eq!(e.stats.len(), 3);
        assert!(e.stats["FOR"] > depart);
        assert_eq!(bonus.iter().filter(|s| e.stats[*s] > depart).count(), 1);
    }

    #[tokio::test]
    async fn les_stats_bonus_sont_tirees_parmi_toutes_les_stats_du_perso() {
        let (pool, compte) = base_prete().await;

        let mut vues = std::collections::BTreeSet::new();
        for _ in 0..30 {
            let mythique = donner(&pool, compte, Rarete::Mythique, Rank::E).await;
            let e = amelioration::etat(&pool, compte, mythique).await.unwrap();

            // FOR + 6 stats bonus différentes.
            assert_eq!(e.stats.len(), 7);
            vues.extend(e.stats.keys().cloned());
        }

        // Pas seulement DEX : la plupart des 12 stats ont été tirées.
        assert!(vues.len() >= 10, "{vues:?}");
        assert!(vues.contains("SAG") || vues.contains("CHA") || vues.contains("INT"));
    }

    #[tokio::test]
    async fn on_ne_fusionne_que_des_objets_de_meme_matiere() {
        let (pool, compte) = base_prete().await;

        let bois_1 = donner(&pool, compte, Rarete::Commun, Rank::E).await;
        let bois_2 = donner(&pool, compte, Rarete::Commun, Rank::E).await;

        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_artefact(&ArtefactTire {
            nom: "épée de pierre".to_string(),
            quantite: 1,
            rarete: Some(Rarete::Commun),
            rank: Some(Rank::E),
        })
        .await
        .unwrap();
        let pierre: i64 = sqlx::query_scalar("SELECT MAX(stuff_id) FROM stuff WHERE account_id = ?")
            .bind(compte).fetch_one(&pool).await.unwrap();

        let e = fusionner(&pool, compte, bois_1, pierre).await.unwrap_err().to_string();
        assert!(e.contains("même matière"), "{e}");
        let e = fusionner(&pool, compte, pierre, bois_1).await.unwrap_err().to_string();
        assert!(e.contains("même matière"), "{e}");

        // Rien n'a bougé ; deux épées de bois fusionnent toujours.
        let n: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM stuff WHERE account_id = ?")
            .bind(compte).fetch_one(&pool).await.unwrap();
        assert_eq!(n, 3);
        assert!(fusionner(&pool, compte, bois_1, bois_2).await.is_ok());
    }
}
