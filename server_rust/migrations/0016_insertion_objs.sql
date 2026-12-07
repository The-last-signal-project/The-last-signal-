INSERT INTO objets_dispo (
    nom,
    type,
    image_path,
    prix_base
)
VALUES
    
('fruit et légumes', 'consumable', 'fruit_et_legumes.png', 10),
('herbes et racines', 'consumable', 'herbes_et_racines.png', 10),
('tacos', 'consumable', 'tacos.png', 15),
('burger', 'consumable', 'burger.png', 15),
('sushi', 'consumable', 'sushi.png', 20),
('boulette de riz', 'consumable', 'boulette_de_riz.png', 8),
('sucrerie', 'consumable', 'sucrerie.png', 5),
('amélioration pour épée','basic','amelioration_epee.png',10000),

('mouton', 'consumable', 'mouton.png', 8),
('cerf', 'consumable', 'cerf.png', 12),
('sanglier', 'consumable', 'sanglier.png', 15),
('pigeon', 'consumable', 'pigeon.png', 5),
('poulet', 'consumable', 'poulet.png', 7),
('porc', 'consumable', 'porc.png', 8),
('boeuf', 'consumable', 'boeuf.png', 10),
('agneau', 'consumable', 'agneau.png', 10),
('veau', 'consumable', 'veau.png', 10),
('karage', 'consumable', 'karage.png', 12),
('calamar', 'consumable', 'calamar.png', 12),
('morue', 'consumable', 'morue.png', 10),
('crabe', 'consumable', 'crabe.png', 15),
('saumon', 'consumable', 'saumon.png', 15),
('thon', 'consumable', 'thon.png', 15),
('fugu', 'consumable', 'fugu.png', 50),
('poisson globe', 'consumable', 'poisson_globe.png', 40),
('sashimi', 'consumable', 'sashimi.png', 25),
('minerais', 'basic', 'minerais.png', 100),
('matos', 'military_equipment', 'matos.png', 500),
('parachute', 'military_equipment', 'parachute.png', 1200),
('ogive', 'military_equipment', 'ogive.png', 5000),
('combinaison anti g', 'military_equipment', 'combinaison_anti_g.png', 3000),




    
    ('livre enchant niv 1', 'enchanted_book', 'livre enchant.png', 100000),
    ('livre enchant niv 2', 'enchanted_book', 'livre enchant.png', 200000),
    ('livre enchant niv 3', 'enchanted_book', 'livre enchant.png', 300000),
    ('livre enchant niv 4', 'enchanted_book', 'livre enchant.png', 400000),
    ('livre enchant niv 5', 'enchanted_book', 'livre enchant.png', 500000),
    ('livre enchant niv 6', 'enchanted_book', 'livre enchant.png', 600000),

    ('viande', 'consumable', 'viande.png', 7),
    ('pain', 'consumable', 'pain.png', 5),

    
    ('gemmes', 'basic', 'gemmes.png', 100000),
    ('sac', 'material', 'sac.png', 10),
    ('corde', 'material', 'corde.png', 10),


    ('torche', 'material', 'torche.png', 5),
    ('chargeur', 'muni', 'chargeur.png', 120),
    ('balles',  'muni',	'balles.png',20),
    ('flèches communes', 'muni', 'fleches.png',	10),
    ('flèches peu rares', 'muni', 'fleches.png', 25),
    ('flèches rares', 'muni', 'fleches.png', 60),
    ('flèches super rares', 'muni', 'fleches.png', 120),
    ('flèches exotiques', 'muni', 'fleches.png', 250),
    ('flèches épiques', 'muni', 'fleches.png', 500),
    ('flèches légendaires', 'muni', 'fleches.png', 1000),
    ('Cu', 'mineral', 'cu.png',30),
    ('Fe', 'mineral', 'fe.png',60),
    ('Lapiz', 'mineral', 'lapiz.png',80),
    ('Rougite', 'mineral', 'rougite.png',90),
    ('Au', 'mineral', 'au.png',150),
    ('Diam', 'mineral', 'diam.png',400),
    ('Re', 'mineral', 'rhénium.png', 1200),
    ('ManaStone G','mineral','manastone.png',120000),
    ('ManaStone F','mineral','manastone.png',150000),
    ('ManaStone E','mineral','manastone.png',190000),
    ('ManaStone D','mineral','manastone.png',230000),
    ('ManaStone C','mineral','manastone.png',280000),
    ('ManaStone B','mineral','manastone.png',500000),
    ('ManaStone A','mineral','manastone.png',650000),
    ('ManaStone S','mineral','manastone.png',800000),
    ('ManaStone SS','mineral','manastone.png',950000),
    ('ManaStone SSS','mineral','manastone.png',10500000),
    ('carreau pour arbalète', 'muni', 'carreau.png', 50);
    INSERT INTO objets_dispo (
    nom,
    type,
    image_path,
    prix_base,
    est_empilable
)
VALUES
('épée de bois', 'armes', 'epee_bois.png', 100,0),

('épée de pierre', 'armes', 'epee_pierre.png', 200,0),
('épée de fer', 'armes', 'epee_fer.png', 300,0),
('épée de diamant', 'armes', 'epee_bois.png', 400,0),
('casque de bois', 'armes', 'casque_bois.png', 100,0),

('casque de pierre', 'armes', 'casque_pierre.png', 200,0),
('casque de fer', 'armes', 'casque_fer.png', 300,0),
('outils',"material",'outils.png',500,0),
('potion de soin léger', 'potion', 'potion_de_soin_léger.png', 25,0),
('potion de soin modéré', 'potion', 'potion_de_soin_modéré.png', 35,0),
('potion de délivrance', 'potion', 'potion_de_délivrance.png', 200,0),
('trousse','basic','trousse.png',35,0),
('potion de mana', 'potion', 'potion_de_mana.png', 75,0);
