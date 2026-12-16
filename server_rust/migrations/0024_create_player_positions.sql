-- 0024_create_player_positions.sql
-- Dernière position connue de chaque personnage (une ligne par compte).

CREATE TABLE IF NOT EXISTS player_positions (
    account_id INTEGER PRIMARY KEY
               REFERENCES accounts(account_id)
               ON DELETE CASCADE,

    x          INTEGER NOT NULL,
    y          INTEGER NOT NULL,
    z          INTEGER NOT NULL,

    updated_at TEXT    NOT NULL DEFAULT CURRENT_TIMESTAMP
);
