
# THE LAST SIGNAL V1
## Guide d'installation sur Windows

Bienvenue dans **The Last Signal** !

Ce guide vous accompagne dans le téléchargement, l'installation et le lancement du jeu sur Windows.

---

## 1. Configuration requise

Avant de commencer, assurez-vous de disposer de :

- Windows 10 ou Windows 11 (64 bits).
- Une connexion Internet.
- Plusieurs Go d'espace disque disponible.
- Des droits administrateur.
- `winget` (Gestionnaire de packages Windows).

> **Attention :** l'installation des outils de compilation Visual Studio peut nécessiter plusieurs Go d'espace disque et un redémarrage de Windows.

---

## 2. Télécharger le projet

1. Rendez-vous sur le dépôt officiel :
   https://github.com/The-last-signal-project/The-last-signal-

2. Cliquez sur le bouton **Code**.
3. Sélectionnez **Download ZIP**.
4. Extrayez l'archive téléchargée dans un dossier de votre choix.
5. Ouvrez le dossier du projet.

Vous devez notamment retrouver les éléments suivants :

```text
The-last-signal/
├── client_python/
├── server_rust/
├── requirements.txt
├── start.ps1
└── install_windows.bat
```

---

## 3. Installer les dépendances

Le projet dispose d'un installateur automatique pour Windows.

1. Ouvrez le dossier du projet.
2. Repérez `install_windows.bat`.
3. Faites un clic droit sur le fichier.
4. Cliquez sur **Exécuter en tant qu'administrateur**.
5. Autorisez les installations si Windows vous le demande.
6. Patientez jusqu'à la fin de l'installation.

L'installateur prend en charge :

- **Python 3.14** : environnement d'exécution du client.
- **Rust et Cargo** : compilation du serveur.
- **Visual Studio Build Tools** : outils de compilation C++.
- **Git** : gestion du code source.
- **Dépendances Python** : bibliothèques nécessaires au jeu.
- **Environnement virtuel** : installation isolée des dépendances.
- **Compilation du serveur Rust**.

L'installation peut prendre plusieurs minutes.

Ne fermez pas la fenêtre pendant le processus.

> Si Windows doit redémarrer pour terminer l'installation des outils, redémarrez votre ordinateur puis relancez l'installateur.

---

## 4. Lancer The Last Signal

Une fois l'installation terminée, vous pouvez lancer le jeu.

### Méthode 1 : depuis l'installateur

Si l'installateur vous propose de démarrer le jeu, choisissez **Oui**.

### Méthode 2 : manuellement

1. Ouvrez le dossier du projet.
2. Ouvrez un terminal PowerShell dans ce dossier.
3. Exécutez la commande suivante :

```powershell
powershell -ExecutionPolicy Bypass -File .\start.ps1
```

Le script démarre le serveur local puis lance le client du jeu.

---

## 5. Résolution des problèmes

### Python introuvable

Redémarrez Windows puis relancez l'installateur.

### Rust ou Cargo introuvable

Vérifiez que Rust est installé. Si nécessaire, relancez l'installateur après un redémarrage.

### Erreur de compilation C++

Vérifiez que les Visual Studio Build Tools sont installés avec la charge de travail **Développement Desktop en C++**.

### Le jeu ne démarre pas

Vérifiez que l'installation des dépendances s'est terminée correctement.

Consultez les messages affichés dans le terminal pour identifier l'erreur.

Si le problème persiste, signalez-le dans la section [Issues du projet](https://github.com/The-last-signal-project/The-last-signal-/issues).

---

## 6. Informations sur la V1

La V1 est une version destinée aux premiers essais de The Last Signal.

Certaines fonctionnalités peuvent être incomplètes ou évoluer au fil des mises à jour.

**Important :** le lancement actuel utilise un serveur local. Cela ne signifie pas qu'un serveur public est disponible.

---

## 7. Support et communauté

Vous avez rencontré un problème ou souhaitez signaler un bug ?

Rendez-vous sur le dépôt officiel :

[The Last Signal — GitHub](https://github.com/The-last-signal-project/The-last-signal-)

Vous pouvez également consulter les [Issues](https://github.com/The-last-signal-project/The-last-signal-/issues).

---

**The Last Signal — Installation Guide V1**

*Merci de participer aux premiers tests du projet !*
