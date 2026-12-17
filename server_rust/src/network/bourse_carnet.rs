//! Carnet d'ordres entre joueurs. Un ordre limite croise d'abord les ordres
//! opposés des autres joueurs (meilleur prix d'abord, puis le plus ancien) au
//! prix de l'ordre en attente ; le reste attend dans le carnet.
//!
//! Achat : l'argent est mis de côté (prix limite x quantité), l'écart avec le
//! prix réel est rendu. Vente : les titres sont mis de côté. Les frais de
//! courtage ne sont payés que par celui qui croise le carnet (« taker »).

use serde_json::{Value, json};
use sqlx::{Row, SqlitePool};

use super::bourse::{Tx, ajouter_realise, cours_de, ecrire_position, erreur, frais, position, rembourser_dette, verifier_quantite};
use crate::gameplay::wallet_manager::WalletManager;

async fn crediter(tx: &mut Tx<'_>, compte: i64, montant: i64) -> Result<(), sqlx::Error> {
    if montant > 0 {
        WalletManager::crediter_tx(tx, compte, montant).await?;
    }
    Ok(())
}

/// Ajoute `quantite` titres achetés à `prix` à la position (prix moyen pondéré).
async fn recevoir_titres(tx: &mut Tx<'_>, compte: i64, titre: &str, quantite: i64, prix: f64) -> Result<(), sqlx::Error> {
    let (q, pru, marge) = position(tx, compte, titre).await?;
    let nouveau = (q as f64 * pru + quantite as f64 * prix) / (q + quantite) as f64;
    ecrire_position(tx, compte, titre, q + quantite, nouveau, marge).await
}

/// Le vendeur encaisse (la dette de levier est remboursée d'abord).
async fn encaisser_vente(tx: &mut Tx<'_>, compte: i64, quantite: i64, prix: i64, pru: f64) -> Result<(), sqlx::Error> {
    let reste = rembourser_dette(tx, compte, quantite * prix).await?;
    crediter(tx, compte, reste).await?;
    ajouter_realise(tx, compte, ((prix as f64 - pru) * quantite as f64).round() as i64).await
}

pub async fn agir(tx: &mut Tx<'_>, compte: i64, action: &str, requete: &Value) -> Result<String, sqlx::Error> {
    match action {
        "bourse_book_order" => placer(tx, compte, requete).await,
        "bourse_book_cancel" => {
            let id = requete["id"].as_i64().ok_or_else(|| erreur("Valeur invalide"))?;
            let o = sqlx::query("SELECT titre, sens, prix, quantite, prix_moyen FROM carnet_bourse WHERE id = ? AND account_id = ?")
                .bind(id)
                .bind(compte)
                .fetch_optional(&mut **tx)
                .await?
                .ok_or_else(|| erreur("Ordre introuvable"))?;
            rendre(tx, compte, &o).await?;
            sqlx::query("DELETE FROM carnet_bourse WHERE id = ?").bind(id).execute(&mut **tx).await?;
            Ok("Ordre retiré du carnet".to_string())
        }
        _ => Err(erreur("Action inconnue")),
    }
}

/// Rend à son propriétaire ce qui était mis de côté.
async fn rendre(tx: &mut Tx<'_>, compte: i64, o: &sqlx::sqlite::SqliteRow) -> Result<(), sqlx::Error> {
    let (prix, quantite): (i64, i64) = (o.get("prix"), o.get("quantite"));
    if o.get::<String, _>("sens") == "achat" {
        crediter(tx, compte, prix * quantite).await
    } else {
        let titre: String = o.get("titre");
        recevoir_titres(tx, compte, &titre, quantite, o.get("prix_moyen")).await
    }
}

async fn placer(tx: &mut Tx<'_>, compte: i64, requete: &Value) -> Result<String, sqlx::Error> {
    let titre = requete["titre"].as_str().ok_or_else(|| erreur("Titre invalide"))?.to_string();
    let sens = requete["sens"].as_str().unwrap_or("").to_string();
    let prix = requete["prix"].as_i64().filter(|v| *v > 0).ok_or_else(|| erreur("Prix invalide"))?;
    let mut restant = requete["quantite"].as_i64().unwrap_or(0);
    verifier_quantite(restant)?;
    let quantite_initiale = restant;
    let achat = match sens.as_str() {
        "achat" => true,
        "vente" => false,
        _ => return Err(erreur("Sens invalide")),
    };
    cours_de(tx, &titre).await?;

    let (q, pru, marge) = position(tx, compte, &titre).await?;
    if q < 0 {
        return Err(erreur("Position à découvert ouverte sur ce titre"));
    }
    if achat {
        WalletManager::debiter_tx(tx, compte, prix * restant).await?; // argent mis de côté
    } else {
        if q < restant {
            return Err(erreur("Vous n'avez pas assez d'actions"));
        }
        ecrire_position(tx, compte, &titre, q - restant, pru, marge).await?; // titres mis de côté
    }

    // Croisement avec les ordres des autres joueurs.
    let contreparties = if achat {
        sqlx::query("SELECT id, account_id, prix, quantite, prix_moyen FROM carnet_bourse \
                     WHERE titre = ? AND sens = 'vente' AND prix <= ? AND account_id <> ? ORDER BY prix ASC, id ASC")
    } else {
        sqlx::query("SELECT id, account_id, prix, quantite, prix_moyen FROM carnet_bourse \
                     WHERE titre = ? AND sens = 'achat' AND prix >= ? AND account_id <> ? ORDER BY prix DESC, id ASC")
    }
    .bind(&titre)
    .bind(prix)
    .bind(compte)
    .fetch_all(&mut **tx)
    .await?;

    let (mut execute, mut valeur) = (0_i64, 0_i64);
    for c in contreparties {
        if restant == 0 {
            break;
        }
        let (id, autre, prix_c, dispo): (i64, i64, i64, i64) =
            (c.get("id"), c.get("account_id"), c.get("prix"), c.get("quantite"));

        // Un acheteur passé à découvert entre-temps : son ordre est annulé.
        if !achat && position(tx, autre, &titre).await?.0 < 0 {
            crediter(tx, autre, prix_c * dispo).await?;
            sqlx::query("DELETE FROM carnet_bourse WHERE id = ?").bind(id).execute(&mut **tx).await?;
            continue;
        }

        let n = restant.min(dispo);
        if achat {
            // Je reçois les titres au prix du vendeur ; le vendeur encaisse.
            recevoir_titres(tx, compte, &titre, n, prix_c as f64).await?;
            encaisser_vente(tx, autre, n, prix_c, c.get("prix_moyen")).await?;
        } else {
            // L'acheteur reçoit mes titres (il avait déjà payé) ; j'encaisse.
            recevoir_titres(tx, autre, &titre, n, prix_c as f64).await?;
            encaisser_vente(tx, compte, n, prix_c, pru).await?;
        }
        execute += n;
        valeur += n * prix_c;
        restant -= n;
        if n == dispo {
            sqlx::query("DELETE FROM carnet_bourse WHERE id = ?").bind(id).execute(&mut **tx).await?;
        } else {
            sqlx::query("UPDATE carnet_bourse SET quantite = quantite - ? WHERE id = ?")
                .bind(n)
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
    }

    // Frais du « taker », et argent rendu s'il a acheté moins cher que sa limite.
    if execute > 0 {
        let frais = frais(valeur);
        if achat {
            let net = (prix * execute - valeur) - frais;
            if net >= 0 {
                crediter(tx, compte, net).await?;
            } else {
                WalletManager::debiter_tx(tx, compte, -net).await?;
            }
        } else {
            WalletManager::debiter_tx(tx, compte, frais).await.or_else(|_| Ok::<(), sqlx::Error>(()))?;
        }
        ajouter_realise(tx, compte, -frais).await?;
    }

    if restant > 0 {
        sqlx::query("INSERT INTO carnet_bourse (account_id, titre, sens, prix, quantite, prix_moyen) VALUES (?, ?, ?, ?, ?, ?)")
            .bind(compte)
            .bind(&titre)
            .bind(&sens)
            .bind(prix)
            .bind(restant)
            .bind(if achat { 0.0 } else { pru })
            .execute(&mut **tx)
            .await?;
    }

    Ok(match (execute, restant) {
        (0, _) => format!("Ordre au carnet : {restant} {titre} {sens} à {prix}"),
        (_, 0) => format!("{execute} {titre} échangée(s) avec d'autres joueurs (moyenne {:.1})", valeur as f64 / execute as f64),
        _ => format!("{execute}/{quantite_initiale} {titre} échangée(s), {restant} en attente au carnet"),
    })
}

/// Meilleurs prix agrégés par titre, et ordres du joueur.
pub async fn vue(pool: &SqlitePool, compte: i64) -> Result<(Value, Vec<Value>, i64), sqlx::Error> {
    let mut par_titre = serde_json::Map::new();
    let titres: Vec<String> = sqlx::query_scalar("SELECT titre FROM actions_bourse ORDER BY rowid").fetch_all(pool).await?;
    for t in titres {
        let achats = sqlx::query(
            "SELECT prix, SUM(quantite) AS q FROM carnet_bourse WHERE titre = ? AND sens = 'achat' \
             GROUP BY prix ORDER BY prix DESC LIMIT 5",
        )
        .bind(&t)
        .fetch_all(pool)
        .await?;
        let ventes = sqlx::query(
            "SELECT prix, SUM(quantite) AS q FROM carnet_bourse WHERE titre = ? AND sens = 'vente' \
             GROUP BY prix ORDER BY prix ASC LIMIT 5",
        )
        .bind(&t)
        .fetch_all(pool)
        .await?;
        let niveaux = |l: &[sqlx::sqlite::SqliteRow]| -> Vec<Value> {
            l.iter().map(|r| json!([r.get::<i64, _>("prix"), r.get::<i64, _>("q")])).collect()
        };
        par_titre.insert(t.clone(), json!({ "achats": niveaux(&achats), "ventes": niveaux(&ventes) }));
    }

    let mes_ordres = sqlx::query(
        "SELECT c.id, c.titre, c.sens, c.prix, c.quantite, a.cours FROM carnet_bourse c \
         JOIN actions_bourse a ON a.titre = c.titre WHERE c.account_id = ? ORDER BY c.id",
    )
    .bind(compte)
    .fetch_all(pool)
    .await?;
    // Valeur mise de côté : argent des achats, titres des ventes (au cours).
    let reserve: i64 = mes_ordres
        .iter()
        .map(|o| {
            let q: i64 = o.get("quantite");
            if o.get::<String, _>("sens") == "achat" { q * o.get::<i64, _>("prix") } else { q * o.get::<i64, _>("cours") }
        })
        .sum();
    let ordres = mes_ordres
        .iter()
        .map(|o| json!({
            "id": o.get::<i64, _>("id"), "titre": o.get::<String, _>("titre"),
            "sens": o.get::<String, _>("sens"), "prix": o.get::<i64, _>("prix"),
            "quantite": o.get::<i64, _>("quantite"),
        }))
        .collect();
    Ok((Value::Object(par_titre), ordres, reserve))
}
