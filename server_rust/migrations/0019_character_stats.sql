-- 0019_character_stats.sql
-- Stats de personnage persistantes (une ligne par compte de jeu).
-- Aucune instruction ALTER / DROP : table nouvelle, CREATE IF NOT EXISTS.
-- Les valeurs derivees (HP_max, MP_max, DEF, attaques...) sont recalculees
-- par le serveur a partir de ces colonnes.

CREATE TABLE IF NOT EXISTS character_stats (
    account_id INTEGER PRIMARY KEY,

    niv INTEGER NOT NULL DEFAULT 1,
    xp INTEGER NOT NULL DEFAULT 0,
    points_competence INTEGER NOT NULL DEFAULT 5,

    stat_for INTEGER NOT NULL,
    stat_dex INTEGER NOT NULL,
    stat_con INTEGER NOT NULL,
    stat_int INTEGER NOT NULL,
    stat_sag INTEGER NOT NULL,
    stat_cha INTEGER NOT NULL,

    -- Valeurs courantes (les maximums sont calcules)
    hp REAL NOT NULL,
    mp REAL NOT NULL,
    bouff REAL NOT NULL,

    portee INTEGER NOT NULL,
    precision_base INTEGER NOT NULL,

    taux_critique REAL NOT NULL DEFAULT 1.0,
    critique REAL NOT NULL DEFAULT 0.0,

    res_foudre INTEGER NOT NULL DEFAULT 0,
    res_poison INTEGER NOT NULL DEFAULT 0,
    res_feu INTEGER NOT NULL DEFAULT 0,
    res_glace INTEGER NOT NULL DEFAULT 0,

    -- Equipement porte (objet_id, NULL = rien)
    casque_id INTEGER,
    plastron_id INTEGER,
    jambieres_id INTEGER,
    bottes_id INTEGER,
    anneau_id INTEGER,
    arme_contact_id INTEGER,
    arme_distance_id INTEGER,
    arme_feu_id INTEGER,
    arme_magique_id INTEGER,

    -- Listes JSON
    competences TEXT NOT NULL DEFAULT '[]',
    competences_passives TEXT NOT NULL DEFAULT '[]',
    affixs TEXT NOT NULL DEFAULT '[]',

    FOREIGN KEY (account_id)
        REFERENCES accounts(account_id)
        ON DELETE CASCADE,

    FOREIGN KEY (casque_id) REFERENCES objets_dispo(objet_id) ON DELETE SET NULL,
    FOREIGN KEY (plastron_id) REFERENCES objets_dispo(objet_id) ON DELETE SET NULL,
    FOREIGN KEY (jambieres_id) REFERENCES objets_dispo(objet_id) ON DELETE SET NULL,
    FOREIGN KEY (bottes_id) REFERENCES objets_dispo(objet_id) ON DELETE SET NULL,
    FOREIGN KEY (anneau_id) REFERENCES objets_dispo(objet_id) ON DELETE SET NULL,
    FOREIGN KEY (arme_contact_id) REFERENCES objets_dispo(objet_id) ON DELETE SET NULL,
    FOREIGN KEY (arme_distance_id) REFERENCES objets_dispo(objet_id) ON DELETE SET NULL,
    FOREIGN KEY (arme_feu_id) REFERENCES objets_dispo(objet_id) ON DELETE SET NULL,
    FOREIGN KEY (arme_magique_id) REFERENCES objets_dispo(objet_id) ON DELETE SET NULL,

    CHECK (niv >= 1),
    CHECK (xp >= 0),
    CHECK (points_competence >= 0),
    CHECK (hp >= 0),
    CHECK (mp >= 0),
    CHECK (bouff >= 0)
);
