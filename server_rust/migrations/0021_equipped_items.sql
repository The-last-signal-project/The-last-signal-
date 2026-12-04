-- 0021_equipped_items.sql
-- Objets équipés par un personnage : un exemplaire (stuff_id) par emplacement.

-- Emplacement d'un équipement dans le catalogue (casque, plastron,
-- jambieres, bottes). NULL pour les autres catégories : l'emplacement est
-- alors celui de la catégorie.
ALTER TABLE objet_equipement ADD COLUMN emplacement TEXT
    CHECK (emplacement IS NULL OR emplacement IN (
        'casque', 'plastron', 'jambieres', 'bottes'
    ));

CREATE TABLE IF NOT EXISTS equipped_items (
    account_id INTEGER NOT NULL,
    emplacement TEXT NOT NULL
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
    stuff_id INTEGER NOT NULL UNIQUE,

    PRIMARY KEY (account_id, emplacement),

    FOREIGN KEY (account_id)
        REFERENCES accounts(account_id)
        ON DELETE CASCADE,

    -- Un exemplaire supprimé (vendu, consommé) est retiré automatiquement.
    FOREIGN KEY (stuff_id)
        REFERENCES stuff(stuff_id)
        ON DELETE CASCADE
);

-- Un exemplaire masqué (séquestre du marché) ou transféré à un autre
-- compte n'est plus équipé.
CREATE TRIGGER IF NOT EXISTS unequip_when_stuff_leaves
AFTER UPDATE OF visible, account_id ON stuff
FOR EACH ROW
WHEN NEW.visible = 0 OR NEW.account_id <> OLD.account_id
BEGIN
    DELETE FROM equipped_items WHERE stuff_id = NEW.stuff_id;
END;
