//! Salon de discussion des comptes 1 et 2 et « Conseiller » de trading.
//!
//! Le Conseiller n'invente rien : il calcule, avec les vraies règles du jeu, ce
//! qui a la meilleure espérance de gain pour le joueur, et peut l'exécuter.
//! Il classe, dans l'ordre :
//! 1. les urgences (risque de liquidation) ;
//! 2. l'arbitrage entre le carnet des joueurs et le cours du marché (sans risque) ;
//! 3. la capture de dividende juste avant son versement ;
//! 4. les protections (stop loss).
//! Sans opportunité, il le dit : les cours sont aléatoires, ne rien faire est
//! alors le plus rentable.

use serde_json::{Value, json};
use sqlx::{Row, SqliteConnection};

use super::bourse::{Tx, acheter, erreur, frais, position, racheter, vendre};
use super::bourse_options::sigma_periode;

/// Salon et conseiller réservés à ces comptes.
pub const COMPTES_CHAT: [i64; 2] = [1, 2];
const MESSAGES_GARDES: i64 = 50;
const TAILLE_MAX_MESSAGE: usize = 300;
const DIVIDENDE_FENETRE_SECS: i64 = 300;
use super::bourse::INTERVALLE_DIVIDENDE_SECS;

pub fn autorise(compte: i64) -> bool {
    COMPTES_CHAT.contains(&compte)
}

#[derive(Clone, Debug)]
pub struct Conseil {
    pub kind: &'static str,
    pub titre: String,
    pub gain: f64,
    pub urgent: bool,
    pub executable: bool,
    pub risque: String,
    pub texte: String,
}

impl Conseil {
    pub fn json(&self) -> Value {
        json!({
            "kind": self.kind, "titre": self.titre, "gain": (self.gain * 10.0).round() / 10.0,
            "urgent": self.urgent, "executable": self.executable,
            "risque": self.risque, "texte": self.texte,
        })
    }
}

async fn maintenant(c: &mut SqliteConnection) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("SELECT CAST(strftime('%s','now') AS INTEGER)").fetch_one(&mut *c).await
}

async fn argent(c: &mut SqliteConnection, compte: i64) -> Result<i64, sqlx::Error> {
    Ok(sqlx::query_scalar("SELECT balance FROM wallets WHERE account_id = ?")
        .bind(compte)
        .fetch_optional(&mut *c)
        .await?
        .unwrap_or(0))
}

/// Meilleur niveau de prix d'un côté du carnet (hors ordres du joueur) : (prix, quantité).
async fn meilleur_niveau(c: &mut SqliteConnection, compte: i64, titre: &str, vente: bool, cours: i64) -> Result<Option<(i64, i64)>, sqlx::Error> {
    let ligne = if vente {
        sqlx::query("SELECT prix, SUM(quantite) AS q FROM carnet_bourse WHERE titre = ? AND sens = 'vente' \
                     AND account_id <> ? AND prix < ? GROUP BY prix ORDER BY prix ASC LIMIT 1")
    } else {
        sqlx::query("SELECT prix, SUM(quantite) AS q FROM carnet_bourse WHERE titre = ? AND sens = 'achat' \
                     AND account_id <> ? AND prix > ? GROUP BY prix ORDER BY prix DESC LIMIT 1")
    }
    .bind(titre)
    .bind(compte)
    .bind(cours)
    .fetch_optional(&mut *c)
    .await?;
    Ok(ligne.map(|l| (l.get("prix"), l.get("q"))))
}

/// Les conseils du moment pour ce joueur, du meilleur au moins bon.
pub async fn conseils(c: &mut SqliteConnection, compte: i64) -> Result<Vec<Conseil>, sqlx::Error> {
    let now = maintenant(c).await?;
    let solde = argent(c, compte).await?;
    let mut liste: Vec<Conseil> = Vec::new();

    let titres = sqlx::query(
        "SELECT a.titre, a.cours, a.volatilite, a.dividende_bp, a.div_at, \
                COALESCE(p.quantite, 0) AS q, COALESCE(p.prix_moyen, 0.0) AS pru, COALESCE(p.marge, 0) AS marge \
         FROM actions_bourse a LEFT JOIN positions_bourse p ON p.titre = a.titre AND p.account_id = ? \
         ORDER BY a.rowid",
    )
    .bind(compte)
    .fetch_all(&mut *c)
    .await?;

    for t in &titres {
        let titre: String = t.get("titre");
        let cours: i64 = t.get("cours");
        let (q, pru, marge): (i64, f64, i64) = (t.get("q"), t.get("pru"), t.get("marge"));
        let sigma = sigma_periode(t.get("volatilite"));

        // 1. Arbitrage carnet / marché : achat au carnet sous le cours, revente au marché.
        if let Some((prix, dispo)) = meilleur_niveau(c, compte, &titre, true, cours).await? {
            let par_action = (cours - prix) as f64 - 0.001 * (cours + prix) as f64;
            let n = dispo.min(solde / (prix + 1));
            if par_action > 0.5 && n >= 1 && q >= 0 {
                liste.push(Conseil {
                    kind: "arbitrage_carnet", titre: titre.clone(), gain: par_action * n as f64,
                    urgent: false, executable: true, risque: "aucun (sans risque)".into(),
                    texte: format!(
                        "Arbitrage {titre} : un joueur vend à {prix} alors que le cours est {cours}. \
                         Achète {n} au carnet puis revends au marché : gain d'environ {:.0} après frais.",
                        par_action * n as f64),
                });
            }
        }
        // ... ou achat au marché sous la demande d'un joueur, revente à son prix.
        if let Some((prix, dispo)) = meilleur_niveau(c, compte, &titre, false, cours).await? {
            let par_action = (prix - cours) as f64 - 0.001 * (cours + prix) as f64;
            let n = dispo.min(solde / (cours + 1));
            if par_action > 0.5 && n >= 1 && q >= 0 {
                liste.push(Conseil {
                    kind: "arbitrage_carnet", titre: titre.clone(), gain: par_action * n as f64,
                    urgent: false, executable: true, risque: "aucun (sans risque)".into(),
                    texte: format!(
                        "Arbitrage {titre} : un joueur achète à {prix} alors que le cours est {cours}. \
                         Achète {n} au marché et vends-les-lui : gain d'environ {:.0} après frais.",
                        par_action * n as f64),
                });
            }
        }

        // 2. Capture de dividende juste avant le versement.
        let bp: i64 = t.get("dividende_bp");
        let avant_versement = t.get::<i64, _>("div_at") + INTERVALLE_DIVIDENDE_SECS - now;
        if bp > 0 && avant_versement > 0 && avant_versement <= DIVIDENDE_FENETRE_SECS {
            let par_action = (cours * bp / 10_000).max(1);
            if q > 0 {
                liste.push(Conseil {
                    kind: "garder", titre: titre.clone(), gain: (q * par_action) as f64, urgent: false,
                    executable: false, risque: "faible".into(),
                    texte: format!("Garde tes {q} {titre} : dividende de {} dans {} min {:02} s.", q * par_action, avant_versement / 60, avant_versement % 60),
                });
            } else if q == 0 {
                let n = (solde as f64 * 0.9 / (cours as f64 * 1.001)).floor() as i64;
                let gain = (n * par_action) as f64 - n as f64 * cours as f64 * 0.002;
                let ecart = sigma * ((avant_versement as f64 / 15.0).sqrt()) * cours as f64 * n as f64;
                if n >= 1 && gain > 0.0 {
                    liste.push(Conseil {
                        kind: "achat_dividende", titre: titre.clone(), gain, urgent: false, executable: true,
                        risque: format!("moyen (le cours peut bouger de ±{ecart:.0} en attendant)"),
                        texte: format!(
                            "Dividende {titre} dans {} min {:02} s : {par_action} par action. Achète {n} maintenant, \
                             gain d'environ {gain:.0} après frais, puis revends après le versement.",
                            avant_versement / 60, avant_versement % 60),
                    });
                }
            }
        }

        // 3. Protections.
        if q < 0 && cours as f64 >= 1.6 * pru {
            liste.push(Conseil {
                kind: "proteger_decouvert", titre: titre.clone(), gain: marge as f64 * 0.0, urgent: true, executable: true,
                risque: "perte de toute la marge à 2x le prix de départ".into(),
                texte: format!("URGENT {titre} : ton découvert (départ {pru:.0}) est à {cours} ; liquidation à {:.0}. Rachète maintenant.", pru * 2.0),
            });
        }
        if q > 0 {
            let stop: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ordres_bourse WHERE account_id = ? AND titre = ? AND sens = 'vente' AND genre = 'stop'")
                .bind(compte).bind(&titre).fetch_one(&mut *c).await?;
            if stop == 0 {
                liste.push(Conseil {
                    kind: "stop_loss", titre: titre.clone(), gain: 0.0, urgent: false, executable: true,
                    risque: "limite la perte".into(),
                    texte: format!("Protège tes {q} {titre} : stop de vente à {} (92 % du cours).", (cours * 92 / 100).max(1)),
                });
            }
        }
    }

    // Levier trop proche de la liquidation.
    let dette: i64 = sqlx::query_scalar("SELECT dette FROM marge_bourse WHERE account_id = ?")
        .bind(compte).fetch_optional(&mut *c).await?.unwrap_or(0);
    if dette > 0 {
        let valeur: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(p.quantite * a.cours), 0) FROM positions_bourse p \
                JOIN actions_bourse a ON a.titre = p.titre WHERE p.account_id = ? AND p.quantite > 0")
            .bind(compte).fetch_one(&mut *c).await?;
        if dette * 100 > valeur * 65 {
            liste.push(Conseil {
                kind: "reduire_levier", titre: String::new(), gain: 0.0, urgent: true, executable: true,
                risque: "liquidation de tout le portefeuille à 80 % de dette".into(),
                texte: format!("URGENT : dette {dette} pour {valeur} de titres (liquidation à 80 %). Vends une partie pour la réduire."),
            });
        }
    }

    liste.sort_by(|a, b| b.urgent.cmp(&a.urgent).then(b.gain.partial_cmp(&a.gain).unwrap_or(std::cmp::Ordering::Equal)));
    if liste.is_empty() {
        // Prochain versement le plus intéressant, pour dire quoi attendre.
        let prochain = titres
            .iter()
            .filter(|t| t.get::<i64, _>("dividende_bp") > 0)
            .map(|t| (t.get::<i64, _>("div_at") + INTERVALLE_DIVIDENDE_SECS - now, t))
            .filter(|(reste, _)| *reste > 0)
            .min_by_key(|(reste, _)| *reste);
        let attente = prochain.map_or(String::new(), |(reste, t)| {
            format!(
                " Prochain versement : {} dans {} min {:02} s ({} % du cours par action) ; le conseiller te le proposera \
                 dans la dernière fenêtre de {} min.",
                t.get::<String, _>("titre"), reste / 60, reste % 60,
                t.get::<i64, _>("dividende_bp") as f64 / 100.0, DIVIDENDE_FENETRE_SECS / 60,
            )
        });
        liste.push(Conseil {
            kind: "aucune", titre: String::new(), gain: 0.0, urgent: false, executable: false, risque: "-".into(),
            texte: format!(
                "Aucune opportunité à espérance positive pour l'instant : les cours sont aléatoires, une position \
                 de plus n'a pas d'avantage.{attente} Le cash ne perd rien."),
        });
    }
    Ok(liste)
}

/// Exécute le conseil demandé (recalculé ici : on ne fait jamais confiance au client).
pub async fn executer(tx: &mut Tx<'_>, compte: i64, kind: &str, titre: &str) -> Result<String, sqlx::Error> {
    let liste = conseils(&mut **tx, compte).await?;
    let conseil = liste
        .iter()
        .find(|c| c.kind == kind && c.titre == titre && c.executable)
        .ok_or_else(|| erreur("Opportunité disparue : demandez un nouveau conseil"))?
        .clone();

    match kind {
        "arbitrage_carnet" => {
            // Recalcule les quantités sur l'état exact du carnet.
            let cours: i64 = sqlx::query_scalar("SELECT cours FROM actions_bourse WHERE titre = ?").bind(titre).fetch_one(&mut **tx).await?;
            let solde = argent(&mut **tx, compte).await?;
            let (q0, _, _) = position(tx, compte, titre).await?;
            if let Some((prix, dispo)) = meilleur_niveau(&mut **tx, compte, titre, true, cours).await? {
                let n = dispo.min(solde / (prix + 1));
                super::bourse_carnet::agir(tx, compte, "bourse_book_order", &json!({"titre": titre, "sens": "achat", "prix": prix, "quantite": n})).await?;
                if position(tx, compte, titre).await?.0 - q0 != n {
                    return Err(erreur("Opportunité disparue"));
                }
                return vendre(tx, compte, titre, n).await.map(|m| format!("Arbitrage : {n} achetée(s) au carnet à {prix}. {m}"));
            }
            if let Some((prix, dispo)) = meilleur_niveau(&mut **tx, compte, titre, false, cours).await? {
                let n = dispo.min(solde / (cours + 1));
                acheter(tx, compte, titre, n, 1).await?;
                super::bourse_carnet::agir(tx, compte, "bourse_book_order", &json!({"titre": titre, "sens": "vente", "prix": prix, "quantite": n})).await?;
                if position(tx, compte, titre).await?.0 != q0 {
                    return Err(erreur("Opportunité disparue"));
                }
                return Ok(format!("Arbitrage : {n} achetée(s) au marché et revendue(s) à {prix} à un joueur."));
            }
            Err(erreur("Opportunité disparue"))
        }
        "achat_dividende" => {
            let cours: i64 = sqlx::query_scalar("SELECT cours FROM actions_bourse WHERE titre = ?").bind(titre).fetch_one(&mut **tx).await?;
            let solde = argent(&mut **tx, compte).await?;
            let n = (solde as f64 * 0.9 / (cours as f64 * 1.001)).floor() as i64;
            acheter(tx, compte, titre, n, 1).await
        }
        "proteger_decouvert" => {
            let (q, _, _) = position(tx, compte, titre).await?;
            racheter(tx, compte, titre, -q).await
        }
        "stop_loss" => {
            let (q, _, _) = position(tx, compte, titre).await?;
            let cours: i64 = sqlx::query_scalar("SELECT cours FROM actions_bourse WHERE titre = ?").bind(titre).fetch_one(&mut **tx).await?;
            let prix = (cours * 92 / 100).max(1);
            sqlx::query("INSERT INTO ordres_bourse (account_id, titre, sens, genre, prix, quantite) VALUES (?, ?, 'vente', 'stop', ?, ?)")
                .bind(compte).bind(titre).bind(prix).bind(q).execute(&mut **tx).await?;
            Ok(format!("Stop de vente placé : {q} {titre} à {prix}"))
        }
        "reduire_levier" => {
            let mut ventes = Vec::new();
            for _ in 0..5 {
                let dette: i64 = sqlx::query_scalar("SELECT dette FROM marge_bourse WHERE account_id = ?")
                    .bind(compte).fetch_optional(&mut **tx).await?.unwrap_or(0);
                let valeur: i64 = sqlx::query_scalar("SELECT COALESCE(SUM(p.quantite * a.cours), 0) FROM positions_bourse p \
                        JOIN actions_bourse a ON a.titre = p.titre WHERE p.account_id = ? AND p.quantite > 0")
                    .bind(compte).fetch_one(&mut **tx).await?;
                if dette * 2 <= valeur {
                    break;
                }
                let gros = sqlx::query("SELECT p.titre, p.quantite, a.cours FROM positions_bourse p \
                        JOIN actions_bourse a ON a.titre = p.titre WHERE p.account_id = ? AND p.quantite > 0 \
                        ORDER BY p.quantite * a.cours DESC LIMIT 1")
                    .bind(compte).fetch_optional(&mut **tx).await?;
                let Some(g) = gros else { break };
                let (t, q, c): (String, i64, i64) = (g.get("titre"), g.get("quantite"), g.get("cours"));
                let n = q.min(((2 * dette - valeur) as f64 / c as f64).ceil() as i64).max(1);
                ventes.push(vendre(tx, compte, &t, n).await?);
            }
            Ok(if ventes.is_empty() { "Rien à vendre".to_string() } else { ventes.join(" ; ") })
        }
        _ => Err(erreur(&format!("Pas d'action pour : {}", conseil.texte))),
    }
}

// ---------------------------------------------------------------- salon

pub async fn envoyer(tx: &mut Tx<'_>, compte: i64, texte: &str) -> Result<String, sqlx::Error> {
    if !autorise(compte) {
        return Err(erreur("Salon réservé aux comptes 1 et 2"));
    }
    let texte: String = texte.trim().chars().take(TAILLE_MAX_MESSAGE).collect();
    if texte.is_empty() {
        return Err(erreur("Message vide"));
    }
    let nom: String = sqlx::query_scalar("SELECT account_name FROM accounts WHERE account_id = ?")
        .bind(compte).fetch_one(&mut **tx).await?;
    poster(&mut **tx, &nom, &texte).await?;

    // Le Conseiller répond quand on s'adresse à lui (question, demande, « conseil »).
    if s_adresse_au_conseiller(&texte) {
        let reponse = repondre(&mut **tx, compte, &nom, &texte).await?;
        poster(&mut **tx, "Conseiller", &reponse).await?;
    }
    Ok(String::new())
}

/// Minuscules sans accents, pour reconnaître les mots-clés.
fn simplifier(texte: &str) -> String {
    texte
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'à' | 'â' | 'ä' => 'a',
            'î' | 'ï' => 'i',
            'ô' | 'ö' => 'o',
            'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            '’' => '\'',
            autre => autre,
        })
        .collect()
}

/// Question ou demande (pas la simple conversation entre amis).
fn s_adresse_au_conseiller(texte: &str) -> bool {
    let t = simplifier(texte);
    t.contains('?')
        || t.contains("conseil")
        || t.contains("aide")
        || t.contains("explique")
        || [
            "comment", "pourquoi", "quoi", "quel", "combien", "est-ce", "peux", "puis-je", "ou ", "quand",
            "qu'est", "c'est quoi", "dis-moi",
        ]
        .iter()
        .any(|m| t.starts_with(m) || t.contains(&format!(" {m}")))
}

const SUJETS: &str = "dividendes, levier, vente à découvert, options, carnet entre joueurs, ordres stop/limite, \
frais, cours des titres, ton portefeuille, ou « conseil » pour l'action la plus rentable";

fn pourcent(bp: i64) -> String {
    format!("{:.2} %", bp as f64 / 100.0)
}

fn duree(secs: i64) -> String {
    format!("{} min {:02} s", secs / 60, secs % 60)
}

/// Réponse du Conseiller à une question, avec les chiffres du joueur.
async fn repondre(c: &mut SqliteConnection, compte: i64, nom: &str, texte: &str) -> Result<String, sqlx::Error> {
    let t = simplifier(texte);
    let a = |mots: &[&str]| mots.iter().any(|m| t.contains(m));
    let now = maintenant(c).await?;
    let solde = argent(c, compte).await?;
    let titres = sqlx::query(
        "SELECT a.titre, a.cours, a.volatilite, a.dividende_bp, a.div_at, COALESCE(p.quantite, 0) AS q, \
                COALESCE(p.prix_moyen, 0.0) AS pru \
         FROM actions_bourse a LEFT JOIN positions_bourse p ON p.titre = a.titre AND p.account_id = ? \
         ORDER BY a.rowid",
    )
    .bind(compte)
    .fetch_all(&mut *c)
    .await?;
    let intervalle_min = INTERVALLE_DIVIDENDE_SECS / 60;

    if a(&["dividende", "versement", "rente", "revenu", "verse"]) {
        // Le titre cité, sinon celui qui rapporte le plus.
        let choisi = titres
            .iter()
            .find(|r| t.contains(&simplifier(&r.get::<String, _>("titre"))))
            .or_else(|| titres.iter().max_by_key(|r| r.get::<i64, _>("dividende_bp")))
            .expect("au moins un titre");
        let (titre, cours, bp): (String, i64, i64) = (choisi.get("titre"), choisi.get("cours"), choisi.get("dividende_bp"));
        let reste = (choisi.get::<i64, _>("div_at") + INTERVALLE_DIVIDENDE_SECS - now).max(0);
        let par_action = (cours * bp / 10_000).max(1);
        let n = (solde as f64 * 0.9 / (cours as f64 * 1.001)).floor() as i64;
        let q: i64 = choisi.get("q");
        let mut r = format!(
            "Un dividende est de l'argent versé automatiquement à celui qui détient le titre, toutes les {intervalle_min} minutes. \
             Pour en recevoir : onglet Ordres, choisis le titre, une quantité, puis « Acheter », et garde les actions jusqu'au versement. \
             {titre} verse {} du cours, soit {par_action} par action ; prochain versement dans {}. ",
            pourcent(bp), duree(reste));
        if q > 0 {
            r.push_str(&format!("Tu en détiens {q} : tu recevras {}. ", q * par_action));
        } else {
            r.push_str(&format!(
                "Avec tes {solde} tu peux en acheter {n} : versement d'environ {} (frais 0,2 % aller-retour). ",
                n * par_action));
        }
        let mut classes: Vec<(i64, String)> = titres.iter().map(|r| (r.get("dividende_bp"), r.get("titre"))).collect();
        classes.sort_by(|x, y| y.0.cmp(&x.0));
        r.push_str(&format!(
            "Meilleurs rendements : {}. Plus tu détiens d'actions, plus tu reçois ; vendre avant le versement te le fait perdre.",
            classes.iter().take(3).map(|(bp, n)| format!("{n} {}", pourcent(*bp))).collect::<Vec<_>>().join(", ")));
        return Ok(r);
    }
    if a(&["levier", "emprunt", "marge", "dette"]) {
        let dette: i64 = sqlx::query_scalar("SELECT dette FROM marge_bourse WHERE account_id = ?")
            .bind(compte).fetch_optional(&mut *c).await?.unwrap_or(0);
        return Ok(format!(
            "Le levier (x2 ou x3, dans Ordres à côté de « Acheter ») te prête de l'argent pour acheter plus : gains ET pertes sont multipliés. \
             La dette coûte 0,01 % par période de 15 s et est remboursée en premier quand tu vends. Si elle dépasse 80 % de la valeur de tes titres, \
             tout est vendu de force. Ta dette actuelle : {dette}."));
    }
    if a(&["decouvert", "short", "baisse", "parier"]) {
        return Ok("La vente à découvert (« Vendre à découvert » dans Ordres) parie sur une baisse : tu vends des actions que tu n'as pas, \
             en bloquant une marge égale à leur valeur. Si le cours baisse, tu rachètes moins cher et gagnes l'écart ; s'il monte, tu perds. \
             Si le cours double, la position est fermée et la marge perdue. Les dividendes sont payés sur ta marge. \
             Un stop d'achat ferme automatiquement ta position quand le cours atteint ton prix.".into());
    }
    if a(&["option", "call", "put", "strike"]) {
        return Ok("Une option est un droit payé d'avance (la prime). Call : tu gagnes si le cours dépasse le strike ; put : s'il passe dessous. \
             1 option = 1 action, échéance 5, 15 ou 60 minutes, réglée en argent. Ta perte maximale est la prime. \
             Onglet Options : « Demander la prime » donne le prix avant d'acheter ; tu peux revendre avant l'échéance (écart de 2 %).".into());
    }
    if a(&["carnet", "joueur", "ami", "echange"]) {
        return Ok("Le carnet entre joueurs te laisse fixer ton prix : ton ordre croise ceux des autres joueurs, au prix de celui qui attendait, \
             sinon il attend. L'argent (achat) ou les actions (vente) sont mis de côté en attendant. Seul celui qui croise paie les frais. \
             Si un joueur vend sous le cours, le conseiller te propose l'arbitrage.".into());
    }
    if a(&["stop", "limite", "ordre", "loss", "protege"]) {
        return Ok("Ordres automatiques (Ordres → type d'ordre) : stop de vente = vend si le cours descend à ton prix (limite la perte) ; \
             limite de vente = vend si le cours monte à ton prix (prend le gain) ; limite d'achat = achète si le cours descend à ton prix ; \
             stop d'achat = ferme un découvert si le cours monte. Ils s'exécutent au cours du moment.".into());
    }
    if a(&["frais", "courtage", "commission"]) {
        return Ok("Chaque achat, vente, rachat, option ou ordre croisé coûte 0,1 % du montant (1 minimum). Les ordres déposés au carnet ne \
             coûtent rien à celui qui attend. C'est pour ça qu'un gain doit dépasser 0,2 % pour couvrir l'aller-retour.".into());
    }
    if a(&["portefeuille", "solde", "patrimoine", "combien j'ai", "mon argent", "mes actions", "ma position", "mes titres"]) {
        let mut detail = Vec::new();
        for r in &titres {
            let q: i64 = r.get("q");
            if q != 0 {
                let gain = (q as f64 * (r.get::<i64, _>("cours") as f64 - r.get::<f64, _>("pru"))).round() as i64;
                detail.push(format!("{q} {} ({gain:+})", r.get::<String, _>("titre")));
            }
        }
        return Ok(format!(
            "{nom}, tu as {solde} en argent. Positions : {}.",
            if detail.is_empty() { "aucune".to_string() } else { detail.join(", ") }));
    }
    if a(&["cours", "prix", "titre", "liste", "quelles actions", "quels titres"]) && !a(&["conseil", "rentable"]) {
        let lignes: Vec<String> = titres
            .iter()
            .map(|r| format!(
                "{} {} (volatilité {} %, dividende {})",
                r.get::<String, _>("titre"), r.get::<i64, _>("cours"), r.get::<i64, _>("volatilite"),
                pourcent(r.get("dividende_bp"))))
            .collect();
        return Ok(format!("Titres : {}.", lignes.join(" ; ")));
    }
    if a(&["conseil", "rentable", "meilleur", "opportunit", "gagner", "que faire", "quoi faire", "analyse", "investir", "acheter"]) {
        let liste = conseils(c, compte).await?;
        let mut r = format!("Conseil pour {nom} : {}", liste[0].texte);
        for autre in liste.iter().skip(1).take(2) {
            r.push_str(&format!("\nEnsuite : {}", autre.texte));
        }
        return Ok(r);
    }
    Ok(format!("Je n'ai pas compris la question. Je peux t'expliquer : {SUJETS}."))
}

async fn poster(c: &mut SqliteConnection, nom: &str, texte: &str) -> Result<(), sqlx::Error> {
    sqlx::query("INSERT INTO chat_bourse (nom, texte) VALUES (?, ?)").bind(nom).bind(texte).execute(&mut *c).await?;
    sqlx::query("DELETE FROM chat_bourse WHERE id <= (SELECT MAX(id) FROM chat_bourse) - ?").bind(MESSAGES_GARDES).execute(&mut *c).await?;
    Ok(())
}

/// Messages récents et conseils, pour les comptes autorisés.
pub async fn vue(c: &mut SqliteConnection, compte: i64) -> Result<Value, sqlx::Error> {
    let messages: Vec<Value> = sqlx::query("SELECT nom, texte, at FROM chat_bourse ORDER BY id ASC")
        .fetch_all(&mut *c)
        .await?
        .iter()
        .map(|m| json!({ "nom": m.get::<String, _>("nom"), "texte": m.get::<String, _>("texte"), "at": m.get::<i64, _>("at") }))
        .collect();
    let liste = conseils(c, compte).await?;
    Ok(json!({
        "messages": messages,
        "conseil": liste[0].json(),
        "autres": liste.iter().skip(1).map(Conseil::json).collect::<Vec<_>>(),
    }))
}

#[allow(dead_code)]
fn _utilise(m: i64) -> i64 {
    frais(m)
}
