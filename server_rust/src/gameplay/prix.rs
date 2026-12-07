//! Valeur d'un exemplaire sur le marché.
//!
//! Le prix d'un objet se décompose en deux parties :
//!
//! ```text
//! prix = prix de référence de l'objet  ×  facteur de qualité de l'exemplaire
//! ```
//!
//! - **Prix de référence** : le prix d'un exemplaire « standard » (facteur 1).
//!   C'est `objets_dispo.prix_marche` quand des ventes ont eu lieu, sinon
//!   `objets_dispo.prix_base` (le catalogue).
//! - **Facteur de qualité** (armes et équipements uniquement) :
//!   `multiplicateur de rareté × multiplicateur de rang × multiplicateur de
//!   matériau × buffs × durabilité`, où :
//!   - `buffs` est le rapport entre les stats actuelles de l'exemplaire et
//!     ses stats de départ : chaque montée de niveau augmente le prix ;
//!   - `durabilité` est la durabilité ACTUELLE divisée par la durabilité de
//!     base de l'objet (500 + matériau + rang + rareté, voir
//!     `amelioration::durabilite_de_base`). Un objet neuf vaut 1 ; chaque
//!     amélioration payée et chaque niveau, qui augmentent la durabilité,
//!     augmentent le prix ; l'usure le fait baisser.
//!   Les autres objets (objets de base, livres, potions) valent toujours 1.
//!
//! Les ventes passées sont ramenées au prix de référence en divisant leur
//! prix par le facteur de l'exemplaire vendu : une épée de fer rang S vendue
//! 6 000 pèse donc comme un prix de référence de 6 000 / (rareté × rang × 8),
//! et non comme une épée standard.
//!
//! Les multiplicateurs de rang sont ceux de `Rank::multiplicateur` (ceux des
//! statistiques). Ceux de rareté sont définis ici : ils sont à ajuster.

use crate::gameplay::amelioration::{self, Materiau};
use crate::gameplay::objets::{Rank, Rarete};
use crate::gameplay::variantes;

/// Facteur de durabilité : durabilité actuelle / durabilité de base de
/// l'objet (1 pour un objet neuf, plus quand la durabilité a été augmentée,
/// moins quand il est usé). Sans durabilité connue : 1.
pub fn ratio_durabilite(durabilite: Option<i64>, durabilite_de_base: i64) -> f64 {
    match durabilite {
        Some(courante) if durabilite_de_base > 0 => {
            courante.max(0) as f64 / durabilite_de_base as f64
        }
        _ => 1.0,
    }
}

/// Le prix ne tombe jamais à 0 : au minimum 1 % du prix de référence (et le
/// prix d'une ligne de marché doit rester > 0).
pub const FACTEUR_MIN: f64 = 0.01;

/// Multiplicateur de prix de la rareté (à ajuster à ta convenance).
pub fn multiplicateur_rarete(rarete: Rarete) -> f64 {
    match rarete {
            Rarete::Commun => 1.0,
            Rarete::PeuCommun => 1.1,
            Rarete::Rare => 1.25,
            Rarete::SuperRare => 1.5,
            Rarete::Epique => 1.75,
            Rarete::Legendaire => 2.0,
            Rarete::Mythique => 2.5,
        }
}

/// Facteur de qualité d'un exemplaire (voir la documentation du module).
///
/// Une rareté ou un rang inconnu compte pour 1.
///
/// Le matériau (Bois x1 ... Oricalque x120, Trixium x300) multiplie aussi le prix, ainsi
/// que les `buffs` : stats actuelles / stats de départ de l'exemplaire
/// (1 pour un exemplaire neuf). Un matériau inconnu ou absent compte pour 1.
///
/// La `durabilite` actuelle compte aussi, par rapport à la durabilité de
/// base de l'objet (voir `ratio_durabilite`) : `None` compte pour 1.
pub fn facteur_qualite(
    type_objet: &str,
    rarete: Option<&str>,
    rang: Option<&str>,
    durabilite: Option<i64>,
    materiau: Option<&str>,
    buffs: Option<f64>,
) -> f64 {
    // Seuls les armes et équipements ont une qualité.
    if !variantes::type_a_fiche_equipement(type_objet) {
        return 1.0;
    }

    let mut facteur = 1.0;

    let rarete = rarete.and_then(Rarete::depuis_label);
    let rang = rang.and_then(Rank::depuis_label);
    let materiau = materiau.and_then(Materiau::depuis_label);

    if let Some(rarete) = rarete {
        facteur *= multiplicateur_rarete(rarete);
    }

    if let Some(rang) = rang {
        facteur *= rang.multiplicateur();
    }

    if let Some(materiau) = materiau {
        facteur *= materiau.multiplicateur_prix();
    }

    facteur *= ratio_durabilite(
        durabilite,
        amelioration::durabilite_de_base(rarete, rang, materiau),
    );

    if let Some(buffs) = buffs.filter(|b| b.is_finite()) {
        facteur *= buffs.max(1.0);
    }

    facteur.max(FACTEUR_MIN)
}

/// Prix d'un exemplaire : prix de référence × facteur, arrondi, au moins 1.
pub fn prix_estime(prix_reference: i64, facteur: f64) -> i64 {
    ((prix_reference as f64 * facteur).round() as i64).max(1)
}

/// Prix de référence d'un objet : le prix du marché s'il existe (des ventes
/// ont eu lieu), sinon le prix du catalogue.
pub fn prix_reference(prix_base: i64, prix_marche: i64) -> i64 {
    if prix_marche > 0 { prix_marche } else { prix_base }
}

/// Prix d'un exemplaire précis : rareté, rang, matériau, stats et
/// durabilité compris.
#[allow(clippy::too_many_arguments)]
pub fn prix_exemplaire(
    type_objet: &str,
    rarete: Option<&str>,
    rang: Option<&str>,
    durabilite: Option<i64>,
    materiau: Option<&str>,
    buffs: Option<f64>,
    prix_base: i64,
    prix_marche: i64,
) -> i64 {
    prix_estime(
        prix_reference(prix_base, prix_marche),
        facteur_qualite(
            type_objet,
            rarete,
            rang,
            durabilite,
            materiau,
            buffs,
        ),
    )
}

/// Prix de référence que révèlent des transactions récentes.
///
/// Chaque élément est `(prix_total, quantite, facteur de l'exemplaire)`.
/// Moyenne pondérée par la quantité des prix ramenés au facteur 1, arrondie
/// à l'entier le plus proche. `None` s'il n'y a aucune transaction.
pub fn prix_reference_moyen(transactions: &[(i64, i64, f64)]) -> Option<i64> {
    let mut total_normalise = 0.0_f64;
    let mut quantite_totale = 0.0_f64;

    for &(prix_total, quantite, facteur) in transactions {
        if quantite <= 0 || facteur <= 0.0 {
            continue;
        }

        total_normalise += prix_total as f64 / facteur;
        quantite_totale += quantite as f64;
    }

    if quantite_totale <= 0.0 {
        return None;
    }

    Some(((total_normalise / quantite_totale).round() as i64).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gameplay::amelioration::durabilite_de_base;

    fn proche(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    /// Durabilité de base d'un objet (Commun, rang E, bois) : 900.
    const DURA_E: i64 = 900;

    #[test]
    fn un_exemplaire_standard_vaut_le_prix_de_reference() {
        // Commun, rang E (x1), en bois, neuf (durabilité de base), stats de départ.
        let f = facteur_qualite("armes", Some("Commun"), Some("E"), Some(DURA_E), None, None);
        assert!(proche(f, 1.0));
        assert_eq!(prix_estime(60, f), 60);

        // Durabilité inconnue : comme un objet neuf.
        let f = facteur_qualite("armes", Some("Commun"), Some("E"), None, None, None);
        assert!(proche(f, 1.0));
    }

    #[test]
    fn la_rarete_et_le_rang_multiplient_le_prix() {
        let rare = multiplicateur_rarete(Rarete::Rare);
        let neuf = |r, k| {
            let base = durabilite_de_base(Rarete::depuis_label(r), Rank::depuis_label(k), None);
            facteur_qualite("equipment", Some(r), Some(k), Some(base), None, None)
        };

        // Rare et rang B (x4), neuf : rare x 4.
        assert!(proche(neuf("Rare", "B"), rare * 4.0));

        // Un rang G ramène le prix à 60 % (x0,6).
        assert!(proche(neuf("Commun", "G"), 0.6));
        assert_eq!(prix_estime(60, neuf("Commun", "G")), 36);

        // Seul le rang compte quand la rareté est absente (S = x13).
        let f = facteur_qualite("armes", None, Some("S"), None, None, None);
        assert!(proche(f, 13.0));
    }

    #[test]
    fn la_perte_de_durabilite_baisse_le_prix() {
        let base = durabilite_de_base(Some(Rarete::Rare), Some(Rank::B), None);
        let prix = |dura| prix_exemplaire("armes", Some("Rare"), Some("B"), Some(dura), None, None, 100, 0);

        assert_eq!(prix(base), prix(base * 2) / 2);
        assert!(prix(base / 2) < prix(base));
        assert_eq!(prix(base / 2) * 2, prix(base));

        // Un objet cassé ne vaut jamais 0.
        assert_eq!(prix(0), 1);
    }

    #[test]
    fn plus_de_durabilite_augmente_le_prix() {
        // La durabilité de base ne fait que fixer l'échelle : l'améliorer
        // (argent, niveau) fait monter le prix, même si l'objet est « intact ».
        let prix = |dura| prix_exemplaire("armes", Some("Commun"), Some("E"), Some(dura), None, None, 100, 0);

        assert_eq!(prix(DURA_E), 100);
        assert_eq!(prix(DURA_E + DURA_E / 10), 110); // une amélioration payée : +10 %
        assert_eq!(prix(DURA_E * 2), 200);
        assert!(prix(DURA_E * 4) > prix(DURA_E * 2));
    }

    #[test]
    fn le_prix_initial_applique_deja_rarete_rang_et_durabilite() {
        let rare = multiplicateur_rarete(Rarete::Rare);
        let base = durabilite_de_base(Some(Rarete::Rare), Some(Rank::C), None);

        // Aucune vente (prix_marche = 0) : on part du catalogue, soit 60.
        // Épée Rare, rang C (x2), à 40 % de sa durabilité : 60 x rare x 2 x 0,4.
        let usee = prix_exemplaire("armes", Some("Rare"), Some("C"), Some(base * 2 / 5), None, None, 60, 0);
        assert_eq!(usee, (60.0 * rare * 2.0 * 0.4).round() as i64);

        // Même épée neuve : 60 x rare x 2.
        let neuf = prix_exemplaire("armes", Some("Rare"), Some("C"), Some(base), None, None, 60, 0);
        assert_eq!(neuf, (60.0 * rare * 2.0).round() as i64);

        // Une fois le marché connu (référence 100), il remplace le catalogue.
        let marche = prix_exemplaire("armes", Some("Rare"), Some("C"), Some(base), None, None, 60, 100);
        assert_eq!(marche, (100.0 * rare * 2.0).round() as i64);

        // Objet de base : ni rareté ni rang ni durabilité.
        assert_eq!(prix_exemplaire("mineral", None, None, None, None, None, 7, 0), 7);
        assert_eq!(prix_exemplaire("mineral", None, None, None, None, None, 7, 9), 9);
    }

    #[test]
    fn le_materiau_augmente_le_prix() {
        // Catalogue 30 (bois) : une épée de pierre neuve vaut 60.
        let base = durabilite_de_base(None, None, Some(Materiau::Pierre));
        let pierre = facteur_qualite("armes", None, None, Some(base), Some("Pierre"), Some(1.0));
        assert!(proche(pierre, 2.0));
        assert_eq!(prix_estime(30, pierre), 60);

        // Plus le matériau est précieux, plus le prix monte (bois -> oricalque).
        let mut precedent = 0.0;
        for nom in ["Bois", "Pierre", "Cuivre", "Fer", "Diamant", "Mithril", "Oricalque", "Trixium"] {
            let materiau = Materiau::depuis_label(nom);
            let neuf = durabilite_de_base(None, None, materiau);
            let f = facteur_qualite("armes", None, None, Some(neuf), Some(nom), None);
            assert!(f > precedent, "{nom}");
            precedent = f;
        }
        assert!(proche(precedent, 300.0)); // le plus précieux : Trixium
    }

    #[test]
    fn les_stats_augmentent_le_prix() {
        // Fer (x8) neuf avec des stats multipliées par 1,5 par les niveaux.
        let base = durabilite_de_base(None, None, Some(Materiau::Fer));
        let fer = facteur_qualite("armes", None, None, Some(base), Some("Fer"), Some(1.5));
        assert!(proche(fer, 12.0));

        // Plus les stats montent, plus le prix monte.
        let prix = |buffs| {
            prix_exemplaire("armes", Some("Commun"), Some("E"), Some(DURA_E), None, Some(buffs), 100, 0)
        };
        assert!(prix(1.0) < prix(2.0) && prix(2.0) < prix(5.0));
        assert_eq!(prix(1.0), 100);
        assert_eq!(prix(3.0), 300);

        // Des stats inférieures au départ ne font jamais baisser le prix.
        let f = facteur_qualite("armes", None, None, None, None, Some(0.2));
        assert!(proche(f, 1.0));

        // Les objets sans fiche d'équipement ignorent matériau, stats et durabilité.
        let f = facteur_qualite("potion", None, None, Some(5), Some("Fer"), Some(3.0));
        assert!(proche(f, 1.0));
    }

    #[test]
    fn matiere_stats_et_durabilite_se_cumulent_avec_le_rang_et_la_rarete() {
        let rare = multiplicateur_rarete(Rarete::Rare);
        let base = durabilite_de_base(Some(Rarete::Rare), Some(Rank::C), Some(Materiau::Diamant));

        // Rare, rang C (x2), diamant (x20), stats x3, durabilité x2 : tout se multiplie.
        let f = facteur_qualite("armes", Some("Rare"), Some("C"), Some(base * 2), Some("Diamant"), Some(3.0));
        assert!(proche(f, rare * 2.0 * 20.0 * 3.0 * 2.0));
    }

    #[test]
    fn le_prix_ne_tombe_jamais_a_zero() {
        assert_eq!(prix_estime(30, FACTEUR_MIN), 1);
        assert_eq!(prix_estime(0, 5.0), 1);
    }

    #[test]
    fn les_autres_objets_n_ont_pas_de_qualite() {
        // Même avec une marque ou une durabilité résiduelle dans la base.
        for type_objet in ["mineral", "consumable", "enchanted_book", "potion", "military_equipment"] {
            let f = facteur_qualite(type_objet, Some("Mythique"), Some("SSS"), Some(1), None, None);
            assert!(proche(f, 1.0), "{type_objet}");
        }
    }

    #[test]
    fn rarete_ou_rang_inconnus_valent_un() {
        // Marque inconnue : facteur 1 (la durabilité s'évalue sur 500, le minimum).
        let f = facteur_qualite("armes", Some("Divin"), Some("ZZ"), Some(500), None, None);
        assert!(proche(f, 1.0));
    }

    #[test]
    fn la_durabilite_inconnue_ne_penalise_pas() {
        assert!(proche(ratio_durabilite(None, 900), 1.0));
        assert!(proche(ratio_durabilite(Some(450), 900), 0.5));
        assert!(proche(ratio_durabilite(Some(1800), 900), 2.0));
        assert!(proche(ratio_durabilite(Some(5), 0), 1.0));
    }

    #[test]
    fn les_ventes_passees_sont_ramenees_au_prix_de_reference() {
        // Épée rang S (x6) neuve vendue 600 : référence 100.
        assert_eq!(prix_reference_moyen(&[(600, 1, 6.0)]), Some(100));

        // Épée rang S à moitié usée (x3) vendue 300 : même référence.
        assert_eq!(prix_reference_moyen(&[(300, 1, 3.0)]), Some(100));

        // Moyenne pondérée : 3 x 10 puis 1 x 20 -> 12,5 -> 13.
        assert_eq!(prix_reference_moyen(&[(30, 3, 1.0), (20, 1, 1.0)]), Some(13));

        // Rien à moyenner.
        assert_eq!(prix_reference_moyen(&[]), None);
    }
}
