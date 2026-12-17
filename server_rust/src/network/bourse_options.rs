//! Options d'achat (call) et de vente (put) sur les titres, prix Black-Scholes
//! sans taux d'intérêt, écart achat/vente de 2 %, réglées en argent.
//! 1 option = 1 action. Échéances : 5, 15 ou 60 minutes.

use serde_json::{Value, json};
use sqlx::{Row, SqlitePool};
use sqlx::Sqlite;

use super::bourse::{PERIODE_SECS, Tx, ajouter_realise, cours_de, erreur, frais, verifier_quantite};
use crate::gameplay::wallet_manager::WalletManager;

const ECHEANCES_MIN: [i64; 3] = [5, 15, 60];
const ECART: f64 = 0.02;

/// Écart-type d'une variation de cours sur une période pour la volatilité donnée.
pub fn sigma_periode(volatilite: i64) -> f64 {
    let marche = 0.02_f64 / 3_f64.sqrt();
    let propre = volatilite as f64 * 0.005;
    (marche * marche + propre * propre).sqrt()
}

/// Fonction de répartition de la loi normale (Abramowitz-Stegun 26.2.17).
fn phi(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.2316419 * x.abs());
    let d = 0.398_942_28 * (-x * x / 2.0).exp();
    let p = d * t * (0.319_381_53 + t * (-0.356_563_78 + t * (1.781_477_9 + t * (-1.821_255_98 + t * 1.330_274_43))));
    if x >= 0.0 { 1.0 - p } else { p }
}

/// Valeur théorique d'une option par action. `t_periodes` : durée restante.
pub fn valeur_theorique(s: f64, k: f64, sigma: f64, t_periodes: f64, call: bool) -> f64 {
    let intrinseque = if call { (s - k).max(0.0) } else { (k - s).max(0.0) };
    if t_periodes <= 0.0 {
        return intrinseque;
    }
    let sd = sigma * t_periodes.sqrt();
    let d1 = ((s / k).ln() + 0.5 * sd * sd) / sd;
    let d2 = d1 - sd;
    let v = if call { s * phi(d1) - k * phi(d2) } else { k * phi(-d2) - s * phi(-d1) };
    v.max(intrinseque)
}

fn prix_achat(v: f64) -> i64 {
    ((v * (1.0 + ECART)).ceil() as i64).max(1)
}
fn prix_vente(v: f64) -> i64 {
    (v * (1.0 - ECART)).floor() as i64
}

async fn volatilite(tx: &mut Tx<'_>, titre: &str) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT volatilite FROM actions_bourse WHERE titre = ?")
        .bind(titre)
        .fetch_one(&mut **tx)
        .await
}

fn genre_call(requete: &Value) -> Result<bool, sqlx::Error> {
    match requete["genre"].as_str() {
        Some("call") => Ok(true),
        Some("put") => Ok(false),
        _ => Err(erreur("Type d'option invalide (call ou put)")),
    }
}

pub async fn agir(tx: &mut Tx<'_>, compte: i64, action: &str, requete: &Value) -> Result<String, sqlx::Error> {
    let entier = |cle: &str| requete[cle].as_i64().filter(|v| *v > 0).ok_or_else(|| erreur("Valeur invalide"));
    match action {
        "bourse_option_quote" | "bourse_option_buy" => {
            let titre = requete["titre"].as_str().ok_or_else(|| erreur("Titre invalide"))?.to_string();
            let call = genre_call(requete)?;
            let strike = entier("strike")?;
            let minutes = entier("minutes")?;
            if !ECHEANCES_MIN.contains(&minutes) {
                return Err(erreur("Échéance : 5, 15 ou 60 minutes"));
            }
            let cours = cours_de(tx, &titre).await?;
            if strike * 2 < cours || strike > cours * 2 {
                return Err(erreur("Strike entre 50 % et 200 % du cours"));
            }
            let vol = volatilite(tx, &titre).await?;
            let t = (minutes * 60) as f64 / PERIODE_SECS as f64;
            let theorique = valeur_theorique(cours as f64, strike as f64, sigma_periode(vol), t, call);
            let prime = prix_achat(theorique);

            if action == "bourse_option_quote" {
                return Ok(format!("Prime : {prime} par option (valeur théorique {theorique:.2})"));
            }
            let quantite = entier("quantite")?;
            verifier_quantite(quantite)?;
            let cout = prime * quantite;
            let frais = frais(cout);
            WalletManager::debiter_tx(tx, compte, cout + frais).await?;
            sqlx::query(
                "INSERT INTO options_bourse (account_id, titre, genre, strike, expire_at, quantite, prime_unitaire) \
                 VALUES (?, ?, ?, ?, CAST(strftime('%s','now') AS INTEGER) + ?, ?, ?)",
            )
            .bind(compte)
            .bind(&titre)
            .bind(if call { "call" } else { "put" })
            .bind(strike)
            .bind(minutes * 60)
            .bind(quantite)
            .bind(prime)
            .execute(&mut **tx)
            .await?;
            ajouter_realise(tx, compte, -frais).await?;
            Ok(format!(
                "{quantite} {} {titre} strike {strike} achetée(s), prime {prime} (frais {frais})",
                if call { "call" } else { "put" }
            ))
        }
        "bourse_option_sell" => {
            let id = entier("id")?;
            let o = sqlx::query(
                "SELECT titre, genre, strike, quantite, prime_unitaire, \
                        expire_at - CAST(strftime('%s','now') AS INTEGER) AS reste \
                 FROM options_bourse WHERE id = ? AND account_id = ?",
            )
            .bind(id)
            .bind(compte)
            .fetch_optional(&mut **tx)
            .await?
            .ok_or_else(|| erreur("Option introuvable"))?;
            let titre: String = o.get("titre");
            let cours = cours_de(tx, &titre).await?;
            let vol = volatilite(tx, &titre).await?;
            let reste: i64 = o.get("reste");
            let theorique = valeur_theorique(
                cours as f64, o.get::<i64, _>("strike") as f64, sigma_periode(vol),
                reste as f64 / PERIODE_SECS as f64, o.get::<String, _>("genre") == "call",
            );
            let unite = prix_vente(theorique);
            if unite < 1 {
                return Err(erreur("Option sans valeur : laissez-la expirer"));
            }
            let quantite: i64 = o.get("quantite");
            let recu = unite * quantite;
            let frais = frais(recu).min(recu - 1).max(0);
            WalletManager::crediter_tx(tx, compte, recu - frais).await?;
            let gain = quantite * (unite - o.get::<i64, _>("prime_unitaire")) - frais;
            ajouter_realise(tx, compte, gain).await?;
            sqlx::query("DELETE FROM options_bourse WHERE id = ?").bind(id).execute(&mut **tx).await?;
            Ok(format!("Options revendues {unite} pièce(s) ({gain:+})"))
        }
        _ => Err(erreur("Action inconnue")),
    }
}

/// Règle à l'échéance (au cours du moment où la liquidation passe).
pub async fn expirer(tx: &mut Tx<'_>) -> Result<(), sqlx::Error> {
    let echues = sqlx::query(
        "SELECT o.id, o.account_id, o.genre, o.strike, o.quantite, o.prime_unitaire, a.cours \
         FROM options_bourse o JOIN actions_bourse a ON a.titre = o.titre \
         WHERE o.expire_at <= CAST(strftime('%s','now') AS INTEGER)",
    )
    .fetch_all(&mut **tx)
    .await?;
    for o in echues {
        let (cours, strike): (i64, i64) = (o.get("cours"), o.get("strike"));
        let unite = if o.get::<String, _>("genre") == "call" { cours - strike } else { strike - cours }.max(0);
        let quantite: i64 = o.get("quantite");
        let compte: i64 = o.get("account_id");
        if unite > 0 {
            WalletManager::crediter_tx(tx, compte, unite * quantite).await?;
        }
        ajouter_realise(tx, compte, quantite * (unite - o.get::<i64, _>("prime_unitaire"))).await?;
        sqlx::query("DELETE FROM options_bourse WHERE id = ?")
            .bind(o.get::<i64, _>("id"))
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}

pub async fn vue(pool: &SqlitePool, compte: i64) -> Result<Vec<Value>, sqlx::Error> {
    let lignes = sqlx::query(
        "SELECT o.id, o.titre, o.genre, o.strike, o.quantite, o.prime_unitaire, a.cours, a.volatilite, \
                o.expire_at - CAST(strftime('%s','now') AS INTEGER) AS reste \
         FROM options_bourse o JOIN actions_bourse a ON a.titre = o.titre \
         WHERE o.account_id = ? ORDER BY o.id",
    )
    .bind(compte)
    .fetch_all(pool)
    .await?;
    Ok(lignes
        .iter()
        .map(|o| {
            let reste: i64 = o.get("reste");
            let valeur = valeur_theorique(
                o.get::<i64, _>("cours") as f64, o.get::<i64, _>("strike") as f64,
                sigma_periode(o.get("volatilite")), reste as f64 / PERIODE_SECS as f64,
                o.get::<String, _>("genre") == "call",
            );
            json!({
                "id": o.get::<i64, _>("id"), "titre": o.get::<String, _>("titre"),
                "genre": o.get::<String, _>("genre"), "strike": o.get::<i64, _>("strike"),
                "quantite": o.get::<i64, _>("quantite"), "prime": o.get::<i64, _>("prime_unitaire"),
                "valeur": prix_vente(valeur).max(0), "reste_secs": reste.max(0),
            })
        })
        .collect())
}

#[allow(dead_code)]
type _Db = Sqlite;
