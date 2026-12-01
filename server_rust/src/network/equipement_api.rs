//! Interface JSON de l'équipement des objets pour le client (touche E).
//!
//! Le client envoie un paquet `EquipRequest` dont le corps est un JSON
//! `{"action": ..., ...}` ; le serveur répond par un paquet `EquipResponse`
//! `{"action": ..., "ok": bool, "message"?: ..., ...}`.
//!
//! | action    | paramètres    | réponse                                        |
//! |-----------|---------------|------------------------------------------------|
//! | `list`    | -             | `etat` : `objets`, `emplacements`, `bonus`     |
//! | `equip`   | `stuff_id`    | `etat`                                         |
//! | `unequip` | `emplacement` | `etat`                                         |
//!
//! Le compte est toujours celui de la connexion.

use log::{debug, error};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::gameplay::equipement;

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Requete {
    List,
    Equip { stuff_id: i64 },
    Unequip { emplacement: String },
}

/// Traite une requête et retourne le corps JSON de la réponse.
pub async fn traiter(pool: SqlitePool, account_id: i64, payload: &[u8]) -> Vec<u8> {
    let reponse = match serde_json::from_slice::<Requete>(payload) {
        Ok(requete) => executer(&pool, account_id, requete).await,
        Err(e) => {
            debug!("Requête d'équipement invalide : {}", e);
            echec("inconnue", "Requête invalide")
        }
    };

    serde_json::to_vec(&reponse)
        .unwrap_or_else(|_| br#"{"ok":false,"message":"Erreur serveur"}"#.to_vec())
}

async fn executer(pool: &SqlitePool, account_id: i64, requete: Requete) -> Value {
    match requete {
        Requete::List => match equipement::etat(pool, account_id).await {
            Ok(etat) => json!({ "action": "list", "ok": true, "etat": etat }),
            Err(e) => echec_sql("list", &e),
        },

        Requete::Equip { stuff_id } => match equipement::equiper(pool, account_id, stuff_id).await {
            Ok(etat) => json!({
                "action": "equip",
                "ok": true,
                "message": "Objet équipé",
                "etat": etat,
            }),
            Err(e) => echec_sql("equip", &e),
        },

        Requete::Unequip { emplacement } => {
            match equipement::retirer(pool, account_id, &emplacement).await {
                Ok(etat) => json!({
                    "action": "unequip",
                    "ok": true,
                    "message": "Objet retiré",
                    "etat": etat,
                }),
                Err(e) => echec_sql("unequip", &e),
            }
        }
    }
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
            error!("Équipement ({}) refusé par la base : {}", action, db.message());
            db.message().to_string()
        }
        autre => {
            error!("Équipement ({}) : {}", action, autre);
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
            serde_json::from_str::<Requete>(r#"{"action":"equip","stuff_id":3}"#).unwrap(),
            Requete::Equip { stuff_id: 3 }
        ));
        assert!(matches!(
            serde_json::from_str::<Requete>(r#"{"action":"unequip","emplacement":"anneau"}"#).unwrap(),
            Requete::Unequip { .. }
        ));
    }

    #[test]
    fn une_requete_invalide_est_refusee() {
        assert!(serde_json::from_str::<Requete>(r#"{"action":"equip"}"#).is_err());
        assert!(serde_json::from_str::<Requete>(r#"{"action":"voler"}"#).is_err());
    }
}
