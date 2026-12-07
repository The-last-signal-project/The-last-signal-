-- 0022_character_max_ref.sql
-- Dernier maximum connu de chaque jauge (vie, mana, faim).
--
-- Les maximums sont recalculés à chaque lecture des stats (constitution,
-- intelligence, objets équipés...). Quand un maximum change, la valeur
-- courante est remise à l'échelle pour garder la même proportion :
--     nouvelle valeur = valeur x nouveau maximum / ancien maximum
-- Un maximum de référence à 0 signifie « inconnu » : aucune mise à l'échelle,
-- le maximum courant devient la référence.

ALTER TABLE character_stats ADD COLUMN hp_max_ref REAL NOT NULL DEFAULT 0
    CHECK (hp_max_ref >= 0);

ALTER TABLE character_stats ADD COLUMN mp_max_ref REAL NOT NULL DEFAULT 0
    CHECK (mp_max_ref >= 0);

ALTER TABLE character_stats ADD COLUMN bouff_max_ref REAL NOT NULL DEFAULT 0
    CHECK (bouff_max_ref >= 0);
