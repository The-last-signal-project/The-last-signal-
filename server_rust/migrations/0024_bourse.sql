-- Mini Wall Street : cours, historique, positions (longues et à découvert),
-- ordres stop/limite, levier, dividendes, options et carnet entre joueurs.
CREATE TABLE IF NOT EXISTS actions_bourse (
    titre         TEXT PRIMARY KEY,
    cours         INTEGER NOT NULL CHECK (cours > 0),
    ancien        INTEGER NOT NULL,
    volatilite    INTEGER NOT NULL,                -- variation typique par période, en %
    dividende_bp  INTEGER NOT NULL DEFAULT 0,      -- dividende, en points de base du cours
    div_at        INTEGER NOT NULL DEFAULT (strftime('%s', 'now')),
    maj_at        INTEGER NOT NULL DEFAULT (strftime('%s', 'now'))
);

-- Dividende versé toutes les 10 minutes, en points de base du cours (100 = 1 %).
INSERT INTO actions_bourse (titre, cours, ancien, volatilite, dividende_bp) VALUES
    ('F corp', 100, 100, 3, 200),   -- solide
    ('C corp', 100, 100, 5, 150),   -- moyenne
    ('M corp', 100, 100, 9, 50),    -- très volatile
    ('S corp',  80,  80, 2, 300),   -- services : très stable, gros dividende
    ('B corp', 120, 120, 4, 250),   -- banque
    ('T corp', 150, 150, 7, 100),   -- technologie
    ('E corp',  60,  60, 8, 150);   -- énergie

CREATE TABLE IF NOT EXISTS bourse_historique (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    titre  TEXT NOT NULL REFERENCES actions_bourse(titre),
    cours  INTEGER NOT NULL
);
INSERT INTO bourse_historique (titre, cours) SELECT titre, cours FROM actions_bourse;

-- quantite > 0 : position longue ; quantite < 0 : vente à découvert (marge bloquée).
CREATE TABLE IF NOT EXISTS positions_bourse (
    account_id  INTEGER NOT NULL REFERENCES accounts(account_id) ON DELETE CASCADE,
    titre       TEXT NOT NULL REFERENCES actions_bourse(titre),
    quantite    INTEGER NOT NULL CHECK (quantite <> 0),
    prix_moyen  REAL NOT NULL,
    marge       INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, titre)
);

-- Ordres stop / limite exécutés au cours du marché.
CREATE TABLE IF NOT EXISTS ordres_bourse (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id  INTEGER NOT NULL REFERENCES accounts(account_id) ON DELETE CASCADE,
    titre       TEXT NOT NULL REFERENCES actions_bourse(titre),
    sens        TEXT NOT NULL CHECK (sens IN ('achat', 'vente')),
    genre       TEXT NOT NULL CHECK (genre IN ('limite', 'stop')),
    prix        INTEGER NOT NULL CHECK (prix > 0),
    quantite    INTEGER NOT NULL CHECK (quantite > 0)
);

CREATE TABLE IF NOT EXISTS bourse_resultats (
    account_id  INTEGER PRIMARY KEY REFERENCES accounts(account_id) ON DELETE CASCADE,
    realise     INTEGER NOT NULL DEFAULT 0
);

-- Dette de l'achat à levier (intérêts ajoutés à chaque période).
CREATE TABLE IF NOT EXISTS marge_bourse (
    account_id  INTEGER PRIMARY KEY REFERENCES accounts(account_id) ON DELETE CASCADE,
    dette       INTEGER NOT NULL DEFAULT 0 CHECK (dette >= 0)
);

-- Options d'achat (call) et de vente (put), réglées en argent à l'échéance.
CREATE TABLE IF NOT EXISTS options_bourse (
    id              INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id      INTEGER NOT NULL REFERENCES accounts(account_id) ON DELETE CASCADE,
    titre           TEXT NOT NULL REFERENCES actions_bourse(titre),
    genre           TEXT NOT NULL CHECK (genre IN ('call', 'put')),
    strike          INTEGER NOT NULL CHECK (strike > 0),
    expire_at       INTEGER NOT NULL,
    quantite        INTEGER NOT NULL CHECK (quantite > 0),
    prime_unitaire  INTEGER NOT NULL
);

-- Carnet d'ordres entre joueurs : ordres limite en attente d'une contrepartie.
-- Achat : l'argent est mis de côté ; vente : les titres sont mis de côté.
CREATE TABLE IF NOT EXISTS carnet_bourse (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    account_id  INTEGER NOT NULL REFERENCES accounts(account_id) ON DELETE CASCADE,
    titre       TEXT NOT NULL REFERENCES actions_bourse(titre),
    sens        TEXT NOT NULL CHECK (sens IN ('achat', 'vente')),
    prix        INTEGER NOT NULL CHECK (prix > 0),
    quantite    INTEGER NOT NULL CHECK (quantite > 0),
    prix_moyen  REAL NOT NULL DEFAULT 0
);

-- Salon de discussion des comptes 1 et 2 (le « Conseiller » y répond aussi).
CREATE TABLE IF NOT EXISTS chat_bourse (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    nom    TEXT NOT NULL,
    texte  TEXT NOT NULL,
    at     INTEGER NOT NULL DEFAULT (strftime('%s', 'now'))
);
