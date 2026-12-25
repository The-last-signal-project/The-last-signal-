[🏠 Documentation](../README.md) > [🎮 GDD](README.md)


# 🛡️ Classes

> **Document :** Classes  
> **Code :** GDD-014  
> **Version :** 1.0.0  
> **Statut :** 🟡 En cours de définition

---

## 📑 Table des matières

1. [Présentation](#1--présentation)
2. [Objectifs](#2--objectifs)
3. [Principes](#3--principes)
4. [Structure des classes](#4--structure-des-classes)
5. [Caractéristiques des classes](#5--caractéristiques-des-classes)
6. [Liste des classes](#6--liste-des-classes)
7. [Classes magiques](#7--classes-magiques)
8. [Classes de combat rapproché](#8--classes-de-combat-rapproché)
9. [Classes militaires](#9--classes-militaires)
10. [Classes spécialisées](#10--classes-spécialisées)
11. [Portée et précision](#11--portée-et-précision)
12. [Initialisation d'une classe](#12--initialisation-dune-classe)
13. [Classe par défaut](#13--classe-par-défaut)
14. [Interactions avec les statistiques](#14--interactions-avec-les-statistiques)
15. [Interactions avec les compétences](#15--interactions-avec-les-compétences)
16. [Équilibrage](#16--équilibrage)
17. [Implémentation technique](#17--implémentation-technique)
18. [Tableau récapitulatif](#18--tableau-récapitulatif)
19. [Documents liés](#19--documents-liés)

---

## 1. 📖 Présentation

Les classes définissent les caractéristiques de base et les spécialisations possibles d'un personnage dans **The Last Signal**.

Chaque classe possède une configuration de base déterminant huit paramètres :

- Force ;
- Dextérité ;
- Constitution ;
- Intelligence ;
- Sagesse ;
- Charisme ;
- Portée ;
- Précision.

Ces valeurs permettent de différencier les classes dès leur initialisation.

Le système actuel comporte **15 classes** :

- Mage ;
- Druide ;
- Prêtre ;
- Nécromancien ;
- Sorcier ;
- Épéiste ;
- Chevalier lourd ;
- Chevalier ;
- Soldat d'infanterie ;
- Soldat de cavalerie ;
- Gendarme ;
- Force spéciale d'intervention ;
- Voleur ;
- Assassin ;
- Archer.

---

## 2. 🎯 Objectifs

Le système de classes doit permettre de :

- différencier les personnages ;
- proposer plusieurs spécialisations ;
- définir des caractéristiques initiales propres à chaque classe ;
- créer des styles de jeu différents ;
- fournir une base aux systèmes de combat ;
- favoriser la complémentarité entre les joueurs ;
- fonctionner avec les compétences et la progression.

---

## 3. 🧭 Principes

### Spécialisation

Chaque classe possède une répartition de caractéristiques qui lui est propre.

### Différenciation

Deux personnages de classes différentes peuvent posséder des caractéristiques initiales différentes.

### Cohérence

Les valeurs des classes doivent correspondre aux systèmes de statistiques et de gameplay.

### Équilibrage

Aucune classe ne doit être systématiquement supérieure aux autres dans toutes les situations.

### Évolution

Les caractéristiques de base constituent le point de départ du personnage. Leur évolution doit être définie avec le système de progression.

---

## 4. 🧩 Structure des classes

Chaque classe est représentée par une structure `ClassBase`.

Cette structure contient huit valeurs :

| Champ Rust | Statistique correspondante | Description |
|---|---|---|
| `strength` | FOR | Force |
| `dex` | DEX | Dextérité |
| `con` | CON | Constitution |
| `int` | INT | Intelligence |
| `sag` | SAG | Sagesse |
| `cha` | CHA | Charisme |
| `portee` | Portée | Valeur de portée |
| `precision` | Précision | Valeur de précision |

Les six premières valeurs correspondent aux caractéristiques principales définies dans `12_STATISTIQUES.md`.

Les deux dernières sont des paramètres supplémentaires propres à la configuration de classe.

---

## 5. 📊 Caractéristiques des classes

### FOR — Force

Correspond au champ `strength`.

Représente la force physique de base attribuée à la classe.

### DEX — Dextérité

Correspond au champ `dex`.

Représente la dextérité de base attribuée à la classe.

### CON — Constitution

Correspond au champ `con`.

Représente la constitution de base attribuée à la classe.

### INT — Intelligence

Correspond au champ `int`.

Représente l'intelligence de base attribuée à la classe.

### SAG — Sagesse

Correspond au champ `sag`.

Représente la sagesse de base attribuée à la classe.

### CHA — Charisme

Correspond au champ `cha`.

Représente le charisme de base attribué à la classe.

### Portée

Correspond au champ `portee`.

Définit une valeur de portée propre à la classe.

L'unité, les limites et les règles d'utilisation de cette valeur restent à définir.

### Précision

Correspond au champ `precision`.

Définit une valeur de précision propre à la classe.

Sa formule d'utilisation dans les systèmes de combat reste à définir.

---

## 6. 📋 Liste des classes

Les valeurs ci-dessous sont celles de l'implémentation actuelle de `class_base`.

### 6.1 Mage

<badge color="info">Classe magique</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 10 |
| DEX | 10 |
| CON | 13 |
| INT | 20 |
| SAG | 15 |
| CHA | 10 |
| Portée | 15 |
| Précision | 10 |

### 6.2 Druide

<badge color="info">Classe magique</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 10 |
| DEX | 12 |
| CON | 14 |
| INT | 14 |
| SAG | 20 |
| CHA | 12 |
| Portée | 12 |
| Précision | 12 |

### 6.3 Prêtre

<badge color="info">Classe magique</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 11 |
| DEX | 10 |
| CON | 14 |
| INT | 15 |
| SAG | 20 |
| CHA | 14 |
| Portée | 10 |
| Précision | 11 |

### 6.4 Nécromancien

<badge color="info">Classe magique</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 8 |
| DEX | 10 |
| CON | 12 |
| INT | 20 |
| SAG | 16 |
| CHA | 12 |
| Portée | 14 |
| Précision | 10 |

### 6.5 Sorcier

<badge color="info">Classe magique</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 8 |
| DEX | 11 |
| CON | 12 |
| INT | 19 |
| SAG | 14 |
| CHA | 14 |
| Portée | 14 |
| Précision | 10 |

### 6.6 Épéiste

<badge color="success">Combat rapproché</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 17 |
| DEX | 16 |
| CON | 14 |
| INT | 8 |
| SAG | 11 |
| CHA | 12 |
| Portée | 3 |
| Précision | 12 |

### 6.7 Chevalier lourd

<badge color="success">Combat rapproché</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 18 |
| DEX | 8 |
| CON | 18 |
| INT | 8 |
| SAG | 10 |
| CHA | 12 |
| Portée | 2 |
| Précision | 9 |

### 6.8 Chevalier

<badge color="success">Combat rapproché</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 16 |
| DEX | 11 |
| CON | 16 |
| INT | 9 |
| SAG | 11 |
| CHA | 14 |
| Portée | 3 |
| Précision | 10 |

### 6.9 Soldat d'infanterie

<badge color="warning">Classe militaire</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 15 |
| DEX | 12 |
| CON | 16 |
| INT | 9 |
| SAG | 12 |
| CHA | 10 |
| Portée | 10 |
| Précision | 12 |

### 6.10 Soldat de cavalerie

<badge color="warning">Classe militaire</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 15 |
| DEX | 15 |
| CON | 14 |
| INT | 9 |
| SAG | 11 |
| CHA | 12 |
| Portée | 4 |
| Précision | 11 |

### 6.11 Gendarme

<badge color="warning">Classe militaire</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 14 |
| DEX | 13 |
| CON | 15 |
| INT | 11 |
| SAG | 13 |
| CHA | 14 |
| Portée | 12 |
| Précision | 12 |

### 6.12 Force spéciale d'intervention

<badge color="warning">Classe militaire</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 15 |
| DEX | 16 |
| CON | 15 |
| INT | 12 |
| SAG | 14 |
| CHA | 10 |
| Portée | 20 |
| Précision | 14 |

### 6.13 Voleur

<badge color="discovery">Classe spécialisée</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 11 |
| DEX | 20 |
| CON | 11 |
| INT | 12 |
| SAG | 12 |
| CHA | 13 |
| Portée | 6 |
| Précision | 13 |

### 6.14 Assassin

<badge color="discovery">Classe spécialisée</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 13 |
| DEX | 19 |
| CON | 11 |
| INT | 11 |
| SAG | 14 |
| CHA | 9 |
| Portée | 4 |
| Précision | 15 |

### 6.15 Archer

<badge color="discovery">Classe spécialisée</badge>

| Caractéristique | Valeur |
|---|---:|
| FOR | 11 |
| DEX | 19 |
| CON | 12 |
| INT | 10 |
| SAG | 16 |
| CHA | 10 |
| Portée | 25 |
| Précision | 15 |

---

## 7. 🔮 Classes magiques

Cette catégorie regroupe les classes suivantes :

- Mage ;
- Druide ;
- Prêtre ;
- Nécromancien ;
- Sorcier.

Leurs configurations présentent des valeurs élevées en Intelligence ou en Sagesse.

Les rôles détaillés, les pouvoirs et les mécaniques propres à ces classes restent à définir dans les systèmes de compétences et de gameplay.

---

## 8. ⚔️ Classes de combat rapproché

Cette catégorie regroupe :

- Épéiste ;
- Chevalier lourd ;
- Chevalier.

Ces classes possèdent des valeurs de Force et de Constitution adaptées à leur configuration actuelle.

Leur fonctionnement détaillé sera défini avec les systèmes de combat et d'équipement.

---

## 9. 🎖️ Classes militaires

Cette catégorie regroupe :

- Soldat d'infanterie ;
- Soldat de cavalerie ;
- Gendarme ;
- Force spéciale d'intervention.

Ces classes possèdent des configurations de caractéristiques et de portée différentes.

Leur intégration avec le mode armée et le système de grades devra être précisée.

---

## 10. 🥷 Classes spécialisées

Cette catégorie regroupe :

- Voleur ;
- Assassin ;
- Archer.

Ces classes possèdent des valeurs de Dextérité élevées et des paramètres de portée et de précision qui leur sont propres.

Leurs mécaniques détaillées restent à définir.

---

## 11. 🎯 Portée et précision

Chaque classe possède deux paramètres supplémentaires.

### Portée

La valeur `portee` est définie directement dans `ClassBase`.

Exemples :

- Chevalier lourd : 2 ;
- Épéiste : 3 ;
- Mage : 15 ;
- Force spéciale d'intervention : 20 ;
- Archer : 25.

L'unité de mesure et les règles de conversion de cette valeur ne sont pas encore définies.

Il faudra notamment déterminer si la portée représente :

- une distance maximale d'action ;
- une portée d'attaque ;
- une portée de compétence ;
- une valeur de référence utilisée par le système de combat.

### Précision

La valeur `precision` est également définie dans `ClassBase`.

Exemples :

- Chevalier lourd : 9 ;
- Mage : 10 ;
- Épéiste : 12 ;
- Assassin : 15 ;
- Archer : 15.

La formule qui transforme cette valeur en chance de réussite ou en précision effective reste à définir dans `16_COMBAT.md`.

---

## 12. ⚙️ Initialisation d'une classe

La classe d'un personnage est utilisée pour obtenir sa configuration de base.

La fonction Rust actuelle est :

```rust
pub fn class_base(class: &str) -> ClassBase {
    match class {
        "Mage" => ClassBase {
            strength: 10,
            dex: 10,
            con: 13,
            int: 20,
            sag: 15,
            cha: 10,
            portee: 15,
            precision: 10
        },

        // Autres classes...

        _ => ClassBase {
            strength: 10,
            dex: 10,
            con: 10,
            int: 10,
            sag: 10,
            cha: 10,
            portee: 10,
            precision: 10
        },
    }
}
```

La fonction reçoit le nom d'une classe et retourne une structure `ClassBase` contenant ses huit valeurs.

Les valeurs retournées constituent la configuration de base de la classe.

---

## 13. 🔧 Classe par défaut

Lorsque le nom fourni ne correspond à aucune classe reconnue, le code utilise une configuration par défaut.

| Caractéristique | Valeur |
|---|---:|
| FOR | 10 |
| DEX | 10 |
| CON | 10 |
| INT | 10 |
| SAG | 10 |
| CHA | 10 |
| Portée | 10 |
| Précision | 10 |

Cette configuration est définie dans le cas `_` du `match`.

Elle permet à la fonction de retourner une structure `ClassBase` même lorsqu'aucune correspondance n'est trouvée.

**Point de vigilance :** le système devra décider si une classe inconnue doit réellement recevoir cette configuration ou si elle doit être refusée lors de la création du personnage.

---

## 14. 📊 Interactions avec les statistiques

Les six caractéristiques de `ClassBase` correspondent aux statistiques principales de `12_STATISTIQUES.md`.

| ClassBase | Statistique GDD |
|---|---|
| `strength` | FOR |
| `dex` | DEX |
| `con` | CON |
| `int` | INT |
| `sag` | SAG |
| `cha` | CHA |

Les modificateurs associés pourront être calculés à partir des valeurs de caractéristiques avec la fonction `get_modifier` définie dans `PersoCore`.

Les interactions exactes entre les valeurs de classe et la génération des statistiques doivent être déterminées.

**Règle à valider :** il faut préciser si les valeurs de `ClassBase` remplacent les caractéristiques générées, ou si elles servent de base à laquelle s'ajoutent d'autres valeurs.

---

## 15. 🧠 Interactions avec les compétences

Les classes devront fonctionner avec l'arbre de compétences défini dans `13_COMPETENCES.md`.

Les compétences pourront être utilisées pour développer différentes spécialisations.

Les éventuelles restrictions de compétences par classe restent à définir.

Le système devra notamment déterminer si :

- toutes les classes peuvent débloquer toutes les compétences ;
- certaines compétences sont réservées à certaines classes ;
- certaines classes bénéficient de bonus particuliers ;
- les classes peuvent évoluer vers des spécialisations supplémentaires.

Aucune restriction de ce type n'est actuellement définie par la fonction `class_base`.

---

## 16. ⚖️ Équilibrage

L'équilibrage des classes devra prendre en compte :

- les six caractéristiques principales ;
- la portée ;
- la précision ;
- les modificateurs ;
- les statistiques dérivées ;
- les compétences disponibles ;
- l'équipement ;
- les systèmes PvE et PvP.

Il faudra éviter qu'une classe possède simultanément les meilleures caractéristiques dans toutes les catégories.

Les valeurs actuelles constituent une base d'implémentation et pourront être ajustées après les tests.

---

## 17. 💻 Implémentation technique

La logique actuelle est implémentée en Rust.

La fonction `class_base` utilise une correspondance `match` sur le nom de classe.

Chaque branche retourne une structure `ClassBase`.

Les champs utilisés actuellement sont :

```rust
strength
dex
con
int
sag
cha
portee
precision
```

Les noms des classes doivent correspondre aux chaînes utilisées dans la fonction.

Exemples :

```text
"Mage"
"Druide"
"Prêtre"
"Chevalier lourd"
"Soldat d'infanterie"
"Force spéciale d'intervention"
```

La gestion des noms de classes devra être cohérente entre :

- le client ;
- le serveur ;
- la création du personnage ;
- la sauvegarde ;
- le chargement du personnage.

À terme, l'utilisation d'identifiants internes stables pour les classes pourra éviter les problèmes liés aux différences d'écriture ou de casse.

---

## 18. 📋 Tableau récapitulatif

| Classe | FOR | DEX | CON | INT | SAG | CHA | Portée | Précision |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Mage | 10 | 10 | 13 | 20 | 15 | 10 | 15 | 10 |
| Druide | 10 | 12 | 14 | 14 | 20 | 12 | 12 | 12 |
| Prêtre | 11 | 10 | 14 | 15 | 20 | 14 | 10 | 11 |
| Nécromancien | 8 | 10 | 12 | 20 | 16 | 12 | 14 | 10 |
| Sorcier | 8 | 11 | 12 | 19 | 14 | 14 | 14 | 10 |
| Épéiste | 17 | 16 | 14 | 8 | 11 | 12 | 3 | 12 |
| Chevalier lourd | 18 | 8 | 18 | 8 | 10 | 12 | 2 | 9 |
| Chevalier | 16 | 11 | 16 | 9 | 11 | 14 | 3 | 10 |
| Soldat d'infanterie | 15 | 12 | 16 | 9 | 12 | 10 | 10 | 12 |
| Soldat de cavalerie | 15 | 15 | 14 | 9 | 11 | 12 | 4 | 11 |
| Gendarme | 14 | 13 | 15 | 11 | 13 | 14 | 12 | 12 |
| Force spéciale d'intervention | 15 | 16 | 15 | 12 | 14 | 10 | 20 | 14 |
| Voleur | 11 | 20 | 11 | 12 | 12 | 13 | 6 | 13 |
| Assassin | 13 | 19 | 11 | 11 | 14 | 9 | 4 | 15 |
| Archer | 11 | 19 | 12 | 10 | 16 | 10 | 25 | 15 |

---

## 19. 📚 Documents liés

### GDD

* [`01_VISION.md`](01_VISION.md)
* [`09_PERSONNAGES.md`](09_PERSONNAGES.md)
* [`10_CREATION_PERSONNAGE.md`](10_CREATION_PERSONNAGE.md)
* [`11_PROGRESSION.md`](11_PROGRESSION.md)
* [`12_STATISTIQUES.md`](12_STATISTIQUES.md)
* [`13_COMPETENCES.md`](13_COMPETENCES.md)
* [`15_GAMEPLAY.md`](15_GAMEPLAY.md)
* [`16_COMBAT.md`](16_COMBAT.md)
* [`20_INVENTAIRE.md`](20_INVENTAIRE.md)
* [`21_EQUIPEMENT.md`](21_EQUIPEMENT.md)
* [`36_GUILDES.md`](36_GUILDES.md)
* [`37_GROUPES.md`](37_GROUPES.md)
* [`39_PVE.md`](39_PVE.md)
* [`40_PVP.md`](40_PVP.md)

### Documentation générale

* [`../README.md`](../README.md)
* [`../ROADMAP.md`](../ROADMAP.md)
* [`../ARCHITECTURE.md`](../ARCHITECTURE.md)

---

## 📌 État du document

**Version :** 1.0.0  
**Statut :** 🟡 En cours de définition  
**Dernière mise à jour :** À définir

Ce document décrit les 15 classes actuellement présentes dans l'implémentation Rust de `class_base`.

Les valeurs de caractéristiques, de portée et de précision sont reprises de la fonction existante.

Les rôles détaillés, les restrictions de compétences et les règles d'évolution restent à définir.

---

## Navigation

⬅️ [Competences](13_COMPETENCES.md)

➡️ [Gameplay](15_GAMEPLAY.md)


----
<img width="1024" height="559" alt="image" src="https://github.com/user-attachments/assets/d96d0663-e01c-4911-841e-838f23e0e7cb" />
