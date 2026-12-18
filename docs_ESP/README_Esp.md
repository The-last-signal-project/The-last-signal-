# 📚 The Last Signal Online

<img width="1408" height="768" alt="Gemini_Generated_Image_tig9jktig9jktig9" src="https://github.com/user-attachments/assets/b8f7d28b-d2b1-4b1b-96b1-6382d06b9b5d" />

## 🌐 **Idiomas de la documentación**

🇫🇷 **[Français] — ➡️[Version Francaise](../README.md)**<br>
🇬🇧 **[English]— ➡️[Version Anglaise](../docs_ENG/README_ENG.md)**<br>
🇪🇸 **Español  —  Actualmente está consultando la versión en español**<br>
🇯🇵 **日本語 — ➡️[Version Japonais](../docs_JP/docJP.md)**<br>

> Documentación oficial del proyecto

Bienvenido a la documentación oficial de **The Last Signal Online**.

Esta documentación está organizada como una **wiki** para facilitar la navegación entre los diferentes documentos del proyecto.

---

## 🗂 Documentación

## 🎮 Diseño del juego (Game Design)

> Define la visión, las mecánicas y las reglas del juego.

| Documento | Descripción |
|-----------|-------------|
| 📖 [Game Design Document (GDD)](gdd/README.md) | Punto de entrada de todo el diseño del juego. |

---

## 🏗 Documentación técnica

> Describe el funcionamiento interno del motor y de la arquitectura.

| Documento | Descripción |
|-----------|-------------|
| 🏗 [Technical Design Document (TDD)](tdd/README.md) | Arquitectura técnica general. |
| 🖥 [Arquitectura](ARCHITECTURE.md) | Organización del código y de los módulos. |
| 🗄 [Base de datos](DATABASE.md) | Estructura de PostgreSQL. |
| 🌐 [Red](NETWORK.md) | Comunicación Cliente ↔ Servidor. |

---

## 🌍 Universo

| Documento | Descripción |
|-----------|-------------|
| 📚 [Lore](lore/README.md) | Universo, argumento e historia. |
| 🎮 [Jugabilidad](gameplay/README.md) | Mecánicas del juego. |

---

## 📅 Gestión del proyecto

| Documento | Descripción |
|-----------|-------------|
| 📅 [Hoja de ruta](ROADMAP.md) | Planificación del desarrollo. |
| 👥 [Equipo](TEAM.md) | Organización del estudio. |
| 💻 [Normas de desarrollo](CODING_RULES.md) | Convenciones de Git, Python, Rust… |

---

## 📜 Historial

| Documento | Descripción |
|-----------|-------------|
| 📝 [Registro de cambios](CHANGELOG.md) | Historial de versiones del proyecto. |

---

# 📊 Estado del proyecto

| Módulo | Estado |
|---------|:----:|
| 📚 Documentación | 🟡 En curso |
| 🐍 Cliente Python | 🟡 En proceso de reestructuración |
| 🦀 Servidor Rust | ⚪ No iniciado |
| 🌐 Red | ⚪ No iniciada |
| 🗄 Base de datos | ⚪ No iniciada |
| 🎮 Jugabilidad | 🟢 Prototipo |
| 🌍 Mundo | 🟢 Prototipo |

---

# 📂 Estructura de la documentación

```text
docs/
│
├── README.md
│
├── gdd/
│   ├── README.md
│   ├── 01_VISION.md
│   ├── 02_UNIVERSO.md
│   ├── 03_ESCENARIO.md
│   ├── 04_CRONOLOGIA.md
│   ├── 05_FACCIONES.md
│   ├── 06_REGIONES.md
│   ├── 07_CIUDADES.md
│   ├── 08_MAZMORRAS.md
│   ├── 09_PERSONAJES.md
│   ├── 10_CREACION_PERSONAJE.md
│   ├── 11_PROGRESION.md
│   ├── 12_ESTADISTICAS.md
│   ├── 13_HABILIDADES.md
│   ├── 14_CLASES.md
│   ├── 15_JUGABILIDAD.md
│   ├── 16_COMBATE.md
│   ├── 17_IA.md
│   ├── 18_MONSTRUOS.md
│   ├── 19_JEFES.md
│   ├── 20_INVENTARIO.md
│   ├── 21_EQUIPAMIENTO.md
│   ├── 22_OBJETOS.md
│   ├── 23_BANCO.md
│   ├── 24_COFRES.md
│   ├── 25_ECONOMIA.md
│   ├── 26_COMERCIO.md
│   ├── 27_CASA_DE_SUBASTAS.md
│   ├── 28_MONEDAS.md
│   ├── 29_PROFESIONES.md
│   ├── 30_CRAFTEO.md
│   ├── 31_RECOLECCION.md
│   ├── 32_MAPA.md
│   ├── 33_BIOMAS.md
│   ├── 34_CLIMA.md
│   ├── 35_DIA_NOCHE.md
│   ├── 36_GUILDAS.md
│   ├── 37_GRUPOS.md
│   ├── 38_CHAT.md
│   ├── 39_PVE.md
│   ├── 40_PVP.md
│   ├── 41_MISIONES.md
│   ├── 42_EVENTOS.md
│   ├── 43_LOGROS.md
│   ├── 44_HUD.md
│   ├── 45_MENUS.md
│   ├── 46_ACCESIBILIDAD.md
│   ├── 47_MUSICA.md
│   ├── 48_AMBIENTES.md
│   ├── 49_EFECTOS_SONOROS.md
│   ├── 50_DIRECCION_ARTISTICA.md
│   ├── 51_ARTE_CONCEPTUAL.md
│   ├── 52_MODELOS_3D.md
│   ├── 53_ANIMACIONES.md
│   ├── 54_EXTENSIONES.md
│   └── 55_IDEAS.md
│
├── tdd/
├── lore/
├── gameplay/
├── ARCHITECTURE.md
├── DATABASE.md
├── NETWORK.md
├── ROADMAP.md
├── TEAM.md
└── CODING_RULES.md
```

---

# 🚀 Objetivo del proyecto

Crear **The Last Signal Online**, un MMORPG de supervivencia postapocalíptico que ofrece:

- 🌍 Un mundo persistente
- 👥 Varios cientos de jugadores simultáneos
- ⚔️ PvE y PvP
- 🏰 Gremios
- 💰 Economía entre jugadores
- 🛠 Artesanía
- 📖 Una historia en constante evolución

---

# 👥 Equipo

| Nombre | Función |
|--------|---------|
| Morgan Piva | Director y fundador |
| Cyril Capiez | Subdirector y desarrollador principal |

---

<img width="1024" height="559" alt="image" src="https://github.com/user-attachments/assets/d96d0663-e01c-4911-841e-838f23e0e7cb" />

> **Versión de la documentación:** 1.0.0
