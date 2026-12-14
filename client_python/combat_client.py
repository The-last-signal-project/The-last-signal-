"""
Combat côté client : arme choisie, clic pour attaquer, arc bandé, recharge,
monstres, effets visuels et journal.

Aucune dépendance à Qt : la fenêtre de jeu (game.py) lui transmet la souris,
les paquets du serveur et dessine ce qu'il expose. Le serveur décide de tout
(jets de dés, dégâts, recharge de 0,5 s) ; ce module ne fait que préparer les
requêtes COMBAT_REQUEST et mémoriser les réponses.

Commandes :
    C            : change d'arme parmi celles qui sont équipées
    clic gauche  : attaque la cible la plus proche du curseur (à mains nues si
                   aucune arme n'est équipée)
    clic maintenu: bande un arc ou une arbalète ; on tire en relâchant
"""

from __future__ import annotations

import time
from dataclasses import dataclass
from typing import Callable

# Emplacements des armes, dans l'ordre de changement avec C.
ARMES = ("arme_contact", "arme_distance", "arme_feu", "arme_magique")

NOMS_ARMES = {
    "arme_contact": "Arme de contact",
    "arme_distance": "Arc / arbalète",
    "arme_feu": "Arme à feu",
    "arme_magique": "Arme magique",
}

# Valeur de `arme` dans la requête pour frapper sans arme (comme le serveur).
MAINS_NUES = "mains_nues"

# Mêmes valeurs que le serveur (combat/regles.rs) : l'affichage seulement,
# le serveur reste seul juge.
COOLDOWN_S = 0.5
CHARGE_MIN_S = 0.6
RAYON_CURSEUR = 40

DUREE_TRAIT_S = 0.18
DUREE_TEXTE_S = 1.0
DUREE_JOURNAL_S = 7.0
LIGNES_JOURNAL = 6

# Couleurs (R, G, B)
ROUGE = (230, 60, 60)
ORANGE = (255, 170, 40)
GRIS = (170, 170, 170)
BLEU = (110, 180, 255)
BLANC = (240, 240, 240)
COULEURS_ARMES = {
    "arme_contact": (255, 255, 255),
    "arme_distance": (255, 220, 120),
    "arme_feu": (255, 140, 60),
    "arme_magique": (160, 120, 255),
}


def armes_equipees(stats: dict | None) -> list[dict]:
    """Armes portées et en état, d'après les stats du serveur, dans l'ordre de
    `ARMES`."""

    portees = (stats or {}).get("equipement") or []
    par_emplacement = {
        o.get("emplacement"): o for o in portees if (o.get("durabilite") or 0) > 0
    }

    return [par_emplacement[a] for a in ARMES if a in par_emplacement]


def arme_suivante(courante: str | None, armes: list[dict]) -> str | None:
    """Arme qui suit `courante` parmi `armes` (la première si `courante` n'en
    fait pas partie ; `None` s'il n'y en a aucune)."""

    emplacements = [a["emplacement"] for a in armes]

    if not emplacements:
        return None

    if courante not in emplacements:
        return emplacements[0]

    return emplacements[(emplacements.index(courante) + 1) % len(emplacements)]


@dataclass
class Effet:
    """Un effet visuel temporaire : texte flottant ou trait d'attaque."""

    genre: str            # "texte" ou "trait"
    x: float
    y: float
    debut: float
    fin: float
    texte: str = ""
    couleur: tuple = BLANC
    x2: float = 0.0
    y2: float = 0.0

    def progression(self, maintenant: float) -> float:
        duree = max(self.fin - self.debut, 1e-6)

        return min(1.0, max(0.0, (maintenant - self.debut) / duree))


class CombatClient:
    """État du combat du joueur local."""

    def __init__(self, horloge: Callable[[], float] = time.monotonic) -> None:
        self.horloge = horloge

        self.monstres: list[dict] = []
        self.arme: str | None = None
        self.curseur: tuple[float, float] = (0.0, 0.0)

        self.cooldown_fin = 0.0
        self.charge_debut: float | None = None
        # Une attaque envoyée attend sa réponse (évite les doubles envois).
        self.attente_jusqua = 0.0

        self.effets: list[Effet] = []
        self.journal: list[tuple[str, float]] = []

    # ---------------------------------------------------------
    # JOURNAL
    # ---------------------------------------------------------

    def ecrire(self, message: str) -> None:
        self.journal.append((message, self.horloge() + DUREE_JOURNAL_S))
        self.journal = self.journal[-LIGNES_JOURNAL:]

    def lignes_journal(self) -> list[str]:
        maintenant = self.horloge()
        self.journal = [(m, fin) for m, fin in self.journal if fin > maintenant]

        return [m for m, _ in self.journal]

    # ---------------------------------------------------------
    # MONSTRES
    # ---------------------------------------------------------

    def maj_monstres(self, donnees: dict) -> None:
        monstres = donnees.get("monstres") if isinstance(donnees, dict) else None
        self.monstres = list(monstres) if isinstance(monstres, list) else []

    # ---------------------------------------------------------
    # ARME CHOISIE (touche C)
    # ---------------------------------------------------------

    def choisir_arme_suivante(self, stats: dict | None) -> str:
        """Passe à l'arme équipée suivante. Retourne le message affiché."""

        if stats is None:
            message = "Stats pas encore chargées"
        else:
            armes = armes_equipees(stats)
            self.arme = arme_suivante(self.arme, armes)

            if self.arme is None:
                message = "Mains nues (aucune arme équipée)"
            else:
                objet = next(a for a in armes if a["emplacement"] == self.arme)
                message = f"Arme : {NOMS_ARMES[self.arme]} - {objet.get('nom', '?')}"

        self.annuler_charge()
        self.ecrire(message)

        return message

    def arme_courante(self, stats: dict | None) -> dict | None:
        """L'arme choisie si elle est toujours équipée ; sinon la première."""

        armes = armes_equipees(stats)

        if self.arme not in [a["emplacement"] for a in armes]:
            self.arme = armes[0]["emplacement"] if armes else None

        return next((a for a in armes if a["emplacement"] == self.arme), None)

    # ---------------------------------------------------------
    # RECHARGE
    # ---------------------------------------------------------

    def cooldown_restant(self) -> float:
        return max(0.0, self.cooldown_fin - self.horloge())

    def en_recharge(self) -> bool:
        return self.cooldown_restant() > 0

    # ---------------------------------------------------------
    # SOURIS
    # ---------------------------------------------------------

    def deplacer(self, x: float, y: float) -> None:
        self.curseur = (x, y)

    def _requete(self, x: float, y: float, charge_ms: int) -> dict:
        self.attente_jusqua = self.horloge() + 1.5

        # Sans arme équipée, on frappe à mains nues.
        return {
            "action": "attack",
            "arme": self.arme or MAINS_NUES,
            "x": x,
            "y": y,
            "charge_ms": charge_ms,
        }

    def appuyer(self, x: float, y: float, stats: dict | None) -> dict | None:
        """Clic gauche enfoncé. Retourne la requête à envoyer, ou `None`
        (un arc se bande d'abord : le tir part au relâchement)."""

        self.curseur = (x, y)

        if stats is None:
            self.ecrire("Stats pas encore chargées")
            return None

        # Sans arme équipée (`arme` devient None) : mains nues.
        self.arme_courante(stats)

        if self.en_recharge():
            self.ecrire(f"Recharge : encore {self.cooldown_restant():.1f} s")
            return None

        if self.horloge() < self.attente_jusqua:
            return None

        if self.arme == "arme_distance":
            self.charge_debut = self.horloge()
            return None

        return self._requete(x, y, 0)

    def relacher(self, x: float, y: float) -> dict | None:
        """Clic gauche relâché : tire à l'arc s'il était assez bandé."""

        self.curseur = (x, y)

        if self.charge_debut is None:
            return None

        duree = self.horloge() - self.charge_debut
        self.charge_debut = None

        if duree < CHARGE_MIN_S:
            self.ecrire("Bandez l'arc plus longtemps avant de tirer")
            return None

        return self._requete(x, y, int(duree * 1000))

    def annuler_charge(self) -> None:
        self.charge_debut = None

    def charge_ratio(self) -> float | None:
        """Avancement du bandage (0 à 1, 1 = prêt à tirer), ou `None` si on ne
        bande pas."""

        if self.charge_debut is None:
            return None

        return min(1.0, (self.horloge() - self.charge_debut) / CHARGE_MIN_S)

    # ---------------------------------------------------------
    # RÉPONSE DU SERVEUR
    # ---------------------------------------------------------

    def gerer_reponse(self, donnees: dict) -> bool:
        """Traite la réponse à une attaque. Retourne vrai si les stats du
        personnage ont pu changer (mana, XP, niveau, dégâts, butin)."""

        self.attente_jusqua = 0.0

        if not isinstance(donnees, dict):
            return False

        if not donnees.get("ok"):
            self.ecrire(donnees.get("message", "Attaque impossible"))

            restant = donnees.get("cooldown_restant_ms")
            if restant:
                self.cooldown_fin = self.horloge() + restant / 1000.0

            return False

        self.cooldown_fin = self.horloge() + donnees.get("cooldown_ms", 500) / 1000.0
        self.ecrire(donnees.get("message", "Attaque"))

        for butin in donnees.get("butin") or []:
            marque = " - ".join(x for x in (butin.get("rarete"), butin.get("rang")) if x)
            self.ecrire(
                f"Butin : {butin.get('nom', '?')} x{butin.get('quantite', 1)}"
                + (f"  [{marque}]" if marque else "")
            )

        if donnees.get("niveaux_gagnes"):
            self.ecrire(f"Niveau {donnees.get('niv')} ! (+20 % PV, PM et faim)")

        if donnees.get("affixes_gagnes"):
            self.ecrire("Affixe gagné")

        return True

    # ---------------------------------------------------------
    # ÉVÉNEMENTS (diffusés à tous les joueurs)
    # ---------------------------------------------------------

    def _texte(self, x: float, y: float, texte: str, couleur: tuple) -> None:
        maintenant = self.horloge()
        self.effets.append(Effet("texte", x, y, maintenant, maintenant + DUREE_TEXTE_S, texte, couleur))

    def gerer_evenement(
        self,
        donnees: dict,
        session_locale: str | None,
        position_locale: tuple[float, float],
    ) -> bool:
        """Traite un événement du combat. Retourne vrai s'il concerne le joueur
        local (ses PV ont pu changer)."""

        if not isinstance(donnees, dict):
            return False

        genre = donnees.get("type")
        maintenant = self.horloge()
        x, y = donnees.get("x", 0), donnees.get("y", 0)
        moi = session_locale is not None and donnees.get("session") == session_locale

        if genre == "boule_de_feu":
            self.effets.append(Effet(
                "explosion", x, y, maintenant, maintenant + 0.5,
                couleur=ORANGE, x2=donnees.get("rayon", 50),
            ))
        elif genre == "soin" and moi:
            self.ecrire("Affixe Soin : PV rendus")
            return True
        elif genre == "mana" and moi:
            self.ecrire("Affixe Mana : mana rendu")
            return True
        elif genre == "attaque":
            self.effets.append(Effet(
                "trait", donnees.get("px", 0), donnees.get("py", 0),
                maintenant, maintenant + DUREE_TRAIT_S,
                couleur=COULEURS_ARMES.get(donnees.get("arme"), BLANC),
                x2=x, y2=y,
            ))
        elif genre == "monstre_touche":
            critique = donnees.get("critique")
            self._texte(x, y - 15, f"-{donnees.get('degats', 0)}" + ("!" if critique else ""),
                        ORANGE if critique else BLANC)
        elif genre == "monstre_rate":
            self._texte(x, y - 15, "raté", GRIS)
        elif genre == "monstre_mort":
            self._texte(x, y - 30, "tué", BLANC)
        elif genre == "joueur_touche" and moi:
            critique = donnees.get("critique")
            self._texte(
                position_locale[0], position_locale[1] - 10,
                f"-{donnees.get('degats', 0)}" + ("!" if critique else ""), ROUGE,
            )
            self.ecrire(
                f"Un monstre vous frappe : -{donnees.get('degats', 0)} PV"
                + (" (20 naturel : dégâts doublés)" if critique else "")
            )

            usure = donnees.get("usure")
            if usure:
                self.ecrire(
                    f"Votre {usure.get('nom', '?')} se brise !"
                    if usure.get("detruit")
                    else f"Votre {usure.get('nom', '?')} s'use (-{usure.get('perte', 0)})"
                )

            return True
        elif genre == "equipement_detruit" and moi:
            self.ecrire(f"Votre {donnees.get('nom', 'arme')} se brise !")
            return True
        elif genre == "joueur_esquive" and moi:
            self._texte(position_locale[0], position_locale[1] - 10, "esquivé", BLEU)
        elif genre == "joueur_ko" and moi:
            self.ecrire("Vous êtes mort(e)")
            return True

        return False

    def effets_actifs(self) -> list[Effet]:
        maintenant = self.horloge()
        self.effets = [e for e in self.effets if e.fin > maintenant]

        return list(self.effets)
