# Versionado — The Last Signal

## 1. Propósito

Este documento define la convención de versionado utilizada por **The Last Signal**.

El proyecto utiliza un sistema de versionado personalizado con el siguiente formato:

`MAJOR.MINOR.PATCH`

Esta convención se utiliza para rastrear la evolución del proyecto. Un número de versión no garantiza que el juego sea estable, completo o esté disponible públicamente.

## 2. Componentes de la versión

### MAJOR

Se incrementa cuando comienza un nuevo ciclo de desarrollo principal.

Ejemplo:

- `1.1.0` → `2.0.0`

### MINOR

Se incrementa cuando se introduce un hito de desarrollo significativo o un conjunto sustancial de nuevas funcionalidades.

El número de PATCH se reinicia a cero.

Ejemplo:

- `1.0.16` → `1.1.0`

### PATCH

Se incrementa para mejoras menores y correcciones de errores.

Ejemplo:

- `1.0.15` → `1.0.16`

## 3. Ejemplos

| Versión | Significado |
|---|---|
| `1.0.0` | Inicio del proyecto |
| `1.0.1` | Primera evolución |
| `1.0.15` | Versión actual de desarrollo |
| `1.1.0` | Nuevo hito principal de desarrollo |
| `2.0.0` | Nuevo ciclo de desarrollo principal |

## 4. Estabilidad y lanzamientos

El número de versión no refleja necesariamente la estabilidad del proyecto.

Una versión `1.x.x` puede seguir siendo experimental, estar incompleta o encontrarse en desarrollo activo.

Crear una nueva versión no implica automáticamente que deba publicarse un GitHub Release.

## 5. Convención personalizada

Esta convención está inspirada en Semantic Versioning (SemVer), pero sus reglas están adaptadas a las necesidades de The Last Signal.

Las reglas definidas en este documento tienen prioridad para la numeración de versiones interna del proyecto.
