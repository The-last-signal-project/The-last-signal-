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


/// L'UNIQUE affixe du jeu : a chaque kill, les degats de chaque categorie
/// (contact, distance, armes a feu, magique) augmentent de 1 par exemplaire
/// de l'affixe. Les comptes autorises en recoivent un a la creation du
/// personnage, puis un de plus a chaque passage de niveau.
const COMPTES_AUTORISES: [i64; 2] = [1, 2];
/// « Mana » : +1 point de mana par minute et par exemplaire.
pub const AFFIXE_MANA: &str = "Mana";
pub const AFFIXE_MASSACRE: &str = "Massacre";

/// Affixes « Feu » (boule de feu) et « Soin » (+1 PV par minute). Jamais plus
/// de 2 exemplaires : le doublon double l'effet.
pub const AFFIXE_FEU: &str = "Feu";
pub const AFFIXE_SOIN: &str = "Soin";
pub const RANG_MAX_AFFIXE: i64 = 2;
/// « Portée » : +1 de portée par kill et par exemplaire.
pub const AFFIXE_PORTEE: &str = "Portée";

pub const COMPETENCE_BOULE_DE_FEU: &str = "Boule de feu niv 1";

/// Rang (0, 1 ou 2) de l'affixe « Feu » du personnage.
pub async fn rang_feu(pool: &SqlitePool, account_id: i64) -> Result<i64, sqlx::Error> {
    let affixs: Option<String> =
        sqlx::query_scalar("SELECT affixs FROM character_stats WHERE account_id = ?")
            .bind(account_id)
            .fetch_optional(pool)
            .await?;
    Ok(affixs.map_or(0, |a| compter_affixe(&a, AFFIXE_FEU)).min(RANG_MAX_AFFIXE))
}

/// Soin d'une minute. Retourne vrai si des PV ont été rendus (jamais à un mort).
pub async fn soigner(pool: &SqlitePool, account_id: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "UPDATE character_stats SET hp = MIN(hp_max_ref, hp + MIN(?1, \
             (SELECT COUNT(*) FROM json_each(affixs) WHERE value = ?2))) \
         WHERE account_id = ?3 AND hp > 0 AND hp < hp_max_ref \
           AND EXISTS (SELECT 1 FROM json_each(affixs) WHERE value = ?2)",
    )
    .bind(RANG_MAX_AFFIXE)
    .bind(AFFIXE_SOIN)
    .bind(account_id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Tire un affixe au hasard. « Feu », « Soin » et « Portée » s'arrêtent à 2
/// exemplaires ; « Massacre » s'empile sans limite.
fn tirer_affixe(deja: &[String]) -> String {
    let mut choix = vec![AFFIXE_MASSACRE];
    choix.extend([AFFIXE_FEU, AFFIXE_SOIN, AFFIXE_PORTEE, AFFIXE_MANA].into_iter().filter(|nom| {
        (deja.iter().filter(|a| a == nom).count() as i64) < RANG_MAX_AFFIXE
    }));
    choix[rand::RngExt::random_range(&mut rand::rng(), 0..choix.len())].to_string()
}

/// Un personnage de niveau N a exactement N affixes : un au niveau 1, puis un
/// tiré à chaque niveau. S'il en a trop (ancien système), tout est retiré au sort.
async fn completer_affixes(pool: &SqlitePool, account_id: i64) -> Result<(), sqlx::Error> {
    let r = sqlx::query("SELECT niv, affixs FROM character_stats WHERE account_id = ?")
        .bind(account_id)
        .fetch_one(pool)
        .await?;
    let niv = r.get::<i64, _>("niv").max(1) as usize;
    let avant: String = r.get("affixs");
    let mut affixs: Vec<String> = serde_json::from_str(&avant).unwrap_or_default();
    if affixs.len() == niv {
        return Ok(());
    }
    if affixs.len() > niv {
        affixs.clear();
    }
    while affixs.len() < niv {
        let nouveau = tirer_affixe(&affixs);
        affixs.push(nouveau);
    }
    // Sans effet si la liste a changé entre-temps.
    sqlx::query("UPDATE character_stats SET affixs = ? WHERE account_id = ? AND affixs = ?")
        .bind(json!(affixs).to_string())
        .bind(account_id)
        .bind(avant)
        .execute(pool)
        .await?;
    Ok(())
}

/// Mana d'une minute (affixe « Mana »). Vrai si du mana a été rendu.
pub async fn regenerer_mana(pool: &SqlitePool, account_id: i64) -> Result<bool, sqlx::Error> {
    let r = sqlx::query(
        "UPDATE character_stats SET mp = MIN(mp_max_ref, mp + MIN(?1, \
             (SELECT COUNT(*) FROM json_each(affixs) WHERE value = ?2))) \
         WHERE account_id = ?3 AND hp > 0 AND mp < mp_max_ref \
           AND EXISTS (SELECT 1 FROM json_each(affixs) WHERE value = ?2)",
    )
    .bind(RANG_MAX_AFFIXE)
    .bind(AFFIXE_MANA)
    .bind(account_id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

/// Aucune catégorie de dégâts ne descend sous cette valeur.
pub const DEGATS_MIN: i64 = 1;
pub const DEGATS_PAR_NIVEAU: i64 = 1;

/// Nombre d'exemplaires de `nom` dans la liste d'affixes (JSON).
pub fn compter_affixe(affixs_json: &str, nom: &str) -> i64 {
    serde_json::from_str::<Vec<String>>(affixs_json)
        .map(|liste| liste.iter().filter(|a| a.as_str() == nom).count() as i64)
        .unwrap_or(0)
}

/// Resultat d'un gain d'XP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResultatXp {
    pub niv_avant: i64,
    pub niv: i64,
    pub niveaux_gagnes: i64,
    /// Exemplaires de l'affixe gagnes (comptes autorises, 1 par niveau).
    pub affixes_gagnes: i64,
}

/// XP necessaire pour passer du niveau `niv` au suivant.
fn xp_pour_niveau(niv: i64) -> i64 {
    100 * niv
}

/// Remet une jauge a l'echelle quand son maximum change : la valeur courante
/// garde la meme proportion du maximum (valeur x nouveau max / ancien max).
/// Une seule requete atomique : un second appel concurrent ne la rejoue pas
/// (la reference est deja a jour). Reference a 0 : inconnue, on se contente
/// de la memoriser.
const SQL_AJUSTER_HP: &str = "UPDATE character_stats SET \
    hp = CASE WHEN hp_max_ref > 0 THEN MIN(?1, hp * ?1 / hp_max_ref) ELSE MIN(?1, hp) END, \
    hp_max_ref = ?1 WHERE account_id = ?2 AND hp_max_ref <> ?1";

const SQL_AJUSTER_MP: &str = "UPDATE character_stats SET \
    mp = CASE WHEN mp_max_ref > 0 THEN MIN(?1, mp * ?1 / mp_max_ref) ELSE MIN(?1, mp) END, \
    mp_max_ref = ?1 WHERE account_id = ?2 AND mp_max_ref <> ?1";

const SQL_AJUSTER_BOUFF: &str = "UPDATE character_stats SET \
    bouff = CASE WHEN bouff_max_ref > 0 THEN MIN(?1, bouff * ?1 / bouff_max_ref) ELSE MIN(?1, bouff) END, \
    bouff_max_ref = ?1 WHERE account_id = ?2 AND bouff_max_ref <> ?1";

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
            hp, mp, bouff, hp_max_ref, mp_max_ref, bouff_max_ref, portee, precision_base
        ) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, 20, ?, ?, 20, ?, ?)
        "#,
    )
    .bind(account_id)
    .bind(b.strength).bind(b.dex).bind(b.con).bind(b.int).bind(b.sag).bind(b.cha)
    .bind(hp0).bind(mp0)
    // Maximums de depart : la jauge commence pleine, a l'echelle de ce maximum.
    .bind(hp0).bind(mp0)
    .bind(b.portee).bind(b.precision)
    .execute(pool)
    .await?;

    // L'affixe « Vitesse » n'existe plus : retiré des personnages qui l'ont reçu.
    sqlx::query(
        "UPDATE character_stats \
         SET affixs = (SELECT json_group_array(value) FROM json_each(affixs) WHERE value <> 'Vitesse') \
         WHERE account_id = ? \
           AND EXISTS (SELECT 1 FROM json_each(affixs) WHERE value = 'Vitesse')",
    )
    .bind(account_id)
    .execute(pool)
    .await?;

    if COMPTES_AUTORISES.contains(&account_id) {
        completer_affixes(pool, account_id).await?;
    } else {
        // Réservés aux comptes 1 et 2 : retirés aux autres.
        sqlx::query("UPDATE character_stats SET affixs = '[]' WHERE account_id = ? AND affixs <> '[]'")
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
    // Points d'armure et degats des armes equipees.
    let apports = crate::gameplay::equipement::contributions(pool, account_id).await?;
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

    // Quand un maximum change (equipement, niveau d'un objet, constitution...),
    // la jauge garde sa proportion : a moitie pleine, elle reste a moitie pleine.
    for (sql, maximum) in [
        (SQL_AJUSTER_HP, hp_max),
        (SQL_AJUSTER_MP, mp_max),
        (SQL_AJUSTER_BOUFF, bouff_max),
    ] {
        sqlx::query(sql)
            .bind(maximum)
            .bind(account_id)
            .execute(pool)
            .await?;
    }

    // Valeurs courantes apres mise a l'echelle.
    let (hp, mp, bouff): (f64, f64, f64) =
        sqlx::query_as("SELECT hp, mp, bouff FROM character_stats WHERE account_id = ?")
            .bind(account_id)
            .fetch_one(pool)
            .await?;

    let mut stats = json!({
        "ok": true,
        "nom": name,
        "classe": class,
        "niv": niv,
        "xp": r.get::<i64, _>("xp"),
        "xp_suivant": xp_pour_niveau(niv),
        "points_competence": r.get::<i64, _>("points_competence"),
        "FOR": f, "DEX": dex, "CON": con, "INT": int, "SAG": sag, "CHA": cha,
        // Chaque point d'armure ajoute 1/2 de DEF.
        "points_armure": apports.points_armure,
        "DEF": 10.0 + dex + bonus("DEF") + apports.points_armure as f64 / 2.0,
        "hp": hp.min(hp_max), "hp_max": hp_max,
        "mp": mp.min(mp_max), "mp_max": mp_max,
        "bouff": bouff.min(bouff_max), "bouff_max": bouff_max,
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
        // 1 au niveau 1, puis +1 par niveau.
        "critique": r.get::<i64, _>("niv") as f64 + r.get::<f64, _>("critique"),
        "foudre": r.get::<i64, _>("res_foudre"),
        "poison": r.get::<i64, _>("res_poison"),
        "feu": r.get::<i64, _>("res_feu"),
        "glace": r.get::<i64, _>("res_glace"),
        "affixs": affixs,
        "competences": [COMPETENCE_BOULE_DE_FEU],
        "equipement": portes,
    });

    // Degats par categorie : bonus des kills + armes equipees. Ils sont
    // separes des jets d'attaque (att_*) ci-dessus. (Deuxieme bloc : un seul
    // json! aurait trop de cles pour la limite de recursion de la macro.)
    // +1 de dégâts dans chaque catégorie par niveau au-dessus du premier.
    let bonus_niveau = (r.get::<i64, _>("niv") - 1).max(0) * DEGATS_PAR_NIVEAU;
    let degats = json!({
        "degats_contact": (r.get::<i64, _>("bonus_degats_contact") + apports.degats_contact).max(DEGATS_MIN) + bonus_niveau,
        "degats_distance": (r.get::<i64, _>("bonus_degats_distance") + apports.degats_distance).max(DEGATS_MIN) + bonus_niveau,
        "degats_feu": (r.get::<i64, _>("bonus_degats_feu") + apports.degats_feu).max(DEGATS_MIN) + bonus_niveau,
        "degats_magique": (r.get::<i64, _>("bonus_degats_magique") + apports.degats_magique).max(DEGATS_MIN) + bonus_niveau,
    });

    if let (Some(cible), Some(ajout)) = (stats.as_object_mut(), degats.as_object()) {
        cible.extend(ajout.clone());
    }

    Ok(stats)
}

/// Ajoute de l'XP et gere les passages de niveau. A chaque niveau gagne :
/// +20 % de HP_max, MP_max et bouff_max (plafonnes), +0,1 % de taux de
/// critique, et, pour les comptes autorises, un exemplaire de l'affixe.
pub async fn add_xp(
    pool: &SqlitePool,
    account_id: i64,
    amount: i64,
) -> Result<ResultatXp, sqlx::Error> {
    // Garantit l'existence de la ligne et la mise a l'echelle des jauges ; les
    // maximums reels (equipement compris) servent de plafond ci-dessous.
    let stats = snapshot(pool, account_id).await?;
    let hp_max = stats["hp_max"].as_f64().unwrap_or(1.0);
    let mp_max = stats["mp_max"].as_f64().unwrap_or(0.0);

    let mut tx = pool.begin().await?;
    let r = sqlx::query("SELECT niv, xp, affixs FROM character_stats WHERE account_id = ?")
        .bind(account_id)
        .fetch_one(&mut *tx)
        .await?;
    let niv_avant = r.get::<i64, _>("niv");
    let (mut niv, mut xp) = (niv_avant, r.get::<i64, _>("xp") + amount.max(0));

    let mut gains = 0;
    while xp >= xp_pour_niveau(niv) {
        xp -= xp_pour_niveau(niv);
        niv += 1;
        gains += 1;
    }

    // Un affixe tiré au sort par niveau gagne, pour les comptes autorises.
    let affixes_gagnes = if COMPTES_AUTORISES.contains(&account_id) { gains } else { 0 };
    let mut affixs: Vec<String> =
        serde_json::from_str(&r.get::<String, _>("affixs")).unwrap_or_default();
    for _ in 0..affixes_gagnes {
        let nouveau = tirer_affixe(&affixs);
        affixs.push(nouveau);
    }

    sqlx::query(
        r#"
        UPDATE character_stats SET
            niv = ?, xp = ?,
            points_competence = points_competence + ?,
            -- +1 dans chaque caractéristique par niveau gagné
            stat_for = stat_for + ?, stat_dex = stat_dex + ?, stat_con = stat_con + ?,
            stat_int = stat_int + ?, stat_sag = stat_sag + ?, stat_cha = stat_cha + ?,
            hp = MIN(?, hp + ? * 0.20 * ?),
            mp = MIN(?, mp + ? * 0.20 * ?),
            bouff = MIN(20, bouff + ? * 0.20 * 20),
            taux_critique = taux_critique + ? * 0.1,
            affixs = ?
        WHERE account_id = ?
        "#,
    )
    .bind(niv).bind(xp)
    .bind(gains) // 1 point de competence par niveau (a ajuster)
    .bind(gains).bind(gains).bind(gains).bind(gains).bind(gains).bind(gains)
    .bind(hp_max).bind(gains as f64).bind(hp_max)
    .bind(mp_max).bind(gains as f64).bind(mp_max)
    .bind(gains as f64)
    .bind(gains as f64)
    .bind(json!(affixs).to_string())
    .bind(account_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(ResultatXp { niv_avant, niv, niveaux_gagnes: gains, affixes_gagnes })
}

/// Un kill : chaque exemplaire de l'affixe augmente de 1 les degats de chaque
/// categorie (contact, distance, armes a feu, magique), pour toujours.
/// Retourne le nombre d'exemplaires (donc le gain par categorie).
pub async fn enregistrer_kill(pool: &SqlitePool, account_id: i64) -> Result<i64, sqlx::Error> {
    let affixs: Option<String> =
        sqlx::query_scalar("SELECT affixs FROM character_stats WHERE account_id = ?")
            .bind(account_id)
            .fetch_optional(pool)
            .await?;

    let exemplaires = affixs.map_or(0, |a| compter_affixe(&a, AFFIXE_MASSACRE));

    sqlx::query(
        "UPDATE character_stats SET portee = portee + MIN(?1, \
             (SELECT COUNT(*) FROM json_each(affixs) WHERE value = ?2)) \
         WHERE account_id = ?3",
    )
    .bind(RANG_MAX_AFFIXE)
    .bind(AFFIXE_PORTEE)
    .bind(account_id)
    .execute(pool)
    .await?;

    if exemplaires > 0 {
        sqlx::query(
            r#"
            UPDATE character_stats SET
                bonus_degats_contact = bonus_degats_contact + ?1,
                bonus_degats_distance = bonus_degats_distance + ?1,
                bonus_degats_feu = bonus_degats_feu + ?1,
                bonus_degats_magique = bonus_degats_magique + ?1
            WHERE account_id = ?2
            "#,
        )
        .bind(exemplaires)
        .bind(account_id)
        .execute(pool)
        .await?;
    }

    Ok(exemplaires)
}

/// Retire des points de vie (jamais en dessous de 0). Retourne la vie restante.
pub async fn appliquer_degats(
    pool: &SqlitePool,
    account_id: i64,
    degats: f64,
) -> Result<f64, sqlx::Error> {
    sqlx::query_scalar(
        "UPDATE character_stats SET hp = MAX(0, hp - ?) WHERE account_id = ? RETURNING hp",
    )
    .bind(degats.max(0.0))
    .bind(account_id)
    .fetch_one(pool)
    .await
}

/// Un personnage a 0 PV retrouve tous ses PV. Retourne vrai s'il a ete releve.
pub async fn relever_si_ko(pool: &SqlitePool, account_id: i64) -> Result<bool, sqlx::Error> {
    let resultat = sqlx::query(
        "UPDATE character_stats SET hp = hp_max_ref WHERE account_id = ? AND hp <= 0",
    )
    .bind(account_id)
    .execute(pool)
    .await?;

    Ok(resultat.rows_affected() > 0)
}

/// Depense du mana si le personnage en a assez (une requete atomique).
pub async fn depenser_mana(
    pool: &SqlitePool,
    account_id: i64,
    cout: f64,
) -> Result<bool, sqlx::Error> {
    let resultat = sqlx::query(
        "UPDATE character_stats SET mp = mp - ?1 WHERE account_id = ?2 AND mp >= ?1",
    )
    .bind(cout.max(0.0))
    .bind(account_id)
    .execute(pool)
    .await?;

    Ok(resultat.rows_affected() > 0)
}
