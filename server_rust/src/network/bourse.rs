//! Mini Wall Street : ordres au marché, vente à découvert, ordres limite et
//! stop, historique des cours, gains réalisés et latents.
//!
//! Règles :
//! * le cours bouge toutes les `PERIODE_SECS` secondes (tendance commune à tous
//!   les titres + bruit propre à chacun, plus fort pour M corp que pour F corp) ;
//! * achat : le prix est débité ; vente : il est crédité ;
//! * vente à découvert : une marge égale à 100 % de la valeur est bloquée ; au
//!   rachat, la marge est rendue +/- le gain. Si le cours double, la position
//!   est liquidée (la marge est perdue) ;
//! * ordre limite : achat si cours <= prix, vente si cours >= prix ;
//!   ordre stop : achat si cours >= prix, vente si cours <= prix. Exécuté au
//!   cours du moment ; supprimé si l'argent ou les titres manquent.

use rand::RngExt;
use serde_json::{Value, json};
use sqlx::{Row, SqlitePool};

use crate::gameplay::wallet_manager::WalletManager;

pub(crate) type Tx<'a> = sqlx::Transaction<'a, sqlx::Sqlite>;

pub(crate) const PERIODE_SECS: i64 = 15;
/// Intérêt de la dette de levier : 0,01 % par période.
const INTERET_LEVIER: f64 = 1.0001;
/// Liquidation si la dette dépasse 80 % de la valeur des titres (levier max x3).
const SEUIL_APPEL_DE_MARGE: i64 = 8;
/// Dividendes versés toutes les 10 minutes.
pub(crate) const INTERVALLE_DIVIDENDE_SECS: i64 = 600;
const RATTRAPAGE_MAX: i64 = 20;
const COURS_MIN: i64 = 5;
const COURS_MAX: i64 = 10_000;
const QUANTITE_MAX: i64 = 1_000_000;
const ORDRES_MAX: i64 = 20;
const HISTORIQUE_GARDE: i64 = 200;
const HISTORIQUE_ENVOYE: i64 = 60;

pub(crate) fn erreur(message: &str) -> sqlx::Error {
    sqlx::Error::Protocol(message.into())
}

// ----------------------------------------------------------------- cours

/// Applique les périodes écoulées, puis liquide et déclenche les ordres.
pub async fn actualiser(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    // Écriture d'abord : verrou pris avant la lecture.
    sqlx::query("UPDATE actions_bourse SET cours = cours").execute(&mut *tx).await?;

    let lignes = sqlx::query("SELECT titre, cours, volatilite, maj_at FROM actions_bourse ORDER BY rowid")
        .fetch_all(&mut *tx)
        .await?;
    let maintenant: i64 = sqlx::query_scalar("SELECT CAST(strftime('%s','now') AS INTEGER)")
        .fetch_one(&mut *tx)
        .await?;
    let periodes = lignes
        .first()
        .map_or(0, |l| (maintenant - l.get::<i64, _>("maj_at")) / PERIODE_SECS);

    if periodes > 0 {
        let mut titres: Vec<(String, i64, i64, i64)> = lignes
            .iter()
            .map(|l| {
                let cours: i64 = l.get("cours");
                (l.get("titre"), cours, cours, l.get("volatilite"))
            })
            .collect();

        // Tirages faits avant tout `await` (le générateur n'est pas Send).
        let tirages: Vec<(f64, Vec<f64>)> = {
            let mut rng = rand::rng();
            (0..periodes.min(RATTRAPAGE_MAX))
                .map(|_| {
                    let marche = rng.random_range(-1.0..1.0) * 0.02; // tendance commune
                    let bruits = titres
                        .iter()
                        .map(|_| (0..3).map(|_| rng.random_range(-1.0..1.0)).sum::<f64>() / 3.0)
                        .collect();
                    (marche, bruits)
                })
                .collect()
        };

        for (marche, bruits) in tirages {
            for (t, bruit) in titres.iter_mut().zip(bruits) {
                let variation = marche + bruit * (t.3 as f64) * 1.5 / 100.0;
                t.2 = t.1;
                t.1 = ((t.1 as f64 * (1.0 + variation)).round() as i64).clamp(COURS_MIN, COURS_MAX);
                sqlx::query("INSERT INTO bourse_historique (titre, cours) VALUES (?, ?)")
                    .bind(&t.0)
                    .bind(t.1)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        for (titre, cours, ancien, _) in &titres {
            sqlx::query("UPDATE actions_bourse SET cours = ?, ancien = ?, maj_at = maj_at + ? WHERE titre = ?")
                .bind(cours)
                .bind(ancien)
                .bind(periodes * PERIODE_SECS)
                .bind(titre)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "DELETE FROM bourse_historique WHERE titre = ?1 AND id <= \
                 (SELECT MAX(id) FROM bourse_historique WHERE titre = ?1) - ?2",
            )
            .bind(titre)
            .bind(HISTORIQUE_GARDE)
            .execute(&mut *tx)
            .await?;
        }
    }

    if periodes > 0 {
        let dettes = sqlx::query("SELECT account_id, dette FROM marge_bourse WHERE dette > 0")
            .fetch_all(&mut *tx)
            .await?;
        for d in dettes {
            let nouvelle = (d.get::<i64, _>("dette") as f64 * INTERET_LEVIER.powi(periodes as i32)).ceil() as i64;
            sqlx::query("UPDATE marge_bourse SET dette = ? WHERE account_id = ?")
                .bind(nouvelle)
                .bind(d.get::<i64, _>("account_id"))
                .execute(&mut *tx)
                .await?;
        }
    }

    declencher_dans(&mut tx).await?;
    tx.commit().await
}

/// Liquidations et ordres, au cours actuel (utilisé aussi par les tests).
pub async fn declencher(pool: &SqlitePool) -> Result<(), sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE actions_bourse SET cours = cours").execute(&mut *tx).await?;
    declencher_dans(&mut tx).await?;
    tx.commit().await
}

async fn declencher_dans(tx: &mut Tx<'_>) -> Result<(), sqlx::Error> {
    // Découverts dont la perte atteint la marge : liquidés.
    let a_liquider = sqlx::query(
        "SELECT p.account_id, p.titre, p.quantite, p.prix_moyen, p.marge, a.cours \
         FROM positions_bourse p JOIN actions_bourse a ON a.titre = p.titre \
         WHERE p.quantite < 0 AND a.cours >= 2 * p.prix_moyen",
    )
    .fetch_all(&mut **tx)
    .await?;
    for l in a_liquider {
        let compte: i64 = l.get("account_id");
        let marge: i64 = l.get("marge");
        sqlx::query("DELETE FROM positions_bourse WHERE account_id = ? AND titre = ?")
            .bind(compte)
            .bind(l.get::<String, _>("titre"))
            .execute(&mut **tx)
            .await?;
        ajouter_realise(tx, compte, -marge).await?;
    }

    // Appel de marge : dette de levier trop forte par rapport aux titres.
    let endettes = sqlx::query("SELECT account_id, dette FROM marge_bourse WHERE dette > 0")
        .fetch_all(&mut **tx)
        .await?;
    for e in endettes {
        let compte: i64 = e.get("account_id");
        let dette: i64 = e.get("dette");
        if dette * 10 <= valeur_longs(tx, compte).await? * SEUIL_APPEL_DE_MARGE {
            continue;
        }
        let longs = sqlx::query(
            "SELECT p.quantite, p.prix_moyen, a.cours FROM positions_bourse p \
             JOIN actions_bourse a ON a.titre = p.titre WHERE p.account_id = ? AND p.quantite > 0",
        )
        .bind(compte)
        .fetch_all(&mut **tx)
        .await?;
        let (mut produit, mut gains) = (0_i64, 0_i64);
        for l in &longs {
            let (q, cours): (i64, i64) = (l.get("quantite"), l.get("cours"));
            produit += q * cours;
            gains += (q as f64 * (cours as f64 - l.get::<f64, _>("prix_moyen"))).round() as i64;
        }
        sqlx::query("DELETE FROM positions_bourse WHERE account_id = ? AND quantite > 0")
            .bind(compte)
            .execute(&mut **tx)
            .await?;
        let reste = produit - dette;
        if reste > 0 {
            WalletManager::crediter_tx(tx, compte, reste).await?;
        }
        // Ce que la dette dépasse du produit est absorbé par le courtier.
        ajouter_realise(tx, compte, gains + (-reste).max(0)).await?;
        ecrire_dette(tx, compte, 0).await?;
    }

    // Dividendes : versés aux détenteurs, payés par les vendeurs à découvert.
    let dividendes = sqlx::query(
        "SELECT titre, cours, dividende_bp FROM actions_bourse WHERE dividende_bp > 0 \
         AND CAST(strftime('%s','now') AS INTEGER) - div_at >= ?",
    )
    .bind(INTERVALLE_DIVIDENDE_SECS)
    .fetch_all(&mut **tx)
    .await?;
    for d in dividendes {
        let titre: String = d.get("titre");
        let par_action = (d.get::<i64, _>("cours") * d.get::<i64, _>("dividende_bp") / 10_000).max(1);
        let detenteurs = sqlx::query("SELECT account_id, quantite, marge FROM positions_bourse WHERE titre = ?")
            .bind(&titre)
            .fetch_all(&mut **tx)
            .await?;
        for h in detenteurs {
            let (compte, q, marge): (i64, i64, i64) = (h.get("account_id"), h.get("quantite"), h.get("marge"));
            if q > 0 {
                WalletManager::crediter_tx(tx, compte, q * par_action).await?;
                ajouter_realise(tx, compte, q * par_action).await?;
            } else {
                let paye = (-q * par_action).min(marge);
                sqlx::query("UPDATE positions_bourse SET marge = marge - ? WHERE account_id = ? AND titre = ?")
                    .bind(paye)
                    .bind(compte)
                    .bind(&titre)
                    .execute(&mut **tx)
                    .await?;
                ajouter_realise(tx, compte, -paye).await?;
            }
        }
        sqlx::query("UPDATE actions_bourse SET div_at = CAST(strftime('%s','now') AS INTEGER) WHERE titre = ?")
            .bind(&titre)
            .execute(&mut **tx)
            .await?;
    }

    crate::network::bourse_options::expirer(tx).await?;

    // Ordres limite / stop.
    let ordres = sqlx::query(
        "SELECT o.id, o.account_id, o.titre, o.sens, o.genre, o.prix, o.quantite, a.cours \
         FROM ordres_bourse o JOIN actions_bourse a ON a.titre = o.titre ORDER BY o.id",
    )
    .fetch_all(&mut **tx)
    .await?;
    for o in ordres {
        let (sens, genre): (String, String) = (o.get("sens"), o.get("genre"));
        let (prix, cours): (i64, i64) = (o.get("prix"), o.get("cours"));
        let declenche = match (sens.as_str(), genre.as_str()) {
            ("achat", "limite") | ("vente", "stop") => cours <= prix,
            _ => cours >= prix,
        };
        if !declenche {
            continue;
        }
        let compte: i64 = o.get("account_id");
        let titre: String = o.get("titre");
        let quantite: i64 = o.get("quantite");
        // Échec (argent ou titres manquants) : l'ordre est simplement supprimé.
        let _ = if sens == "achat" {
            let (q, _, _) = position(tx, compte, &titre).await?;
            if q < 0 {
                // Stop d'achat ou limite d'achat sur un découvert : rachat.
                racheter(tx, compte, &titre, quantite.min(-q)).await
            } else {
                acheter(tx, compte, &titre, quantite, 1).await
            }
        } else {
            vendre(tx, compte, &titre, quantite).await
        };
        sqlx::query("DELETE FROM ordres_bourse WHERE id = ?")
            .bind(o.get::<i64, _>("id"))
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

// ------------------------------------------------------------- positions

/// Frais de courtage : 0,1 % du montant, 1 au minimum.
pub(crate) fn frais(montant: i64) -> i64 {
    (montant / 1000).max(1)
}

async fn dette_levier(tx: &mut Tx<'_>, compte: i64) -> Result<i64, sqlx::Error> {
    Ok(sqlx::query_scalar("SELECT dette FROM marge_bourse WHERE account_id = ?")
        .bind(compte)
        .fetch_optional(&mut **tx)
        .await?
        .unwrap_or(0))
}

async fn ecrire_dette(tx: &mut Tx<'_>, compte: i64, dette: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO marge_bourse (account_id, dette) VALUES (?1, ?2) \
         ON CONFLICT(account_id) DO UPDATE SET dette = ?2",
    )
    .bind(compte)
    .bind(dette)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Rembourse la dette de levier avec `montant` ; retourne ce qui reste.
pub(crate) async fn rembourser_dette(tx: &mut Tx<'_>, compte: i64, montant: i64) -> Result<i64, sqlx::Error> {
    let dette = dette_levier(tx, compte).await?;
    let paye = dette.min(montant);
    if paye > 0 {
        ecrire_dette(tx, compte, dette - paye).await?;
    }
    Ok(montant - paye)
}

async fn valeur_longs(tx: &mut Tx<'_>, compte: i64) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COALESCE(SUM(p.quantite * a.cours), 0) FROM positions_bourse p \
         JOIN actions_bourse a ON a.titre = p.titre WHERE p.account_id = ? AND p.quantite > 0",
    )
    .bind(compte)
    .fetch_one(&mut **tx)
    .await
}

pub(crate) async fn cours_de(tx: &mut Tx<'_>, titre: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT cours FROM actions_bourse WHERE titre = ?")
        .bind(titre)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or_else(|| erreur("Titre inconnu"))
}

/// (quantité, prix moyen, marge) ; (0, 0, 0) sans position.
pub(crate) async fn position(tx: &mut Tx<'_>, compte: i64, titre: &str) -> Result<(i64, f64, i64), sqlx::Error> {
    let l = sqlx::query("SELECT quantite, prix_moyen, marge FROM positions_bourse WHERE account_id = ? AND titre = ?")
        .bind(compte)
        .bind(titre)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(l.map_or((0, 0.0, 0), |l| (l.get("quantite"), l.get("prix_moyen"), l.get("marge"))))
}

pub(crate) async fn ecrire_position(
    tx: &mut Tx<'_>, compte: i64, titre: &str, quantite: i64, prix_moyen: f64, marge: i64,
) -> Result<(), sqlx::Error> {
    if quantite == 0 {
        sqlx::query("DELETE FROM positions_bourse WHERE account_id = ? AND titre = ?")
            .bind(compte)
            .bind(titre)
            .execute(&mut **tx)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO positions_bourse (account_id, titre, quantite, prix_moyen, marge) \
             VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT(account_id, titre) DO UPDATE SET \
             quantite = ?3, prix_moyen = ?4, marge = ?5",
        )
        .bind(compte)
        .bind(titre)
        .bind(quantite)
        .bind(prix_moyen)
        .bind(marge)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

pub(crate) async fn ajouter_realise(tx: &mut Tx<'_>, compte: i64, delta: i64) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO bourse_resultats (account_id, realise) VALUES (?1, ?2) \
         ON CONFLICT(account_id) DO UPDATE SET realise = realise + ?2",
    )
    .bind(compte)
    .bind(delta)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(crate) fn verifier_quantite(quantite: i64) -> Result<(), sqlx::Error> {
    if quantite <= 0 || quantite > QUANTITE_MAX {
        return Err(erreur("Quantité invalide"));
    }
    Ok(())
}

pub(crate) async fn acheter(tx: &mut Tx<'_>, compte: i64, titre: &str, quantite: i64, levier: i64) -> Result<String, sqlx::Error> {
    verifier_quantite(quantite)?;
    if !(1..=3).contains(&levier) {
        return Err(erreur("Levier : x1, x2 ou x3"));
    }
    let cours = cours_de(tx, titre).await?;
    let (q, pru, marge) = position(tx, compte, titre).await?;
    if q < 0 {
        return Err(erreur("Position à découvert ouverte : utilisez « Racheter »"));
    }
    let total = cours * quantite;
    let propre = (total + levier - 1) / levier;
    let emprunt = total - propre;
    let frais = frais(total);
    if emprunt > 0 {
        let dette = dette_levier(tx, compte).await? + emprunt;
        let valeur = valeur_longs(tx, compte).await? + total;
        if dette * 3 > valeur * 2 {
            return Err(erreur("Levier maximal dépassé (x3)"));
        }
        ecrire_dette(tx, compte, dette).await?;
    }
    WalletManager::debiter_tx(tx, compte, propre + frais).await?;
    let nouveau = (q as f64 * pru + total as f64) / (q + quantite) as f64;
    ecrire_position(tx, compte, titre, q + quantite, nouveau, marge).await?;
    ajouter_realise(tx, compte, -frais).await?;
    let levier_txt = if emprunt > 0 { format!(", levier x{levier}, emprunt {emprunt}") } else { String::new() };
    Ok(format!("{quantite} {titre} achetée(s) à {cours} (frais {frais}{levier_txt})"))
}

pub(crate) async fn vendre(tx: &mut Tx<'_>, compte: i64, titre: &str, quantite: i64) -> Result<String, sqlx::Error> {
    verifier_quantite(quantite)?;
    let cours = cours_de(tx, titre).await?;
    let (q, pru, marge) = position(tx, compte, titre).await?;
    if q < quantite {
        return Err(erreur("Vous n'avez pas assez d'actions"));
    }
    ecrire_position(tx, compte, titre, q - quantite, pru, marge).await?;
    let produit = cours * quantite;
    let frais = frais(produit).min(produit - 1);
    // La dette de levier est remboursée avant de verser le reste.
    let reste = rembourser_dette(tx, compte, produit - frais).await?;
    if reste > 0 {
        WalletManager::crediter_tx(tx, compte, reste).await?;
    }
    let gain = ((cours as f64 - pru) * quantite as f64).round() as i64 - frais;
    ajouter_realise(tx, compte, gain).await?;
    Ok(format!("{quantite} {titre} vendue(s) à {cours} (frais {frais}, {gain:+})"))
}

async fn vendre_decouvert(tx: &mut Tx<'_>, compte: i64, titre: &str, quantite: i64) -> Result<String, sqlx::Error> {
    verifier_quantite(quantite)?;
    let cours = cours_de(tx, titre).await?;
    let (q, pru, marge) = position(tx, compte, titre).await?;
    if q > 0 {
        return Err(erreur("Vous détenez ces actions : vendez-les d'abord"));
    }
    let en_attente: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM carnet_bourse WHERE account_id = ? AND titre = ?")
        .bind(compte)
        .bind(titre)
        .fetch_one(&mut **tx)
        .await?;
    if en_attente > 0 {
        return Err(erreur("Retirez d'abord vos ordres du carnet sur ce titre"));
    }
    let depot = cours * quantite;
    let frais = frais(depot);
    WalletManager::debiter_tx(tx, compte, depot + frais).await?; // marge bloquée + frais
    ajouter_realise(tx, compte, -frais).await?;
    let total = -q + quantite;
    let nouveau = (-q as f64 * pru + depot as f64) / total as f64;
    ecrire_position(tx, compte, titre, -total, nouveau, marge + depot).await?;
    Ok(format!("{quantite} {titre} vendue(s) à découvert à {cours} (marge {depot}, frais {frais})"))
}

pub(crate) async fn racheter(tx: &mut Tx<'_>, compte: i64, titre: &str, quantite: i64) -> Result<String, sqlx::Error> {
    verifier_quantite(quantite)?;
    let cours = cours_de(tx, titre).await?;
    let (q, pru, marge) = position(tx, compte, titre).await?;
    if q >= 0 || -q < quantite {
        return Err(erreur("Pas assez d'actions vendues à découvert"));
    }
    let marge_part = (marge as f64 * quantite as f64 / -q as f64).round() as i64;
    let pnl = ((pru - cours as f64) * quantite as f64).round() as i64;
    let pnl = pnl.max(-marge_part);
    let brut = (marge_part + pnl).max(0);
    let frais = frais(cours * quantite).min(brut);
    ecrire_position(tx, compte, titre, q + quantite, pru, marge - marge_part).await?;
    if brut - frais > 0 {
        WalletManager::crediter_tx(tx, compte, brut - frais).await?;
    }
    ajouter_realise(tx, compte, pnl - frais).await?;
    Ok(format!("{quantite} {titre} rachetée(s) à {cours} (frais {frais}, {:+})", pnl - frais))
}

// --------------------------------------------------------------- requêtes

/// Exécute une action `bourse_*` ; retourne le message pour le joueur.
pub async fn agir(pool: &SqlitePool, compte: i64, action: &str, requete: &Value) -> Result<String, sqlx::Error> {
    if action == "bourse_info" {
        return Ok(String::new());
    }
    let entier = |cle: &str| requete[cle].as_i64().filter(|v| *v > 0).ok_or_else(|| erreur("Valeur invalide"));
    let texte = |cle: &str| requete[cle].as_str().map(str::to_string).ok_or_else(|| erreur("Valeur invalide"));

    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE actions_bourse SET cours = cours").execute(&mut *tx).await?;

    let message = match action {
        "bourse_buy" => {
            let levier = requete["levier"].as_i64().unwrap_or(1);
            acheter(&mut tx, compte, &texte("titre")?, entier("quantite")?, levier).await?
        }
        a if a.starts_with("bourse_option_") => crate::network::bourse_options::agir(&mut tx, compte, a, requete).await?,
        "bourse_chat_send" => {
            let texte = requete["texte"].as_str().unwrap_or("");
            crate::network::bourse_conseil::envoyer(&mut tx, compte, texte).await?
        }
        "bourse_advisor_do" => {
            if !crate::network::bourse_conseil::autorise(compte) {
                return Err(erreur("Conseiller réservé aux comptes 1 et 2"));
            }
            let kind = requete["kind"].as_str().unwrap_or("");
            let titre = requete["titre"].as_str().unwrap_or("");
            crate::network::bourse_conseil::executer(&mut tx, compte, kind, titre).await?
        }
        a if a.starts_with("bourse_book_") => crate::network::bourse_carnet::agir(&mut tx, compte, a, requete).await?,
        "bourse_sell" => vendre(&mut tx, compte, &texte("titre")?, entier("quantite")?).await?,
        "bourse_short" => vendre_decouvert(&mut tx, compte, &texte("titre")?, entier("quantite")?).await?,
        "bourse_cover" => racheter(&mut tx, compte, &texte("titre")?, entier("quantite")?).await?,
        "bourse_order" => {
            let (titre, sens, genre) = (texte("titre")?, texte("sens")?, texte("genre")?);
            let (prix, quantite) = (entier("prix")?, entier("quantite")?);
            verifier_quantite(quantite)?;
            if !["achat", "vente"].contains(&sens.as_str()) || !["limite", "stop"].contains(&genre.as_str()) {
                return Err(erreur("Ordre invalide"));
            }
            cours_de(&mut tx, &titre).await?;
            let nb: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ordres_bourse WHERE account_id = ?")
                .bind(compte)
                .fetch_one(&mut *tx)
                .await?;
            if nb >= ORDRES_MAX {
                return Err(erreur("Trop d'ordres en attente (20 max)"));
            }
            sqlx::query("INSERT INTO ordres_bourse (account_id, titre, sens, genre, prix, quantite) VALUES (?, ?, ?, ?, ?, ?)")
                .bind(compte).bind(&titre).bind(&sens).bind(&genre).bind(prix).bind(quantite)
                .execute(&mut *tx)
                .await?;
            format!("Ordre {genre} de {sens} placé : {quantite} {titre} à {prix}")
        }
        "bourse_cancel" => {
            let r = sqlx::query("DELETE FROM ordres_bourse WHERE id = ? AND account_id = ?")
                .bind(entier("id")?)
                .bind(compte)
                .execute(&mut *tx)
                .await?;
            if r.rows_affected() == 0 {
                return Err(erreur("Ordre introuvable"));
            }
            "Ordre annulé".to_string()
        }
        _ => return Err(erreur("Action inconnue")),
    };
    tx.commit().await?;
    Ok(message)
}

/// Cotations, position du joueur, historique, ordres et résultats.
pub async fn vue(pool: &SqlitePool, compte: i64) -> Result<Value, sqlx::Error> {
    let lignes = sqlx::query(
        "SELECT a.titre, a.cours, a.ancien, a.volatilite, a.dividende_bp, \
                a.div_at + ?2 - CAST(strftime('%s','now') AS INTEGER) AS prochain_div, \
                COALESCE(p.quantite, 0) AS quantite, COALESCE(p.prix_moyen, 0.0) AS pru, \
                COALESCE(p.marge, 0) AS marge \
         FROM actions_bourse a \
         LEFT JOIN positions_bourse p ON p.titre = a.titre AND p.account_id = ?1 \
         ORDER BY a.rowid",
    )
    .bind(compte)
    .bind(INTERVALLE_DIVIDENDE_SECS)
    .fetch_all(pool)
    .await?;

    let mut valeur = 0_i64;
    let mut titres = Vec::new();
    for l in &lignes {
        let titre: String = l.get("titre");
        let (cours, q, pru, marge): (i64, i64, f64, i64) = (l.get("cours"), l.get("quantite"), l.get("pru"), l.get("marge"));
        let pnl = (q as f64 * (cours as f64 - pru)).round() as i64;
        valeur += if q > 0 { q * cours } else if q < 0 { (marge + pnl).max(0) } else { 0 };

        let mut historique: Vec<i64> = sqlx::query_scalar(
            "SELECT cours FROM bourse_historique WHERE titre = ? ORDER BY id DESC LIMIT ?",
        )
        .bind(&titre)
        .bind(HISTORIQUE_ENVOYE)
        .fetch_all(pool)
        .await?;
        historique.reverse();

        titres.push(json!({
            "titre": titre, "cours": cours, "ancien": l.get::<i64, _>("ancien"),
            "volatilite": l.get::<i64, _>("volatilite"),
            "dividende_bp": l.get::<i64, _>("dividende_bp"),
            "div_intervalle": INTERVALLE_DIVIDENDE_SECS,
            "prochain_div": l.get::<i64, _>("prochain_div").max(0),
            "quantite": q, "prix_moyen": (pru * 100.0).round() / 100.0,
            "marge": marge, "pnl": if q == 0 { 0 } else { pnl },
            "historique": historique,
        }));
    }

    let ordres: Vec<Value> = sqlx::query("SELECT id, titre, sens, genre, prix, quantite FROM ordres_bourse WHERE account_id = ? ORDER BY id")
        .bind(compte)
        .fetch_all(pool)
        .await?
        .iter()
        .map(|o| json!({
            "id": o.get::<i64, _>("id"), "titre": o.get::<String, _>("titre"),
            "sens": o.get::<String, _>("sens"), "genre": o.get::<String, _>("genre"),
            "prix": o.get::<i64, _>("prix"), "quantite": o.get::<i64, _>("quantite"),
        }))
        .collect();

    let realise: i64 = sqlx::query_scalar("SELECT realise FROM bourse_resultats WHERE account_id = ?")
        .bind(compte)
        .fetch_optional(pool)
        .await?
        .unwrap_or(0);

    let dette: i64 = sqlx::query_scalar("SELECT dette FROM marge_bourse WHERE account_id = ?")
        .bind(compte)
        .fetch_optional(pool)
        .await?
        .unwrap_or(0);
    let options = crate::network::bourse_options::vue(pool, compte).await?;
    let valeur_options: i64 = options.iter().map(|o| o["valeur"].as_i64().unwrap_or(0) * o["quantite"].as_i64().unwrap_or(0)).sum();
    let (carnet, ordres_carnet, reserve) = crate::network::bourse_carnet::vue(pool, compte).await?;

    let chat = if crate::network::bourse_conseil::autorise(compte) {
        let mut connexion = pool.acquire().await?;
        Some(crate::network::bourse_conseil::vue(&mut connexion, compte).await?)
    } else {
        None
    };

    Ok(json!({
        "chat_autorise": chat.is_some(), "chat": chat,
        "titres": titres, "ordres": ordres, "realise": realise,
        "dette_levier": dette, "options": options, "carnet": carnet, "ordres_carnet": ordres_carnet,
        "valeur_portefeuille": valeur + valeur_options + reserve - dette,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::sqlite::SqlitePoolOptions;

    async fn base() -> SqlitePool {
        let pool = SqlitePoolOptions::new().max_connections(1).connect("sqlite::memory:").await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        for (id, user) in [(1_i64, "u1"), (2, "u2")] {
            sqlx::query("INSERT INTO users (user_id,email,password_hash) VALUES (?1, ?1 || '@b.c', 'x')").bind(user).execute(&pool).await.unwrap();
            sqlx::query("INSERT INTO accounts (account_id,user_id,account_name,class_name,role_id) VALUES (?1, ?2, 'T' || ?1, 'Mage', (SELECT role_id FROM roles LIMIT 1))")
                .bind(id).bind(user).execute(&pool).await.unwrap();
            sqlx::query("INSERT OR IGNORE INTO wallets (account_id,balance) VALUES (?, 0)").bind(id).execute(&pool).await.unwrap();
            sqlx::query("UPDATE wallets SET balance = 10000 WHERE account_id = ?").bind(id).execute(&pool).await.unwrap();
        }
        pool
    }
    async fn cours(pool: &SqlitePool, titre: &str, valeur: i64) {
        sqlx::query("UPDATE actions_bourse SET cours = ? WHERE titre = ?").bind(valeur).bind(titre).execute(pool).await.unwrap();
    }
    async fn argent_de(pool: &SqlitePool, compte: i64) -> i64 {
        sqlx::query_scalar("SELECT balance FROM wallets WHERE account_id = ?").bind(compte).fetch_one(pool).await.unwrap()
    }
    async fn argent(pool: &SqlitePool) -> i64 {
        argent_de(pool, 1).await
    }
    async fn pour(pool: &SqlitePool, compte: i64, corps: Value) -> Result<String, sqlx::Error> {
        let action = corps["action"].as_str().unwrap().to_string();
        agir(pool, compte, &action, &corps).await
    }
    async fn agir_ok(pool: &SqlitePool, corps: Value) -> Result<String, sqlx::Error> {
        pour(pool, 1, corps).await
    }

    #[test]
    fn les_frais_font_un_dixieme_de_pour_cent_minimum_un() {
        assert_eq!((frais(5), frais(1000), frais(250_000)), (1, 1, 250));
    }

    #[tokio::test]
    async fn achat_vente_frais_et_prix_moyen() {
        let pool = base().await;
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"F corp","quantite":10})).await.unwrap();
        assert_eq!(argent(&pool).await, 10000 - 1000 - 1);
        cours(&pool, "F corp", 200).await;
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"F corp","quantite":10})).await.unwrap();
        let v = vue(&pool, 1).await.unwrap();
        assert_eq!(v["titres"][0]["quantite"], 20);
        assert_eq!(v["titres"][0]["prix_moyen"], 150.0);
        assert_eq!(v["titres"][0]["pnl"], 1000);
        agir_ok(&pool, json!({"action":"bourse_sell","titre":"F corp","quantite":20})).await.unwrap();
        assert_eq!(argent(&pool).await, 10000 - 1001 - 2002 + 4000 - 4);
        assert_eq!(vue(&pool, 1).await.unwrap()["realise"], -1 - 2 + 1000 - 4);
        assert!(agir_ok(&pool, json!({"action":"bourse_sell","titre":"F corp","quantite":1})).await.is_err());
    }

    #[tokio::test]
    async fn vente_a_decouvert_gain_perte_et_liquidation() {
        let pool = base().await;
        agir_ok(&pool, json!({"action":"bourse_short","titre":"M corp","quantite":10})).await.unwrap();
        assert_eq!(argent(&pool).await, 10000 - 1000 - 1); // marge bloquée + frais
        assert!(agir_ok(&pool, json!({"action":"bourse_buy","titre":"M corp","quantite":1})).await.is_err());
        cours(&pool, "M corp", 60).await;
        agir_ok(&pool, json!({"action":"bourse_cover","titre":"M corp","quantite":10})).await.unwrap();
        assert_eq!(argent(&pool).await, 8999 + 1400 - 1); // marge + 400 de gain - frais
        // Le cours double : liquidation, marge perdue.
        agir_ok(&pool, json!({"action":"bourse_short","titre":"M corp","quantite":10})).await.unwrap();
        let avant = argent(&pool).await;
        cours(&pool, "M corp", 120).await;
        declencher(&pool).await.unwrap();
        assert_eq!(argent(&pool).await, avant);
        assert!(vue(&pool, 1).await.unwrap()["titres"][2]["quantite"] == 0);
    }

    #[tokio::test]
    async fn ordres_limite_et_stop() {
        let pool = base().await;
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"C corp","quantite":10})).await.unwrap();
        agir_ok(&pool, json!({"action":"bourse_order","titre":"C corp","sens":"vente","genre":"stop","prix":90,"quantite":10})).await.unwrap();
        agir_ok(&pool, json!({"action":"bourse_order","titre":"C corp","sens":"achat","genre":"limite","prix":80,"quantite":5})).await.unwrap();
        declencher(&pool).await.unwrap();
        assert_eq!(vue(&pool, 1).await.unwrap()["ordres"].as_array().unwrap().len(), 2);
        cours(&pool, "C corp", 85).await;
        declencher(&pool).await.unwrap();
        let v = vue(&pool, 1).await.unwrap();
        assert_eq!(v["titres"][1]["quantite"], 0);
        assert_eq!(v["ordres"].as_array().unwrap().len(), 1);
        cours(&pool, "C corp", 78).await;
        declencher(&pool).await.unwrap();
        assert_eq!(vue(&pool, 1).await.unwrap()["titres"][1]["quantite"], 5);
        assert!(agir_ok(&pool, json!({"action":"bourse_cancel","id":999})).await.is_err());
    }

    #[tokio::test]
    async fn levier_dette_et_appel_de_marge() {
        let pool = base().await;
        assert!(agir_ok(&pool, json!({"action":"bourse_buy","titre":"F corp","quantite":1,"levier":4})).await.is_err());
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"F corp","quantite":30,"levier":3})).await.unwrap();
        assert_eq!(argent(&pool).await, 10000 - 1000 - 3); // seul le tiers est payé
        let v = vue(&pool, 1).await.unwrap();
        assert_eq!(v["dette_levier"], 2000);
        // Cours en baisse : un nouvel achat à levier dépasserait le x3 autorisé.
        cours(&pool, "F corp", 80).await;
        assert!(agir_ok(&pool, json!({"action":"bourse_buy","titre":"F corp","quantite":10,"levier":3})).await.is_err());
        // Le cours chute : la dette dépasse 80 % des titres, tout est liquidé.
        cours(&pool, "F corp", 70).await;
        declencher(&pool).await.unwrap();
        assert_eq!(argent(&pool).await, 8997 + (2100 - 2000));
        let v = vue(&pool, 1).await.unwrap();
        assert_eq!((v["dette_levier"].as_i64(), v["titres"][0]["quantite"].as_i64()), (Some(0), Some(0)));
        assert_eq!(v["realise"], -900 - 3);
    }

    #[tokio::test]
    async fn la_vente_rembourse_d_abord_la_dette() {
        let pool = base().await;
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"F corp","quantite":20,"levier":2})).await.unwrap();
        assert_eq!(vue(&pool, 1).await.unwrap()["dette_levier"], 1000);
        let avant = argent(&pool).await;
        agir_ok(&pool, json!({"action":"bourse_sell","titre":"F corp","quantite":20})).await.unwrap();
        assert_eq!(argent(&pool).await, avant + 2000 - 2 - 1000);
        assert_eq!(vue(&pool, 1).await.unwrap()["dette_levier"], 0);
    }

    #[tokio::test]
    async fn dividendes_pour_les_detenteurs_et_payes_par_les_vendeurs_a_decouvert() {
        let pool = base().await;
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"F corp","quantite":10})).await.unwrap();
        pour(&pool, 2, json!({"action":"bourse_short","titre":"F corp","quantite":10})).await.unwrap();
        let (a1, a2) = (argent_de(&pool, 1).await, argent_de(&pool, 2).await);
        sqlx::query("UPDATE actions_bourse SET div_at = 0").execute(&pool).await.unwrap();
        declencher(&pool).await.unwrap();
        assert_eq!(argent_de(&pool, 1).await, a1 + 20); // 2 % de 100 par action
        assert_eq!(argent_de(&pool, 2).await, a2);       // payé sur la marge
        let marge: i64 = sqlx::query_scalar("SELECT marge FROM positions_bourse WHERE account_id = 2").fetch_one(&pool).await.unwrap();
        assert_eq!(marge, 980);
        // Le versement n'est pas répété avant la prochaine échéance.
        declencher(&pool).await.unwrap();
        assert_eq!(argent_de(&pool, 1).await, a1 + 20);
    }

    #[tokio::test]
    async fn options_prix_achat_revente_et_echeance() {
        use super::super::bourse_options::{sigma_periode, valeur_theorique};
        let s = sigma_periode(5);
        let (call, put) = (valeur_theorique(100.0, 100.0, s, 60.0, true), valeur_theorique(100.0, 100.0, s, 60.0, false));
        assert!((call - put).abs() < 0.01 && call > 1.0); // parité à la monnaie, taux nul
        assert!(valeur_theorique(120.0, 100.0, s, 60.0, true) > call);
        assert!(valeur_theorique(100.0, 100.0, s, 240.0, true) > call); // plus de temps, plus de valeur

        let pool = base().await;
        let devis = agir_ok(&pool, json!({"action":"bourse_option_quote","titre":"C corp","genre":"call","strike":100,"minutes":15})).await.unwrap();
        assert!(devis.starts_with("Prime"), "{devis}");
        assert!(agir_ok(&pool, json!({"action":"bourse_option_buy","titre":"C corp","genre":"call","strike":300,"minutes":15,"quantite":1})).await.is_err());
        assert!(agir_ok(&pool, json!({"action":"bourse_option_buy","titre":"C corp","genre":"call","strike":100,"minutes":7,"quantite":1})).await.is_err());

        agir_ok(&pool, json!({"action":"bourse_option_buy","titre":"C corp","genre":"call","strike":100,"minutes":15,"quantite":5})).await.unwrap();
        let apres_achat = argent(&pool).await;
        assert!(apres_achat < 10000);
        let v = vue(&pool, 1).await.unwrap();
        assert_eq!(v["options"].as_array().unwrap().len(), 1);
        assert!(v["valeur_portefeuille"].as_i64().unwrap() > 0);

        // Revente immédiate : on perd l'écart et les frais.
        let id = v["options"][0]["id"].as_i64().unwrap();
        agir_ok(&pool, json!({"action":"bourse_option_sell","id":id})).await.unwrap();
        assert!(argent(&pool).await > apres_achat && argent(&pool).await < 10000);

        // À l'échéance : paiement de (cours - strike) par option dans la monnaie.
        agir_ok(&pool, json!({"action":"bourse_option_buy","titre":"C corp","genre":"call","strike":100,"minutes":5,"quantite":4})).await.unwrap();
        agir_ok(&pool, json!({"action":"bourse_option_buy","titre":"C corp","genre":"put","strike":100,"minutes":5,"quantite":4})).await.unwrap();
        cours(&pool, "C corp", 150).await;
        sqlx::query("UPDATE options_bourse SET expire_at = 0").execute(&pool).await.unwrap();
        let avant = argent(&pool).await;
        declencher(&pool).await.unwrap();
        assert_eq!(argent(&pool).await, avant + 4 * 50); // le put expire sans valeur
        assert!(vue(&pool, 1).await.unwrap()["options"].as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn carnet_entre_joueurs_croisement_prix_rendu_et_annulation() {
        let pool = base().await;
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"F corp","quantite":10})).await.unwrap();
        let a1 = argent(&pool).await; // 8999

        // Le joueur 1 propose 10 actions à 110 : les titres sont mis de côté.
        agir_ok(&pool, json!({"action":"bourse_book_order","titre":"F corp","sens":"vente","prix":110,"quantite":10})).await.unwrap();
        assert_eq!(vue(&pool, 1).await.unwrap()["titres"][0]["quantite"], 0);
        assert!(pour(&pool, 1, json!({"action":"bourse_short","titre":"F corp","quantite":1})).await.is_err());

        // Le joueur 2 veut 4 actions jusqu'à 112 : échange à 110, écart rendu, frais du taker.
        pour(&pool, 2, json!({"action":"bourse_book_order","titre":"F corp","sens":"achat","prix":112,"quantite":4})).await.unwrap();
        assert_eq!(argent_de(&pool, 2).await, 10000 - 448 + 8 - 1);
        assert_eq!(argent(&pool).await, a1 + 440); // le vendeur (maker) ne paie pas de frais
        let v2 = vue(&pool, 2).await.unwrap();
        assert_eq!((v2["titres"][0]["quantite"].as_i64(), v2["titres"][0]["prix_moyen"].as_f64()), (Some(4), Some(110.0)));
        assert_eq!(vue(&pool, 1).await.unwrap()["realise"], -1 + 40); // 4 x (110 - 100)

        // Un achat à 105 ne croise pas l'offre à 110 : il attend et mobilise l'argent.
        pour(&pool, 2, json!({"action":"bourse_book_order","titre":"F corp","sens":"achat","prix":105,"quantite":10})).await.unwrap();
        let v = vue(&pool, 1).await.unwrap();
        assert_eq!(v["carnet"]["F corp"]["achats"], json!([[105, 10]]));
        assert_eq!(v["carnet"]["F corp"]["ventes"], json!([[110, 6]]));

        // Le joueur 1 retire son offre restante : ses 6 actions reviennent.
        let id = v["ordres_carnet"][0]["id"].as_i64().unwrap();
        agir_ok(&pool, json!({"action":"bourse_book_cancel","id":id})).await.unwrap();
        assert_eq!(vue(&pool, 1).await.unwrap()["titres"][0]["quantite"], 6);
        assert!(agir_ok(&pool, json!({"action":"bourse_book_cancel","id":id})).await.is_err());

        // Il vend 6 à 100 : croise l'achat à 105, au prix du carnet (105).
        let avant = argent(&pool).await;
        agir_ok(&pool, json!({"action":"bourse_book_order","titre":"F corp","sens":"vente","prix":100,"quantite":6})).await.unwrap();
        assert_eq!(argent(&pool).await, avant + 630 - 1);
        let v = vue(&pool, 1).await.unwrap();
        assert_eq!(v["carnet"]["F corp"]["achats"], json!([[105, 4]]));

        // Pas d'échange avec soi-même ; annulation d'un achat : l'argent revient.
        let argent2 = argent_de(&pool, 2).await;
        let id2 = vue(&pool, 2).await.unwrap()["ordres_carnet"][0]["id"].as_i64().unwrap();
        pour(&pool, 2, json!({"action":"bourse_book_cancel","id":id2})).await.unwrap();
        assert_eq!(argent_de(&pool, 2).await, argent2 + 105 * 4);
        assert_eq!(vue(&pool, 2).await.unwrap()["titres"][0]["quantite"], 10);
    }

    async fn premier_conseil(pool: &SqlitePool, compte: i64) -> Value {
        let mut c = pool.acquire().await.unwrap();
        crate::network::bourse_conseil::vue(&mut c, compte).await.unwrap()
    }

    #[tokio::test]
    async fn un_stop_d_achat_ferme_la_vente_a_decouvert() {
        let pool = base().await;
        agir_ok(&pool, json!({"action":"bourse_short","titre":"M corp","quantite":10})).await.unwrap();
        agir_ok(&pool, json!({"action":"bourse_order","titre":"M corp","sens":"achat","genre":"stop","prix":120,"quantite":10})).await.unwrap();
        cours(&pool, "M corp", 125).await;
        declencher(&pool).await.unwrap();
        let v = vue(&pool, 1).await.unwrap();
        assert_eq!(v["titres"][2]["quantite"], 0);
        assert!(v["ordres"].as_array().unwrap().is_empty());
        // Perte de 250 sur 1000 de marge : 750 rendus, moins les frais.
        assert_eq!(argent(&pool).await, 10000 - 1001 + 750 - 1);
    }

    #[tokio::test]
    async fn le_salon_est_reserve_aux_comptes_1_et_2() {
        let pool = base().await;
        assert!(pour(&pool, 5, json!({"action":"bourse_chat_send","texte":"salut"})).await.is_err());
        assert!(pour(&pool, 5, json!({"action":"bourse_advisor_do","kind":"stop_loss","titre":"F corp"})).await.is_err());
        pour(&pool, 1, json!({"action":"bourse_chat_send","texte":"salut"})).await.unwrap();
        pour(&pool, 2, json!({"action":"bourse_chat_send","texte":"Quelle est l'action la plus rentable ?"})).await.unwrap();
        let v = premier_conseil(&pool, 1).await;
        let noms: Vec<&str> = v["messages"].as_array().unwrap().iter().map(|m| m["nom"].as_str().unwrap()).collect();
        assert_eq!(noms, ["T1", "T2", "Conseiller"]);
        assert_eq!(v["conseil"]["kind"], "aucune"); // marché neutre : ne rien faire
        assert!(vue(&pool, 1).await.unwrap()["chat_autorise"] == true);
    }

    #[tokio::test]
    async fn le_conseiller_trouve_et_execute_un_arbitrage_sans_risque() {
        let pool = base().await;
        // Le joueur 2 vend 10 F corp à 90 alors que le cours est 100.
        pour(&pool, 2, json!({"action":"bourse_buy","titre":"F corp","quantite":10})).await.unwrap();
        pour(&pool, 2, json!({"action":"bourse_book_order","titre":"F corp","sens":"vente","prix":90,"quantite":10})).await.unwrap();

        let v = premier_conseil(&pool, 1).await;
        assert_eq!(v["conseil"]["kind"], "arbitrage_carnet", "{v}");
        assert!(v["conseil"]["gain"].as_f64().unwrap() > 50.0);

        let avant = argent(&pool).await;
        let msg = pour(&pool, 1, json!({"action":"bourse_advisor_do","kind":"arbitrage_carnet","titre":"F corp"})).await.unwrap();
        assert!(msg.contains("Arbitrage"), "{msg}");
        let apres = argent(&pool).await;
        assert!(apres > avant + 50, "gain attendu : {avant} -> {apres}");
        assert_eq!(vue(&pool, 1).await.unwrap()["titres"][0]["quantite"], 0); // tout revendu
        // L'occasion est consommée.
        assert!(pour(&pool, 1, json!({"action":"bourse_advisor_do","kind":"arbitrage_carnet","titre":"F corp"})).await.is_err());
    }

    #[tokio::test]
    async fn le_conseiller_propose_la_capture_de_dividende() {
        let pool = base().await;
        sqlx::query("UPDATE actions_bourse SET div_at = CAST(strftime('%s','now') AS INTEGER) - 400").execute(&pool).await.unwrap();
        let v = premier_conseil(&pool, 1).await;
        assert_eq!(v["conseil"]["kind"], "achat_dividende", "{v}");
        pour(&pool, 1, json!({"action":"bourse_advisor_do","kind":"achat_dividende","titre":"F corp"})).await.unwrap();
        assert!(vue(&pool, 1).await.unwrap()["titres"][0]["quantite"].as_i64().unwrap() > 50);
    }

    #[tokio::test]
    async fn le_conseiller_signale_les_urgences_et_les_protections() {
        let pool = base().await;
        agir_ok(&pool, json!({"action":"bourse_short","titre":"M corp","quantite":10})).await.unwrap();
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"C corp","quantite":10})).await.unwrap();
        // Sans urgence : la protection manquante est suggérée.
        let v = premier_conseil(&pool, 1).await;
        assert_eq!(v["conseil"]["kind"], "stop_loss", "{v}");
        // Le découvert devient dangereux : urgence prioritaire.
        cours(&pool, "M corp", 170).await;
        let v = premier_conseil(&pool, 1).await;
        assert_eq!((v["conseil"]["kind"].as_str(), v["conseil"]["urgent"].as_bool()), (Some("proteger_decouvert"), Some(true)));
        pour(&pool, 1, json!({"action":"bourse_advisor_do","kind":"proteger_decouvert","titre":"M corp"})).await.unwrap();
        assert_eq!(vue(&pool, 1).await.unwrap()["titres"][2]["quantite"], 0);
        // Stop loss posé par le conseiller.
        pour(&pool, 1, json!({"action":"bourse_advisor_do","kind":"stop_loss","titre":"C corp"})).await.unwrap();
        assert_eq!(vue(&pool, 1).await.unwrap()["ordres"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn le_conseiller_reduit_un_levier_dangereux() {
        let pool = base().await;
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"F corp","quantite":30,"levier":3})).await.unwrap();
        cours(&pool, "F corp", 90).await; // dette 2000 pour 2700 : 74 %
        let v = premier_conseil(&pool, 1).await;
        assert_eq!(v["conseil"]["kind"], "reduire_levier", "{v}");
        pour(&pool, 1, json!({"action":"bourse_advisor_do","kind":"reduire_levier","titre":""})).await.unwrap();
        let v = vue(&pool, 1).await.unwrap();
        let (dette, q) = (v["dette_levier"].as_i64().unwrap(), v["titres"][0]["quantite"].as_i64().unwrap());
        assert!(dette * 2 <= q * 90, "dette {dette} pour {q} titres");
    }

    async fn dire(pool: &SqlitePool, compte: i64, texte: &str) -> Vec<String> {
        pour(pool, compte, json!({"action":"bourse_chat_send","texte":texte})).await.unwrap();
        let v = premier_conseil(pool, compte).await;
        v["messages"].as_array().unwrap().iter().map(|m| format!("{}|{}", m["nom"].as_str().unwrap(), m["texte"].as_str().unwrap())).collect()
    }

    #[tokio::test]
    async fn le_conseiller_repond_aux_vraies_questions() {
        let pool = base().await;
        // Conversation entre amis : pas de réponse.
        assert_eq!(dire(&pool, 1, "salut ça va").await.len(), 1);

        // La question de l'utilisateur : comment avoir un versement de F corp.
        let m = dire(&pool, 1, "comment je fais pour avoir un versement de F corp").await;
        let r = m.last().unwrap();
        assert!(r.starts_with("Conseiller|") && r.contains("F corp verse 2.00 %"), "{r}");
        assert!(r.contains("peux en acheter") && r.contains("Meilleurs rendements : S corp 3.00 %"), "{r}");

        // Autres sujets, avec les chiffres du joueur.
        agir_ok(&pool, json!({"action":"bourse_buy","titre":"C corp","quantite":10,"levier":2})).await.unwrap();
        let lev = dire(&pool, 1, "c'est quoi le levier ?").await;
        assert!(lev.last().unwrap().contains("Ta dette actuelle : 500"), "{lev:?}");
        let pf = dire(&pool, 1, "combien j'ai dans mon portefeuille ?").await;
        assert!(pf.last().unwrap().contains("10 C corp"), "{pf:?}");
        let cours = dire(&pool, 2, "quels titres existent ?").await;
        assert!(cours.last().unwrap().contains("S corp 80") && cours.last().unwrap().contains("T corp 150"));
        for (q, mot) in [("comment marche une option ?", "prime"), ("explique la vente à découvert", "marge"),
                         ("quels sont les frais ?", "0,1 %"), ("comment marche le carnet ?", "croise")] {
            assert!(dire(&pool, 1, q).await.last().unwrap().contains(mot), "{q}");
        }
        // Question hors sujet : il le dit et liste ce qu'il sait.
        let r = dire(&pool, 1, "quelle est la capitale de la France ?").await;
        assert!(r.last().unwrap().contains("Je n'ai pas compris") && r.last().unwrap().contains("dividendes"));
    }

    #[tokio::test]
    async fn sept_titres_dont_six_a_dividende_et_versement_toutes_les_10_minutes() {
        let pool = base().await;
        let v = vue(&pool, 1).await.unwrap();
        let titres = v["titres"].as_array().unwrap();
        assert_eq!(titres.len(), 7);
        assert!(titres.iter().all(|t| t["dividende_bp"].as_i64().unwrap() > 0));
        assert_eq!(titres[0]["div_intervalle"], 600);
        assert!(titres[0]["prochain_div"].as_i64().unwrap() <= 600);
        // Même sans opportunité, le conseiller annonce le prochain versement.
        let c = premier_conseil(&pool, 1).await;
        assert!(c["conseil"]["texte"].as_str().unwrap().contains("Prochain versement"), "{c}");
    }
}
