-- 0023_combat_stats.sql
-- Dégâts gagnés par les kills (affixe « Massacre »), par catégorie d'arme.
--
-- Les dégâts d'une catégorie valent : ce bonus de kills + les dégâts des
-- armes équipées de cette catégorie (niveau x (matière + rareté + rang)).

ALTER TABLE character_stats ADD COLUMN bonus_degats_contact INTEGER NOT NULL DEFAULT 0
    CHECK (bonus_degats_contact >= 0);

ALTER TABLE character_stats ADD COLUMN bonus_degats_distance INTEGER NOT NULL DEFAULT 0
    CHECK (bonus_degats_distance >= 0);

ALTER TABLE character_stats ADD COLUMN bonus_degats_feu INTEGER NOT NULL DEFAULT 0
    CHECK (bonus_degats_feu >= 0);

ALTER TABLE character_stats ADD COLUMN bonus_degats_magique INTEGER NOT NULL DEFAULT 0
    CHECK (bonus_degats_magique >= 0);
