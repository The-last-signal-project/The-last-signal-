//! Interface JSON de la fusion d'objets et de la montée de rareté pour le
//! client (touche F).
//!
//! Le client envoie un paquet `FuseRequest` dont le corps est un JSON
//! `{"action": ..., ...}` ; le serveur répond par un paquet `FuseResponse`
//! `{"action": ..., "ok": bool, "message"?: ..., ...}`.
//!
//! | action           | paramètres      | réponse                                   |
//! |------------------|-----------------|-------------------------------------------|
//! | `list`           | -               | `objets` (armes et équipements) et        |
//! |                  |                 | `manastones` (stock par rang)             |
//! | `preview`        | `base`, `autre` | `apercu` : ce que donnerait la fusion     |
//! | `fuse`           | `base`, `autre` | `resultat` : aperçu et objet obtenu       |
//! | `rarity_preview` | `stuff_id`      | `apercu` : coût en ManaStone et résultat  |
//! | `rarity_up`      | `stuff_id`      | `resultat` et `manastones` restantes      |
//!
//! `base` est l'objet conservé, `autre` celui qui disparaît. Les réponses à
//! `preview` (`base`, `autre`) et `rarity_preview` (`stuff_id`) renvoient les
//! identifiants demandés. Le compte est toujours celui de la connexion.

use log::{debug, error};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::SqlitePool;

use crate::gameplay::{equipement, fusion, rarete};

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Requete {
    List,
    Preview { base: i64, autre: i64 },
    Fuse { base: i64, autre: i64 },
    RarityPreview { stuff_id: i64 },
    RarityUp { stuff_id: i64 },
}

/// Traite une requête et retourne le corps JSON de la réponse.
pub async fn traiter(pool: SqlitePool, account_id: i64, payload: &[u8]) -> Vec<u8> {
    let reponse = match serde_json::from_slice::<Requete>(payload) {
        Ok(requete) => executer(&pool, account_id, requete).await,
        Err(e) => {
            debug!("Requête de fusion invalide : {}", e);
            echec("inconnue", "Requête invalide")
        }
    };

    serde_json::to_vec(&reponse)
        .unwrap_or_else(|_| br#"{"ok":false,"message":"Erreur serveur"}"#.to_vec())
}

async fn executer(pool: &SqlitePool, account_id: i64, requete: Requete) -> Value {
    match requete {
        Requete::List => match equipement::etat(pool, account_id).await {
            Ok(etat) => json!({
                "action": "list",
                "ok": true,
                "objets": etat.objets,
                "manastones": rarete::manastones_possedees(pool, account_id).await.ok(),
            }),
            Err(e) => echec_sql("list", &e),
        },

        Requete::Preview { base, autre } => {
            match fusion::apercu(pool, account_id, base, autre).await {
                // `base` et `autre` sont renvoyés pour que le client ignore une
                // réponse périmée (sélection changée entre-temps).
                Ok(apercu) => json!({
                    "action": "preview",
                    "ok": true,
                    "base": base,
                    "autre": autre,
                    "apercu": apercu,
                }),
                Err(e) => echec_sql("preview", &e),
            }
        }

        Requete::Fuse { base, autre } => {
            match fusion::fusionner(pool, account_id, base, autre).await {
                Ok(resultat) => json!({
                    "action": "fuse",
                    "ok": true,
                    "message": format!(
                        "Fusion réussie : rang {} -> {}",
                        resultat.apercu.rang_avant, resultat.apercu.rang_apres
                    ),
                    "resultat": resultat,
                }),
                Err(e) => echec_sql("fuse", &e),
            }
        }

        Requete::RarityPreview { stuff_id } => match rarete::apercu(pool, account_id, stuff_id).await {
            Ok(apercu) => json!({
                "action": "rarity_preview",
                "ok": true,
                "stuff_id": stuff_id,
                "apercu": apercu,
            }),
            Err(e) => echec_sql("rarity_preview", &e),
        },

        Requete::RarityUp { stuff_id } => match rarete::monter(pool, account_id, stuff_id).await {
            Ok(resultat) => json!({
                "action": "rarity_up",
                "ok": true,
                "message": format!(
                    "Rareté {} -> {}",
                    resultat.apercu.rarete_avant, resultat.apercu.rarete_apres
                ),
                "resultat": resultat,
                "manastones": rarete::manastones_possedees(pool, account_id).await.ok(),
            }),
            Err(e) => echec_sql("rarity_up", &e),
        },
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
            error!("Fusion ({}) refusée par la base : {}", action, db.message());
            db.message().to_string()
        }
        autre => {
            error!("Fusion ({}) : {}", action, autre);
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
            serde_json::from_str::<Requete>(r#"{"action":"preview","base":1,"autre":2}"#).unwrap(),
            Requete::Preview { base: 1, autre: 2 }
        ));
        assert!(matches!(
            serde_json::from_str::<Requete>(r#"{"action":"fuse","base":1,"autre":2}"#).unwrap(),
            Requete::Fuse { base: 1, autre: 2 }
        ));
    }

    #[test]
    fn les_requetes_de_rarete_sont_reconnues() {
        assert!(matches!(
            serde_json::from_str::<Requete>(r#"{"action":"rarity_preview","stuff_id":5}"#).unwrap(),
            Requete::RarityPreview { stuff_id: 5 }
        ));
        assert!(matches!(
            serde_json::from_str::<Requete>(r#"{"action":"rarity_up","stuff_id":5}"#).unwrap(),
            Requete::RarityUp { stuff_id: 5 }
        ));
        assert!(serde_json::from_str::<Requete>(r#"{"action":"rarity_up"}"#).is_err());
    }

    #[test]
    fn une_requete_invalide_est_refusee() {
        assert!(serde_json::from_str::<Requete>(r#"{"action":"fuse","base":1}"#).is_err());
        assert!(serde_json::from_str::<Requete>(r#"{"action":"detruire"}"#).is_err());
    }
}
