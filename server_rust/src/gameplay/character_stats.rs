//! Stats de personnage : valeurs de base par classe, calcul des valeurs
//! derivees, persistance dans la table `character_stats`.

use serde_json::{json, Value};
use sqlx::{Row, SqlitePool};

/// Valeurs de depart d'une classe.
pub struct ClassBase {
    pub strength: i64,
    pub dex: i64,
    pub con: i64,
    pub int: i64,
    pub sag: i64,
    pub cha: i64,
    pub portee: i64,
    pub precision: i64,
}

/// Valeurs de depart de chaque classe (precision = base, + SAG/2 au calcul).
/// Une classe inconnue retombe sur un profil neutre.
pub fn class_base(class: &str) -> ClassBase {
    match class {
        "Mage" => ClassBase { strength: 10, dex: 10, con: 13, int: 20, sag: 15, cha: 10, portee: 15, precision: 10 },
        "Druide" => ClassBase { strength: 10, dex: 12, con: 14, int: 14, sag: 20, cha: 12, portee: 12, precision: 12 },
        "Prêtre" => ClassBase { strength: 11, dex: 10, con: 14, int: 15, sag: 20, cha: 14, portee: 10, precision: 11 },
        "Nécromancien" => ClassBase { strength: 8, dex: 10, con: 12, int: 20, sag: 16, cha: 12, portee: 14, precision: 10 },
        "Sorcier" => ClassBase { strength: 8, dex: 11, con: 12, int: 19, sag: 14, cha: 14, portee: 14, precision: 10 },
        "Épéiste" => ClassBase { strength: 17, dex: 16, con: 14, int: 8, sag: 11, cha: 12, portee: 3, precision: 12 },
        "Chevalier lourd" => ClassBase { strength: 18, dex: 8, con: 18, int: 8, sag: 10, cha: 12, portee: 2, precision: 9 },
        "Chevalier" => ClassBase { strength: 16, dex: 11, con: 16, int: 9, sag: 11, cha: 14, portee: 3, precision: 10 },
        "Soldat d'infanterie" => ClassBase { strength: 15, dex: 12, con: 16, int: 9, sag: 12, cha: 10, portee: 10, precision: 12 },
        "Soldat de cavalerie" => ClassBase { strength: 15, dex: 15, con: 14, int: 9, sag: 11, cha: 12, portee: 4, precision: 11 },
        "Gendarme" => ClassBase { strength: 14, dex: 13, con: 15, int: 11, sag: 13, cha: 14, portee: 12, precision: 12 },
        "Force spéciale d'intervention" => ClassBase { strength: 15, dex: 16, con: 15, int: 12, sag: 14, cha: 10, portee: 20, precision: 14 },
        "Voleur" => ClassBase { strength: 11, dex: 20, con: 11, int: 12, sag: 12, cha: 13, portee: 6, precision: 13 },
        "Assassin" => ClassBase { strength: 13, dex: 19, con: 11, int: 11, sag: 14, cha: 9, portee: 4, precision: 15 },
        "Archer" => ClassBase { strength: 11, dex: 19, con: 12, int: 10, sag: 16, cha: 10, portee: 25, precision: 15 },
        _ => ClassBase { strength: 10, dex: 10, con: 10, int: 10, sag: 10, cha: 10, portee: 10, precision: 10 },
    }
}

/// Comptes (account_id) autorises a recevoir les affixes cheates.
const COMPTES_AUTORISES: [i64; 2] = [1, 2];

/// Affixes cheates (noms provisoires, aucun effet de jeu encore branche).
const AFFIXS_CHEAT: [&str; 3] = ["Invincible", "Mana infini", "Critique divin"];

/// XP necessaire pour passer du niveau `niv` au suivant.
fn xp_pour_niveau(niv: i64) -> i64 {
    100 * niv
}

/// Cree la ligne si elle manque, puis renvoie les stats completes en JSON.
pub async fn snapshot(pool: &SqlitePool, account_id: i64) -> Result<Value, sqlx::Error> {
    let (class, name): (String, String) =
        sqlx::query_as("SELECT class_name, account_name FROM accounts WHERE account_id = ?")
            .bind(account_id)
            .fetch_one(pool)
            .await?;

    let b = class_base(&class);
    let hp0 = 15.0 + b.con as f64 / 2.0;
    let mp0 = 2.0 * b.int as f64;

    sqlx::query(
        r#"
        INSERT OR IGNORE INTO character_stats (
            account_id, stat_for, stat_dex, stat_con, stat_int, stat_sag, stat_cha,
            hp, mp, bouff, portee, precision_base
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 20, ?, ?)
        "#,
    )
    .bind(account_id)
    .bind(b.strength).bind(b.dex).bind(b.con).bind(b.int).bind(b.sag).bind(b.cha)
    .bind(hp0).bind(mp0)
    .bind(b.portee).bind(b.precision)
    .execute(pool)
    .await?;

    if COMPTES_AUTORISES.contains(&account_id) {
        sqlx::query("UPDATE character_stats SET affixs = ? WHERE account_id = ? AND affixs = '[]'")
            .bind(json!(AFFIXS_CHEAT).to_string())
            .bind(account_id)
            .execute(pool)
            .await?;
    }

    let r = sqlx::query("SELECT * FROM character_stats WHERE account_id = ?")
        .bind(account_id)
        .fetch_one(pool)
        .await?;

    // Stats des objets equipes (et en etat) : elles s'ajoutent a celles du
    // personnage (voir `equipement::bonus_stats`).
    let equipe = crate::gameplay::equipement::bonus_stats(pool, account_id).await?;
    // Objets portes et leur durabilite (barres d'usure du client).
    let portes = crate::gameplay::equipement::portes(pool, account_id).await?;
    let bonus = |cle: &str| equipe.get(cle).copied().unwrap_or(0) as f64;

    let g = |c: &str| r.get::<i64, _>(c) as f64;
    let (f, dex, con, int, sag, cha) = (
        g("stat_for") + bonus("FOR"),
        g("stat_dex") + bonus("DEX"),
        g("stat_con") + bonus("CON"),
        g("stat_int") + bonus("INT"),
        g("stat_sag") + bonus("SAG"),
        g("stat_cha") + bonus("CHA"),
    );
    let niv = r.get::<i64, _>("niv");
    let n = niv as f64;

    let affixs: Value = serde_json::from_str(&r.get::<String, _>("affixs")).unwrap_or(json!([]));

    let hp_max = 15.0 + con / 2.0 + bonus("HP_max");
    let mp_max = 2.0 * int + bonus("Mana_max");
    let bouff_max = 20.0;

    Ok(json!({
        "ok": true,
        "nom": name,
        "classe": class,
        "niv": niv,
        "xp": r.get::<i64, _>("xp"),
        "xp_suivant": xp_pour_niveau(niv),
        "points_competence": r.get::<i64, _>("points_competence"),
        "FOR": f, "DEX": dex, "CON": con, "INT": int, "SAG": sag, "CHA": cha,
        "DEF": 10.0 + dex + bonus("DEF"),
        "hp": r.get::<f64, _>("hp").min(hp_max), "hp_max": hp_max,
        "mp": r.get::<f64, _>("mp").min(mp_max), "mp_max": mp_max,
        "bouff": r.get::<f64, _>("bouff").min(bouff_max), "bouff_max": bouff_max,
        "vitesse": dex + bonus("vitesse"),
        "att_contact": f + n,
        "att_distance": dex + n,
        "att_magique": int + n,
        "att_explosive": sag + n,
        "res_elements": 2.0 + con / 2.0,
        "res_poisons": 1.0 + con / 2.0,
        "portee": r.get::<i64, _>("portee") as f64 + bonus("portee"),
        "precision": r.get::<i64, _>("precision_base") as f64 + sag / 2.0 + bonus("precision"),
        "taux_critique": r.get::<f64, _>("taux_critique"),
        "critique": r.get::<f64, _>("critique"),
        "foudre": r.get::<i64, _>("res_foudre"),
        "poison": r.get::<i64, _>("res_poison"),
        "feu": r.get::<i64, _>("res_feu"),
        "glace": r.get::<i64, _>("res_glace"),
        "affixs": affixs,
        "equipement": portes,
    }))
}

/// Ajoute de l'XP et gere les passages de niveau : +20 % de HP_max, MP_max et
/// bouff_max (plafonnes) et +0,1 % de taux de critique par niveau.
/// Pas encore appelee : le projet n'a pas de combat.
#[allow(dead_code)]
pub async fn add_xp(pool: &SqlitePool, account_id: i64, amount: i64) -> Result<(), sqlx::Error> {
    snapshot(pool, account_id).await?; // garantit l'existence de la ligne

    let mut tx = pool.begin().await?;
    let r = sqlx::query("SELECT niv, xp, stat_con, stat_int FROM character_stats WHERE account_id = ?")
        .bind(account_id)
        .fetch_one(&mut *tx)
        .await?;
    let (mut niv, mut xp) = (r.get::<i64, _>("niv"), r.get::<i64, _>("xp") + amount.max(0));
    let (con, int) = (r.get::<i64, _>("stat_con") as f64, r.get::<i64, _>("stat_int") as f64);
    let (hp_max, mp_max) = (15.0 + con / 2.0, 2.0 * int);

    let mut gains = 0;
    while xp >= xp_pour_niveau(niv) {
        xp -= xp_pour_niveau(niv);
        niv += 1;
        gains += 1;
    }

    sqlx::query(
        r#"
        UPDATE character_stats SET
            niv = ?, xp = ?,
            points_competence = points_competence + ?,
            hp = MIN(?, hp + ? * 0.20 * ?),
            mp = MIN(?, mp + ? * 0.20 * ?),
            bouff = MIN(20, bouff + ? * 0.20 * 20),
            taux_critique = taux_critique + ? * 0.1
        WHERE account_id = ?
        "#,
    )
    .bind(niv).bind(xp)
    .bind(gains) // 1 point de competence par niveau (a ajuster)
    .bind(hp_max).bind(gains as f64).bind(hp_max)
    .bind(mp_max).bind(gains as f64).bind(mp_max)
    .bind(gains as f64)
    .bind(gains as f64)
    .bind(account_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await
}
