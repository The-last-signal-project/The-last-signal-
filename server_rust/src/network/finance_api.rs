//! Banque et mini Wall Street, sur les mêmes paquets que le marché.
//! Actions `bank_*` et `bourse_*` ; le compte est celui de la connexion.

use log::error;
use rand::RngExt;
use serde_json::{Value, json};
use sqlx::{Row, SqlitePool};

use crate::auth::session_manager::is_admin_role;
use crate::gameplay::bank_manager::BankManager;
use crate::gameplay::wallet_manager::WalletManager;

/// Le cours change une fois par période.
const PERIODE_COURS_SECS: i64 = 60;
/// Variation maximale par période, en pour cent.
const VARIATION_MAX: i64 = 5;
const COURS_MIN: i64 = 10;
const COURS_MAX: i64 = 10_000;
const QUANTITE_MAX: i64 = 1_000_000;

fn erreur(message: &str) -> sqlx::Error {
    sqlx::Error::Protocol(message.into())
}

/// `None` si l'action n'est pas une action de banque ou de bourse.
pub async fn traiter(pool: &SqlitePool, account_id: i64, payload: &[u8]) -> Option<Value> {
    let requete: Value = serde_json::from_slice(payload).ok()?;
    let action = requete["action"].as_str()?.to_string();
    if !action.starts_with("bank_") && !action.starts_with("bourse_") {
        return None;
    }

    Some(match executer(pool, account_id, &action, &requete).await {
        Ok(mut reponse) => {
            reponse["action"] = json!(action);
            reponse["ok"] = json!(true);
            reponse
        }
        Err(e) => {
            let message = match &e {
                sqlx::Error::Protocol(m) => m.clone(),
                autre => {
                    error!("Finance ({}) : {}", action, autre);
                    "Erreur serveur".to_string()
                }
            };
            json!({ "action": action, "ok": false, "message": message })
        }
    })
}

async fn executer(
    pool: &SqlitePool,
    account_id: i64,
    action: &str,
    requete: &Value,
) -> Result<Value, sqlx::Error> {
    let banque = BankManager::new(pool.clone());
    let entier = |cle: &str| {
        requete[cle]
            .as_i64()
            .filter(|v| *v > 0)
            .ok_or_else(|| erreur("Montant invalide"))
    };

    let message = match action {
        "bank_info" | "bourse_info" => String::new(),
        "bank_borrow" => {
            let role: Option<String> = sqlx::query_scalar(
                "SELECT r.role_name FROM accounts a JOIN roles r ON r.role_id = a.role_id \
                 WHERE a.account_id = ?",
            )
            .bind(account_id)
            .fetch_optional(pool)
            .await?;
            let admin = role.is_some_and(|r| is_admin_role(&r));
            let du = banque.emprunter(account_id, admin, entier("montant")?).await?;
            format!("Prêt accordé, à rembourser : {du}")
        }
        "bank_repay" => {
            let paye = banque.rembourser(account_id, entier("montant")?).await?;
            format!("{paye} remboursé(s)")
        }
        "bank_invest" => {
            let montant = entier("montant")?;
            banque.investir(account_id, montant).await?;
            format!("{montant} investi(s), +2 % par jour")
        }
        "bank_withdraw" => {
            let id = investissement_ouvert(pool, account_id)
                .await?
                .ok_or_else(|| erreur("Aucun investissement"))?;
            let (verse, _) = banque.retirer_investissement(account_id, id).await?;
            format!("{verse} retiré(s)")
        }
        "bourse_buy" | "bourse_sell" => {
            let titre = requete["titre"].as_str().ok_or_else(|| erreur("Titre invalide"))?;
            let quantite = entier("quantite")?;
            actualiser_cours(pool).await?;
            echanger(pool, account_id, titre, quantite, action == "bourse_buy").await?
        }
        _ => return Err(erreur("Action inconnue")),
    };

    let balance = WalletManager::new(pool.clone(), account_id).get_balance().await?;
    let mut reponse = if action.starts_with("bank_") {
        let investi = match investissement_ouvert(pool, account_id).await? {
            Some(id) => banque.valeur_investissement(id).await?.to_string(),
            None => "0".to_string(),
        };
        json!({ "dette": banque.dette_totale(account_id).await?.to_string(), "investi": investi })
    } else {
        actualiser_cours(pool).await?;
        json!({ "titres": cotations(pool, account_id).await? })
    };
    reponse["balance"] = json!(balance);
    reponse["message"] = json!(message);
    Ok(reponse)
}

async fn investissement_ouvert(pool: &SqlitePool, account_id: i64) -> Result<Option<i64>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM investments WHERE account_id = ? AND closed_at IS NULL")
        .bind(account_id)
        .fetch_optional(pool)
        .await
}

/// Applique les variations des périodes écoulées (au plus 100 d'un coup).
async fn actualiser_cours(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    // Écriture d'abord : verrou pris avant la lecture.
    sqlx::query("UPDATE actions_bourse SET cours = cours").execute(&mut *tx).await?;

    let lignes = sqlx::query(
        "SELECT titre, cours, (CAST(strftime('%s','now') AS INTEGER) - maj_at) / ? AS periodes \
         FROM actions_bourse",
    )
    .bind(PERIODE_COURS_SECS)
    .fetch_all(&mut *tx)
    .await?;

    for ligne in lignes {
        let periodes: i64 = ligne.get("periodes");
        if periodes <= 0 {
            continue;
        }
        let mut cours: i64 = ligne.get("cours");
        let mut ancien = cours;
        for _ in 0..periodes.min(100) {
            let pct = rand::rng().random_range(-VARIATION_MAX..=VARIATION_MAX);
            ancien = cours;
            cours = ((cours as f64 * (100 + pct) as f64 / 100.0).round() as i64)
                .clamp(COURS_MIN, COURS_MAX);
        }
        sqlx::query(
            "UPDATE actions_bourse SET cours = ?, ancien = ?, maj_at = maj_at + ? WHERE titre = ?",
        )
        .bind(cours)
        .bind(ancien)
        .bind(periodes * PERIODE_COURS_SECS)
        .bind(ligne.get::<String, _>("titre"))
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await
}

async fn echanger(
    pool: &SqlitePool,
    account_id: i64,
    titre: &str,
    quantite: i64,
    achat: bool,
) -> Result<String, sqlx::Error> {
    if quantite > QUANTITE_MAX {
        return Err(erreur("Quantité trop grande"));
    }
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE actions_bourse SET cours = cours WHERE titre = ?")
        .bind(titre)
        .execute(&mut *tx)
        .await?;
    let cours: i64 = sqlx::query_scalar("SELECT cours FROM actions_bourse WHERE titre = ?")
        .bind(titre)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| erreur("Titre inconnu"))?;
    let total = cours * quantite;

    if achat {
        WalletManager::debiter_tx(&mut tx, account_id, total).await?;
        sqlx::query(
            "INSERT INTO titres_detenus (account_id, titre, quantite) VALUES (?, ?, ?) \
             ON CONFLICT(account_id, titre) DO UPDATE SET quantite = quantite + excluded.quantite",
        )
        .bind(account_id)
        .bind(titre)
        .bind(quantite)
        .execute(&mut *tx)
        .await?;
    } else {
        let r = sqlx::query(
            "UPDATE titres_detenus SET quantite = quantite - ?1 \
             WHERE account_id = ?2 AND titre = ?3 AND quantite >= ?1",
        )
        .bind(quantite)
        .bind(account_id)
        .bind(titre)
        .execute(&mut *tx)
        .await?;
        if r.rows_affected() == 0 {
            return Err(erreur("Vous n'avez pas assez d'actions"));
        }
        WalletManager::crediter_tx(&mut tx, account_id, total).await?;
    }
    tx.commit().await?;
    let verbe = if achat { "achetée(s)" } else { "vendue(s)" };
    Ok(format!("{quantite} action(s) {titre} {verbe} pour {total}"))
}

async fn cotations(pool: &SqlitePool, account_id: i64) -> Result<Vec<Value>, sqlx::Error> {
    let lignes = sqlx::query(
        "SELECT a.titre, a.cours, a.ancien, COALESCE(t.quantite, 0) AS quantite \
         FROM actions_bourse a \
         LEFT JOIN titres_detenus t ON t.titre = a.titre AND t.account_id = ? \
         ORDER BY a.rowid",
    )
    .bind(account_id)
    .fetch_all(pool)
    .await?;
    Ok(lignes
        .iter()
        .map(|l| {
            json!({
                "titre": l.get::<String, _>("titre"),
                "cours": l.get::<i64, _>("cours"),
                "ancien": l.get::<i64, _>("ancien"),
                "quantite": l.get::<i64, _>("quantite"),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn appel(pool: &SqlitePool, corps: &str) -> Value {
        traiter(pool, 1, corps.as_bytes()).await.unwrap()
    }

    #[tokio::test]
    async fn banque_et_bourse() {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for sql in [
            "INSERT INTO users (user_id,email,password_hash) VALUES ('u1','a@b.c','x')",
            "INSERT INTO accounts (account_id,user_id,account_name,class_name,role_id) \
             VALUES (1,'u1','T','Mage',(SELECT role_id FROM roles LIMIT 1))",
            "INSERT OR IGNORE INTO wallets (account_id,balance) VALUES (1,0)",
        ] {
            sqlx::query(sql).execute(&pool).await.unwrap();
        }

        let r = appel(&pool, r#"{"action":"bank_borrow","montant":1000}"#).await;
        assert_eq!((r["ok"].as_bool(), r["balance"].as_i64()), (Some(true), Some(1000)), "{r}");
        assert_ne!(r["dette"], "0");

        let r = appel(&pool, r#"{"action":"bourse_buy","titre":"F corp","quantite":3}"#).await;
        assert_eq!(r["balance"].as_i64(), Some(700), "{r}");
        assert_eq!(r["titres"][0]["quantite"], 3);

        let r = appel(&pool, r#"{"action":"bourse_sell","titre":"F corp","quantite":4}"#).await;
        assert_eq!(r["ok"], false);
        let r = appel(&pool, r#"{"action":"bourse_sell","titre":"F corp","quantite":3}"#).await;
        assert_eq!(r["balance"].as_i64(), Some(1000), "{r}");

        let r = appel(&pool, r#"{"action":"bank_invest","montant":500}"#).await;
        assert_eq!(r["investi"], "500", "{r}");
        let r = appel(&pool, r#"{"action":"bank_withdraw"}"#).await;
        assert_eq!(r["balance"].as_i64(), Some(1000), "{r}");
        assert!(traiter(&pool, 1, br#"{"action":"search"}"#).await.is_none());
    }
}
