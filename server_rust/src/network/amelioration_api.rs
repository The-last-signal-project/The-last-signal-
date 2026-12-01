//! Interface JSON de l'amélioration des armes et équipements.
//!
//! Le client envoie un paquet `UpgradeRequest` dont le corps est un JSON
//! `{"action": ..., ...}` ; le serveur répond par un paquet `UpgradeResponse`
//! `{"action": ..., "ok": bool, "message"?: ..., ...}`.
//!
//! | action   | paramètres | réponse                                        |
//! |----------|------------|------------------------------------------------|
//! | `list`   | -          | `items` (état de chaque objet), `balance`      |
//! | `money`  | `stuff_id` | `resultat` (stats gagnées, état), `balance`    |
//! | `level`  | `stuff_id` | `resultat` (stats gagnées, état), `balance`    |
//!
//! Le compte est toujours celui de la connexion.

use log::{debug, error};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::gameplay::amelioration;
use crate::gameplay::wallet_manager::WalletManager;

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Requete {
    List,
    Money { stuff_id: i64 },
    Level { stuff_id: i64 },
}

/// Traite une requête et retourne le corps JSON de la réponse.
pub async fn traiter(pool: SqlitePool, account_id: i64, payload: &[u8]) -> Vec<u8> {
    let reponse = match serde_json::from_slice::<Requete>(payload) {
        Ok(requete) => executer(pool, account_id, requete).await,
        Err(e) => {
            debug!("Requête d'amélioration invalide : {}", e);
            echec("inconnue", "Requête invalide")
        }
    };

    serde_json::to_vec(&reponse)
        .unwrap_or_else(|_| br#"{"ok":false,"message":"Erreur serveur"}"#.to_vec())
}

async fn executer(pool: SqlitePool, account_id: i64, requete: Requete) -> Value {
    match requete {
        Requete::List => match amelioration::lister(&pool, account_id).await {
            Ok(items) => json!({
                "action": "list",
                "ok": true,
                "items": items,
                "balance": solde(&pool, account_id).await,
            }),
            Err(e) => echec_sql("list", &e),
        },

        Requete::Money { stuff_id } => {
            match amelioration::ameliorer_argent(&pool, account_id, stuff_id).await {
                Ok(resultat) => json!({
                    "action": "money",
                    "ok": true,
                    "message": format!(
                        "Durabilité +{} ({} dépensés)",
                        resultat.durabilite_gagnee.unwrap_or(0),
                        resultat.cout.unwrap_or(0)
                    ),
                    "resultat": resultat,
                    "balance": solde(&pool, account_id).await,
                }),
                Err(e) => echec_sql("money", &e),
            }
        }

        Requete::Level { stuff_id } => {
            match amelioration::monter_niveau(&pool, account_id, stuff_id).await {
                Ok(resultat) => json!({
                    "action": "level",
                    "ok": true,
                    "message": format!("Niveau {} atteint", resultat.niveau),
                    "resultat": resultat,
                    "balance": solde(&pool, account_id).await,
                }),
                Err(e) => echec_sql("level", &e),
            }
        }
    }
}

async fn solde(pool: &SqlitePool, account_id: i64) -> Option<i64> {
    WalletManager::new(pool.clone(), account_id)
        .get_balance()
        .await
        .ok()
}

fn echec(action: &str, message: &str) -> Value {
    json!({ "action": action, "ok": false, "message": message })
}

/// Les erreurs métier et les refus des triggers sont lisibles par le joueur,
/// le reste reste interne.
fn echec_sql(action: &str, e: &sqlx::Error) -> Value {
    let message = match e {
        sqlx::Error::Protocol(message) => message.clone(),
        sqlx::Error::Database(db) => {
            error!("Amélioration ({}) refusée par la base : {}", action, db.message());
            db.message().to_string()
        }
        autre => {
            error!("Amélioration ({}) : {}", action, autre);
            "Erreur serveur".to_string()
        }
    };

    echec(action, &message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn les_requetes_sont_reconnues() {
        assert!(matches!(
            serde_json::from_str::<Requete>(r#"{"action":"list"}"#).unwrap(),
            Requete::List
        ));
        assert!(matches!(
            serde_json::from_str::<Requete>(r#"{"action":"money","stuff_id":4}"#).unwrap(),
            Requete::Money { stuff_id: 4 }
        ));
        assert!(matches!(
            serde_json::from_str::<Requete>(r#"{"action":"level","stuff_id":4}"#).unwrap(),
            Requete::Level { stuff_id: 4 }
        ));
    }

    #[test]
    fn une_action_inconnue_est_refusee() {
        assert!(serde_json::from_str::<Requete>(r#"{"action":"hack"}"#).is_err());
        assert!(serde_json::from_str::<Requete>(r#"{"action":"money"}"#).is_err());
        assert!(serde_json::from_str::<Requete>("pas du json").is_err());
    }
}
