-- 0020_equipment_upgrades.sql
-- Amélioration des armes et équipements :
--   * niveau, matériau, catégorie et compteur d'améliorations avec de l'argent ;
--   * stats portées par chaque exemplaire (table equipment_stats) ;
--   * durabilité maximale minimale de 500 ;
--   * objets « amélioration » par catégorie et catalogue catégorie / matériau.

-- ------------------------------------------------------------
-- Colonnes de progression
-- ------------------------------------------------------------

ALTER TABLE equipment ADD COLUMN categorie TEXT NOT NULL DEFAULT 'arme_contact'
    CHECK (categorie IN (
        'arme_contact',
        'equipement',
        'anneau',
        'arme_feu',
        'arme_magique',
        'arme_distance'
    ));

ALTER TABLE equipment ADD COLUMN materiau TEXT NOT NULL DEFAULT 'Bois'
    CHECK (materiau IN (
        'Bois',
        'Pierre',
        'Cuivre',
        'Fer',
        'Diamant',
        'Mithril',
        'Oricalque',
        'Trixium'
    ));

ALTER TABLE equipment ADD COLUMN niveau INTEGER NOT NULL DEFAULT 1
    CHECK (niveau >= 1);

-- Emplacement porté par l'exemplaire (casque, plastron, ... ou celui de sa
-- catégorie). Il détermine l'objet « amélioration » à consommer.
ALTER TABLE equipment ADD COLUMN emplacement TEXT NOT NULL DEFAULT 'arme_contact'
    CHECK (emplacement IN (
        'casque',
        'plastron',
        'jambieres',
        'bottes',
        'anneau',
        'arme_contact',
        'arme_distance',
        'arme_feu',
        'arme_magique'
    ));

-- Somme des stats de départ de l'exemplaire : le prix monte avec le rapport
-- entre ses stats actuelles (buffs des niveaux) et cette somme.
ALTER TABLE equipment ADD COLUMN stats_base INTEGER NOT NULL DEFAULT 0
    CHECK (stats_base >= 0);

-- Nombre TOTAL d'améliorations payées avec de l'argent depuis la création
-- de l'objet (le prix continue de monter d'un niveau à l'autre).
ALTER TABLE equipment ADD COLUMN ameliorations_argent INTEGER NOT NULL DEFAULT 0
    CHECK (ameliorations_argent >= 0);

-- 10 améliorations avec de l'argent par niveau : au niveau N, le compteur
-- reste entre 10 x (N - 1) et 10 x N.
CREATE TRIGGER IF NOT EXISTS equipment_progression_coherente
BEFORE UPDATE OF niveau, ameliorations_argent ON equipment
FOR EACH ROW
WHEN NEW.ameliorations_argent > 10 * NEW.niveau
  OR NEW.ameliorations_argent < 10 * (NEW.niveau - 1)
BEGIN
    SELECT RAISE(ABORT, 'Progression de l''equipement incoherente');
END;

-- ------------------------------------------------------------
-- Durabilité : minimum 500, et le niveau peut l'augmenter
-- ------------------------------------------------------------

DROP TRIGGER IF EXISTS prevent_durability_max_update;

-- Remise à 500 des exemplaires existants trop fragiles (la durabilité
-- actuelle suit la même proportion).
UPDATE equipment
SET durability = MIN(
        500,
        CAST(ROUND(durability * 500.0 / durability_max) AS INTEGER)
    ),
    durability_max = 500
WHERE durability_max < 500;

-- (La durabilité maximale peut diminuer : la fusion remet l'objet au
-- niveau 1 avec la durabilité normale de son nouveau rang. Les montées de
-- niveau, elles, ne la font jamais baisser côté serveur.)

CREATE TRIGGER IF NOT EXISTS durability_max_minimum_insert
BEFORE INSERT ON equipment
FOR EACH ROW
WHEN NEW.durability_max < 500
BEGIN
    SELECT RAISE(ABORT, 'La durabilite maximale minimale est 500');
END;

CREATE TRIGGER IF NOT EXISTS durability_max_minimum_update
BEFORE UPDATE OF durability_max ON equipment
FOR EACH ROW
WHEN NEW.durability_max < 500
BEGIN
    SELECT RAISE(ABORT, 'La durabilite maximale minimale est 500');
END;

-- ------------------------------------------------------------
-- Stats portées par un exemplaire
-- ------------------------------------------------------------

CREATE TABLE IF NOT EXISTS equipment_stats (
    equipment_id INTEGER NOT NULL,
    stat TEXT NOT NULL
        CHECK (stat IN (
            'FOR',
            'DEX',
            'DEF',
            'CON',
            'INT',
            'SAG',
            'CHA',
            'HP_max',
            'Mana_max',
            'portee',
            'precision',
            'vitesse'
        )),
    valeur INTEGER NOT NULL DEFAULT 0
        CHECK (valeur >= 0),

    PRIMARY KEY (equipment_id, stat),

    FOREIGN KEY (equipment_id)
        REFERENCES equipment(equipment_id)
        ON DELETE CASCADE
);

-- ------------------------------------------------------------
-- Objets « amélioration » : un par type d'objet
-- (« amélioration pour épée » existe déjà dans 0016)
-- ------------------------------------------------------------

INSERT INTO objets_dispo (nom, type, image_path, prix_base)
VALUES
    ('amélioration casque', 'basic', 'amelioration_casque.png', 10000),
    ('amélioration plastron', 'basic', 'amelioration_plastron.png', 10000),
    ('amélioration jambières', 'basic', 'amelioration_jambieres.png', 10000),
    ('amélioration bottes', 'basic', 'amelioration_bottes.png', 10000),
    ('amélioration pour anneau', 'basic', 'amelioration_anneau.png', 10000),
    ('amélioration pour arme à feu', 'basic', 'amelioration_arme_feu.png', 10000),
    ('amélioration pour arme magique', 'basic', 'amelioration_arme_magique.png', 10000),
    ('amélioration pour arme à distance', 'basic', 'amelioration_arme_distance.png', 10000);

-- ------------------------------------------------------------
-- Catégories d'objets
-- ------------------------------------------------------------

CREATE TABLE IF NOT EXISTS categories_equipement (
    categorie TEXT PRIMARY KEY
        CHECK (categorie IN (
            'arme_contact',
            'equipement',
            'anneau',
            'arme_feu',
            'arme_magique',
            'arme_distance'
        )),
    nom TEXT NOT NULL
);

INSERT INTO categories_equipement (categorie, nom)
VALUES
    ('arme_contact', 'Arme de contact'),
    ('equipement', 'Équipement'),
    ('anneau', 'Anneau'),
    ('arme_feu', 'Arme à feu'),
    ('arme_magique', 'Arme magique'),
    ('arme_distance', 'Arme à distance');

-- ------------------------------------------------------------
-- Emplacements et leur objet « amélioration » : chaque pièce d'armure a le
-- sien (amélioration casque, plastron, jambières, bottes).
-- ------------------------------------------------------------

CREATE TABLE IF NOT EXISTS emplacements_equipement (
    emplacement TEXT PRIMARY KEY
        CHECK (emplacement IN (
            'casque',
            'plastron',
            'jambieres',
            'bottes',
            'anneau',
            'arme_contact',
            'arme_distance',
            'arme_feu',
            'arme_magique'
        )),
    nom TEXT NOT NULL,
    objet_amelioration_id INTEGER NOT NULL,

    FOREIGN KEY (objet_amelioration_id)
        REFERENCES objets_dispo(objet_id)
        ON DELETE RESTRICT
);

INSERT INTO emplacements_equipement (emplacement, nom, objet_amelioration_id)
VALUES
    ('arme_contact', 'Arme de contact',
        (SELECT objet_id FROM objets_dispo WHERE nom = 'amélioration pour épée')),
    ('arme_distance', 'Arme à distance',
        (SELECT objet_id FROM objets_dispo WHERE nom = 'amélioration pour arme à distance')),
    ('arme_feu', 'Arme à feu',
        (SELECT objet_id FROM objets_dispo WHERE nom = 'amélioration pour arme à feu')),
    ('arme_magique', 'Arme magique',
        (SELECT objet_id FROM objets_dispo WHERE nom = 'amélioration pour arme magique')),
    ('casque', 'Casque',
        (SELECT objet_id FROM objets_dispo WHERE nom = 'amélioration casque')),
    ('plastron', 'Plastron',
        (SELECT objet_id FROM objets_dispo WHERE nom = 'amélioration plastron')),
    ('jambieres', 'Jambières',
        (SELECT objet_id FROM objets_dispo WHERE nom = 'amélioration jambières')),
    ('bottes', 'Bottes',
        (SELECT objet_id FROM objets_dispo WHERE nom = 'amélioration bottes')),
    ('anneau', 'Anneau',
        (SELECT objet_id FROM objets_dispo WHERE nom = 'amélioration pour anneau'));

-- ------------------------------------------------------------
-- Catalogue : catégorie et matériau de chaque arme / équipement
-- ------------------------------------------------------------

CREATE TABLE IF NOT EXISTS objet_equipement (
    objet_id INTEGER PRIMARY KEY,
    categorie TEXT NOT NULL,
    materiau TEXT NOT NULL
        CHECK (materiau IN (
            'Bois',
            'Pierre',
            'Cuivre',
            'Fer',
            'Diamant',
            'Mithril',
            'Oricalque',
            'Trixium'
        )),

    FOREIGN KEY (objet_id)
        REFERENCES objets_dispo(objet_id)
        ON DELETE CASCADE,

    FOREIGN KEY (categorie)
        REFERENCES categories_equipement(categorie)
);

INSERT INTO objet_equipement (objet_id, categorie, materiau)
SELECT objet_id, 'arme_contact', 'Bois'
FROM objets_dispo
WHERE nom = 'épée de bois';

INSERT INTO objet_equipement (objet_id, categorie, materiau)
SELECT objet_id, 'arme_contact', 'Pierre'
FROM objets_dispo
WHERE nom = 'épée de pierre';
INSERT INTO objet_equipement (objet_id, categorie, materiau)
SELECT objet_id, 'arme_contact', 'Fer'
FROM objets_dispo
WHERE nom = 'épée de fer';

INSERT INTO objet_equipement (objet_id, categorie, materiau)
SELECT objet_id, 'equipement', 'Bois'
FROM objets_dispo
WHERE nom = 'casque de bois';

INSERT INTO objet_equipement (objet_id, categorie, materiau)
SELECT objet_id, 'equipement', 'Pierre'
FROM objets_dispo
WHERE nom = 'casque de pierre';
INSERT INTO objet_equipement (objet_id, categorie, materiau)
SELECT objet_id, 'equipement', 'Fer'
FROM objets_dispo
WHERE nom = 'casque de fer';
