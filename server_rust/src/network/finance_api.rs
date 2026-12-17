//! Banque et mini Wall Street, sur les mêmes paquets que le marché.
//! Actions `bank_*` et `bourse_*` ; le compte est celui de la connexion.

use log::error;
use serde_json::{Value, json};
use sqlx::{Row, SqlitePool};

use crate::auth::session_manager::is_admin_role;
use crate::gameplay::bank_manager::BankManager;
use crate::gameplay::wallet_manager::WalletManager;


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
        "bank_info" => String::new(),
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
        a if a.starts_with("bourse_") => {
            crate::network::bourse::actualiser(pool).await?;
            crate::network::bourse::agir(pool, account_id, a, requete).await?
        }
        _ => return Err(erreur("Action inconnue")),
    };

    let balance = WalletManager::new(pool.clone(), account_id).get_balance().await?;
    let mut reponse = if action.starts_with("bank_") {
        let investi = match investissement_ouvert(pool, account_id).await? {
            Some(id) => banque.valeur_investissement(id).await?.to_string(),
            None => "0".to_string(),
        };
        // Prêts et investissement déjà existants du compte (y compris ceux créés
        // ailleurs, par exemple par le débordement du portefeuille).
        let prets: Vec<Value> = sqlx::query(
            "SELECT id, principal, rate_percent, amount_due FROM loans WHERE account_id = ? ORDER BY id",
        )
        .bind(account_id)
        .fetch_all(pool)
        .await?
        .iter()
        .map(|l| json!({
            "id": l.get::<i64, _>("id"),
            "emprunte": l.get::<i64, _>("principal"),
            "taux": l.get::<i64, _>("rate_percent"),
            "reste": l.get::<String, _>("amount_due"),
        }))
        .collect();
        let placement = sqlx::query(
            "SELECT principal, created_at FROM investments WHERE account_id = ? AND closed_at IS NULL",
        )
        .bind(account_id)
        .fetch_optional(pool)
        .await?
        .map(|l| json!({
            "capital": l.get::<String, _>("principal"),
            "depuis": l.get::<i64, _>("created_at"),
        }));
        json!({
            "dette": banque.dette_totale(account_id).await?.to_string(),
            "investi": investi,
            "prets": prets,
            "placement": placement,
        })
    } else {
        crate::network::bourse::actualiser(pool).await?;
        crate::network::bourse::vue(pool, account_id).await?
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

        // Un investissement existant avant toute action (débordement, etc.).
        sqlx::query("INSERT INTO investments (account_id, principal) VALUES (1, '777')")
            .execute(&pool).await.unwrap();
        let r = appel(&pool, r#"{"action":"bank_info"}"#).await;
        assert_eq!(r["investi"], "777", "{r}");
        assert_eq!(r["placement"]["capital"], "777");
        let r = appel(&pool, r#"{"action":"bank_withdraw"}"#).await;
        assert_eq!(r["balance"].as_i64(), Some(777), "{r}");
        sqlx::query("UPDATE wallets SET balance = 0 WHERE account_id = 1").execute(&pool).await.unwrap();

        let r = appel(&pool, r#"{"action":"bank_borrow","montant":1000}"#).await;
        assert_eq!((r["ok"].as_bool(), r["balance"].as_i64()), (Some(true), Some(1000)), "{r}");
        assert_ne!(r["dette"], "0");
        assert_eq!(r["prets"][0]["emprunte"], 1000);

        let r = appel(&pool, r#"{"action":"bourse_buy","titre":"F corp","quantite":3}"#).await;
        assert_eq!(r["balance"].as_i64(), Some(699), "{r}");
        assert_eq!(r["titres"][0]["quantite"], 3);
        assert_eq!(r["titres"][0]["historique"].as_array().unwrap().len(), 1);

        let r = appel(&pool, r#"{"action":"bourse_sell","titre":"F corp","quantite":4}"#).await;
        assert_eq!(r["ok"], false);
        let r = appel(&pool, r#"{"action":"bourse_sell","titre":"F corp","quantite":3}"#).await;
        assert_eq!(r["balance"].as_i64(), Some(998), "{r}");

        let r = appel(&pool, r#"{"action":"bank_invest","montant":500}"#).await;
        assert_eq!(r["investi"], "500", "{r}");
        let r = appel(&pool, r#"{"action":"bank_withdraw"}"#).await;
        assert_eq!(r["balance"].as_i64(), Some(998), "{r}");
        assert!(traiter(&pool, 1, br#"{"action":"search"}"#).await.is_none());
    }
}
