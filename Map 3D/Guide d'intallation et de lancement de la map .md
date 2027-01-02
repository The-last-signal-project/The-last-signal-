\# \*\*THE LAST SIGNAL — GUIDE D'INSTALLATION ET DE LANCEMENT DE LA MAP 3D \*\*



\## 1. PRÉSENTATION



Ce guide explique comment installer les dépendances, configurer l'environnement Python et lancer la map 3D de The Last Signal.



\*\*Version :\*\* Télécharger la version la plus grande disponible 

Puis extraire le dossier que vous venait de télécharger 

\*\*Module principal :\*\* `client\_python.world3d`  

\*\*Langage :\*\* Python  

\*\*Moteur graphique :\*\* VisPy / OpenGL



\## 2. PRÉREQUIS



Avant de commencer, il faut disposer de :



\- Windows 10 ou Windows 11

\- Python installé

\- pip (gestionnaire de paquets Python)

\- Une carte graphique compatible avec OpenGL

\- Une connexion Internet pour installer les dépendances



Vérifier Python :



```cmd

python --version

```



Vérifier pip :



```cmd

python -m pip --version

```



\## 3. ACCÉDER AU DOSSIER DU PROJET



Ouvrir CMD ou le terminal de VS Code.



Se placer dans le dossier racine de la map 3D, celui qui contient `client\_python`.



Exemple :



```cmd

cd /d "D:\\The last signal\\Map\_3D\\V6"

```



Vérifier le contenu :



```cmd

dir

```



\## 4. INSTALLATION DES DÉPENDANCES



\### 4.1 Mettre pip à jour



```cmd

python -m pip install --upgrade pip

```



\### 4.2 Dépendances indispensables



Voici les principales bibliothèques externes utilisées par le code de la map :



| Dépendance | Utilité |

|---|---|

| NumPy | Calculs numériques, terrain et coordonnées |

| VisPy | Rendu graphique 3D |

| GLFW | Gestion de la fenêtre graphique |

| PyOpenGL | Accès à OpenGL |

| Pillow | Gestion des images et textures |



Installation :



```cmd

python -m pip install numpy vispy glfw PyOpenGL Pillow

```



\### 4.3 Dépendances de développement



Ces bibliothèques sont facultatives pour lancer la map. Elles servent aux tests et à la maintenance du code.



```cmd

python -m pip install pytest pytest-cov black flake8 radon pylint bandit interrogate

```



\### 4.4 Dépendances non nécessaires au lancement autonome



Dans les fichiers examinés de cette archive :



\- `PySide6` n'est pas importé par le code de la map.

\- `cryptography` n'est pas importé.

\- `markdown` n'est pas importé.



Elles ne sont donc pas nécessaires pour lancer cette version de la map.



\## 5. VÉRIFICATION DES DÉPENDANCES



Vérifier que les principales bibliothèques graphiques sont installées :



```cmd

python -c "import numpy, vispy, glfw, OpenGL, PIL; print('DEPENDANCES GRAPHIQUES OK')"

```



Vérifier les éventuels conflits :



```cmd

python -m pip check

```



Afficher les paquets installés :



```cmd

python -m pip list

```



\## 6. LANCEMENT DE LA MAP 3D



Toutes les commandes suivantes doivent être exécutées depuis le dossier racine du projet.



\### 6.1 MODE PERFORMANCE



<badge color="success">Recommandé pour commencer</badge>



Mode optimisé pour privilégier la fluidité.



```cmd

python -m client\_python.world3d --quality performance --size 960x540

```



\### 6.2 MODE LOW



Qualité graphique faible.



```cmd

python -m client\_python.world3d --quality low --size 1280x720

```



\### 6.3 MODE MEDIUM



Qualité graphique moyenne.



```cmd

python -m client\_python.world3d --quality medium --size 1280x720

```



\### 6.4 MODE HIGH



Qualité graphique élevée.



```cmd

python -m client\_python.world3d --quality high --size 1920x1080

```



\### 6.5 MODE AUTO



Qualité adaptative.



```cmd

python -m client\_python.world3d --quality auto --size 1280x720

```



Le mode AUTO commence en qualité LOW et ajuste ensuite le niveau selon les performances mesurées.



\*\*Niveaux disponibles :\*\*



\- `performance`

\- `low`

\- `medium`

\- `high`

\- `auto`



\## 7. OPTIONS SUPPLÉMENTAIRES



\### 7.1 Choisir une graine de génération



La graine permet de contrôler la génération du monde.



```cmd

python -m client\_python.world3d --seed 12345

```



\### 7.2 Modifier l'heure du monde



```cmd

python -m client\_python.world3d --hour 12

```



L'heure doit être comprise entre 0 et 24.



\### 7.3 Activer le plein écran



```cmd

python -m client\_python.world3d --fullscreen

```



\### 7.4 Modifier la résolution



Exemple :



```cmd

python -m client\_python.world3d --quality low --size 1600x900

```



\### 7.5 Combiner plusieurs paramètres



Exemple :



```cmd

python -m client\_python.world3d --quality performance --size 1280x720 --seed 12345 --hour 17.3

```



\### 7.6 Afficher toutes les options disponibles



```cmd

python -m client\_python.world3d --help

```



\## 8. COMMANDES ET TOUCHES EN JEU



| Touche | Fonction |

|---|---|

| ZQSD / WASD | Déplacement |

| Flèches directionnelles | Déplacement |

| Souris | Orientation de la caméra |

| Maj | Courir |

| Espace | Sauter |

| V | Changer de vue 1re / 3e personne |

| E | Entrer ou sortir d'un bâtiment accessible |

| T | Changer l'heure |

| R | Activer / modifier la pluie |

| M | Afficher la carte |

| H | Afficher l'aide |

| Échap | Quitter |



Cliquer dans la fenêtre si nécessaire pour capturer la souris.



\## 9. CONSOLE INTÉGRÉE



La console intégrée permet d'exécuter des commandes directement dans le jeu.



Appuyer sur :



```text

TAB

```



\### Afficher l'aide



```text

/help

```



\### Téléportation vers un carré de la carte



```text

/tp 27

```



\### Téléportation avec coordonnées



```text

/tp 500 700

```



Les coordonnées sont exprimées en mètres.



\## 10. DÉPANNAGE



\### 10.1 Erreur : No module named 'OpenGL'



Installer PyOpenGL :



```cmd

python -m pip install PyOpenGL

```



\### 10.2 Erreur : Could not import backend Glfw



Installer GLFW :



```cmd

python -m pip install glfw

```



\### 10.3 Erreur : No module named 'vispy'



```cmd

python -m pip install vispy

```



\### 10.4 Vérifier l'interpréteur Python



```cmd

where python

python --version

python -m pip --version

```



Attention : il faut installer les bibliothèques avec le même interpréteur Python que celui utilisé pour lancer la map.



\### 10.5 Réinstaller les dépendances



Si une installation est endommagée :



```cmd

python -m pip install --force-reinstall numpy vispy glfw PyOpenGL Pillow

```



\## 11. TESTS DU PROJET



Installer les outils de test :



```cmd

python -m pip install pytest pytest-cov

```



Lancer les tests :



```cmd

python -m pytest tests/test\_world3d.py

```



Lancer les tests avec couverture :



```cmd

python -m pytest --cov=client\_python.world3d tests/test\_world3d.py

```



\## 12. CACHE DU MONDE



Le projet utilise un cache pour conserver certaines données générées.



Emplacement :



```text

%USERPROFILE%\\.cache\\the\_last\_signal

```



Le premier lancement peut être plus long que les suivants, car le monde doit être généré.



Les lancements suivants peuvent réutiliser les données enregistrées dans le cache.



\## 13. LANCEMENT RAPIDE



Une fois les dépendances installées, voici les commandes à utiliser pour démarrer rapidement la map.



```cmd

cd /d "D:\\The last signal\\Map\_3D\\V6"

python -m client\_python.world3d --quality performance --size 960x540

```



Pour passer en qualité moyenne :



```cmd

python -m client\_python.world3d --quality medium --size 1280x720

```



Pour passer en qualité élevée :



```cmd

python -m client\_python.world3d --quality high --size 1920x1080

```



\---



\## INFORMATIONS DU PROJET



\*\*Nom :\*\* The Last Signal  

\*\*Module :\*\* World3D  

\*\*Version :\*\* V6  

\*\*Langage :\*\* Python  

\*\*Rendu 3D :\*\* VisPy / OpenGL  

\*\*Gestion de fenêtre :\*\* GLFW  



\*\*Fin du guide — The Last Signal\*\*

