//! Système de combat : monstres, attaques des joueurs, butin.
//!
//! * `regles`  : règles pures (jets, XP, ciblage, déplacement), sans état.
//! * `etat`    : monstres vivants et recharge des attaques (état partagé).
//! * `boucle`  : tâche du serveur (hordes toutes les 10 s, marche et coups
//!   des monstres, diffusion de l'état aux clients).
//! * `attaque` : résolution de l'attaque d'un joueur (paquet CombatRequest).

pub mod attaque;
pub mod boucle;
pub mod etat;
pub mod regles;

pub use etat::EtatCombat;
