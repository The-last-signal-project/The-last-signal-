-- Mini Wall Street : cours des actions et portefeuille de titres.
CREATE TABLE IF NOT EXISTS actions_bourse (
    titre    TEXT PRIMARY KEY,
    cours    INTEGER NOT NULL CHECK (cours > 0),
    ancien   INTEGER NOT NULL,
    maj_at   INTEGER NOT NULL DEFAULT (strftime('%s', 'now'))
);

INSERT INTO actions_bourse (titre, cours, ancien) VALUES
    ('F corp', 100, 100),
    ('C corp', 100, 100),
    ('M corp', 100, 100);

CREATE TABLE IF NOT EXISTS titres_detenus (
    account_id INTEGER NOT NULL REFERENCES accounts(account_id) ON DELETE CASCADE,
    titre      TEXT NOT NULL REFERENCES actions_bourse(titre),
    quantite   INTEGER NOT NULL CHECK (quantite >= 0),
    PRIMARY KEY (account_id, titre)
);
