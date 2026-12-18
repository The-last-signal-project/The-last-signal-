# THE LAST SIGNAL V1
## Guía de instalación para Windows

¡Bienvenido a **The Last Signal**!

Esta guía te ayudará a descargar, instalar e iniciar el juego en Windows.

---

## 1. Requisitos del sistema

Antes de empezar, asegúrate de disponer de:

- Windows 10 o Windows 11 (64 bits).
- Una conexión a Internet.
- Varios GB de espacio libre en el disco.
- Permisos de administrador.
- `winget` (Administrador de paquetes de Windows).

> **Advertencia:** La instalación de Visual Studio Build Tools puede requerir varios GB de espacio en disco y un reinicio de Windows.

---

## 2. Descarga del proyecto

1. Visita el repositorio oficial:  
   https://github.com/The-last-signal-project/The-last-signal-

2. Haz clic en el botón **Code**.
3. Selecciona **Download ZIP**.
4. Extrae el archivo descargado en una carpeta de tu elección.
5. Abre la carpeta del proyecto.

Deberías encontrar los siguientes archivos y carpetas:

```text
The-last-signal/
├── client_python/
├── server_rust/
├── requirements.txt
├── start.ps1
└── install_windows.bat
```

---

## 3. Instalación de las dependencias

El proyecto incluye un instalador automático para Windows.

1. Abre la carpeta del proyecto.
2. Busca el archivo `install_windows.bat`.
3. Haz clic derecho sobre el archivo.
4. Selecciona **Ejecutar como administrador**.
5. Autoriza las instalaciones si Windows solicita permiso.
6. Espera hasta que finalice la instalación.

El instalador se encarga de instalar y configurar:

- **Python 3.14**: entorno de ejecución del cliente del juego.
- **Rust y Cargo**: compilación del servidor.
- **Visual Studio Build Tools**: herramientas de compilación de C++.
- **Git**: gestión del código fuente.
- **Dependencias de Python**: bibliotecas necesarias para el juego.
- **Entorno virtual**: instalación aislada de las dependencias.
- **Compilación del servidor Rust**.

La instalación puede tardar varios minutos.

No cierres la ventana mientras el proceso esté en ejecución.

> Si Windows necesita reiniciarse para terminar de instalar las herramientas, reinicia el ordenador y vuelve a ejecutar el instalador.

---

## 4. Iniciar The Last Signal

Una vez finalizada la instalación, puedes iniciar el juego.

### Método 1: Desde el instalador

Si el instalador te ofrece iniciar el juego, selecciona **Sí**.

### Método 2: Inicio manual

1. Abre la carpeta del proyecto.
2. Abre una terminal de PowerShell en esa carpeta.
3. Ejecuta el siguiente comando:

```powershell
powershell -ExecutionPolicy Bypass -File .\start.ps1
```

El script inicia el servidor local y, a continuación, ejecuta el cliente del juego.

---

## 5. Solución de problemas

### No se encuentra Python

Reinicia Windows y vuelve a ejecutar el instalador.

### No se encuentra Rust o Cargo

Asegúrate de que Rust esté instalado. Si es necesario, reinicia el ordenador y vuelve a ejecutar el instalador.

### Error de compilación de C++

Asegúrate de que Visual Studio Build Tools esté instalado con la carga de trabajo **Desarrollo para el escritorio con C++**.

### El juego no se inicia

Comprueba que todas las dependencias se hayan instalado correctamente.

Revisa los mensajes que aparecen en la terminal para identificar el error.

Si el problema persiste, informa de ello en la sección [Problemas del proyecto](https://github.com/The-last-signal-project/The-last-signal-/issues).

---

## 6. Acerca de V1

V1 es una versión de prueba inicial de The Last Signal.

Algunas funciones pueden estar incompletas o cambiar en futuras actualizaciones.

**Importante:** El proceso de inicio actual utiliza un servidor local. Esto no significa que haya un servidor público disponible.

---

## 7. Soporte y comunidad

¿Has encontrado algún problema o quieres informar de un error?

Visita el repositorio oficial:

[The Last Signal — GitHub](https://github.com/The-last-signal-project/The-last-signal-)

También puedes visitar la sección de [Incidencias](https://github.com/The-last-signal-project/The-last-signal-/issues).

---

**The Last Signal — Guía de instalación V1**

*¡Gracias por participar en las primeras pruebas del proyecto!*
