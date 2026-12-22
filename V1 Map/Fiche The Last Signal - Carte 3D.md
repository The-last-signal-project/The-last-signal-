# The Last Signal - Carte 3D : fiche d'installation et de depannage

## 1. Dependances Python

Python 3.10 ou plus recent (teste avec 3.14 sur Windows).

| Paquet | Role |
|---|---|
| numpy | calcul du monde (terrain, arbres, collisions) |
| pillow | affichage de l'interface (HUD, minicarte) |
| vispy | rendu OpenGL |
| glfw | fenetre, clavier et souris |
| PyOpenGL | rendu des arbres instancies (obligatoire) |

### Windows (Invite de commandes)
```
pip install numpy pillow vispy glfw PyOpenGL
```
Si `pip` n'est pas reconnu :
```
python -m pip install numpy pillow vispy glfw PyOpenGL
```

### Linux (Debian / Ubuntu)
```
sudo apt install python3 python3-pip libglfw3 libgl1 mesa-utils
pip install numpy pillow vispy glfw PyOpenGL
```
Si pip refuse (erreur "externally managed environment") :
```
python3 -m venv venv
source venv/bin/activate
pip install numpy pillow vispy glfw PyOpenGL
```
Sur Fedora : `sudo dnf install glfw mesa-libGL`.

## 2. Lancer la carte

Se placer dans le dossier qui CONTIENT `client_python` (pas dedans).

### Windows
```
cd /d "D:\The last signal\world3d"
python -m client_python.world3d --quality medium
```
### Linux
```
cd ~/chemin/vers/le/depot
python3 -m client_python.world3d --quality medium
```

La generation du monde prend 10 a 40 secondes au demarrage : c'est normal.

### Options
| Option | Effet |
|---|---|
| --quality low / medium / high | qualite du rendu |
| --size 1280x720 | taille de la fenetre |
| --fullscreen | plein ecran |
| --hour 18 | heure de la journee (0 a 24) |
| --seed 42 | autre variante du monde |

### Touches
ZQSD / WASD / fleches : se deplacer. Souris : regarder. Maj : courir. Espace : sauter.
V : changer de vue. T : changer l'heure. R : pluie. M : carte. H : aide. Echap : quitter.

### Ou aller
Vous apparaissez dans la ville en ruine (sud-ouest). La foret est au centre, la montagne enneigee au nord-est. Suivez les routes et les sentiers.

## 3. Si ca lag

1. Baisser la qualite et la fenetre :
```
python -m client_python.world3d --quality low --size 1280x720
```
2. Windows : forcer la carte graphique dediee. Reglages, Systeme, Affichage, Graphismes, ajouter `python.exe` (dossier d'installation de Python), Options, "Hautes performances".
3. Mettre a jour les pilotes de la carte graphique (NVIDIA, AMD ou Intel).
4. Fermer les autres programmes lourds (navigateur, jeux, OBS).
5. Portable : brancher le chargeur et activer le mode performance.
6. Si ca lag encore en `low`, noter le modele de la carte graphique et si le lag est partout ou seulement en ville/foret, et le transmettre pour optimiser.

## 4. Erreurs frequentes

| Message | Solution |
|---|---|
| No module named 'client_python' | Vous n'etes pas dans le bon dossier : `cd` vers le dossier qui contient `client_python` |
| No module named 'OpenGL' | `pip install PyOpenGL` |
| No module named 'glfw' / 'vispy' / 'PIL' | `pip install glfw vispy pillow` |
| Failed to resolve 'pypi.org' | Pas d'internet : verifier la connexion, desactiver VPN/proxy, reessayer |
| Invalid requirement 'PyOpenGL.' | Un point s'est glisse a la fin de la commande, le retirer |
| 'D:\The' n'est pas reconnu | Un chemin a ete colle comme une commande : taper `cd /d "chemin"` |
| Fenetre noire ou plantage OpenGL | Mettre a jour les pilotes graphiques, essayer `--quality low` |
| Linux : libglfw ou libGL introuvable | `sudo apt install libglfw3 libgl1` |

## 5. Limites de cette version
- Pas d'ombres portees.
- Mode en ligne non active : le serveur Rust est limite a une zone de 1000x700.
- Performances non mesurees sur GPU reel.
