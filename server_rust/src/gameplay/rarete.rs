//! Montée de rareté d'une arme ou d'un équipement avec des ManaStone
//! (fenêtre de fusion, touche F).
//!
//! # Règles
//!
//! * Il faut des **ManaStone du rang de l'objet** (« ManaStone C » pour un
//!   objet de rang C).
//! * Chaque palier de rareté coûte plus que le précédent : **5 ManaStone x le
//!   palier visé** (Peu commun 5, Rare 10, Super rare 15, Épique 20,
//!   Légendaire 25, Mythique 30).
//! * L'objet garde son niveau, ses stats, ses enchantements et son rang. Il
//!   gagne la durabilité de la nouvelle rareté (+300 par palier, voir
//!   `amelioration::durabilite_max`) et **une stat bonus de plus** (tirée au
//!   hasard) pour atteindre le nombre de stats bonus de sa nouvelle rareté.
//! * La rareté Mythique est le maximum.

use std::collections::BTreeMap;

use rand::RngExt;
use serde::Serialize;
use sqlx::{Sqlite, SqliteConnection, SqlitePool, Transaction};

use crate::gameplay::amelioration::{
    self, Categorie, Materiau, Stat, nb_stats_bonus, palier_rarete, stat_de_base,
};
use crate::gameplay::objets::{Rank, Rarete};
use crate::gameplay::stuff_manager::Inventaire;
use crate::gameplay::variantes;

/// ManaStone demandées par palier de rareté visé.
pub const MANASTONES_PAR_PALIER: i64 = 5;

const RARETES: [Rarete; 7] = [
    Rarete::Commun,
    Rarete::PeuCommun,
    Rarete::Rare,
    Rarete::SuperRare,
    Rarete::Epique,
    Rarete::Legendaire,
    Rarete::Mythique,
];

fn erreur(message: impl Into<String>) -> sqlx::Error {
    sqlx::Error::Protocol(message.into())
}

// ============================================================
// RÈGLES (sans base de données)
// ============================================================

/// Rareté juste au-dessus (`None` pour Mythique).
pub fn rarete_suivante(rarete: Rarete) -> Option<Rarete> {
    RARETES.get(palier_rarete(Some(rarete)) as usize + 1).copied()
}

/// ManaStone à fournir pour atteindre `cible` : 5 x son palier.
pub fn cout_manastones(cible: Rarete) -> i64 {
    MANASTONES_PAR_PALIER * palier_rarete(Some(cible))
}

/// Nom de l'objet ManaStone d'un rang (« ManaStone C »).
pub fn nom_manastone(rang: Rank) -> String {
    format!("ManaStone {}", rang.label())
}

/// Stats bonus à ajouter pour passer de `presentes` stats bonus à celles de
/// la rareté `cible`, tirées parmi celles que l'objet n'a pas encore.
pub fn tirer_stats_a_ajouter(
    categorie: Categorie,
    deja: &[Stat],
    cible: Rarete,
) -> Vec<Stat> {
    let mut possibles: Vec<Stat> = categorie
        .stats_bonus_possibles()
        .into_iter()
        .filter(|stat| !deja.contains(stat))
        .collect();

    let bonus_presents = deja
        .iter()
        .filter(|stat| !categorie.stats_principales().contains(stat))
        .count();

    let a_ajouter = nb_stats_bonus(Some(cible))
        .saturating_sub(bonus_presents)
        .min(possibles.len());

    let mut rng = rand::rng();
    let mut choisies = Vec::with_capacity(a_ajouter);

    for _ in 0..a_ajouter {
        choisies.push(possibles.remove(rng.random_range(0..possibles.len())));
    }

    choisies
}

// ============================================================
// VUES ENVOYÉES AU CLIENT
// ============================================================

#[derive(Debug, Clone, Serialize)]
pub struct ApercuRarete {
    pub stuff_id: i64,
    pub nom: String,
    pub rang: String,
    pub rarete_avant: String,
    pub rarete_apres: String,
    pub manastone: String,
    pub requises: i64,
    pub possedees: i64,
    /// Durabilité maximale après la montée de rareté.
    pub durabilite_max_apres: i64,
    /// Nombre de stats bonus (tirées au hasard) que l'objet va gagner.
    pub stats_bonus_ajoutees: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct ResultatRarete {
    pub apercu: ApercuRarete,
    /// Stats bonus tirées (nom des stats).
    pub stats_ajoutees: Vec<String>,
    pub objet: amelioration::EtatAmelioration,
}

// ============================================================
// LECTURE
// ============================================================

#[derive(Debug, sqlx::FromRow)]
struct Ligne {
    equipment_id: i64,
    nom: String,
    categorie: String,
    materiau: String,
    niveau: i64,
    ameliorations_argent: i64,
    durability: i64,
    durability_max: i64,
    rarete: Option<String>,
    rang: Option<String>,
}

async fn charger(
    conn: &mut SqliteConnection,
    account_id: i64,
    stuff_id: i64,
) -> Result<Ligne, sqlx::Error> {
    sqlx::query_as(
        r#"
        SELECT
            eq.equipment_id         AS equipment_id,
            o.nom                   AS nom,
            eq.categorie            AS categorie,
            eq.materiau             AS materiau,
            eq.niveau               AS niveau,
            eq.ameliorations_argent AS ameliorations_argent,
            eq.durability           AS durability,
            eq.durability_max       AS durability_max,
            s.rarete                AS rarete,
            s.rang                  AS rang
        FROM equipment eq
        JOIN stuff s        ON s.stuff_id = eq.stuff_id
        JOIN objets_dispo o ON o.objet_id = s.objet_id
        WHERE s.stuff_id = ? AND s.account_id = ? AND s.visible = 1
        "#,
    )
    .bind(stuff_id)
    .bind(account_id)
    .fetch_optional(conn)
    .await?
    .ok_or_else(|| erreur("Objet introuvable (ou en vente sur le marché)"))
}

/// ManaStone d'un nom donné possédées (pile de base visible).
async fn possedees(
    conn: &mut SqliteConnection,
    account_id: i64,
    nom: &str,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        r#"
        SELECT COALESCE(SUM(s.quantity), 0)
        FROM stuff s
        JOIN objets_dispo o ON o.objet_id = s.objet_id
        WHERE s.account_id = ? AND o.nom = ? AND s.stack_key = 'base' AND s.visible = 1
        "#,
    )
    .bind(account_id)
    .bind(nom)
    .fetch_one(conn)
    .await
}

/// ManaStone possédées par rang (« G » -> 12), pour les 10 rangs.
pub async fn manastones_possedees(
    pool: &SqlitePool,
    account_id: i64,
) -> Result<BTreeMap<String, i64>, sqlx::Error> {
    let mut conn = pool.acquire().await?;
    let mut stock = BTreeMap::new();

    for rang in Rank::TOUS {
        stock.insert(
            rang.label().to_string(),
            possedees(&mut conn, account_id, &nom_manastone(rang)).await?,
        );
    }

    Ok(stock)
}

/// Ce que donnerait la montée de rareté de l'objet (rien n'est modifié).
async fn calculer(
    conn: &mut SqliteConnection,
    account_id: i64,
    stuff_id: i64,
) -> Result<(Ligne, ApercuRarete, Rarete, Rank), sqlx::Error> {
    let ligne = charger(&mut *conn, account_id, stuff_id).await?;

    let (Some(rarete), Some(rang)) = (
        ligne.rarete.as_deref().and_then(Rarete::depuis_label),
        ligne.rang.as_deref().and_then(Rank::depuis_label),
    ) else {
        return Err(erreur(format!("« {} » n'a ni rareté ni rang", ligne.nom)));
    };

    let apres = rarete_suivante(rarete).ok_or_else(|| {
        erreur(format!(
            "« {} » est déjà de rareté {} : c'est le maximum",
            ligne.nom,
            rarete.label()
        ))
    })?;

    let categorie = Categorie::depuis_label(&ligne.categorie)
        .ok_or_else(|| erreur("Catégorie d'objet inconnue"))?;

    let presentes: Vec<String> =
        sqlx::query_scalar("SELECT stat FROM equipment_stats WHERE equipment_id = ?")
            .bind(ligne.equipment_id)
            .fetch_all(&mut *conn)
            .await?;

    let deja: Vec<Stat> = presentes.iter().filter_map(|s| Stat::depuis_label(s)).collect();
    let bonus_presents = deja
        .iter()
        .filter(|stat| !categorie.stats_principales().contains(stat))
        .count();

    let a_ajouter = nb_stats_bonus(Some(apres))
        .saturating_sub(bonus_presents)
        .min(
            categorie
                .stats_bonus_possibles()
                .into_iter()
                .filter(|stat| !deja.contains(stat))
                .count(),
        );

    let manastone = nom_manastone(rang);

    let apercu = ApercuRarete {
        stuff_id,
        nom: ligne.nom.clone(),
        rang: rang.label().to_string(),
        rarete_avant: rarete.label().to_string(),
        rarete_apres: apres.label().to_string(),
        requises: cout_manastones(apres),
        possedees: possedees(&mut *conn, account_id, &manastone).await?,
        manastone,
        durabilite_max_apres: amelioration::durabilite_max(
            Some(apres),
            Some(rang),
            Materiau::depuis_label(&ligne.materiau),
            ligne.niveau,
            ligne.ameliorations_argent,
        )
        .max(ligne.durability_max),
        stats_bonus_ajoutees: a_ajouter,
    };

    Ok((ligne, apercu, apres, rang))
}

/// Coût et résultat de la montée de rareté, sans rien modifier.
pub async fn apercu(
    pool: &SqlitePool,
    account_id: i64,
    stuff_id: i64,
) -> Result<ApercuRarete, sqlx::Error> {
    let mut conn = pool.acquire().await?;

    Ok(calculer(&mut conn, account_id, stuff_id).await?.1)
}

// ============================================================
// MONTÉE DE RARETÉ
// ============================================================

/// Prend le verrou d'écriture AVANT toute lecture (évite
/// SQLITE_BUSY_SNAPSHOT) et vérifie que l'objet est au compte et visible.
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
              SELECT stuff_id FROM stuff WHERE stuff_id = ?1 AND account_id = ?2 AND visible = 1
          )
        "#,
    )
    .bind(stuff_id)
    .bind(account_id)
    .execute(&mut **tx)
    .await?;

    if resultat.rows_affected() == 0 {
        return Err(erreur("Objet introuvable (ou en vente sur le marché)"));
    }

    Ok(())
}

/// Augmente la rareté de l'objet d'un palier en consommant des ManaStone de
/// son rang.
pub async fn monter(
    pool: &SqlitePool,
    account_id: i64,
    stuff_id: i64,
) -> Result<ResultatRarete, sqlx::Error> {
    let mut tx = pool.begin().await?;

    verrouiller_tx(&mut tx, account_id, stuff_id).await?;

    let (ligne, apercu, apres, rang) = calculer(&mut tx, account_id, stuff_id).await?;

    if apercu.possedees < apercu.requises {
        return Err(erreur(format!(
            "Il faut {} × « {} » (vous en avez {})",
            apercu.requises, apercu.manastone, apercu.possedees
        )));
    }

    let objet_id: i64 = sqlx::query_scalar("SELECT objet_id FROM objets_dispo WHERE nom = ?")
        .bind(&apercu.manastone)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| erreur(format!("« {} » n'existe pas dans le catalogue", apercu.manastone)))?;

    Inventaire::retirer_tx(&mut tx, account_id, objet_id, apercu.requises as u64).await?;

    let categorie = Categorie::depuis_label(&ligne.categorie)
        .ok_or_else(|| erreur("Catégorie d'objet inconnue"))?;

    // Stats bonus manquantes pour la nouvelle rareté, au départ de la valeur
    // d'un objet neuf de cette rareté et de ce rang.
    let presentes: Vec<String> =
        sqlx::query_scalar("SELECT stat FROM equipment_stats WHERE equipment_id = ?")
            .bind(ligne.equipment_id)
            .fetch_all(&mut *tx)
            .await?;
    let deja: Vec<Stat> = presentes.iter().filter_map(|s| Stat::depuis_label(s)).collect();

    let nouvelles = tirer_stats_a_ajouter(categorie, &deja, apres);
    let valeur = stat_de_base(Some(apres), Some(rang));

    for stat in &nouvelles {
        sqlx::query("INSERT INTO equipment_stats (equipment_id, stat, valeur) VALUES (?, ?, ?)")
            .bind(ligne.equipment_id)
            .bind(stat.label())
            .bind(valeur)
            .execute(&mut *tx)
            .await?;
    }

    // La durabilité maximale ne diminue jamais ; la durabilité actuelle gagne
    // la même différence. `stats_base` (stats de départ du calcul du prix) ne
    // change pas : les stats ajoutées comptent comme des stats gagnées et
    // font monter le prix.
    let difference = apercu.durabilite_max_apres - ligne.durability_max;

    sqlx::query(
        r#"
        UPDATE equipment
        SET durability_max = ?1,
            durability = MIN(?1, durability + ?2)
        WHERE equipment_id = ?3
        "#,
    )
    .bind(apercu.durabilite_max_apres)
    .bind(difference)
    .bind(ligne.equipment_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE stuff SET rarete = ? WHERE stuff_id = ?")
        .bind(apres.label())
        .bind(stuff_id)
        .execute(&mut *tx)
        .await?;

    // Variante de marché de la nouvelle rareté.
    variantes::assurer_variante_pour_stuff_tx(&mut tx, stuff_id).await?;

    tx.commit().await?;

    Ok(ResultatRarete {
        apercu,
        stats_ajoutees: nouvelles.iter().map(|s| s.label().to_string()).collect(),
        objet: amelioration::etat(pool, account_id, stuff_id).await?,
    })
}

// ============================================================
// TESTS
// ============================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gameplay::tresor::ArtefactTire;
    use sqlx::sqlite::SqlitePoolOptions;

    #[test]
    fn la_rarete_monte_d_un_palier_jusqu_a_mythique() {
        assert_eq!(rarete_suivante(Rarete::Commun), Some(Rarete::PeuCommun));
        assert_eq!(rarete_suivante(Rarete::Epique), Some(Rarete::Legendaire));
        assert_eq!(rarete_suivante(Rarete::Legendaire), Some(Rarete::Mythique));
        assert_eq!(rarete_suivante(Rarete::Mythique), None);
    }

    #[test]
    fn chaque_rarete_superieure_coute_plus_de_manastones() {
        let couts: Vec<i64> = RARETES[1..].iter().map(|r| cout_manastones(*r)).collect();
        assert_eq!(couts, vec![5, 10, 15, 20, 25, 30]);
        assert!(couts.windows(2).all(|w| w[0] < w[1]));
        // Total pour monter de Commun à Mythique.
        assert_eq!(couts.iter().sum::<i64>(), 105);
    }

    #[test]
    fn la_manastone_est_celle_du_rang() {
        assert_eq!(nom_manastone(Rank::G), "ManaStone G");
        assert_eq!(nom_manastone(Rank::C), "ManaStone C");
        assert_eq!(nom_manastone(Rank::SSS), "ManaStone SSS");
    }

    #[test]
    fn la_montee_ajoute_les_stats_bonus_manquantes_sans_doublon() {
        let c = Categorie::ArmeContact;

        // Objet Commun : FOR seulement -> Peu commun : 1 stat bonus.
        let t = tirer_stats_a_ajouter(c, &[Stat::For], Rarete::PeuCommun);
        assert_eq!(t.len(), 1);
        assert!(!t.contains(&Stat::For));

        // Déjà 2 bonus, cible Rare (2) : rien à ajouter.
        let t = tirer_stats_a_ajouter(c, &[Stat::For, Stat::Dex, Stat::Con], Rarete::Rare);
        assert!(t.is_empty());

        // Jamais de doublon avec ce que l'objet a déjà.
        for _ in 0..50 {
            let deja = [Stat::For, Stat::Dex, Stat::Int];
            let t = tirer_stats_a_ajouter(c, &deja, Rarete::Mythique);
            assert_eq!(t.len(), 6 - 2); // 6 bonus visés, 2 déjà présents
            assert!(t.iter().all(|s| !deja.contains(s)));
        }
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

    async fn stones(pool: &SqlitePool, compte: i64, nom: &str, n: u64) {
        let mut inv = Inventaire::new(pool.clone(), compte).await.unwrap();
        inv.ajouter_objet(nom, n).await.unwrap();
    }

    #[tokio::test]
    async fn les_manastones_du_rang_font_monter_la_rarete_palier_par_palier() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, Rarete::Commun, Rank::E).await;

        // Il faut les ManaStone du RANG de l'objet : des ManaStone D ne servent à rien.
        stones(&pool, compte, "ManaStone D", 200).await;
        stones(&pool, compte, "ManaStone E", 4).await;

        let a = apercu(&pool, compte, epee).await.unwrap();
        assert_eq!((a.rarete_avant.as_str(), a.rarete_apres.as_str()), ("Commun", "Peu commun"));
        assert_eq!((a.manastone.as_str(), a.requises, a.possedees), ("ManaStone E", 5, 4));
        assert_eq!(a.durabilite_max_apres, 900 + 300);
        assert_eq!(a.stats_bonus_ajoutees, 1);

        let e = monter(&pool, compte, epee).await.unwrap_err().to_string();
        assert!(e.contains("5 × « ManaStone E »") && e.contains("4"), "{e}");
        assert_eq!(manastones_possedees(&pool, compte).await.unwrap()["E"], 4); // rien consommé

        // Palier par palier : 5, 10, 15, 20, 25, 30 ManaStone E.
        stones(&pool, compte, "ManaStone E", 101).await; // 105 au total
        let mut restantes = 105;
        let mut bonus_attendus = 0;

        for (rarete, cout) in [
            ("Peu commun", 5), ("Rare", 10), ("Super rare", 15),
            ("Épique", 20), ("Légendaire", 25), ("Mythique", 30),
        ] {
            let r = monter(&pool, compte, epee).await.unwrap();
            restantes -= cout;
            bonus_attendus += 1;

            assert_eq!(r.objet.rarete.as_deref(), Some(rarete));
            assert_eq!(r.apercu.requises, cout);
            assert_eq!(manastones_possedees(&pool, compte).await.unwrap()["E"], restantes);
            // Une stat bonus de plus à chaque palier (FOR + les bonus).
            assert_eq!(r.stats_ajoutees.len(), 1);
            assert_eq!(r.objet.stats.len(), 1 + bonus_attendus);
        }

        // Les ManaStone D n'ont pas été touchées ; Mythique est le maximum.
        assert_eq!(manastones_possedees(&pool, compte).await.unwrap()["D"], 200);
        let e = monter(&pool, compte, epee).await.unwrap_err().to_string();
        assert!(e.contains("maximum"), "{e}");
    }

    #[tokio::test]
    async fn la_montee_de_rarete_garde_le_niveau_les_stats_et_met_a_jour_durabilite_et_prix() {
        use crate::gameplay::market_manager::MarketManager;

        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, Rarete::Commun, Rank::E).await;

        // Niveau 2 : FOR 1 -> 2.
        for _ in 0..10 {
            amelioration::ameliorer_argent(&pool, compte, epee).await.unwrap();
        }
        stones(&pool, compte, "amélioration pour épée", 30).await;
        amelioration::monter_niveau(&pool, compte, epee).await.unwrap();
        let avant = amelioration::etat(&pool, compte, epee).await.unwrap();
        assert_eq!((avant.niveau, avant.stats["FOR"]), (2, 2));
        assert_eq!(avant.durabilite_max, 3600); // 900 x niveau 2 x (1 + 10 x 10 %)

        let prix = |pool: SqlitePool| async move {
            MarketManager::new(pool)
                .inventaire_vendable(compte)
                .await
                .unwrap()
                .into_iter()
                .find(|o| o.stuff_id == epee)
                .unwrap()
        };
        let avant_prix = prix(pool.clone()).await;

        stones(&pool, compte, "ManaStone E", 5).await;
        let r = monter(&pool, compte, epee).await.unwrap();

        // Même niveau, même FOR, mêmes enchantements ; durabilité de la rareté
        // (+300 de base, x niveau 2, x2 pour l'argent) ; une stat bonus de plus.
        assert_eq!((r.objet.niveau, r.objet.stats["FOR"]), (2, 2));
        assert_eq!(r.objet.durabilite_max, 1200 * 2 * 2);
        assert_eq!(r.objet.durabilite, 1200 * 2 * 2); // la durabilité gagne la différence
        assert_eq!(r.objet.stats.len(), 2);
        let bonus = &r.stats_ajoutees[0];
        assert_eq!(r.objet.stats[bonus], 1); // stat de base de Peu commun, rang E

        // La rareté de l'inventaire et de la variante de marché a changé.
        let apres_prix = prix(pool.clone()).await;
        assert_eq!(apres_prix.rarete.as_deref(), Some("Peu commun"));
        assert!(apres_prix.prix_conseille > avant_prix.prix_conseille);

        let variantes: i64 = sqlx::query_scalar(
            "SELECT COUNT(*) FROM variantes_marche WHERE rarete = 'Peu commun' AND rang = 'E'",
        )
        .fetch_one(&pool).await.unwrap();
        assert!(variantes >= 1);
    }

    #[tokio::test]
    async fn les_cas_invalides_sont_refuses_sans_rien_consommer() {
        let (pool, compte) = base_prete().await;
        let epee = donner(&pool, compte, Rarete::Commun, Rank::E).await;
        stones(&pool, compte, "ManaStone E", 50).await;

        // Objet inconnu ou d'un autre compte.
        assert!(monter(&pool, compte, 9999).await.is_err());
        assert!(monter(&pool, compte + 1, epee).await.is_err());

        // Objet en vente (masqué) : refusé.
        sqlx::query("UPDATE stuff SET visible = 0 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();
        assert!(monter(&pool, compte, epee).await.unwrap_err().to_string().contains("introuvable"));
        sqlx::query("UPDATE stuff SET visible = 1 WHERE stuff_id = ?")
            .bind(epee).execute(&pool).await.unwrap();

        // Rien n'a été consommé.
        assert_eq!(manastones_possedees(&pool, compte).await.unwrap()["E"], 50);
        assert_eq!(amelioration::etat(&pool, compte, epee).await.unwrap().rarete.as_deref(), Some("Commun"));
    }
}
