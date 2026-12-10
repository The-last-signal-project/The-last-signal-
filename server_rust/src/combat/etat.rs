//! État du combat, partagé entre la boucle du serveur (apparition, marche et
//! coups des monstres) et les attaques des joueurs.

use std::collections::{BTreeMap, HashMap};
use std::time::Instant;

use serde_json::{Value, json};
use uuid::Uuid;

use crate::combat::regles::{
    self, COOLDOWN_ATTAQUE_MS, Cible, DELAI_REAPPARITION_MS, MONSTRES_MAX,
    MONSTRES_MAX_PAR_JOUEUR, NouveauMonstre, TAILLE_MONSTRE,
};

#[derive(Debug, Clone, PartialEq)]
pub struct Monstre {
    pub id: u64,
    pub niv: i64,
    pub hp: i64,
    pub hp_max: i64,
    /// Bonus ajouté au d20 d'attaque.
    pub attaque: i64,
    pub def: i64,
    /// Coin haut gauche (la taille est `TAILLE_MONSTRE`).
    pub x: f64,
    pub y: f64,
    /// Heure (en ms de l'horloge du combat) à partir de laquelle il peut frapper.
    pub prochain_coup_ms: u64,
}

impl Monstre {
    pub fn centre(&self) -> (f64, f64) {
        (self.x + TAILLE_MONSTRE / 2.0, self.y + TAILLE_MONSTRE / 2.0)
    }
}

pub struct EtatCombat {
    pub monstres: BTreeMap<u64, Monstre>,
    prochain_id: u64,
    /// Heure (ms) à partir de laquelle chaque joueur peut attaquer de nouveau.
    cooldowns: HashMap<Uuid, u64>,
    /// Heure (ms) de la prochaine horde.
    pub prochaine_horde_ms: u64,
    /// Vrai si le dernier état envoyé aux clients était vide.
    pub dernier_etat_vide: bool,
    depart: Instant,
}

impl Default for EtatCombat {
    fn default() -> Self {
        Self::new()
    }
}

impl EtatCombat {
    pub fn new() -> Self {
        Self {
            monstres: BTreeMap::new(),
            prochain_id: 1,
            cooldowns: HashMap::new(),
            prochaine_horde_ms: 0,
            dernier_etat_vide: false,
            depart: Instant::now(),
        }
    }

    /// Millisecondes écoulées depuis la création de l'état.
    pub fn maintenant_ms(&self) -> u64 {
        self.depart.elapsed().as_millis() as u64
    }

    // ---------------- monstres ----------------

    /// Ajoute des monstres (dans la limite de `MONSTRES_MAX`). Retourne les
    /// identifiants créés.
    pub fn ajouter(&mut self, nouveaux: &[NouveauMonstre], maintenant_ms: u64) -> Vec<u64> {
        let mut crees = Vec::new();

        for nouveau in nouveaux {
            if self.monstres.len() >= MONSTRES_MAX {
                break;
            }

            let stats = regles::stats_monstre(nouveau.niv);
            let id = self.prochain_id;
            self.prochain_id += 1;

            self.monstres.insert(
                id,
                Monstre {
                    id,
                    niv: nouveau.niv,
                    hp: stats.hp,
                    hp_max: stats.hp,
                    attaque: stats.attaque,
                    def: stats.def,
                    x: nouveau.x,
                    y: nouveau.y,
                    // Un monstre qui vient d'apparaître ne frappe pas tout de suite.
                    prochain_coup_ms: maintenant_ms + regles::INTERVALLE_ATTAQUE_MONSTRE_MS,
                },
            );
            crees.push(id);
        }

        crees
    }

    /// Nombre de monstres qu'une horde peut encore ajouter : 6 par joueur
    /// présent, 60 au plus, moins ceux qui sont déjà en vie.
    pub fn place_pour_horde(&self, nb_joueurs: usize) -> usize {
        let plafond = (MONSTRES_MAX_PAR_JOUEUR * nb_joueurs).min(MONSTRES_MAX);

        plafond.saturating_sub(self.monstres.len())
    }

    /// Une horde est attendue : l'échéance est passée, il y a un joueur et de
    /// la place.
    pub fn horde_attendue(&self, nb_joueurs: usize, maintenant_ms: u64) -> bool {
        nb_joueurs > 0
            && maintenant_ms >= self.prochaine_horde_ms
            && self.place_pour_horde(nb_joueurs) > 0
    }

    /// Un monstre vient d'être tué : la prochaine horde attend au moins le
    /// délai de réapparition.
    pub fn monstre_tue(&mut self, maintenant_ms: u64) {
        self.prochaine_horde_ms = self
            .prochaine_horde_ms
            .max(maintenant_ms + DELAI_REAPPARITION_MS);
    }

    /// Centres des monstres vivants, pour le ciblage.
    pub fn cibles(&self) -> Vec<Cible> {
        self.monstres
            .values()
            .map(|m| {
                let (cx, cy) = m.centre();
                Cible { id: m.id, cx, cy }
            })
            .collect()
    }

    // ---------------- recharge des attaques ----------------

    /// `Ok` si le joueur peut attaquer, sinon `Err(ms restantes)`.
    pub fn verifier_cooldown(&self, joueur: Uuid, maintenant_ms: u64) -> Result<(), u64> {
        match self.cooldowns.get(&joueur) {
            Some(fin) if *fin > maintenant_ms => Err(*fin - maintenant_ms),
            _ => Ok(()),
        }
    }

    /// Démarre les 3 secondes de recharge du joueur.
    pub fn demarrer_cooldown(&mut self, joueur: Uuid, maintenant_ms: u64) {
        self.cooldowns.insert(joueur, maintenant_ms + COOLDOWN_ATTAQUE_MS);
    }

    pub fn oublier_joueur(&mut self, joueur: Uuid) {
        self.cooldowns.remove(&joueur);
    }

    // ---------------- vue envoyée aux clients ----------------

    pub fn en_json(&self) -> Value {
        let monstres: Vec<Value> = self
            .monstres
            .values()
            .map(|m| {
                json!({
                    "id": m.id,
                    "niv": m.niv,
                    "hp": m.hp,
                    "hp_max": m.hp_max,
                    "x": m.x.round() as i64,
                    "y": m.y.round() as i64,
                })
            })
            .collect();

        json!({ "monstres": monstres })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nouveau(niv: i64) -> NouveauMonstre {
        NouveauMonstre { niv, x: 10.0, y: 5.0 }
    }

    #[test]
    fn un_monstre_cree_a_les_stats_de_son_niveau() {
        let mut etat = EtatCombat::new();
        let ids = etat.ajouter(&[nouveau(3)], 1_000);

        let m = &etat.monstres[&ids[0]];
        assert_eq!((m.niv, m.hp, m.hp_max, m.attaque, m.def), (3, 30, 30, 3, 11));
        // Il ne frappe pas à la seconde où il apparaît.
        assert_eq!(m.prochain_coup_ms, 1_000 + regles::INTERVALLE_ATTAQUE_MONSTRE_MS);
    }

    #[test]
    fn les_identifiants_sont_uniques_et_le_plafond_est_respecte() {
        let mut etat = EtatCombat::new();
        let lot: Vec<NouveauMonstre> = (0..MONSTRES_MAX + 20).map(|_| nouveau(1)).collect();
        let ids = etat.ajouter(&lot, 0);

        assert_eq!(ids.len(), MONSTRES_MAX);
        assert_eq!(etat.monstres.len(), MONSTRES_MAX);

        let uniques: std::collections::HashSet<u64> = ids.iter().copied().collect();
        assert_eq!(uniques.len(), MONSTRES_MAX);

        // Plein : plus rien n'apparaît.
        assert!(etat.ajouter(&[nouveau(2)], 0).is_empty());
    }

    #[test]
    fn le_nombre_de_monstres_est_limite_par_joueur_present() {
        let mut etat = EtatCombat::new();

        // Personne : aucune place.
        assert_eq!(etat.place_pour_horde(0), 0);
        assert_eq!(etat.place_pour_horde(1), regles::MONSTRES_MAX_PAR_JOUEUR);
        assert_eq!(etat.place_pour_horde(3), 3 * regles::MONSTRES_MAX_PAR_JOUEUR);
        // Jamais plus que le plafond absolu.
        assert_eq!(etat.place_pour_horde(1000), MONSTRES_MAX);

        // La place diminue avec les monstres vivants.
        etat.ajouter(&[nouveau(1), nouveau(1)], 0);
        assert_eq!(etat.place_pour_horde(1), regles::MONSTRES_MAX_PAR_JOUEUR - 2);

        let lot: Vec<NouveauMonstre> = (0..regles::MONSTRES_MAX_PAR_JOUEUR).map(|_| nouveau(1)).collect();
        etat.ajouter(&lot, 0);
        assert_eq!(etat.place_pour_horde(1), 0);
        assert!(!etat.horde_attendue(1, u64::MAX));
    }

    #[test]
    fn un_monstre_tue_retarde_la_prochaine_horde() {
        let mut etat = EtatCombat::new();
        etat.prochaine_horde_ms = 5_000;

        // Tué à 4 s : la horde prévue à 5 s est repoussée à 4 + 15 = 19 s.
        etat.monstre_tue(4_000);
        assert_eq!(etat.prochaine_horde_ms, 4_000 + DELAI_REAPPARITION_MS);
        assert!(!etat.horde_attendue(1, 18_999));
        assert!(etat.horde_attendue(1, 19_000));

        // Une horde déjà plus lointaine n'est jamais avancée.
        etat.prochaine_horde_ms = 100_000;
        etat.monstre_tue(10_000);
        assert_eq!(etat.prochaine_horde_ms, 100_000);

        // Sans joueur, rien n'est attendu.
        assert!(!etat.horde_attendue(0, u64::MAX));
    }

    #[test]
    fn la_recharge_dure_trois_secondes_par_joueur() {
        let mut etat = EtatCombat::new();
        let (a, b) = (Uuid::new_v4(), Uuid::new_v4());

        assert!(etat.verifier_cooldown(a, 0).is_ok());

        etat.demarrer_cooldown(a, 1_000);
        assert_eq!(etat.verifier_cooldown(a, 1_000), Err(3_000));
        assert_eq!(etat.verifier_cooldown(a, 3_500), Err(500));
        assert!(etat.verifier_cooldown(a, 4_000).is_ok());

        // Chaque joueur a sa propre recharge.
        assert!(etat.verifier_cooldown(b, 1_000).is_ok());

        etat.oublier_joueur(a);
        assert!(etat.verifier_cooldown(a, 1_000).is_ok());
    }

    #[test]
    fn la_vue_json_liste_les_monstres() {
        let mut etat = EtatCombat::new();
        assert_eq!(etat.en_json(), json!({ "monstres": [] }));

        etat.ajouter(&[NouveauMonstre { niv: 2, x: 10.4, y: 5.6 }], 0);
        let vue = etat.en_json();

        assert_eq!(vue["monstres"][0]["niv"], 2);
        assert_eq!(vue["monstres"][0]["hp"], 20);
        assert_eq!(vue["monstres"][0]["hp_max"], 20);
        assert_eq!(vue["monstres"][0]["x"], 10);
        assert_eq!(vue["monstres"][0]["y"], 6);
    }

    #[test]
    fn le_centre_et_les_cibles() {
        let mut etat = EtatCombat::new();
        etat.ajouter(&[NouveauMonstre { niv: 1, x: 100.0, y: 200.0 }], 0);

        assert_eq!(etat.monstres[&1].centre(), (115.0, 215.0));
        assert_eq!(etat.cibles(), vec![Cible { id: 1, cx: 115.0, cy: 215.0 }]);
    }
}
